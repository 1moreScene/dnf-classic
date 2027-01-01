//! 49561E 与 42CA64 用 211 和房间 UID 索引怪物。控制角色身份单独写在运动包里。
use crate::global::object::GetDirection;
use super::attack_motion::{BANTU_RELEASE, BANTU_THROW, BITE_RELEASE, BITE_START};
mod skill_effect;
use super::*;
use crate::character::state::CharacterState;
use dnf_protocol::{nudp::PeerMessage, peer::*};

#[derive(Default)]
pub(super) struct Replica {
    /// 6A7F7F、6A7FA2 将破魔符本次命中与该目标绑定，1A 仅含施放者标识。
    pub(super) nirvana_owner: Option<[u16;2]>,
    pub(super) nirvana_kill: Option<SkillEffectPacket<0>>,
    pub(super) armor: Vec<MonsterArmorPacket>,
    pub(super) reflections: Vec<reflection::Pending>,
    pub(super) reflected: Vec<PeerMessage>,
    /// 500840 对每次非空目标变化独立发送 20h，不能合并同帧中途改变过的目标。
    pub(super) targets: Vec<dnf_protocol::peer::MonsterTargetPacket>,
    /// 4C3820 按属性来源分别累计 +2218 的伤害和 +2240 的次数。控制权交接保留已有记录。
    contributions: Vec<([u16; 2], i32, u16)>,
    /// 本次受击的资源变化及其击杀归属，与后续命中的来源分开。
    pub(super) delayed: Vec<(crate::character::equipment_effects::Restore, Option<u16>)>,
    pub(super) outgoing_mp: Option<MpPacket>,
    pub(crate) last_hit: crate::combat::damage_number::LastHit,
    pub(super) reports: Vec<HpDamagePacket>,
    /// 同帧致死与后续追加段按原顺序夹在死亡状态和零 HP 之间发送。
    lethal_reports: Vec<HpDamagePacket>,
    motion: Option<(MotionPacket, i32)>,
    hp: Option<i32>,
    /// 对等 HP 先于频道 38 抵达时，保留能继续战斗的上一次生命。
    pub(super) pending_death: Option<i32>,
    /// 分配前已由本机确认的扣血必须先于同一条可靠连接中的 06 抵达。
    pub(super) outgoing_hp: Option<HpPacket>,
    /// 换主后的首份状态是动作基准，相同攻击不能再次触发已消费的投掷帧。
    pub(super) resuming: bool,
}

/// AFD705、AEDBE8 的 33h 和 34h 必须先于受体因该命令提交的 05h。
/// 攻击首帧可生成子物件，保留 05h 在这些 15h 之前，且不能越过来源本身的创建。
fn passive_attack_position(
    packets: &[PeerMessage],
    source: [u16; 2],
    command: SummonCommandPacket,
) -> Result<usize> {
    // 忙碌的受体也能收到命令。只移动同一受体、同一原槽的状态前置消息。
    for (i, msg) in packets.iter().enumerate().rev() {
        if msg.opcode == CREATE_PASSIVE_OBJECT
            && PassiveObjectHeader::decode(&msg.body)?.identity == source
        {
            break;
        }
        if msg.opcode != SET_STATE {
            continue;
        }
        let state = SetStatePacket::decode_body(&msg.body)?;
        if [state.network_id, state.object_id] == command.target {
            if state.state == CharacterState::NormalAttack.native_code() as u8
                && let [slot] = state.arguments[..]
                && command.command == SummonCommand::Attack(slot)
            {
                return Ok(i);
            }
            break;
        }
    }
    Ok(packets.len())
}

/// 04 保留控制席的剩余加速时长，换主时不从当前位置重新计算初速。
pub(super) fn hover_motion(p: &MotionPacket) -> Option<crate::physics::MotionAxis> {
    (p.acceleration[2] != 0 && p.remaining[2] > 0).then_some(crate::physics::MotionAxis {
        position: p.position[2],
        velocity: p.velocity[2],
        acceleration: p.acceleration[2],
        acceleration_remaining_ms: p.remaining[2],
    })
}

impl Replica {
    /// 04 已给出收包时的轴和位置，当前帧只积分校正之后的时间，命中停顿仍由调用者扣除。
    pub(super) fn motion_elapsed(&self, now: i32, dt: i32) -> i32 {
        self.motion.map_or(dt, |(_, at)| now.wrapping_sub(at).clamp(0, dt))
    }

    /// 交接时清除运动与生命发送基准，保留尚未收到 38 的致死状态。
    pub(super) fn reset(&mut self) {
        self.motion = None;
        self.hp = None;
        self.targets.clear();
        self.armor.clear();
        self.reflections.clear();
    }
}

impl Monster {
    /// 4C2700 对离场活动对象删除 +2218 伤害及 +2240 次数；不让旧来源污染后续身份。
    pub(super) fn forget_damage_source(&mut self, id: [u16; 2]) {
        self.sync.contributions.retain(|row|row.0 != id);
    }
    /// 4BF9A0 复用 +2218 累计伤害，同一对象跨控制权交接不另建选敌加分表。
    pub(super) fn damage_contribution(&self, id: [u16; 2]) -> i32 {
        self.sync.contributions.iter().find(|row| row.0 == id).map_or(0, |row| row.1)
    }

    /// 4C3A88 在生命限幅前取差值，4C3B5C 只对正值调用 +564。
    pub(super) fn record_damage(&mut self, id: [u16; 2], damage: i32) {
        if damage <= 0 { return; }
        if let Some((_, total, count)) = self.sync.contributions.iter_mut().find(|v|v.0==id) {
            *total = total.wrapping_add(damage);
            *count = count.wrapping_add(1);
        } else {
            self.sync.contributions.push((id, damage, 1));
        }
    }

    /// 目标控制端结算之后逐次交付，不能由帧末净 HP 变化合并多段攻击。
    pub fn take_damage_reports(&mut self) -> Vec<HpDamagePacket> {
        std::mem::take(&mut self.sync.reports)
    }

    /// 14 也会在接收端写 HP。先让 04、05 交付末帧和死亡动作，避免分批收包时按默认动作发射。
    pub fn publish_damage_report(&mut self, report: HpDamagePacket, out: &mut Vec<PeerMessage>) {
        if report.hp == 0 && self.is_map_monster() && self.death.is_some() && !self.acknowledged {
            self.sync.lethal_reports.push(report);
        } else {
            out.push(report.message());
        }
    }

    /// 起手帧可能创建其他对象，先让接收席装入相应动作。鲁卡斯的分身也可独立施放。
    fn state_before_creation(&self) -> bool {
        // 首帧可以连续创建，必须先让接收席切到对应的攻击 ACT 再核对 33h 和 15h。
        // 7CF2EA、7D0DD6、7D1193 的枪口取本帧机体坐标。首次 04 仍须等 16h 登记来源。
        self.air_machine.is_some() && self.sync.motion.is_some()
            || self.zepplin.as_ref().is_some_and(|s| s.pending_unload || matches!(self.state,State::Attack(_))) && self.hp > 0
            || self.nugol.is_some() && self.hp>0 || (self.is_map_monster() && self.hp > 0 && matches!(self.state, State::Attack(_))
            && !self.attack_body().creations.is_empty())
            || (self.is_map_monster() && self.hp > 0 && self.data.native.as_ref().is_some_and(|n| !n.lasers.is_empty()))
            || ((self.casillas.is_some() || self.luis_departure_limit().is_some()) && self.state==State::Down)
            || (self.data.summon_skill.is_some() && matches!(self.state,State::Attack(_)))
            || (self.is_map_monster() && (self.drake.is_some() || self.golem.is_some() && self.hp > 0))
            || self.is_map_monster() && self.hp>0 && (self.hunter_command().is_some() || self.rolling_hunter() || self.throwing_eye())
            || (self.hakudo.is_some() || self.cold.is_some() || matches!(self.info.monster_index,1040..=1043)) && self.hp>0 && matches!(self.state,State::Attack(_))
            || (sky_dragon::lakius(self.info.monster_index) || self.lord.is_some() || self.data.statue.is_some()) && self.hp > 0
    }

    /// 7CD11F 移出场前按 5228A0 的运动基准更新爆炸来源。15h 核对枪口或落点时不能读取上一帧坐标。
    pub(super) fn publish_creation_motion(&mut self, party: &mut PartyFrame<'_>, now: i32) {
        if party.others.is_empty() || !party.controller { return; }
        let Some((last, _)) = self.sync.motion else { return; };
        let packet = MotionPacket {
            position: self.position,
            direction: self.right.into(),
            velocity: [0.; 3],
            acceleration: [0; 3],
            remaining: [0; 3],
            ..last
        };
        packet.collect(&mut self.sync.motion, now, &mut party.summons.created);
    }

    /// 原 51F090 登记的身份与 51CC50 查找键。
    pub fn identity(&self) -> [u16; 2] {
        self.summon
            .as_ref()
            .map_or([MONSTER as u16, self.info.monster_unique_id], |s| {
                s.row.identity
            })
    }

    /// 7AC4A0 先压入技能行号，再提交普通攻击状态。站立和步行共用状态零。
    pub(super) fn state_packet(&self) -> SetStatePacket {
        if let Some(super::mechanic::GroundOrder::Leap{point,..})=self.rx78.as_ref().and_then(|r|r.order) {
            let [network_id,object_id]=self.identity();
            return SetStatePacket{network_id,object_id,state: mechanic::COUNTDOWN_JUMP, arguments: point.to_vec()};
        }
        if let Some(packet)=self.air_state(){return packet}
        if let Some(packet)=self.casillas_packet(){return packet}
        if let Some(packet)=self.nen_flower_packet(){return packet}
        if self.eye_dying() {
            let [network_id, object_id] = self.identity();
            return SetStatePacket { network_id, object_id, state: CharacterState::Down.native_code() as u8, arguments: vec![] };
        }
        // 811753 的初始状态 22 供本地查询，客户端各自推进 +6F8，不提交普通 05。
        if self.soldier_sleeping() {
            let [network_id, object_id] = self.identity();
            return SetStatePacket { network_id, object_id, state: 22, arguments: vec![] };
        }
        // 80AC70 的防御主体与原 AI 模式 22 分开，05 只携带状态 17。
        if self.knight_defending() && self.hp > 0 && self.state == State::Waiting {
            let [network_id, object_id] = self.identity();
            return SetStatePacket { network_id, object_id, state: 17, arguments: vec![] };
        }
        if self.chandelier_falling() && self.hp > 0 {
            let [network_id, object_id] = self.identity();
            return SetStatePacket { network_id, object_id, state: 19, arguments: vec![] };
        }
        if self.burrowing() {
            let [network_id,object_id]=self.identity();
            let state=if self.attack_motion.underground.is_some(){18}else{17};
            return SetStatePacket{network_id,object_id,state,arguments:vec![]};
        }
        if self.eye_laser() && self.attack_motion.extra == Some(0) {
            let [network_id, object_id] = self.identity();
            return SetStatePacket {network_id,object_id,state:17,arguments:vec![]};
        }
        if let Some((state, arguments)) = self.hold_packet().or_else(|| self.bite_packet()).or_else(||self.huntress_packet()) {
            let [network_id, object_id] = self.identity();
            return SetStatePacket {
                network_id,
                object_id,
                state,
                arguments,
            };
        }
        let (state, arguments) = match self.state {
            State::Spirit(state)=>{
                let [network_id,object_id]=self.identity();
                return SetStatePacket{network_id,object_id,state,arguments:if matches!(state,17|22) {
                    self.ador.decoy.packet_target.into_iter().flatten().map(i32::from).collect()
                }else{vec![]}};
            }
            State::Custom(dendroid::ROOT_SLOT) if self.tree.is_some() => (
                CharacterState::JobSpecific(i32::from(dendroid::ROOT)),
                vec![self.root_kind()],
            ),
            State::Custom(slot)=>{
                let [network_id,object_id]=self.identity();
                if self.bones.is_some() && matches!(slot,4|5) {
                    return SetStatePacket{network_id,object_id,state:21,arguments:vec![(slot-4) as i32]};
                }
                if self.legion_sliding() {
                    let target = self.knight.as_ref().and_then(|k| k.slide_target).expect("Legion target");
                    return SetStatePacket{network_id,object_id,state:23,arguments:target.map(i32::from).to_vec()};
                }
                if self.lord.is_some() && slot==0 {
                    return SetStatePacket{network_id,object_id,state:17,arguments:vec![lord_of_light::ALTITUDE]};
                }
                if slot==1 && let Some(split)=self.dragon.as_ref().and_then(|d|d.split) {
                    return SetStatePacket{network_id,object_id,state:18,arguments:vec![split.side.into(),split.uid.into()]};
                }
                if let Some(d) = &self.doll_master {
                    return SetStatePacket{network_id,object_id,state:17,arguments:vec![d.cast]};
                }
                return SetStatePacket{network_id,object_id,state:FIRST_CUSTOM_STATE + slot as u8,arguments:vec![]};
            }
            State::Ritual(r) => {
                let [network_id, object_id] = self.identity();
                let (state, arguments) = r.encode();
                return SetStatePacket {
                    network_id,
                    object_id,
                    state,
                    arguments,
                };
            }
            State::Attack(i) => {
                let slot = self.data.skills[i].index as i32;
                // 852D97、852DD2 分开读取直线的纵坐标和间距、环形攻击的随机参数。
                let args = match (self.data.attack_motion.kinol.is_some(), slot, self.attack_motion.line) {
                    _ if self.rune_arguments().is_some() => self.rune_arguments().unwrap().to_vec(),
                    (_, 5, _) if self.white_target().is_some() => {
                        let [a,b] = self.white_target().unwrap();
                        vec![5, a.into(), b.into()]
                    }
                    (true, 1, Some(y)) => vec![1, y, 80],
                    (true, 2, Some(arg)) => vec![2, arg],
                    _ => vec![slot],
                };
                (CharacterState::NormalAttack, args)
            }
            State::Knockback(_) => (CharacterState::Knockback, self.reaction.arguments.clone()),
            State::Damage => (CharacterState::Damage, self.reaction.arguments.clone()),
            State::Sitting => (CharacterState::SittingMotion, vec![]),
            // 81D6E8 的原槽一在 +238 内直接转入跳跃；两端都须经过攻击的冷却与附加。
            State::Jump(_) if self.hunter_attack_jump() => (CharacterState::NormalAttack, vec![1]),
            State::Jump(phase) => (CharacterState::Jump, self.jump_arguments(phase)),
            // 525D09、5271E5、4CC665、4C96D7 与 5C5151、6E5BE8、720F8F、73C7A5、5D05E3 传空参数。
            // 5D8151、5D8160 另写两个零。
            State::Held if self.held_by_desperado() => (CharacterState::Down, vec![0, 0, 1]),
            State::Held if self.held.is_some_and(|g| g.deferred_death.is_none())
                || self.statuses.as_ref().is_some_and(|s| s.immobilized())
                || self.reaction.runtime.brawler.held()
                || self.white.as_ref().is_some_and(|w|w.resting()) => (CharacterState::Down, vec![]),
            State::Held => (CharacterState::Down, vec![0, 0]),
            State::Down => (
                CharacterState::Dead,
                self.death.iter().map(|d| d.action).collect(),
            ),
            // 7E85E5 的食尸鬼写 17，7ACFC7 写 18。仅供本地查询，不走咬击的 05。
            State::ComeIn => (CharacterState::JobSpecific(if self.rising() { 17 } else { 18 }), vec![]),
            State::Waiting | State::Moving => (CharacterState::Standing, vec![]),
        };
        let [network_id, object_id] = self.identity();
        SetStatePacket {
            network_id,
            object_id,
            state: if self.summon.as_ref().is_some_and(|s| s.exiting) {
                summon::EXIT_STATE
            } else {
                state.native_code() as u8
            },
            arguments,
        }
    }

    /// 普通帧与交接前最后一次扣血共用 0C 的绝对值和差值。
    pub(super) fn hp_change(&self) -> Option<HpPacket> {
        (self.sync.hp != Some(self.hp)).then(|| HpPacket {
            identity: self.identity(),
            requested: self.hp,
            decrease: self
                .sync
                .hp
                .unwrap_or_else(|| self.data.durability.initial(self.data.hp))
                - self.hp,
        })
    }

    /// 同一控制周期只提交一次当前生命，供普通帧和需要复制当前生命的动作共用。
    pub(super) fn collect_hp(&mut self, out: &mut Vec<PeerMessage>) {
        if let Some(change) = self.hp_change() {
            out.push(change.message());
            self.sync.hp = Some(self.hp);
        }
    }

    /// 运动、动作和生命分别沿用角色的 04、05、0C 正文。重新连通后先发原值。
    fn collect(
        &mut self,
        owner: [u16; 2],
        room: [u8; 2],
        now: i32,
        out: &mut Vec<PeerMessage>,
    ) -> Result<()> {
        // 7CBEA0 的场外坐标仅隐藏本体，不能作为地图内的 04 基准。
        if self.air_detonated() || self.rx78_detonated() || self.lantern_detonated() {return Ok(())}
        let last = self.sync.motion;
        let mut velocity = [0.; 3];
        if self.state == State::Moving || self.nugol.is_some() && self.state==State::Custom(7) || (self.info.monster_index==75 && self.state==State::Custom(0)) || (self.data.escape_time.is_some() && self.state == State::Custom(2)) {
            velocity[..2].copy_from_slice(&self.walking_velocity);
        } else if let Some(exec) = &self.act_movement {
            velocity = exec.velocity;
        }
        velocity[2] = self.act_vertical.unwrap_or_default();
        let axes = self
            .reaction
            .axes
            .or(self.attack_motion.axes)
            .or_else(|| self.summon.as_ref().and_then(|s| s.launch));
        let mut motion = MotionPacket {
            object: self.identity(),
            owner,
            room,
            position: self.position,
            velocity: axes.map_or(velocity, |a| a.map(|v| v.velocity)),
            acceleration: axes.map_or([0; 3], |a| a.map(|v| v.acceleration)),
            remaining: axes.map_or([0; 3], |a| a.map(|v| v.acceleration_remaining_ms)),
            direction: self.right as u8,
        };
        if let Some(axis) = self.lord.as_ref().and_then(|s| s.vertical)
            .or_else(|| self.tempester_hover())
            .or_else(|| self.zepplin.as_ref().and_then(|s| s.vertical))
        {
            motion.velocity[2]=axis.velocity;
            motion.acceleration[2]=axis.acceleration;
            motion.remaining[2]=axis.acceleration_remaining_ms;
        }
        // 先安装受击状态，再以 04 校正控制端实际抽出的速度和当前位置，交接时同样适用。
        // 7AD951 在各端独立推进，初始同步、换主和重连均不能把入场覆盖成站立。
        let send_state = !self.eye_dying() && self.state != State::ComeIn && !self.soldier_sleeping() && (self.state_changed || last.is_none());
        let state_first = self.chandelier_falling()
            || last.is_some() && self.tempester_hover().is_some()
            // 下压和回升共用 04，先用 05 切换 +1F0 与有效的加速度。
            || self.zepplin.is_some()
            || self.countdown_height(self.position[2])
            // 8795F4 的消失层先读原点，之后再交付跨越目标的坐标。
            || self.hakudo.is_some() && matches!(self.state, State::Attack(i) if self.data.skills[i].index == 3)
            || self.reaction.axes.is_some()
            || self.casillas.is_some() && matches!(self.state, State::Custom(_))
            // 空中动作初次同步先登记 05 的 ACT。若先发 04，地面旧状态会拒绝脚本授权的高度。
            || (last.is_none() && self.position[2] > 0.
                && self.act_movement.as_ref().is_some_and(|e| e.can_change_height))
            || self.state == State::Held
            || self.hold_packet().is_some()
            || self.huntress_packet().is_some()
            || self.bite_packet().is_some()
            || self.attack_motion.axes.is_some();
        if self.state == State::Custom(1)
            && let Some(p) = self.buffalo.as_mut().and_then(|v| v.fallen_state.take())
        {
            out.push(ObjectMessage::State(p).message()?);
        }
        if let Some(p)=self.dragon.as_mut().and_then(|d|d.pending.take()){out.push(ObjectMessage::State(p).message()?);}
        if let Some(p)=self.take_sacrifice_state(){out.push(ObjectMessage::State(p).message()?);}
        // 7FE833 在状态十八入口复制当前生命。不能让观察席先按上帧生命构造分身。
        let copy_hp = send_state && self.state == State::Custom(1)
            && self.dragon.as_ref().is_some_and(|d| d.split.is_some());
        if copy_hp {
            self.collect_hp(out);
        }
        if let Some(p)=self.take_prey_state(last.is_none()){out.push(ObjectMessage::State(p).message()?);}
        // 若跨多次更新才收集，先发送前一轮已接受的 17/19，再发后续状态。
        if let Some(goal)=self.native_ai_mode.pending_goal.take() {
            let [network_id,object_id]=self.identity();
            out.push(ObjectMessage::State(SetStatePacket{network_id,object_id,state:self.object_goal_state().context("missing object goal state")?,arguments:goal.to_vec()}).message()?);
        }
        if send_state && state_first {
            let mut packet = self.state_packet();
            // 8372F7 的 19 在本机立即回到状态零，仍须让接收端处理一次原请求。
            if self.zepplin.as_mut().is_some_and(|s| std::mem::take(&mut s.pending_return))
                && packet.state == 0 && last.is_some() {
                packet.state = 19;
            }
            out.push(ObjectMessage::State(packet).message()?);
        }
        motion.collect(&mut self.sync.motion, now, out);
        if send_state && !state_first && self.lord.as_ref().is_some_and(|s|s.returning) && last.is_some() {
            let mut p=self.state_packet();
            p.state=18;
            out.push(ObjectMessage::State(p).message()?);
        } else if send_state && !state_first {
            let mut packet=self.state_packet();
            // 4FD040 先将原 8 和槽号送至两端的 81FFF0。重建基准时只发当前实际状态。
            if let Some(slot)=self.lotus.as_mut().and_then(|s|s.closing_request.take()) && last.is_some() {
                packet.state = CharacterState::NormalAttack.native_code() as u8;
                packet.arguments=vec![slot as i32];
            }
            out.push(ObjectMessage::State(packet).message()?);
        }
        self.state_changed = false;
        if self.zepplin.as_mut().is_some_and(|s| std::mem::take(&mut s.pending_unload)) {
            let [network_id, object_id] = self.identity();
            out.push(ObjectMessage::State(SetStatePacket { network_id, object_id, state: 20, arguments: vec![] }).message()?);
        }
        if !self.native.fire_notify.is_empty() {
            let [network_id,object_id]=self.identity();
            for target in self.native.fire_notify.drain(..) {
                out.push(ObjectMessage::State(SetStatePacket{network_id,object_id,state:19,arguments:target.map(i32::from).to_vec()}).message()?);
            }
        }
        if let Some(v) = &mut self.vilmark {
            for p in v.pending.drain(..) {out.push(ObjectMessage::State(p).message()?);}
        }
        if let Some(k) = &mut self.knight {
            for p in k.pending.drain(..) { out.push(ObjectMessage::State(p).message()?); }
            for p in k.messages.drain(..) {out.push(p.message()?);}
        }
        if self.guard_height.is_some() {
            for packet in self.take_guard_states() {
                out.push(ObjectMessage::State(packet).message()?);
            }
        }
        out.extend(self.sync.lethal_reports.drain(..).map(HpDamagePacket::message));
        if !copy_hp {
            self.collect_hp(out);
        }
        if let Some(packet)=self.sync.nirvana_kill.take() {
            out.push(packet.message());
        }
        if let Some(change) = self.sync.outgoing_mp.take() {
            out.push(change.message());
        }
        Ok(())
    }

    /// 6A7F88、6A7FD5。收到 0C/HP 后只允许目标控制席为本次有效命中发一次 1A。
    pub fn accept_nirvana_kill(&mut self,sender:u16,owner:[u16;2])->bool {
        if self.master()!=Some(sender) || self.sync.nirvana_owner!=Some(owner)
            || (self.hp>0 && self.death.is_none() && self.sync.pending_death.is_none()) {return false;}
        self.sync.nirvana_owner=None;
        true
    }

    /// 05 的死亡状态只取一个动作参数。零跳过显示，不能由重复通知重新打开。
    fn receive_death_action(&mut self, packet: &SetStatePacket) -> bool {
        if packet.state == CharacterState::Dead.native_code() as u8
            && let [action @ 0..=5] = packet.arguments.as_slice()
            && let Some(death) = &mut self.death
            && !death.finished
        {
            if native_rtti::evil_eye(self.info.monster_index) && !self.acknowledged {
                if death.eye.is_none() {
                    let now = self.last.unwrap_or(self.created);
                    death.action = *action;
                    death.at = now;
                    death.eye = Some(Box::new(evil_eye::Dying::new(now)));
                    self.sync.pending_death = None;
                    self.hp = 0;
                }
                return true;
            }
            death.action = *action;
            death.finished = *action == 0;
            return true;
        }
        false
    }

    /// 切换远端动画不推进决策，生命达到零时等待频道确认后开门。
    pub(super) fn receive(&mut self, map: &CNRDMap, message: ObjectMessage) -> Result<bool> {
        self.receive_at(map, message, None)
    }

    /// 942DBE → +238 在收到 05h 时安装新动作。若本帧已采样时钟，不能让攻击从上一帧开始。
    fn receive_at(&mut self, map: &CNRDMap, message: ObjectMessage, received_at: Option<i32>) -> Result<bool> {
        // 首次过帧前 ANI 的 frame_start_ms 仍为零，05 启动的恢复必须从实例创建时间算起。
        let now = self.last.unwrap_or(self.created);
        match message {
            ObjectMessage::Motion(p) => {
                if self.nen_flower.is_some() && self.hp>0{
                    if !self.receive_nen_motion(&p){return Ok(false)}
                    self.sync.motion=Some((p,now));
                    return Ok(true)
                }
                // 致死回执会先清除受击轴。淡出期间仍可用 04 校正最后的浮空位置。
                let dying = !self.death_ready();
                let [x, y, z] = p.position;
                let tower_height = self.piper.is_some() && self.piper_tower_height(z);
                let zepplin_height = self.zepplin_motion_height(&p);
                ensure!(
                    // 固定型怪物可按 MAP 声明锚在房间外。只接受与本地原始锚点一致的坐标。
                    (if self.fixed_position(){[x,y]==[self.position[0],self.position[1]]}else{
                        (0.0..(map.columns() * 16) as f32).contains(&x)
                        && (0.0..(map.rows() * 12) as f32).contains(&y)})
                        && (z == self.position[2] || tower_height || zepplin_height
                            || self.air_motion_height(z) || self.countdown_height(z) || self.huntress_height(z)
                            || self.grab_frame().is_some_and(|frame| frame.accepts_ground_contact(z))
                            || ((dying || matches!(self.state, State::Damage | State::Held)
                                || self.act_vertical.is_some()
                                    && self.piper.as_ref().is_none_or(|s| !s.tower_height || z <= self.position[2])
                                || self.attack_can_fly()?
                                || self.summon.as_ref().is_some_and(|s| s.launch.is_some()))
                                && z >= 0.)),
                    "monster outside room"
                );
                if dying {
                    self.position = p.position;
                    self.sync.motion = Some((p, now));
                    return Ok(true);
                }
                if let Some(s) = &mut self.summon
                    && z == 0.
                    && p.velocity[2] <= 0.
                {
                    s.launch = None;
                }
                if let Some(axes) = self
                    .reaction
                    .axes
                    .as_mut()
                    .or_else(|| self.summon.as_mut().and_then(|s| s.launch.as_mut()))
                {
                    for (i, a) in axes.iter_mut().enumerate() {
                        a.position = p.position[i];
                        a.velocity = p.velocity[i];
                        a.acceleration = p.acceleration[i];
                        a.acceleration_remaining_ms = p.remaining[i];
                    }
                    self.reaction.runtime.max_height =
                        self.reaction.runtime.max_height.max(z as i32);
                }
                self.receive_flight(&p)?;
                self.receive_tempester_hover(&p);
                if zepplin_height {
                    self.receive_zepplin_hover(&p);
                }
                if let Some(s)=&mut self.lord && matches!(self.state,State::Custom(0)|State::Waiting|State::Moving) {
                    s.vertical=(p.acceleration[2]!=0).then_some(crate::physics::MotionAxis{
                        position:z,velocity:p.velocity[2],acceleration:p.acceleration[2],acceleration_remaining_ms:p.remaining[2],
                    });
                }
                // 522090 只由控制席写入塔顶，副本记录 04 的离地速度，换主后可接续重力。
                if let Some(s) = &mut self.piper {
                    s.tower_height = tower_height || (s.tower_height && z > 0.);
                }
                if tower_height || self.act_vertical.is_some() || self.act_movement.as_ref().is_some_and(|act| act.can_change_height) {
                    self.act_vertical=(z>0. || p.velocity[2]>0.).then_some(p.velocity[2]);
                }
                self.warp_motion();
                self.position = p.position;
                self.right = self.data.direction(p.direction != 0);
                if let Some(exec) = &mut self.act_movement {
                    exec.velocity = p.velocity;
                }
                self.walking_velocity.copy_from_slice(&p.velocity[..2]);
                let corrected_at = received_at.filter(|_| zepplin_height || self.zepplin_firing()).unwrap_or(now);
                self.sync.motion = Some((p, corrected_at));
                if !self.soldier_sleeping() && !self.knight_defending()
                    && matches!(self.state, State::Waiting | State::Moving) {
                    self.switch(self.walk_state(), now)?;
                }
            }
            ObjectMessage::State(p) => {
                if self.zepplin.is_some() && p.state >= FIRST_CUSTOM_STATE {
                    let at = received_at.filter(|&at| at.wrapping_sub(now) >= 0).unwrap_or(now);
                    return self.receive_zepplin_state(&p, at);
                }
                if self.huntress.is_some() && p.state >= FIRST_CUSTOM_STATE {
                    return match (p.state,p.arguments.as_slice()) {
                        (17,[0x111,id,job]) if u16::try_from(*id).is_ok() =>
                            self.begin_huntress([0x111,*id as u16],*job,now,true),
                        (18,[]) if self.state==State::Custom(0) && self.hp>0 => {
                            self.switch_from(State::Custom(1),now,None,true)?;
                            Ok(true)
                        }
                        _=>Ok(false)
                    }
                }
                if p.state == mechanic::COUNTDOWN_JUMP && self.info.monster_index==60003 {
                    let &[x,y]=p.arguments.as_slice() else{return Ok(false)};
                    if !(0..map.columns() as i32*16).contains(&x) || !(0..map.rows() as i32*12).contains(&y){return Ok(false)}
                    return self.begin_countdown_jump([x,y],now,false)
                }
                if let Some(accepted)=self.receive_desperado(p.state,&p.arguments,now)? {return Ok(accepted);}
                if p.state >= FIRST_CUSTOM_STATE && let Some(accepted)=self.receive_air_state(&p,map,now)? {return Ok(accepted);}
                if p.state == summoner_support::SACRIFICE_STATE && let Some(accepted)=self.receive_sacrifice_state(p.clone()){return Ok(accepted);}
                if self.casillas.is_some() && p.state >= FIRST_CUSTOM_STATE {return self.receive_casillas(map,&p,now)}
                if self.tree.is_some() && matches!(p.state, dendroid::ROOT | dendroid::UPROOT) {
                    return self.receive_root(p.state,&p.arguments,now);
                }
                if self.white.is_some() && p.state == CharacterState::NormalAttack.native_code() as u8 && p.arguments.first() == Some(&5) {
                    let [5, a, b] = p.arguments[..] else {return Ok(false)};
                    let (Ok(a), Ok(b)) = (u16::try_from(a), u16::try_from(b)) else {return Ok(false)};
                    return self.cast_white_healing([a,b],now);
                }
                // 80AD08、80AD33 等在 +304D 置位前拒绝改态，不能用 05 跳过起身。
                if self.soldier_sleeping() && p.state != CharacterState::Dead.native_code() as u8 {
                    return Ok(false);
                }
                // 80AC79…80AC9C 在尚有 HP 的状态 17 只接受状态 0、9。
                // collect 可能在 0C 之前发出致死 05，须保留本批的死亡动作和参数。
                if native_rtti::expeller(self.info.monster_index) && self.knight_defending()
                    && self.hp > 0
                    && !matches!(CharacterState::from_native(p.state.into()),
                        CharacterState::Standing | CharacterState::Down | CharacterState::Dead)
                {
                    return Ok(false);
                }
                if matches!(p.state, 14 | 15) && self.hold_warp.is_some() {
                    return self.receive_hold(p.state, &p.arguments, now);
                }
                if self.nen_flower.is_some()
                    && (nen_flower::FLYING..=nen_flower::DETONATING).contains(&p.state)
                {
                    return self.receive_nen_phase(p.state, &p.arguments, now);
                }
                if let Some(result)=self.receive_ador_decoy_state(p.state,&p.arguments,now)? {return Ok(result)}
                if self.object_goal_state()==Some(p.state) {
                    let [x,y]=p.arguments.as_slice() else{return Ok(false)};
                    if self.hp<=0 || !self.accept_object_goal([*x,*y],now)? {return Ok(false)}
                    return Ok(true)
                }
                if let Some(ok) = self.receive_vilmark_state(map, p.state, &p.arguments, now)? {return Ok(ok);}
                if self.info.monster_index == 704 && p.state == 23 {
                    let [a,b] = p.arguments[..] else {return Ok(false)};
                    let (Ok(a),Ok(b)) = (u16::try_from(a),u16::try_from(b)) else {return Ok(false)};
                    let target = [a,b];
                    let x = self.vapor.scene.iter().find(|c| c.network == Some(target)).map(|c| c.position[0]);
                    return self.start_legion_slide(target,x,now);
                }
                if self.receive_knight_state(p.state, &p.arguments, now)? { return Ok(true); }
                if p.state==17 && self.data.attack_motion.kinol.is_some() {
                    if !p.arguments.is_empty() || self.hp<=0 || !matches!(self.state,State::Waiting|State::Moving) {
                        return Ok(false);
                    }
                    self.native.kinol_events=self.native.kinol_events.saturating_add(1);
                    self.native.sounds.push("BEFORE_THUNDER");
                    return Ok(true);
                }
                if p.state == 19 && self.data.chandelier_hits.is_some() {
                    if !p.arguments.is_empty() || !self.on_chandelier() || self.hp <= 0 || self.state == State::Held {
                        return Ok(false);
                    }
                    self.release_chandelier(now)?;
                    return Ok(true);
                }
                if self.bones.is_some() && matches!(p.state,21|22) {
                    if self.hp <= 0 || p.state!=21 || !matches!(p.arguments.as_slice(),[0|1]) {return Ok(false)}
                    self.switch(State::Custom(4+p.arguments[0] as usize),now)?;
                    return Ok(true)
                }
                if p.state == 19 && self.szak_guarding() { return Ok(false); }
                // 81FF65 触手预警是声音事件，不切换主体也不重启出招时钟。
                if p.state == 18 && self.lotus.is_some() {
                    if !p.arguments.is_empty() || self.hp <= 0
                        || !matches!(self.state,State::Attack(i) if matches!(self.data.skills[i].index,12 | 13)) {
                        return Ok(false);
                    }
                    self.native.sounds.push("TRAP_OCTOPUS_READY");
                    return Ok(true);
                }
                if p.state==19 && self.data.attack_motion.lotus.is_some() {
                    return Ok(self.receive_lotus_mind(p.arguments));
                }
                if p.arguments.is_empty() && self.apply_guard_state(p.state) {
                    return Ok(true);
                }
                if p.arguments.is_empty() && self.hp>0 && self.receive_burrow(p.state,now)? {
                    return Ok(true);
                }
                if p.state == 17 && p.arguments.is_empty() && self.hp > 0 && self.eye_laser() && self.attack_motion.extra.is_none() {
                    self.set_extra(0, now, &mut vec![])?;
                    return Ok(true);
                }
                // 06 后第一份章鱼抓咬基准只校对目标，不重启已经播放的阶段。
                if self.sync.resuming && self.starfish_actor() && matches!(p.state,17|18)
                    && self.bite_packet().is_some_and(|(state,args)|state==p.state && args==p.arguments) {
                    self.sync.resuming=false;
                    return Ok(true);
                }
                if (matches!(p.state, BITE_START | BITE_RELEASE)
                    || self.data.attack_motion.bantu.is_some() && matches!(p.state, BANTU_THROW | BANTU_RELEASE))
                    && self.hp > 0 && self.receive_bite(p.state, &p.arguments, now)?
                {
                    return Ok(true);
                }
                if self.data.escape_time.is_some() && p.state==18 && self.state!=State::Custom(0) {return Ok(false);}
                if self.lord.is_some() && p.state >= FIRST_CUSTOM_STATE {
                    if self.hp<=0 {return Ok(false)}
                    match (p.state,p.arguments.as_slice()) {
                        (17,[lord_of_light::ALTITUDE]) if self.state!=State::Custom(0)=>self.switch(State::Custom(0),now)?,
                        (18,[]) if self.state==State::Custom(0)=>self.switch(State::Waiting,now)?,
                        _=>return Ok(false),
                    }
                    return Ok(true);
                }
                if self.dragon.is_some() && p.state >= FIRST_CUSTOM_STATE && p.state<=19 {
                    return self.receive_dragon_state(&p, map, now);
                }
                if self.doll_master.is_some() && p.state==17 {
                    let [cast]=p.arguments[..] else{return Ok(false)};
                    if self.hp<=0 || !self.permits_doll_cast(cast){return Ok(false)}
                    self.start_doll_cast(cast,now)?;
                    return Ok(true);
                }
                let next = if p.state >= FIRST_CUSTOM_STATE && p.arguments.is_empty() && self.hp>0 && self.data.custom.contains_key(&usize::from(p.state - FIRST_CUSTOM_STATE)) {
                    State::Custom(usize::from(p.state - FIRST_CUSTOM_STATE))
                } else if let Some(r) = self.ritual(p.state, &p.arguments) {
                    State::Ritual(r)
                } else if p.state == summon::EXIT_STATE && !self.is_map_monster() {
                    if let Some(s) = &mut self.summon {
                        s.exiting = true;
                    }
                    self.death = None;
                    State::Down
                } else {
                    match CharacterState::from_native(p.state.into()) {
                        CharacterState::Standing => {
                            self.observe_king_idle();
                            self.walk_state()
                        }
                        CharacterState::NormalAttack => {
                            let i = usize::try_from(
                                *p.arguments.first().context("missing monster attack")?,
                            )?;
                            if self.data.attack_motion.kinol.is_some() && matches!(i, 1 | 2) {
                                match p.arguments.as_slice() {
                                    [1, y, 80] if (-50..map.rows() as i32 * 12 + 50).contains(y) => {}
                                    [2, 70 | 80 | 90 | 100 | 110] => {}
                                    _ => return Ok(false),
                                }
                            }
                            if sky_dragon::lakius(self.info.monster_index) && i==4 {
                                if p.arguments.len()!=1 || self.dragon_hidden(){return Ok(false)}
                                self.receive_cage_cast(now)?;
                                return Ok(true);
                            }
                            let slot = self.data.attack_slot(i)
                                .with_context(|| format!("unknown monster attack {i}"))?;
                            State::Attack(slot)
                        }
                        CharacterState::Knockback => {
                            let Some(i @ 0..=1) = p.arguments.get(2).copied() else {
                                return Ok(false);
                            };
                            State::Knockback(i as usize)
                        }
                        CharacterState::Jump => return self.receive_monster_jump(&p.arguments, now),
                        CharacterState::Damage => State::Damage,
                        CharacterState::Down if p.arguments.is_empty() || p.arguments == [0, 0] => State::Held,
                        CharacterState::SittingMotion if self.data.sitting.is_some() => {
                            State::Sitting
                        }
                        CharacterState::Dead => State::Down,
                        _ => return Ok(false),
                    }
                };
                if self.state == State::Ritual(Ritual::Sacrifice) && next == State::Down && p.arguments == [5] {
                    self.native.sacrifice = true;
                }
                let resuming = std::mem::take(&mut self.sync.resuming);
                if self.hp > 0 {
                    // 81D6E8 的嵌套跳攻已换成状态六。交接时重发同一槽不能重启霸体和起跳时钟。
                    if resuming && self.hunter_attack_jump()
                        && matches!(next, State::Attack(i) if self.data.skills[i].index == 1)
                    {
                        return Ok(true);
                    }
                    if matches!(next, State::Knockback(_) | State::Damage) {
                        if !resuming || next != self.state || self.reaction.arguments != p.arguments
                        {
                            self.enter_reaction(next, p.arguments, now)?;
                        }
                        return Ok(true);
                    } else if !resuming || next != self.state {
                        let start = received_at.filter(|&at| matches!(next, State::Attack(_))
                            && at.wrapping_sub(now) >= 0).unwrap_or(now);
                        self.switch_from(next, start, None, true)?;
                        if matches!(next, State::Attack(_)) { self.accept_rune_arguments(&p.arguments); }
                        if self.data.attack_motion.kinol.is_some() && matches!(next, State::Attack(_)) {
                            self.attack_motion.line = p.arguments.get(1).copied();
                        }
                        // 同一批 04 可先于 05，刚创建的动作实例也要保留已收到的速度。
                        if let Some(exec) = &mut self.act_movement
                            && let Some((motion, _)) = self.sync.motion
                        {
                            exec.velocity = motion.velocity;
                        }
                    }
                }
                if next == State::Down {
                    self.receive_death_action(&p);
                }
            }
            ObjectMessage::Mp(p) => return Ok(self.receive_mp(p.value, now)),
            ObjectMessage::Hp(p) => {
                ensure!(
                    (0..=self.data.hp).contains(&p.requested),
                    "monster HP outside template"
                );
                if self.held_by_desperado(){return Ok(p.requested==0);}
                if p.requested == 0 {
                    if self.is_map_monster() && self.hp > 0 {
                        self.sync.pending_death = Some(self.hp);
                    }
                    self.switch(State::Down, now)?;
                } else {
                    self.sync.pending_death = None;
                    if self.state == State::Down {
                        self.switch(State::Waiting, now)?;
                    }
                }
                self.hp = p.requested;
                self.hela_hp_speech(p.requested);
            }
            ObjectMessage::Destroy(_) if !self.is_map_monster() => {
                // 17 可以直接注销活体，也可能紧跟 05 和 0C 到达。后一种情况保留死亡特效时钟。
                let killed = self.hp == 0;
                if killed {self.confirm_death()?;} else {self.retire_immediately(now)?;}
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
    /// 当前项目的控制权交接策略。频道尚未接受击杀时不能虚构击杀者，也不能留下无法攻击的目标。
    pub(super) fn take_control(&mut self, now: i32) -> Result<()> {
        if self.acknowledged || self.killer.is_some() || self.eye_dying() {
            return Ok(());
        }
        // 82F44E 已在本席确认吞噬，但受体控制人尚未来得及发 0C 就换主。
        if self.starfish.devoured && self.hp > 0 {
            return self.assign_act_hp(0, now);
        }
        if self.held_by_desperado(){
            self.sync.pending_death=None;
            self.record_lethal_hit(self.control.attacker);
            return Ok(());
        }
        if let Some(hp) = self.sync.pending_death.take() {
            // 已提交 835146 的 5 [5] 和零 HP 后换主，不能复活牺牲者并丢失尚未触发的 +5F8。
            if self.starfish.devoured || self.native.sacrifice && self.death.as_ref().is_some_and(|d| d.action == 5) {
                self.killer = Some(self.control.attacker.unwrap_or(u16::MAX));
                return Ok(());
            }
            self.hp = hp;
        }
        if self.hp > 0 && self.state == State::Down {
            self.switch(State::Waiting, now)?;
        }
        Ok(())
    }
    /// 站立状态按同步后的平面速度选取走路或待机动画。
    fn walk_state(&self) -> State {
        if self.moving_doll() || self.air_drop_falling() {return State::Waiting;}
        self.sync.motion.map_or(State::Waiting, |(p, _)| {
            State::ground([p.velocity[0], p.velocity[1]])
        })
    }
}

impl Battle {
    /// 169 和 MOVE_MAP 都按队伍座次提交四个计数，空席不左移。
    pub fn room_attack_counts(&self) -> [u16; 4] {
        std::array::from_fn(|seat| {
            self.roster.members[seat].map_or(0, |id| self.score.room_attacks(id))
        })
    }

    /// 只接收当前队员的个人增量。怪物控制者可代报本队其他成员的对应计分项。
    pub fn receive_score(&mut self, sender: u16, delta: ScorePacket) -> bool {
        let members = &self.roster.members;
        sender != self.roster.local
            && members.contains(&Some(sender))
            && members.contains(&Some(delta.actor))
            && (sender == delta.actor
                || (delta.category == 3
                    && self.monsters.iter().any(|m| m.master() == Some(sender))))
            && self.score.receive(delta)
    }

    /// 换队长或恢复路由时撤销上一控制者的运动基准。
    pub fn reset_peer(&mut self) {
        let host = self.is_host();
        for m in &mut self.monsters {
            m.sync.reset();
            m.publish_condition = m.condition.is_some();
            m.sync.resuming = m.last.is_some();
            m.control.changed = host && m.master().is_some();
        }
    }

    /// 攻击者广播实际接触框，只有怪物当前控制者对怪物发出位置、动作和 HP。
    pub fn collect_peer(
        &mut self,
        owner: [u16; 2],
        room: [u8; 2],
        now: i32,
        out: &mut Vec<PeerMessage>,
    ) -> Result<()> {
        let start = out.len();
        // 6C4810 的 2E、16 必须先于新对象的首帧状态和运动基准。
        // 已登记的地图怪物若在起手帧发 1A 或 15，观察席必须先看到相同攻击槽的 05。
        let host = self.is_host();
        for m in &mut self.monsters {
            if m.state_before_creation() && m.master()==Some(owner[1]) && m.active() && !m.acknowledged{
                if host { m.publish_master(out)?; }
                m.collect(owner,room,now,out)?;
            }
        }
        out.append(&mut self.summons.created);
        let seat=self.roster.members.iter().position(|a|*a==Some(owner[1])).context("missing object controller seat")? as u8;
        let mut deferred=Vec::new();
        for a in &mut self.apcs {
            if a.master!=Some(owner[1]) || a.acknowledged{continue;}
            // 4A5DD0 的注销只发一次。KEY 物件会自行排入 17h，公用回收表只负责其余实例。
            if !a.player.objects.published.is_empty() {
                for message in &a.outgoing {
                    if message.opcode == DESTROY_OBJECT {
                        let id = DestroyObjectPacket::decode_body(&message.body)?.0;
                        a.player.objects.published.remove(&id);
                    }
                }
            }
            // 13h 与 17h 同帧时，接收席必须在销毁之前看到已确认的那次命中。
            for message in a.outgoing.drain(..) {
                if message.opcode==DESTROY_OBJECT && {
                    let id=DestroyObjectPacket::decode_body(&message.body)?.0;
                    self.hits.iter().any(|hit|hit.attacker==id)
                } {deferred.push(message);} else {out.push(message);}
            }
            let axes = a.player.runtime.physics.axes;
            MotionPacket {
                object: a.identity(),
                owner,
                room,
                position: axes.map(|a| a.position),
                velocity: axes.map(|a| a.velocity),
                acceleration: axes.map(|a| a.acceleration),
                remaining: axes.map(|a| a.acceleration_remaining_ms),
                direction: GetDirection(&a.player.runtime.resources) as u8,
            }
            .collect(&mut a.sent, now, out);
            a.player
                .objects
                .collect_native_motion(owner, room, seat, now, out);
        }
        // 末动作首帧即可创建。05、0C 必须先于 15，使接收端能按该次死亡的来源核对位置。
        for m in &mut self.monsters {
            if m.data.last_action.is_some() && m.death.is_some()
                && m.master() == Some(owner[1]) && m.active() && !m.acknowledged {
                m.collect(owner, room, now, out)?;
            }
        }
        out.append(&mut self.summons.last_creations);
        // 15 先于首帧的 33。17 由 publish_removals 在本帧命中之后统一发送。
        for m in &mut self.monsters {
            m.objects.collect_native_motion(owner,room,seat,now,out);
            let parents = std::mem::take(&mut m.objects.removal_parents);
            for p in m.objects.take_messages() {
                if p.opcode==DESTROY_OBJECT {
                    // 6B7000 的 17 在后继 15 之前；其余对象保留命中后注销的顺序。
                    let id=DestroyObjectPacket::decode_body(&p.body)?.0;
                    if !parents.contains(&id) && m.data.magma.is_none() { continue; }
                    m.objects.published.remove(&id);
                    out.push(p);
                    continue;
                }
                if p.opcode == SET_STATE {
                    if SetStatePacket::decode_body(&p.body)?.network_id == passive_network(seat) {
                        out.push(p);
                    }
                    continue;
                }
                if p.opcode==SET_PARTICLE ||p.opcode==CREATE_PASSIVE_OBJECT {
                    if p.opcode==CREATE_PASSIVE_OBJECT {
                        m.objects.published.insert(PassiveObjectHeader::decode(&p.body)?.identity);
                    }
                    out.push(p);
                    continue;
                }
                if p.opcode != DO_BEHAVIOR { continue; }
                // 末动作在各端依 05 独立建立。已分配席位号的子物件才需要回放 33。
                let behavior = BehaviorPacket::decode_body(&p.body)?;
                if behavior.source[0] != MAP_OBJECT_NETWORK {
                    // 944736 触发本席 ACT 时，先交付碰撞源的 13h，再交付成功事件的 33h 和预警 15h。
                    for hit in self.hits.extract_if(.., |hit| hit.attacker == behavior.source
                        && m.objects.instances.iter().any(|o| o.peer_id == Some(hit.attacker) && o.target_reports_contact()))
                    {
                        out.push(ObjectMessage::Hit(hit).message()?);
                    }
                    out.push(p);
                    let first = out.len() - 1;
                    let mut position = first;
                    for (source, packet) in self.summons.passive_attacks.extract_if(.., |(source, packet)| {
                        *source == behavior.source && behavior.targets.contains(&packet.target)
                    }) {
                        if packet.controller == owner[1] {
                            let offset = passive_attack_position(&out[start..first], source, packet)?;
                            position = position.min(start + offset);
                        }
                        out.push(packet.message());
                    }
                    if position < first {
                        let count = out.len() - first;
                        out[position..].rotate_right(count);
                    }
                }
            }
        }
        self.summons.passive_attacks.clear();
        out.append(&mut self.summons.last_messages);
        self.publish_masters(out)?;
        self.publish_conditions(out);
        for m in &mut self.monsters {
            if m.master() == Some(owner[1]) {
                out.extend(m.sync.armor.drain(..).map(MonsterArmorPacket::message));
                out.extend(m.sync.targets.drain(..).map(MonsterTargetPacket::message));
            }
        }
        for hit in self.hits.drain(..) {
            // 直接接触的后继在同帧命中。先发触发它的 13，再发子对象的 15 和子对象自己的 13。
            out.extend(self.summons.contact_creations.extract_if(..,|message|
                message.opcode==dnf_protocol::peer::CREATE_PASSIVE_OBJECT &&
                dnf_protocol::peer::PassiveObjectHeader::decode(&message.body).is_ok_and(|p|p.identity==hit.attacker)));
            out.push(ObjectMessage::Hit(hit).message()?);
        }
        out.append(&mut self.summons.contact_creations);
        out.append(&mut deferred);
        for m in &mut self.monsters {
            out.append(&mut m.sync.reflected);
            m.objects.publish_removals(out)?;
        }
        for a in &mut self.apcs{
            if a.master==Some(owner[1]){a.player.objects.publish_removals(out)?;}
        }
        out.append(&mut self.summons.removed);
        for m in &mut self.monsters {
            if m.master() == Some(owner[1]) && m.active() && !m.acknowledged
                && !m.state_before_creation()
                && !(m.data.last_action.is_some() && m.death.is_some()) {
                m.collect(owner, room, now, out)?;
            }
        }
        Ok(())
    }

    /// 50B9A6、4D25A3 在组装 42 时读取死亡对象的当前坐标，不能使用出生点或掉落偏移。
    pub fn death_command(
        &self, row: &MapMonster, killer: u16, mut seed: u32,
    ) -> Result<dnf_protocol::dungeon::DieMonster> {
        use crate::random::next_15_bits;
        let uid = row.monster_unique_id;
        let mut values = [0; 4];
        let [x, y, _] = if row.is_apc() {
            self.apcs.iter().find(|a| a.summoned.is_none() && a.info == *row)
                .context("missing map APC at death")?.player.runtime.position()
        } else {
            let m = self.monsters.iter().find(|m| m.is_map_monster() && m.info == *row)
                .context("missing map monster at death")?;
            // 82F413 写入的 +2604 在 50BA74 读取。先求第四项，再对第三项单独追加余数。
            if m.starfish.devoured {
                let hp = m.max_hp().wrapping_add(next_15_bits(&mut seed) % 10000);
                values[3] = (hp / 300).max(1) as u32;
                values[2] = hp.wrapping_add(next_15_bits(&mut seed) % 200) as u32;
            }
            m.position()
        };
        Ok(dnf_protocol::dungeon::DieMonster {
            uid, killer, values,
            contributions: self.death_contributions(uid),
            position: [x as u16, y as u16],
            // 50BD4B、4D2908 在两个标志之后另取一次 BD3C60。
            random: next_15_bits(&mut seed) as u16,
        })
    }

    /// 无对等接收席时仍结束本帧的发送生命周期，保留伤害贡献、存活物件及频道死亡报告。
    pub fn finish_solo_frame(&mut self) -> Result<()> {
        for m in &mut self.monsters {
            m.objects.discard_peer_messages();
            m.objects.retire_published(None)?;
            m.sync.targets.clear();
            m.sync.armor.clear();
            m.sync.reflected.clear();
        }
        self.hits.clear();
        self.summons.created.clear();
        self.summons.last_creations.clear();
        self.summons.contact_creations.clear();
        self.summons.last_messages.clear();
        self.summons.passive_attacks.clear();
        self.summons.removed.clear();
        Ok(())
    }

    /// 50BB30..50BCD5 按当前活动对象取双标识、累计伤害和次数。目标本身必须是地图行。
    pub fn death_contributions(&self, uid: u16) -> Vec<(u16, u16, u32, u16)> {
        let Some(m) = self.monsters.iter().find(|m|m.is_map_monster() && m.identity()[1]==uid)
            else {return vec![]};
        m.sync.contributions.iter().filter_map(|&([net,id],total,count)| {
            let present = (net==0x111 && self.roster.members.contains(&Some(id)))
                || self.monsters.iter().any(|v|v.identity()==[net,id])
                || self.apcs.iter().any(|v|v.identity()==[net,id] && !v.acknowledged);
            (present && total>0).then_some((net,id,total as u32,count))
        }).take(0xfe).collect()
    }

    /// 945DA4..945E98 由反击方的控制者发布。先校验两项和身份，再暂停本地副本内的对象。
    pub fn receive_pause(
        &mut self,
        sender: u16,
        remote: &mut PlayerCharacter,
        packet: &dnf_protocol::peer::PauseObjectPacket,
        now: i32,
    ) -> Result<bool> {
        let Ok(pair) = <&[_; 2]>::try_from(packet.0.as_slice()) else { return Ok(false) };
        if sender == self.roster.local || !self.roster.members.contains(&Some(sender))
            || remote.runtime.network_identity != Some([0x111, sender])
        {
            return Ok(false);
        }
        let Some(index) = self.monsters.iter().position(|m| m.identity() == pair[1].identity
            && m.active() && !m.acknowledged && m.hp > 0) else { return Ok(false) };
        let actor = if Some(pair[0].identity) == remote.runtime.network_identity {
            remote
        } else if let Some(a) = self.remote_apc(sender, pair[0].identity) {
            &mut a.player
        } else {
            return Ok(false);
        };
        if !actor.accepts_pause(pair) {
            return Ok(false);
        }
        actor.runtime.pause_for_hit(pair[0].duration.try_into()?)?;
        self.monsters[index].pause_object(pair[1].duration.try_into()?, now)?;
        Ok(true)
    }

    /// 944AA0..944C42 根据攻击对象或其角色归属查找暴击来源，控制权核对失败不挂接效果。
    pub fn receive_monster_damage<'a>(
        &mut self,
        sender: u16,
        p: HpDamagePacket,
        map: &CNRDMap,
        mut players: impl Iterator<Item = &'a mut PlayerCharacter>,
        now: i32,
    ) -> Result<bool> {
        if !self.receive_damage(sender, p, map)? {
            return Ok(false);
        }
        if p.hp == 0 && p.applied > 0
            && let Some(target) = self.monsters.iter_mut().find(|m| m.identity() == p.target)
        {
            target.reaction.runtime.labels.received_damage(now, &p, target.max_hp());
        }
        if (p.critical || p.attacker[0] == 0x111)
            && let Some(source) = players.find(|actor| self.damage_owner(p.attacker, actor))
            && let Some(target) = self.monsters.iter_mut().find(|m| m.identity() == p.target)
        {
            if p.critical && p.hp > 0 { target.critical_change(source, now); }
            source.receive_priest_damage(&p, target.position())?;
        }
        Ok(true)
    }

    /// 944B2E 在非控制端同步生命。沿用 0C 的死亡交接，显示由调用者逐包消费。
    pub fn receive_damage(
        &mut self,
        sender: u16,
        p: HpDamagePacket,
        map: &CNRDMap,
    ) -> Result<bool> {
        let before = if let Some(a) = self.apcs.iter().find(|a| a.identity() == p.target) {
            if a.master != Some(sender) || a.acknowledged || sender == self.roster.local
                || p.hp < 0 || p.hp > a.player.runtime.attributes.integer("[hp max]")? {
                return Ok(false);
            }
            if p.hp == 0 && p.applied == 0 { return Ok(a.player.runtime.hp.dead); }
            Some(a.player.runtime.hp.value)
        } else {
            None
        };
        // 致死后的追加段只消费显示值。仍核对控制者和目标，不能再请求倒地或覆盖待确认的生命。
        if p.hp == 0 && p.applied == 0 {
            return Ok(sender != self.roster.local && self.monsters.iter().any(|m| {
                m.identity() == p.target && m.master() == Some(sender)
                    && m.active() && !m.acknowledged && m.hp == 0
            }));
        }
        // 944B43 在 13 已命中的 64 弹体上保留归属。沿 0C 同样核对目标身份和控制席。
        if before.is_none() && sender!=self.roster.local
            && let Some(m)=self.monsters.iter_mut().find(|m|m.desperado.is_some()
                && m.identity()==p.target && m.master()==Some(sender) && m.active() && !m.acknowledged)
            && m.confirm_desperado(p.attacker,p.hp,m.last.unwrap_or(m.created))? {
            return Ok(true);
        }
        let applied = self.receive_object(
            sender,
            ObjectMessage::Hp(HpPacket {
                identity: p.target,
                requested: p.hp,
                decrease: p.applied,
            }),
            map,
        )?;
        if applied && before.is_some() && let Some(a) = self.remote_apc(sender, p.target) {
            a.player.runtime.confirm_desperado_actor(p.attacker);
        }
        // 944B43 先由目标控制端的结果写生命。仅实际下降的一次回执可以启动换装。
        if applied && p.hp == 0 && before.is_some()
            && let Some(a) = self.remote_apc(sender, p.target)
        {
            let r = &mut a.player.runtime;
            r.damage.labels.received_damage(r.resources.now_ms, &p, r.attributes.integer("[hp max]")?);
        }
        if applied && p.hp > 0 && p.applied > 0
            && let Some(previous) = before.filter(|&hp| hp > p.hp)
            && let Some(a) = self.remote_apc(sender, p.target)
        {
            a.mirror_equipment(previous.min(p.hp.saturating_add(p.applied)))?;
        }
        Ok(applied)
    }

    /// 51CC50 只返回本房间相同身份的上一条运动，房间与控制者由公共解码器核对。
    pub fn motion(&self, id: [u16; 2]) -> Option<MotionPacket> {
        if let Some(a)=self.apcs.iter().find(|a|a.identity()==id){return a.received;}
        if let Some(p)=self.apcs.iter().find_map(|a|a.player.objects.native_motion(id)) {return Some(p);}
        if let Some(p)=self.monsters.iter().find_map(|m|m.objects.native_motion(id)) {return Some(p);}
        self.monsters
            .iter()
            .find(|m| m.identity() == id)?
            .sync
            .motion
            .map(|v| v.0)
    }

    /// 角色和怪物共用对象分派与解码。未生成、已删除或友方对象不可被战斗报文修改。
    pub fn receive_object(
        &mut self,
        sender: u16,
        message: ObjectMessage,
        map: &CNRDMap,
    ) -> Result<bool> {
        self.receive_object_at(sender, message, map, None)
    }

    /// 房间已采样本机帧时钟时，允许提前抵达的 05 在该帧的 PTL 终点切换动作。
    pub fn receive_object_at(
        &mut self, sender: u16, message: ObjectMessage, map: &CNRDMap, received_at: Option<i32>,
    ) -> Result<bool> {
        if let ObjectMessage::Destroy(id)=&message
            && let Some(accepted)=self.receive_apc_pooled_destroy(sender,*id)? {return Ok(accepted);}
        // 4A5DD0(1)由已经命中的受体控制端发送，仍逐实例核对13保存的完整身份。
        if let ObjectMessage::Destroy(id)=&message
            && sender!=self.roster.local && self.roster.members.iter().any(|a|*a==Some(sender)) {
            for target in self.interception_targets(sender,[0x111,sender]) {
                if self.receive_native_interception(*id,target)? {return Ok(true);}
            }
        }
        self.receive_scene_object(sender, message, map, received_at)
    }

    /// 完整房间已先检查 APC 对象池及格挡者拦截。普通 17h 仍逐项核对实际控制席、物件及退场资格。
    pub fn receive_scene_object(
        &mut self, sender: u16, message: ObjectMessage, map: &CNRDMap, received_at: Option<i32>,
    ) -> Result<bool> {
        // 4FD040 → 942550。按发射席和被动对象双标识分流，状态号和参数仍由实例校验。
        if let ObjectMessage::State(packet)=&message
            && sender!=self.roster.local
            && let Some(seat)=self.roster.members.iter().position(|s|*s==Some(sender))
            && packet.network_id==passive_network(seat as u8)
            && let Some(m)=self.monsters.iter_mut().find(|m|m.objects.instances.iter()
                .any(|o| !o.dead && !o.isMyControlObject() && o.network_identity()==Some(message.identity())))
        {
            m.objects.receive_object_state(packet,m.last.unwrap_or(m.created))?;
            return Ok(true);
        }
        if let ObjectMessage::Motion(packet)=&message {
            let Some(seat)=self.roster.members.iter().position(|a|*a==Some(sender)) else{return Ok(false)};
            if sender==self.roster.local {return Ok(false)}
            for m in &mut self.monsters {
                if let Some(result)=m.objects.receive_native_motion(sender,seat as u8,packet)? {return Ok(result)}
            }
            for a in &mut self.apcs {
                if a.master==Some(sender) && let Some(result)=a.player.objects.receive_native_motion(sender,seat as u8,packet)? {return Ok(result)}
            }
        }
        // 15h 带直线运动数据的职业对象按来源分发。怪物投掷物另查攻击槽。
        let message = match message {
            ObjectMessage::Create(p) if !self.apcs.iter().any(|a| a.identity() == p.owner) => {
                return self.receive_throw(sender, p, map);
            }
            ObjectMessage::Create(p) if !self.permits_apc_creation(sender, p.owner, p.identity, p.index) => {
                return Ok(false);
            }
            other => other,
        };
        if let ObjectMessage::Destroy(id) = message
            && sender != self.roster.local
            && self.roster.members.iter().position(|a| *a == Some(sender))
                .is_some_and(|seat| id[0] == passive_network(seat as u8))
            && self.monsters.iter_mut().any(|m| m.objects.remove_inactive(id))
        {
            return Ok(true);
        }
        if let ObjectMessage::Destroy(id) = message
            && self
                .summons
                .impacts
                .get(&id)
                .is_some_and(|i| i.sender == sender)
        {
            self.summons.impacts.remove(&id);
        }
        if let ObjectMessage::Destroy(id) = message
            && sender != self.roster.local
            && let Some(seat) = self.roster.members.iter().position(|a| *a == Some(sender))
            && self.monster_projectile_sender(sender, id).unwrap_or(id[0] == passive_network(seat as u8))
        {
            for m in &mut self.monsters {
                if m.objects.receive_registered_removal(id)? {
                    self.summons.last_sources.remove(&id);
                    // 523287 发出 17h 后，4A8B4D 仍能在同一轮执行越地召唤。已完成或
                    // 部分交付的动作不能重新登记，合法的单次声明仍由 16h 按来源消费。
                    if self.summons.active_deliveries.remove(&id).is_none()
                        && id[0] == passive_network(seat as u8)
                        && !self.summons.delivered_actions.contains(&id)
                        && let Some(source) = last_action::Source::landing(
                            sender, id, &mut m.objects, received_at.unwrap_or(m.last.unwrap_or(m.created)))?
                    {
                        self.summons.last_sources.insert(id, source);
                    }
                    return Ok(true);
                }
            }
        }
        if let ObjectMessage::SetMaster { object, actor } = message {
            return Ok(self.receive_master(sender, object, actor));
        }
        if let Some(a) = self.apcs.iter_mut().find(|a| a.owns(message.identity())) {
            if a.master != Some(sender) || a.acknowledged || sender == self.roster.local {
                return Ok(false);
            }
            let Some(seat) = self.roster.members.iter().position(|s| *s == Some(sender)) else {
                return Ok(false);
            };
            if a.summoned.is_some() && message.identity() == a.identity() {
                match &message {
                    ObjectMessage::State(p) if p.state == Apc::UNSUMMON_STATE => {
                        return if p.arguments.is_empty() {
                            a.begin_unsummon(a.player.runtime.resources.now_ms)
                        } else { Ok(false) };
                    }
                    ObjectMessage::Destroy(id) => {
                        a.acknowledged = true;
                        self.summons.retired.insert(*id);
                        return Ok(true);
                    }
                    _ if a.unsummoning() => return Ok(false),
                    _ => {}
                }
            }
            // 79740A、796170、76DB6F。收到 05 前必须已经核验同一抓取发起者和 13 的实际目标。
            if let ObjectMessage::State(p)=&message && message.identity()==a.identity(){
                let hit=a.grab_contact.take();
                if let Some(target)=a.player.peer_grab_request(p.state,&p.arguments)
                    && a.player.probing_grab()
                    && (hit!=Some(target)||!a.player.bind_peer_grab(target,p.state)){
                    return Ok(false);
                }
            }
            return a.player.receive_controlled_at(
                message,
                seat as u8,
                map,
                &mut a.received,
                [0x111, sender],
                received_at.unwrap_or(a.player.runtime.resources.now_ms),
            );
        }
        if let ObjectMessage::State(p)=&message && p.state==18
            && let [_,uid]=p.arguments[..] && let Ok(uid)=u16::try_from(uid)
            && self.monsters.iter().any(|m|m.identity()==message.identity() && m.info.monster_index==71)
            && (self.has_object([100,uid]) || self.summons.retired.contains(&[100,uid])) {return Ok(false)}
        if let ObjectMessage::State(p)=&message && p.state==22
            && let Some(i)=self.monsters.iter().position(|m|m.identity()==message.identity() && native_rtti::spirit(m.info.monster_index)) {
            return self.receive_absorption(sender,i,&p.arguments);
        }
        if let ObjectMessage::State(p) = &message && matches!(p.state,17..=19)
            && let Some(i)=self.monsters.iter().position(|m|m.identity()==message.identity() && native_rtti::devourer(m.info.monster_index)){
            return self.receive_prey_state(sender,i,p);
        }
        if let ObjectMessage::State(p) = &message && p.state==20
            && self.monsters.iter().any(|m|m.identity()==message.identity() && m.info.monster_index==252) {
            return Ok(sender!=self.roster.local && self.copy_rukuku(sender,p));
        }
        if let ObjectMessage::State(p)=&message && p.state==19
            && let Some(i)=self.monsters.iter().position(|m|m.identity()==message.identity() && m.twilight()) {
            return Ok(self.receive_timed_fire(sender,i,&p.arguments));
        }
        if let ObjectMessage::State(p) = &message
            && p.state == CharacterState::NormalAttack.native_code() as u8 && p.arguments.first() == Some(&5)
            && let Some(caster) = self.monsters.iter().find(|m|m.identity()==message.identity() && m.white.is_some())
            && !self.monsters.iter().any(|m| {
                let [a,b]=m.identity();
                m.active() && !m.acknowledged && m.hp>0 && m.team()==caster.team()
                    && p.arguments==[5, i32::from(a), i32::from(b)]
            })
        {
            return Ok(false);
        }
        // 6DEB00 的强制 05 仅来自这朵花的召唤者。06 的控制席和其他报文资格均不变。
        if let ObjectMessage::State(p) = &message
            && matches!(p.state, 5 | 19) && sender != self.roster.local
            && self.roster.members.contains(&Some(sender))
            && let Some(m) = self.monsters.iter_mut().find(|m| {
                m.identity() == message.identity() && m.nen_flower.is_some() && m.active()
                    && m.master() != Some(sender) && m.source() == Some([0x111, sender])
            })
        {
            return m.receive_nen_order(p);
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            m.identity() == message.identity()
                && m.master() == Some(sender)
                && sender != self.roster.local
                && m.active()
        }) else {
            return Ok(false);
        };
        // 频道 38 与对等包走不同连接。只给尚未发射的地图怪物补最后的坐标和死亡动作，
        // 不再接收生命、普通动作、控制变更，也不重启死亡计时或再次结算。
        if m.acknowledged {
            if !m.is_map_monster() || m.death_ready() {
                return Ok(false);
            }
            return match message {
                ObjectMessage::State(p) => Ok(m.receive_death_action(&p)),
                ObjectMessage::Motion(_) => m.receive(map, message),
                _ => Ok(false),
            };
        }
        if let ObjectMessage::State(p) = &message
            && (p.state == 17 || p.state == 19 && m.data.attack_motion.bantu.is_some())
            && (m.tree.is_some() || m.jungle_lugaru() || m.data.attack_motion.can_bite() || m.info.monster_index == 17)
        {
            // 树精的第三项指定直抓或投掷，其他抓咬只带受体双标识。
            let actor = match p.arguments.as_slice() {
                [0x111, actor, 1 | 2] if m.tree.is_some() => *actor,
                [0x111, actor] if m.tree.is_none() => *actor,
                _ => return Ok(false),
            };
            if !self.roster.members.iter().flatten().any(|&a| i32::from(a) == actor) {
                return Ok(false);
            }
        }
        let division=m.info.monster_index==71 && matches!(&message,ObjectMessage::State(p) if p.state==18);
        let spirit_removed = m.fighting_spirit.is_some() && matches!(&message, ObjectMessage::Destroy(_));
        let accepted = m.receive_at(map, message, received_at)?;
        if accepted && let Some((id, start)) = m.native.repair.take() {
            let team = m.team();
            self.start_repair(team, id, start);
        }
        if accepted && spirit_removed { self.release_fighting_spirit(); }
        if accepted && division {self.install_dragon_copies()?;}
        Ok(accepted)
    }

    /// 944433 按来源身份恢复本体或已同步的独立对象。伤害属性取自对应技能，不能从队友接收扣血值。
    pub fn receive_hit(&mut self, player: &mut PlayerCharacter, packet: HitPacket) -> Result<bool> {
        if let Some([0x111, sender]) = player.runtime.network_identity
            && let Some(accepted) = self.receive_oil_hit(sender, &packet, player, None)
        {
            return Ok(accepted);
        }
        if let Some(a)=self.apcs.iter_mut().find(|a|a.owns(packet.attacker)){
            let Some([0x111,sender])=player.runtime.network_identity else{return Ok(false)};
            if sender==self.roster.local || a.master!=Some(sender) || (a.team!=0 && self.roster.groups.is_none()) || a.acknowledged || a.unsummoning(){return Ok(false);}
            let Some(m)=self.monsters.iter_mut().find(|m|m.identity()==packet.target && m.active()
                && m.enemy_of_character(&a.player, a.team) && !m.acknowledged && m.hp>0) else{return Ok(false)};
            return m.receive_attack(&mut a.player,&packet,m.master()==Some(self.roster.local),&self.rules,&mut self.effects,None);
        }
        // 6C9F90 的接触由受体席提交。只接受该席本人及确实已创建的触手，重复命中不得重新计时。
        if let Some(id @ [0x111,sender]) = player.runtime.network_identity
            && sender != self.roster.local && self.roster.members.contains(&Some(sender))
        {
            if let Some(origin)=if packet.target==id && !player.runtime.hp.dead {
                Some(player.runtime.position())
            } else {
                self.apcs.iter().find(|a|a.identity()==packet.target && a.master==Some(sender)
                    && !a.acknowledged && !a.unsummoning() && !a.player.runtime.hp.dead).map(|a|a.player.runtime.position())
            } && let Some(o)=self.monsters.iter_mut().flat_map(|m|&mut m.objects.instances)
                .find(|o|o.definition.index==267 && o.peer_id==Some(packet.attacker)){
                return o.bind_cage(packet.target,origin,player.runtime.resources.now_ms)
            }
            if packet.target==id && !packet.stuck &&
                let Some(o)=self.monsters.iter_mut().flat_map(|m|&mut m.objects.instances)
                    .find(|o|o.definition.index==30009 && o.peer_id==Some(packet.attacker)) {
                return o.bind_bronze(&packet,player.runtime.position(),player.runtime.resources.now_ms);
            }
            if let Some(accepted) = self.receive_eraser_hit(player,sender,&packet)? {return Ok(accepted);}
            if let Some(accepted) = self.receive_guard_hit(player,sender,&packet)? {return Ok(accepted);}
            if let Some(accepted) = self.receive_leg_hit(player,&packet)? {return Ok(accepted);}
            if packet.target == id && !packet.stuck
                && let Some(leg) = self.monsters.iter_mut().filter(|m|m.info.monster_index==3002)
                    .flat_map(|m|&mut m.objects.instances)
                    .find(|o|!o.dead && o.definition.index==30028 && o.peer_id==Some(packet.attacker))
            {
                if !leg.attack_enabled || leg.leg_target().is_some() {return Ok(false);}
                leg.grab_leg_contact(player,player.runtime.resources.now_ms)?;
                return Ok(leg.leg_target()==Some(id));
            }
        }
        if self.has_object(packet.attacker) {
            let Some([0x111, sender]) = player.runtime.network_identity else {
                return Ok(false);
            };
            if sender == self.roster.local {
                return Ok(false);
            }
            let received =
                self.monster_hit(player, sender, &packet, player.runtime.resources.now_ms)?;
            self.received_hits += usize::from(received);
            return Ok(received);
        }
        let Some(m) = self
            .monsters
            .iter_mut()
            .find(|m| m.identity() == packet.target && m.active() && !m.acknowledged && m.hp > 0 &&
                (m.enemy_of_character(player, player.runtime.combat_team()) || m.nen_flower.is_some() ||
                 (m.team()==player.runtime.combat_team() && Some(packet.attacker)==player.runtime.network_identity &&
                  player.whip_friend_attack(true).is_some())))
        else {
            return Ok(false);
        };
        let received = m.receive_attack(
            player,
            &packet,
            m.master() == Some(self.roster.local),
            &self.rules,
            &mut self.effects,
            None,
        )?;
        self.received_hits += usize::from(received);
        self.received_object_hits +=
            usize::from(received && Some(packet.attacker) != player.runtime.network_identity);
        Ok(received)
    }
}

#[cfg(test)]
#[path = "peer/peer_test.rs"]
mod tests;
