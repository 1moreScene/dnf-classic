//! 49561E 与 42CA64 用 211 和房间 UID 索引怪物。控制角色身份单独写在运动包里。
use crate::global::object::GetDirection;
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
            if state.state == 8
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

impl Replica {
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
    pub(super) fn publish_robot_impact_motion(&mut self, party: &mut PartyFrame<'_>, now: i32) {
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
            return SetStatePacket{network_id,object_id,state:18,arguments:point.to_vec()};
        }
        if let Some(packet)=self.air_state(){return packet}
        if let Some(packet)=self.casillas_packet(){return packet}
        if let Some(packet)=self.nen_flower_packet(){return packet}
        if self.eye_dying() {
            let [network_id, object_id] = self.identity();
            return SetStatePacket { network_id, object_id, state: 9, arguments: vec![] };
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
            State::Custom(2) if self.tree.is_some() => (CharacterState::JobSpecific(19),vec![self.root_kind()]),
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
                return SetStatePacket{network_id,object_id,state:17+slot as u8,arguments:vec![]};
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
        if let Some(axis)=self.lord.as_ref().and_then(|s|s.vertical).or_else(|| self.tempester_hover()) {
            motion.velocity[2]=axis.velocity;
            motion.acceleration[2]=axis.acceleration;
            motion.remaining[2]=axis.acceleration_remaining_ms;
        }
        // 先安装受击状态，再以 04 校正控制端实际抽出的速度和当前位置，交接时同样适用。
        // 7AD951 在各端独立推进，初始同步、换主和重连均不能把入场覆盖成站立。
        let send_state = !self.eye_dying() && self.state != State::ComeIn && !self.soldier_sleeping() && (self.state_changed || last.is_none());
        let state_first = self.chandelier_falling()
            || last.is_some() && self.tempester_hover().is_some()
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
            out.push(ObjectMessage::State(self.state_packet()).message()?);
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
                packet.state=8;
                packet.arguments=vec![slot as i32];
            }
            out.push(ObjectMessage::State(packet).message()?);
        }
        self.state_changed = false;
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
                ensure!(
                    // 固定型怪物可按 MAP 声明锚在房间外。只接受与本地原始锚点一致的坐标。
                    (if self.fixed_position(){[x,y]==[self.position[0],self.position[1]]}else{
                        (0.0..(map.columns() * 16) as f32).contains(&x)
                        && (0.0..(map.rows() * 12) as f32).contains(&y)})
                        && (z == self.position[2]
                            || self.air_motion_height(z) || self.countdown_height(z) || self.huntress_height(z)
                            || self.grab_frame().is_some_and(|frame| frame.accepts_ground_contact(z))
                            || ((dying || matches!(self.state, State::Damage | State::Held)
                                || self.act_vertical.is_some()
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
                if let Some(s)=&mut self.lord && matches!(self.state,State::Custom(0)|State::Waiting|State::Moving) {
                    s.vertical=(p.acceleration[2]!=0).then_some(crate::physics::MotionAxis{
                        position:z,velocity:p.velocity[2],acceleration:p.acceleration[2],acceleration_remaining_ms:p.remaining[2],
                    });
                }
                if self.act_vertical.is_some() || self.act_movement.as_ref().is_some_and(|act| act.can_change_height) {
                    self.act_vertical=(z>0. || p.velocity[2]>0.).then_some(p.velocity[2]);
                }
                self.warp_motion();
                self.position = p.position;
                self.right = self.data.direction(p.direction != 0);
                if let Some(exec) = &mut self.act_movement {
                    exec.velocity = p.velocity;
                }
                self.walking_velocity.copy_from_slice(&p.velocity[..2]);
                self.sync.motion = Some((p, now));
                if !self.soldier_sleeping() && !self.knight_defending()
                    && matches!(self.state, State::Waiting | State::Moving) {
                    self.switch(self.walk_state(), now)?;
                }
            }
            ObjectMessage::State(p) => {
                if self.huntress.is_some() && p.state>=17 {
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
                if p.state==18 && self.info.monster_index==60003 {
                    let &[x,y]=p.arguments.as_slice() else{return Ok(false)};
                    if !(0..map.columns() as i32*16).contains(&x) || !(0..map.rows() as i32*12).contains(&y){return Ok(false)}
                    return self.begin_countdown_jump([x,y],now,false)
                }
                if let Some(accepted)=self.receive_desperado(p.state,&p.arguments,now)? {return Ok(accepted);}
                if p.state>=17 && let Some(accepted)=self.receive_air_state(&p,map,now)? {return Ok(accepted);}
                if p.state==21 && let Some(accepted)=self.receive_sacrifice_state(p.clone()){return Ok(accepted);}
                if self.casillas.is_some() && p.state>=17 {return self.receive_casillas(map,&p,now)}
                if self.tree.is_some() && matches!(p.state,19|20) {
                    return self.receive_root(p.state,&p.arguments,now);
                }
                if self.white.is_some() && p.state == 8 && p.arguments.first() == Some(&5) {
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
                if self.nen_flower.is_some() && (17..=19).contains(&p.state){return self.receive_nen_phase(p.state,&p.arguments,now)}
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
                if (matches!(p.state,17|18) || self.data.attack_motion.bantu.is_some() && matches!(p.state,19|20)) && self.hp>0 && self.receive_bite(p.state,&p.arguments,now)? {
                    return Ok(true);
                }
                if self.data.escape_time.is_some() && p.state==18 && self.state!=State::Custom(0) {return Ok(false);}
                if self.lord.is_some() && p.state>=17 {
                    if self.hp<=0 {return Ok(false)}
                    match (p.state,p.arguments.as_slice()) {
                        (17,[lord_of_light::ALTITUDE]) if self.state!=State::Custom(0)=>self.switch(State::Custom(0),now)?,
                        (18,[]) if self.state==State::Custom(0)=>self.switch(State::Waiting,now)?,
                        _=>return Ok(false),
                    }
                    return Ok(true);
                }
                if self.dragon.is_some() && p.state>=17 && p.state<=19 {
                    return self.receive_dragon_state(&p, map, now);
                }
                if self.doll_master.is_some() && p.state==17 {
                    let [cast]=p.arguments[..] else{return Ok(false)};
                    if self.hp<=0 || !self.permits_doll_cast(cast){return Ok(false)}
                    self.start_doll_cast(cast,now)?;
                    return Ok(true);
                }
                let next = if p.state>=17 && p.arguments.is_empty() && self.hp>0 && self.data.custom.contains_key(&usize::from(p.state-17)) {
                    State::Custom(usize::from(p.state-17))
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
                        self.switch_from(next, now, None, true)?;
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
            && id[0] == passive_network(seat as u8)
        {
            for m in &mut self.monsters {
                if m.objects.receive_registered_removal(id)? {
                    self.summons.last_sources.remove(&id);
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
            && p.state == 8 && p.arguments.first() == Some(&5)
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
        let accepted = m.receive(map, message)?;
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
        if let Some([0x111,sender])=player.runtime.network_identity {
            if let Some(accepted)=self.receive_oil_hit(sender,&packet,player){
                if self.has_object(packet.attacker) ||self.monsters.iter().any(|m|m.identity()==packet.attacker) ||player.objects.instances.iter().any(|o|o.peer_id==Some(packet.attacker)&&o.device_attack()){return Ok(accepted);}
            }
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
mod tests {
    use super::*;
    use dnf_protocol::dungeon::{MapCreateInfo, StartMap};
    mod champion_combat;
    mod status_projection;
    mod priest_awakening;
    mod will_driver;
    mod exorcist_field;
    mod exorcist_magic;
    mod charnak;
    mod charnak_slots;
    mod jungle_lugaru;
    mod purgatory;
    mod temple_catapult;
    mod spine;
    mod spine_jungle;
    mod spine_natural;
    mod temple_spirits;
    mod pvp_field;
    mod device_death;
    mod come_in;
    mod screaming_cave;
    mod epidemic_rasa;
    mod dark_moon;
    mod ghost_step;
    mod blache;
    mod ghost_drive;
    mod stun;
    mod status_reaction;
    mod stand_alone_wave_tests;
    mod object_pass_list;
    mod vilmark;
    mod hell_party;
    mod city_hall;
    mod last_actions;
    mod scasa;
    mod ridge_test;
    mod ice_palace;
    mod drake;
    mod native_behavior;
    mod monster_scale;
    mod hakudo;
    mod monster_audit;
    mod spine_lotus;
    mod fortress_ai;
    mod grozni;
    mod odesa;
    mod antberr;

    /// 天界各入口共用只读的同版 PVF 和 MAP 目录。每次仍重建房间、控制关系及对象。
    fn antberr_archive() -> &'static (Archive, MapCatalog) {
        static DATA: std::sync::LazyLock<(Archive, MapCatalog)> = std::sync::LazyLock::new(|| {
            let pvf = crate::test_archive().unwrap();
            let maps = MapCatalog::load(&pvf).unwrap();
            (pvf, maps)
        });
        &DATA
    }

    mod gent_outer;
    mod gent_east;
    mod gunner_ordnance;
    mod launcher_satellite;
    mod priest_area;
    mod launcher_laser;
    mod launcher_heavy;
    mod at_mechanic_air;
    mod at_mechanic_hit;
    #[path = "../../../../../../../tests/skill_architecture/skills/game_test.rs"]
    mod skills_test;
    #[path = "mechanic_awakening_test.rs"]
    mod mechanic_awakening;
    mod mechanic_ground;
    mod mechanic_air;
    mod at_launcher;
    mod gunner_ammo;
    mod at_spitfire;
    mod at_ranger_dance;
    mod at_ranger_twin_party;
    mod at_ranger_crisis;
    mod gent_south;
    mod gbl_laboratory;
    mod gbl_hatchery;
    mod gbl_branch;
    mod gbl_natural;
    mod get_up_waves;
    mod act_runtime;
    mod underfoot;
    mod expeller;
    mod floating_castle;
    mod night_vision;
    mod young_spider;
    mod cold_boy;
    mod fighter;
    mod fighter_striker;
    mod charnak_goblin_alert;
    mod rebirth_zealot;
    mod temple_starfish;
    mod spine_starfish;
    mod purgatory_zombie;
    mod jungle_hunter;
    mod purgatory_hunter;
    mod revival_actors;
    mod noirpera;
    mod noirpera_vapor_peer;
    mod noirpera_apc_objects;
    mod overgrowth;
    mod darksteel;
    mod doll;
    mod mage_summons;
    mod battle_mage_chaser;
    mod battle_mage_teana;
    mod summoner_support;
    mod summoner;
    mod witch_potions;
    mod witch_enhanced;
    mod witch_broom;
    mod witch_fusion;
    mod witch_devices;
    mod summoner_monsters;
    mod summoner_contract;
    mod mage_magic;
    mod mage_dark;
    mod mage_melee;
    mod battle_mage;
    mod doll_master;
    mod golem;
    mod sky_dragon;
    mod jol;
    mod palace;
    mod temple;
    mod jungle;
    mod jungle_plants;
    mod bloodhell;
    mod asura_runtime;
    mod reflect_guard;
    mod wave_area;
    mod fighter_suplex;
    mod priest_physical;
    mod smasher_dash_test;
    mod exorcist;
    mod monk_apparition;
    mod exorcist_mastery;
    mod ranger_awakening;
    mod ranger_rapid;
    mod ranger_hawk;
    mod fighter_grappler;
    mod fighter_brawler_grab;
    mod fighter_brawler_buffs;
    mod fighter_brawler_strikes;
    mod fighter_brawler_venom;
    mod fighter_nen_guard;

    /// 用真实登记、04 与 05 消费验证暗黑雷鸣废墟的飞扑、抓住、松口与被打断。
    #[test]
    fn monster_attack_sync() -> Result<()> {
        for (map_index, row, id, attack) in
            [(2801, 0, 210, 1), (2812, 0, 50000, 3), (3003, 0, 250, 0)]
        {
            let (pvf, room, mut host, group) = placement_fixture(map_index, row, 18)?;
            let (_, _, mut peer, _) = placement_fixture(map_index, row, 18)?;
            host.install_control(11, Some(group), 0);
            peer.install_control(22, Some(group), 0);
            let mut local = actor(&pvf, 11, [180, 60, 0])?;
            let mut remote = actor(&pvf, 22, [170, 60, 0])?;
            let map = &room.collision;
            let m = &mut host.monsters[0];
            assert_eq!(m.info.monster_index, id);
            let slot = m.data.attack_slot(attack).unwrap();
            m.switch(State::Attack(slot), 0)?;
            let mut packets = Vec::new();
            let mut airborne = false;
            let mut counts = 0;
            let mut previous = None;
            for now in (0..=20000).step_by(16) {
                if now == 0 && id == 210 || now == 1600 && id != 210 {
                    let m = &mut host.monsters[0];
                    m.switch(State::Attack(slot), now)?;
                    assert!(m.try_bite(map, &mut local, now)?, "MOB {id}");
                }
                host.update(&mut local, map, now, &[&remote])?;
                if matches!(id,210|250|50000) {
                    let hold=host.monster_hold([0x111,11]);
                    if local.runtime.update_body_hold(hold,map,hold.is_some(),false,None) {
                        local.apply_notifications(None)?;
                    }
                }
                peer.update(&mut remote, map, now, &[&local])?;
                let mut out = Vec::new();
                host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
                for msg in transfer(0, out)? {
                    if !matches!(msg.opcode, MOTION | SET_STATE | SET_HP) {
                        continue;
                    }
                    let packet =
                        ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |key| peer.motion(key))?
                            .unwrap();
                    if let ObjectMessage::State(p) = &packet {
                        packets.push(p.state);
                    }
                    assert!(peer.receive_object(11, packet, map)?);
                }
                let (a, b) = (&host.monsters[0], &peer.monsters[0]);
                airborne |= b.position()[2] > 0;
                assert_eq!(
                    a.biting([0x111, 11]),
                    b.biting([0x111, 11]),
                    "MOB {id} {now}"
                );
                if a.biting([0x111, 11]) {
                    assert_eq!(a.layers(), b.layers());
                    if previous.is_some_and(|f| f > a.animation.frame) {
                        counts += 1;
                    }
                    previous = Some(a.animation.frame);
                }
                if packets.contains(&18) && !matches!(a.state, State::Attack(_)) {
                    break;
                }
            }
            let m = &mut host.monsters[0];
            assert_eq!(counts, if id == 250 { 5 } else { 1 }, "MOB {id}");
            assert!(matches!(m.state, State::Waiting | State::Moving));
            assert!(
                packets.contains(&17) && packets.contains(&18),
                "MOB {id} {packets:?}"
            );
            assert!(id == 210 || airborne);
            assert_eq!(m.position()[2], 0);
            m.switch(State::Attack(slot), 21000)?;
            assert!(m.receive_bite(17, &[0x111, 11], 21000)?);
            m.switch(State::Knockback(0), 21016)?;
            assert!(!m.biting([0x111, 11]));
            assert!(!m.receive_bite(18, &[], 21032)?);
        }
        Ok(())
    }

    /// 通过地图普通更新验证投石、投眼球和同帧去重。
    #[test]
    fn monster_attack_throws() -> Result<()> {
        for (map, row, id, index, frame) in [(2804, 1, 211, 2, 6), (2805, 3, 50004, 0, 3)] {
            for right in [false, true] {
                let (pvf, room, mut battle, group) = placement_fixture(map, row, 18)?;
                battle.install_control(11, Some(group), 0);
                let mut player = actor(&pvf, 11, [180, 60, 0])?;
                let m = &mut battle.monsters[0];
                assert_eq!(m.info.monster_index, id);
                m.right = right;
                m.switch(State::Attack(m.data.attack_slot(index).unwrap()), 0)?;
                let mut fired = false;
                for now in (0..=3000).step_by(16) {
                    battle.update(&mut player, &room.collision, now, &[])?;
                    let m = &battle.monsters[0];
                    if m.objects.instances.is_empty() {
                        continue;
                    }
                    assert_eq!(m.objects.instances.len(), 1);
                    if fired {
                        break;
                    }
                    assert_eq!(m.animation.frame, Some(frame));
                    let dx = if id == 211 {
                        if right { 40 } else { -30 }
                    } else if right {
                        20
                    } else {
                        -20
                    };
                    assert_eq!(m.objects.instances[0].position()[0] - m.position()[0], dx);
                    fired = true;
                }
                assert!(fired, "MOB {id}");
            }
        }
        Ok(())
    }

    /// 从洛兰实际地图生成一只怪物和固定席位，测试走正式的对象注册和帧更新。
    fn fixture() -> Result<(Archive, Room, Battle, dnf_protocol::party::Party)> {
        map_fixture(3, 1)
    }

    /// 495569 的原队伍号保留到姓名比较。南部溪谷的中立行不能套用同队等级姓名。
    #[test]
    fn monster_overhead_team() -> Result<()> {
        let (_, _, battle, _) = map_fixture(12013, 60)?;
        let monster = &battle.monsters[0];
        assert_eq!(monster.info.monster_index, 61429);
        assert!(!monster.hostile);
        assert_eq!(monster.team(), 200);
        Ok(())
    }

    /// 按地图第一条怪物配置创建房间，保留原出生点和碰撞地图。
    fn map_fixture(
        map_index: u16,
        level: u8,
    ) -> Result<(Archive, Room, Battle, dnf_protocol::party::Party)> {
        placement_fixture(map_index, 0, level)
    }

    /// 保留指定摆放行的怪物编号和实际出生点，隔离同房其他怪物的干扰。
    fn placement_fixture(
        map_index: u16,
        list_index: u8,
        level: u8,
    ) -> Result<(Archive, Room, Battle, dnf_protocol::party::Party)> {
        let pvf = crate::test_archive()?;
        let maps = MapCatalog::load(&pvf)?;
        let (room, battle, group) = placement_with_maps(&pvf, &maps, map_index, list_index, level)?;
        Ok((pvf, room, battle, group))
    }

    /// 批量回放共用原归档和已装载的地图目录。每次新建房间与战斗，互不沿用状态和冷却。
    fn placement_with_maps(
        pvf: &Archive,
        maps: &MapCatalog,
        map_index: u16,
        list_index: u8,
        level: u8,
    ) -> Result<(Room, Battle, dnf_protocol::party::Party)> {
        let entry = &maps.maps[&map_index];
        let m = MapMonster {
            prefix: 0,
            list_index,
            monster_unique_id: 10000,
            monster_index: entry.map.dungeon.placement(list_index).unwrap().index.try_into()?,
            monster_level: level,
            monster_type: 0,
            is_box_monster: 0,
            box_index: 0,
        };
        let room = Room {
            shadow_type: Default::default(),
            monster_difficulty: MonsterDifficulty::new(
                &dnf_pvf::town::dungeon::DungeonScript {
                    basis_level: Some(level.into()),
                    ..Default::default()
                },
                0,
            )?,
            map_index,
            gates: vec![],
            start_area: None,
            collision: CNRDMap::load(pvf, &entry.path, &entry.map)?,
            start: StartMap {
                position: [0; 2],
                map_random_seed: 0,
                dungeon_flags: 0,
                info: MapInfo::Create(MapCreateInfo {
                    map_index,
                    monsters: vec![m],
                    items: vec![],
                    hell_enabled: 0,
                }),
            },
        };
        let battle = Battle::load(pvf, maps, &room, false, 0)?;
        let group = dnf_protocol::party::Party {
            id: 1,
            title: 0,
            capacity: 4,
            members: [Some(11), Some(22), None, None],
            leader: 0,
        };
        Ok((room, battle, group))
    }

    /// 20012 由第二席创建，第一席管理怪物。双方回放 15 和 13，只有怪物控制者能结算。
    #[test]
    fn spirit_wave_saya_battle() -> Result<()> {
        use crate::character::{StateRequest, state::CharacterState};
        let (pvf, room, mut host, party) = fixture()?;
        let mut guest = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &room, false, 0)?;
        host.install_control(11, Some(party.clone()), 0);
        guest.install_control(22, Some(party), 0);
        let make = |local| -> Result<PlayerCharacter> {
            let mut p = PlayerCharacter::load_job(&pvf, 0, [180., 60., 0.], 1, 0, 60, 2)?;
            p.runtime.network_identity = Some([0x111, 22]);
            p.runtime.controlling = local;
            p.objects.remote = !local;
            p.install_skills(&pvf, &[[36, 1], [35, 1]])?;
            for arguments in [vec![0, 0, 36, 500, 600, 0, 4, 0], vec![1]] {
                p.receive_state(&StateRequest {
                    state: CharacterState::Casting,
                    arguments,
                    priority: 1,
                    sent: true,
                })?;
            }
            Ok(p)
        };
        let (mut owner, mut replica) = (make(true)?, make(false)?);
        let mut messages = vec![];
        owner.objects.publish_creations(1, &mut messages)?;
        assert_eq!(messages.len(), 1);
        let body = &messages[0].body;
        assert!(!replica.receive_mastery_object(body, 0, 0)?);
        assert!(replica.receive_mastery_object(body, 1, 0)?);
        assert!(!replica.receive_mastery_object(body, 1, 0)?);
        let [x, y, z] = owner.objects.instances[0].position();
        for (battle, actor) in [(&mut host, &mut replica), (&mut guest, &mut owner)] {
            let m = &mut battle.monsters[0];
            m.position = [x as f32, y as f32, z as f32];
            m.hp = 100000;
            m.set_master(Some(11), 0);
            actor.objects.advance_with_source(0, [0; 3], true, None, Some(crate::skill::SkillSource {
                skills: &actor.runtime.skills, modifier: &mut actor.skill_environment.modifier,
            }))?;
            let o = &mut actor.objects.instances[0];
            assert_eq!((o.definition.index, o.position()), (20012, [x, y, z]));
            let hit = o.area_contact([x + 250, y, 70], false).unwrap();
            assert_eq!(hit.origin[2], 70.);
            assert!(o.area_contact([x + 251, y, 0], false).is_none());
            assert!(o.area_contact([x, y, 71], false).is_none());
            assert!(o.attack_boxes().is_empty());
            let atk = o.attack.as_mut().unwrap();
            assert_eq!(atk.damage_bonus, 5);
            let freeze = &atk.active_status[0];
            assert_eq!(
                (freeze.level, freeze.duration, freeze.probability),
                (33, 2053, 127. * 0.1)
            );
            atk.stuck = -100.;
        }
        guest.resolve_controlled_areas(&mut owner, 0, true)?;
        assert!(guest.hits.is_empty());
        host.resolve_controlled_areas(&mut replica, 0, true)?;
        host.resolve_controlled_areas(&mut replica, 0, true)?;
        assert_eq!(host.hits.len(), 1);
        let packet = host.hits.pop().unwrap();
        assert!(!packet.stuck);
        assert!(host.monsters[0].hp < 100000);
        assert!(!guest.receive_area_hit(33, &mut owner, &packet)?);
        assert!(!guest.receive_hit(&mut owner, packet.clone())?);
        assert!(guest.receive_area_hit(11, &mut owner, &packet)?);
        assert!(!guest.receive_area_hit(11, &mut owner, &packet)?);
        assert_eq!(guest.monsters[0].hp, 100000);
        for (now, active) in [(999, false), (1007, true), (1999, false), (2000, true)] {
            replica.objects.advance(now, [0; 3], true)?;
            assert_eq!(replica.objects.instances[0].area_due(), active);
        }
        Ok(())
    }

    /// 真实右门 TIL 覆盖第二只战士脚底。只有控制端选点，普通合法点不变。
    #[test]
    fn ridge_gate_position() -> Result<()> {
        let (pvf, mut room, mut battle, party) = placement_fixture(5601, 1, 43)?;
        let scene = dnf_pvf::town::Map::parse(&pvf.read("map/charnakridge/s5601.map")?)?;
        let [gx, gy] = scene.dungeon.pathgate_pos.unwrap()[1];
        // 第二名战士与右门一起平移。保持原始相对位置及脚底向左修正四个三像素步长的精确检查。
        let spawn = [gx - 106, gy - 25, 0];
        let resolved = [spawn[0] - 12, spawn[1], spawn[2]];
        let map = &mut room.collision;
        let tile = dnf_pvf::town::Tile::parse(
            &pvf.read("passiveobject/mapobject/pathgate/act5/tile/rightdoor.til")?,
        )?;
        let m = &battle.monsters[0];
        assert_eq!(m.position(), spawn);
        assert!(map.can_place_character(&m.footprint(), 0, &[]));
        map.apply_pathgate(crate::dungeon::Direction::Right, [gx, gy], [12, 12], &tile)?;
        assert!(!map.can_place_character(&m.footprint(), 0, &[]));
        let mut player = actor(&pvf, 22, [gx - 275, gy + 71, 0])?;
        battle.install_control(22, Some(party), 0);
        battle.update(&mut player, map, 0, &[])?;
        assert_eq!(battle.monsters[0].position(), spawn);
        battle.install_control(22, None, 1);
        battle.update(&mut player, map, 1, &[])?;
        let m = &mut battle.monsters[0];
        assert_eq!(m.position(), resolved);
        assert!(map.can_place_character(&m.footprint(), 0, &[]));
        m.resolve_blocked_position(map);
        assert_eq!(m.position(), resolved);
        m.move_to(map, player.runtime.position(), 100, 101)?;
        assert!(m.position()[0] < resolved[0] && m.position()[1] > resolved[1]);
        Ok(())
    }

    /// 血柱对通过受击检查但不可推倒的目标使用状态九，接收端等待控制端释放。
    #[test]
    fn berserker_column_hold() -> Result<()> {
        let (_, room, mut host, _) = fixture()?;
        let (_, _, mut peer, _) = fixture()?;
        let m = &mut host.monsters[0];
        let other = &mut peer.monsters[0];
        m.animation.advance(0)?;
        m.touch_column(0, true, true, false, false);
        assert!(m.column_hit.is_none());
        m.touch_column(1, false, false, false, false);
        m.sync_hold(1, true)?;
        assert_ne!(m.state, State::Held);
        m.touch_column(2, false, true, false, false);
        m.sync_hold(2, true)?;
        let packet = m.state_packet();
        assert_eq!((packet.state, packet.arguments.as_slice()), (9, &[0, 0][..]));
        assert!(other.receive(&room.collision, ObjectMessage::State(packet))?);
        other.sync_hold(3, false)?;
        assert_eq!(other.state, State::Held);
        m.touch_column(200, true, true, false, false);
        m.sync_hold(799, true)?;
        assert_eq!(m.state, State::Held);
        m.sync_hold(800, true)?;
        assert_eq!(m.state, State::Waiting);
        assert!(other.receive(&room.collision, ObjectMessage::State(m.state_packet()))?);
        assert_eq!(other.state, State::Waiting);
        m.touch_column(900, false, true, false, false);
        m.sync_hold(900, true)?;
        assert_eq!(m.state, State::Held);
        m.touch_column(950, false, true, false, true);
        m.sync_hold(950, true)?;
        assert_eq!(m.state, State::Waiting);
        Ok(())
    }

    /// 从真实第九帧攻击框命中，不直接写吸附列表。按住后目标无法行动，松开时解除。
    #[test]
    fn berserker_rave_battle() -> Result<()> {
        let (pvf, room, mut battle, party) = fixture()?;
        battle.install_control(11, Some(party), 0);
        // 扫描实际地图的连续可通行地面，避免在墙内测试吸附。
        let map=&room.collision;
        let mut body=battle.monsters[0].footprint();
        let (x,y)=(1..map.rows() as i32*12).rev().step_by(6).find_map(|y| {
            (0..map.columns() as i32*16-140).step_by(16).find(|&x| {
                (0..=140).all(|dx| {
                    body.position=[x+dx,y,0];
                    map.can_place_character(&body,0,&[])
                })
            }).map(|x|(x,y))
        }).context("no walkable corridor")?;
        let mut p = PlayerCharacter::load_job(&pvf, 0, [x as f32, y as f32, 0.], 0, 0, 60, 3)?;
        p.install_skills(&pvf, &[[76,1],[79,1]])?;
        p.runtime.network_identity = Some([0x111,11]);
        p.runtime.damage.clock = || 0;
        p.runtime.hp.value = p.runtime.attributes.integer("[hp max]")?;
        p.runtime.common_skills.sustain(76, 0, 0., vec![]);
        p.skill_environment.inventory.observe(&dnf_protocol::inventory::Item {
            slot:169,id:3037,additional:5,..Default::default()
        });
        let entries=&mut p.runtime.skill_input.entries;
        let n=entries.iter().position(|v| *v==Some(79)).unwrap();
        entries.swap(n,0);
        let mut device=crate::input::BindingInputContext::default();
        let mut bound=false;
        let mut controlled=0;
        let mut holding_without_movement=false;
        let mut wind=false;
        let mut release=false;
        for now in (10..=8000).step_by(10) {
            device.primary.set_key(p.skill_environment.bindings.shortcuts[0], now<2700);
            let held=p.skill_environment.bindings.sample(&mut device,&mut p.runtime,true);
            p.update(now,&held,None)?;
            p.apply_local_notifications()?;
            p.skill_environment.inventory.take_request();
            let stage=p.runtime.resources.current_motion().and_then(|(_,c)|c.frame);
            wind |= !p.effects.repeated.is_empty();
            if !bound && stage!=Some(9) { continue; }
            let m=&mut battle.monsters[0];
            if !bound {
                assert!(!p.runtime.shows_super_armor());
                m.position=[(x+140) as f32,y as f32,0.];
                m.hp=100000;
                m.animation.advance(now)?;
                p.runtime.resources.motions.attack.stuck=-100.;
            }
            battle.update(&mut p,&room.collision,now,&[])?;
            let m=&battle.monsters[0];
            if let Some(pull)=p.suction(m.identity()) {
                assert_eq!(p.runtime.shows_super_armor(), pull.movement.is_none());
                if pull.movement.is_none() {
                    assert_eq!(m.state,State::Held);
                    assert!(m.super_armor());
                    holding_without_movement=true;
                }
                if !bound {
                    assert!(p.objects.effects.iter().any(|fx|fx.path.ends_with("bloodyrave/hit.ani")));
                }
                bound=true;
                if m.state == State::Held {
                    assert!(m.super_armor());
                    assert!(m.armor.is_none(), "damage motion must not draw the armor outline");
                    controlled += 1;
                }
                if controlled>40 {
                    assert!(m.position()[0]<x+140, "target did not move {:?}",m.position());
                }
            } else if bound && m.state!=State::Held {
                release=true;
                break;
            }
        }
        assert!(wind && bound && controlled>40 && release && holding_without_movement,
            "{wind} {bound} {controlled} {release} {holding_without_movement}");
        Ok(())
    }

    /// 用原版带霸体的 ANI 验证怪物受击门和主体描边读取同一帧。
    #[test]
    fn monster_armor_outline() -> Result<()> {
        let (pvf, _, mut battle, _) = fixture()?;
        let m = &mut battle.monsters[0];
        let ani = Animation::parse(&pvf.read("monster/lotus/lotusani/leg2attacklongdummy.ani")?)?;
        m.animation = CreateAnimation(Arc::new(AnimationClip::from_animation(&ani)?), 0)?;
        m.animation.advance(0)?;
        m.update_armor(1);
        assert!(m.super_armor());
        assert!(m.armor.unwrap().scale_delta > 0.);
        m.update_armor(750);
        let frame = m.armor.unwrap();
        assert_eq!(frame.scale_delta, 0.);
        assert_eq!(frame.color, [255, 200, 0]);
        assert_eq!(m.layers()[m.body_layer()], m.data.motion(m.state).body);
        m.animation = CreateAnimation(m.data.idle.clip.clone(), 751)?;
        m.animation.advance(751)?;
        m.update_armor(751);
        assert!(m.armor.is_none());
        Ok(())
    }

    /// 866820 给班图战士设置 2、2，另一个 MOB 的脚本明确声明 0、1，两者不可互相套用。
    #[test]
    fn ridge_airborne_pause() -> Result<()> {
        let (_, _, mut battle, _) = map_fixture(5601, 43)?;
        check_airborne_pause(&mut battle.monsters[0], 2, 2)?;
        let (_, _, mut scripted, _) = placement_fixture(9000, 3, 43)?;
        assert_eq!(scripted.monsters[0].info.monster_index, 56707);
        check_airborne_pause(&mut scripted.monsters[0], 0, 1)
    }

    /// 暂停和恢复会在内部重新选帧，长时间滞空也不得提前进入躺地段。
    fn check_airborne_pause(m: &mut Monster, up: usize, down: usize) -> Result<()> {
        m.enter_reaction(State::Damage, vec![4, 0, 0, 0, 100], 0)?;
        m.advance_body(500)?;
        assert_eq!(m.animation.frame, Some(up));
        m.animation.SetPause(true, 501)?;
        assert_eq!(m.animation.frame, Some(up));
        m.animation.SetPause(false, 701)?;
        assert_eq!(m.animation.frame, Some(up));
        m.reaction.axes.as_mut().unwrap()[2].velocity = -1.;
        m.advance_body(702)?;
        m.advance_body(1702)?;
        assert_eq!(m.animation.frame, Some(down));
        assert!(!m.animation.finished);
        Ok(())
    }

    /// 山脊首房上挑命中后同帧追加伤害，班图战士须再次扣血并保留原浮空速度。
    #[test]
    fn ridge_upper_slash_with_additional_damage() -> Result<()> {
        use crate::character::{StateRequest, active_status::StatusAttack};
        use crate::jobs::swordman::state::{SwordmanAttackState, SwordmanState};
        let (pvf, room, mut battle, _) = map_fixture(5601, 43)?;
        battle.install_control(11, None, 0);
        let [x, y, z] = battle.monsters[0].position();
        let mut player = actor(&pvf, 11, [x - 40, y, z])?;
        player.receive_state(&StateRequest {
            state: CharacterState::for_job(SwordmanState::NormalAttackSkill),
            arguments: SwordmanAttackState::UpperSlash.arguments(2),
            priority: 1,
            sent: true,
        })?;
        let before = battle.monsters[0].hp;
        let mut added = false;
        let mut peak = 0;
        let mut phases = Vec::new();
        for now in (0..2000).step_by(16) {
            player.update(now, &Default::default(), Some(&room.collision))?;
            player.apply_local_notifications()?;
            battle.update(&mut player, &room.collision, now, &[])?;
            let m = &battle.monsters[0];
            if !added && m.hp < before {
                let hp = m.hp;
                let args = m.reaction.arguments.clone();
                let velocity = m.reaction.axes.as_ref().unwrap()[2].velocity;
                assert_eq!(m.state, State::Damage);
                assert!(velocity > 0.);
                let p = m.immediate_packet(StatusAttack::ABSOLUTE, 12, player.runtime.network_identity);
                let (_, hit) = battle
                    .immediate_hit(&pvf, &mut player, p, None, None)?
                    .context("missing additional damage")?;
                assert!(!hit.stuck);
                let m = &battle.monsters[0];
                assert!(m.hp > 0 && m.hp < hp);
                assert_eq!(m.state, State::Damage);
                assert_eq!(m.reaction.arguments, args);
                assert_eq!(m.reaction.axes.as_ref().unwrap()[2].velocity, velocity);
                assert_eq!(battle.immediate_attacks[&StatusAttack::ABSOLUTE].damage_reaction, 3);
                added = true;
            }
            let m = &battle.monsters[0];
            peak = peak.max(m.position()[2]);
            if m.state == State::Damage {
                let sample = (m.reaction.arguments[1], m.animation.frame.unwrap());
                if phases.last() != Some(&sample) {
                    phases.push(sample);
                }
            }
        }
        assert_eq!(phases, [(0, 0), (0, 1), (0, 2), (1, 2), (1, 3), (2, 3)]);
        assert!(added);
        assert!(peak > 0);
        assert_eq!(battle.monsters[0].position()[2], 0);
        Ok(())
    }

    /// 51CF90 实际筛选、编码、控制端校验和半血边界。只有站立时才能重新采样。
    #[test]
    fn breakable_monster_ai_condition() -> Result<()> {
        let (_, _, mut host, party) = fixture()?;
        let (_, _, mut guest, _) = fixture()?;
        host.install_control(11, Some(party.clone()), 0);
        guest.install_control(22, Some(party), 0);
        let id = host.monsters[0].identity();
        let mut out = Vec::new();
        host.update_conditions(999);
        host.publish_conditions(&mut out);
        assert!(out.is_empty());
        host.update_conditions(1000);
        host.publish_conditions(&mut out);
        let packet = PeerMessage::decode(&out.pop().unwrap().encode())?;
        assert_eq!((packet.kind, packet.opcode), (2, MONSTER_AI_CONDITION));
        assert_eq!(packet.body, [0x11, 2, 0x10, 0x27, 2, 0, 255, 255]);
        let rows = MonsterAICondition::decode_body(&packet.body)?;
        assert!(!guest.receive_monster_ai_condition(22, &rows));
        assert!(!guest.receive_monster_ai_condition(33, &rows));
        assert!(guest.receive_monster_ai_condition(11, &rows));
        assert!(!guest.receive_monster_ai_condition(11, &rows));
        assert_eq!(guest.monsters[0].ai_condition(), Some([2, 0]));
        host.update_conditions(2000);
        host.monsters[0].hp = host.monsters[0].max_hp() / 2;
        host.monsters[0].state = State::Damage;
        host.update_conditions(3000);
        host.publish_conditions(&mut out);
        assert!(out.is_empty());
        host.monsters[0].state = State::Moving;
        host.update_conditions(4000);
        host.publish_conditions(&mut out);
        let mut rows = MonsterAICondition::decode_body(&out.pop().unwrap().body)?;
        assert_eq!(rows[0].hp, 0);
        rows.insert(
            0,
            MonsterAICondition {
                object: [0x111, id[1]],
                hp: 2,
                allies: 2,
            },
        );
        assert!(guest.receive_monster_ai_condition(11, &rows));
        assert_eq!(guest.monsters[0].ai_condition(), Some([0, 0]));
        assert!(guest.receive_master(11, id, 22));
        assert!(
            !guest
                .receive_monster_ai_condition(11, &MonsterAICondition::decode_body(&packet.body)?)
        );
        assert_eq!(guest.monsters[0].ai_condition(), Some([0, 0]));
        Ok(())
    }

    /// 50325 的五份声明全部经 7C8952 分派，前两份的第二个参数和第一个不同。
    #[test]
    fn breakable_drop_origin() -> Result<()> {
        let pvf = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &dnf_pvf::KeyMaterial::default(),
        )?;
        let paths = Doc::paths(&pvf)?;
        for (id, expected) in [(61704, 300), (61456, 200), (61811, 0), (61812, 0), (61813, 0)] {
            let (_, doc) = Doc::load(&pvf, &paths, id)?;
            assert_eq!(Template::drop_offset(&doc, id)?, expected);
        }
        Ok(())
    }

    /// 用原 MOB 和 PTL 推进载具、飞刀、施法与维修，确保 05 回放和 16 使用同一标识。
    #[test]
    fn breakable_vehicle_zealot() -> Result<()> {
        use dnf_protocol::peer::{ParticleMovement, PassiveObjectPacket, StationaryObjectPacket};
        let (pvf, room, mut battle, group) = fixture()?;
        let other = actor(&pvf, 22, [800, 180, 0])?;
        let (_, _, mut peer, _) = fixture()?;
        let mut info = battle.monsters[0].info.clone();
        let mut player = actor(&pvf, 11, [600, 180, 0])?;
        for index in [
            263, 270, 271, 272, 273, 260, 261, 262, 264, 265, 266, 55008, 55024, 60102, 61433,
            61434, 50009, 50010, 50011, 50012, 56414, 56415, 56416, 56417,
        ] {
            info.monster_index = index;
            info.monster_level = 29;
            info.is_box_monster = 1;
            info.monster_unique_id += 1;
            battle
                .release_box_monster(&pvf, &room, info.clone(), [300, 180, 0], 0)
                .with_context(|| format!("monster {index}"))?;
        }
        battle.install_control(11, None, 0);
        // 半血、同队数量与席位比较，槽 4 的概率和槽 0 分属不同派生类。
        for (i, slot) in [(2, 0), (5, 4)] {
            let m = &mut battle.monsters[i];
            let chance = m.data.attack_kinds[slot].parameters[0];
            assert!(m.apply_condition([2, 1]));
            assert_eq!(m.condition_chance(slot, chance), chance);
            // 只改变同伴数量，生命列为 -2，不满足 831B70 的 (2,0)。
            assert!(m.apply_condition([2, 0]));
            assert_eq!(m.condition_chance(slot, chance), chance);
            assert!(m.apply_condition([2, 1]));
            assert!(m.apply_condition([0, 2]));
            assert!(!m.apply_condition([0, 2]));
            assert_eq!(m.condition_chance(slot, chance), chance * 3.);
            assert_eq!(m.condition_chance(1, 0.), m.data.attack_kinds[1].parameters[0]);
            assert!(m.apply_condition([2, 1]));
            assert_eq!(m.condition_chance(slot, chance), chance);
        }
        let id = battle.monsters[2].identity();
        let max = battle.monsters[2].max_hp();
        battle.monsters[2].hp = max / 10;
        let m = &mut battle.monsters[1];
        let repair = Ritual::Repair(id);
        m.switch(State::Ritual(repair), 7000)?;
        let p = m.state_packet();
        assert_eq!(m.ritual(p.state, &p.arguments), Some(repair));
        assert!(m.ritual(p.state, &[-1, 1]).is_none());
        // 05 已到但尚未推进下一帧时交接，恢复时间应从入态时算，接管后只交付剩余部分。
        peer.monsters = battle.monsters[1..=2]
            .iter()
            .map(|source| {
                Monster::spawn(
                    source.data.clone(),
                    source.info.clone(),
                    [300, 180, 0],
                    true,
                    7000,
                )
            })
            .collect::<Result<_>>()?;
        peer.install_control(22, Some(group.clone()), 7000);
        for v in &mut peer.monsters {
            v.set_master(Some(11), 7000);
        }
        assert!(peer.receive_object(11, ObjectMessage::State(p), &room.collision)?);
        assert_eq!(peer.monsters[1].sync.delayed.len(), 1);
        peer.monsters[1].advance_resources(9500, false)?;
        let partial = max / 10 + (max as f32 * 0.3) as i32 / 2;
        assert!(peer.receive_object(
            11,
            ObjectMessage::Hp(HpPacket {
                identity: id,
                requested: partial,
                decrease: max - partial
            }),
            &room.collision
        )?);
        assert!(peer.receive_object(
            11,
            ObjectMessage::SetMaster {
                object: id,
                actor: 22
            },
            &room.collision
        )?);
        peer.monsters[1].advance_resources(12000, true)?;
        assert_eq!(peer.monsters[1].hp, max / 10 + (max as f32 * 0.3) as i32);
        battle.resolve_zealots(&pvf, &room.collision, &mut player, 7000)?;
        let m = &mut battle.monsters[2];
        m.advance_resources(9500, true)?;
        assert!(m.hp > max / 10 && m.hp < max * 4 / 10);
        m.advance_resources(12000, true)?;
        assert_eq!(m.hp, max / 10 + (max as f32 * 0.3) as i32);
        for r in [
            Ritual::Barrier(battle.monsters[1].identity()),
            Ritual::Berserk(battle.monsters[6].identity()),
            Ritual::Summon,
        ] {
            let m = &mut battle.monsters[if matches!(r, Ritual::Berserk(_)) {
                8
            } else {
                7
            }];
            m.switch(State::Ritual(r), 12000)?;
            let msg = m.state_packet();
            assert_eq!(m.ritual(msg.state, &msg.arguments), Some(r));
            m.switch(State::Waiting, 13000)?;
            battle.resolve_zealots(&pvf, &room.collision, &mut player, 13000)?;
        }
        assert_eq!(battle.monsters[1].native.barrier, 5);
        assert!(battle.monsters[6].native.berserk);
        battle.resolve_act_summons(&pvf,&room.collision,&mut player,13000)?;
        let end=13000+battle.monster_circles()[0].layers[0].1.clip.duration_ms();
        battle.resolve_act_summons(&pvf,&room.collision,&mut player,end)?;
        assert_eq!(battle.monsters.last().unwrap().info.monster_index, 602);
        // 本档 272 的 Fire.ani 只有九帧，不能伪造第十一帧。单独检验其 PTL 的真实落地消费者。
        let fire = &battle.monsters[4].data.skills[0];
        assert_eq!(fire.motion.clip.frames.len(), 9);
        let t = &fire.throws[0];
        let mut world = ObjectWorld::default();
        t.object
            .fire(&mut world, 0, [300, 180, 50], true, t.life, [0; 2])?;
        world.advance_on_map(700, [0; 3], true, Some(&room.collision))?;
        assert!(
            world
                .instances
                .iter()
                .any(|o| o.definition.index == 30046 && o.level == 5)
        );
        // 831650、8320B0、832A19 由真实 ANI 越过发声帧。维修以外的各类载具也走过帧。
        for (n, slot) in [(3, 0), (4, 2)] {
            let mut m = Monster::spawn(
                battle.monsters[n].data.clone(),
                battle.monsters[n].info.clone(),
                [300, 180, 0],
                true,
                0,
            )?;
            let attack = m
                .data
                .attack_slot(slot)
                .context("missing ram or flame slot")?;
            m.switch(State::Attack(attack), 0)?;
            let old = std::mem::replace(&mut battle.monsters, vec![m]);
            battle.install_control(11, None, 0);
            let deadline = battle.monsters[0].animation.clip.duration_ms() * 4;
            for now in (0..=deadline).step_by(16) {
                battle.update(&mut player, &room.collision, now, &[])?;
                if battle.monsters[0].native.fired {
                    break;
                }
            }
            let m = &mut battle.monsters[0];
            ensure!(
                m.native.fired,
                "missing firing frame {slot} on {}",
                m.info.monster_index
            );
            assert_eq!(m.native.flame.is_some(), n == 4);
            m.switch(State::Waiting, deadline)?;
            assert!(m.native.flame.is_none());
            battle.monsters = old;
        }
        for index in [15, 16, 40] {
            assert!(vehicle::Effects::load(&pvf, 270, Some(index))?.is_some());
        }
        for (n, slot, index) in [
            (1, 1, 30014),
            (17, 1, 30041),
            (20, 2, 30042),
            (2, 0, 30034),
            (2, 1, 30034),
            (5, 3, 30036),
            (5, 4, 30036),
        ] {
            let mut m = Monster::spawn(
                battle.monsters[n].data.clone(),
                battle.monsters[n].info.clone(),
                [300, 180, 0],
                true,
                0,
            )?;
            let attack = m
                .data
                .attack_slot(slot)
                .with_context(|| format!("missing {n} {slot}"))?;
            m.switch(State::Attack(attack), 0)?;
            peer.monsters = vec![Monster::spawn(
                m.data.clone(),
                m.info.clone(),
                [300, 180, 0],
                true,
                0,
            )?];
            peer.install_control(22, Some(group.clone()), 0);
            peer.monsters[0].set_master(Some(11), 0);
            peer.monsters[0].receive(&room.collision, ObjectMessage::State(m.state_packet()))?;
            let old = std::mem::replace(&mut battle.monsters, vec![m]);
            battle.install_control(11, Some(group.clone()), 0);
            battle.monsters[0].set_master(Some(11), 0);
            battle.summons.created.clear();
            let deadline = battle.monsters[0].animation.clip.duration_ms() * 4;
            for t in (0..=deadline).step_by(16) {
                battle.update(&mut player, &room.collision, t, &[&other])?;
                let m = &mut battle.monsters[0];
                if let Some(o) = m
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.definition.index == index)
                {
                    if n == 5 {
                        assert_eq!(o.laser_segments().count(), o.level as usize);
                        assert_eq!(battle.summons.created.len(), 2);
                        for msg in &battle.summons.created {
                            let mut p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                            p.parameter += 1;
                            assert!(!peer.receive_laser(11, &p, &room.collision, t)?);
                            p.parameter -= 1;
                            assert!(peer.receive_laser(11, &p, &room.collision, t)?);
                            assert!(!peer.receive_laser(11, &p, &room.collision, t)?);
                        }
                    } else {
                        let msg = battle
                            .summons
                            .created
                            .first()
                            .context("missing native throw")?;
                        let mut p =
                            PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
                        assert!(!peer.receive_native_throw(22, &p, &room.collision, t)?);
                        p.motion.right = !p.motion.right;
                        assert!(!peer.receive_native_throw(11, &p, &room.collision, t)?);
                        p.motion.right = !p.motion.right;
                        assert!(peer.receive_native_throw(11, &p, &room.collision, t)?);
                        assert!(!peer.receive_native_throw(11, &p, &room.collision, t)?);
                    }
                    if index == 30034 && slot == 0 {
                        battle.update(&mut player, &room.collision, t + 700, &[&other])?;
                        let msg = battle.summons.created.last().context("missing impact")?;
                        let p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                        assert_eq!(peer.receive_impact(22, &p, t + 700)?, Some(false));
                        assert_eq!(peer.receive_impact(11, &p, t + 700)?, Some(true));
                        assert_eq!(peer.receive_impact(11, &p, t + 700)?, None);
                        assert!(
                            battle.monsters[0]
                                .objects
                                .instances
                                .iter()
                                .any(|v| v.definition.index == 30035)
                        );
                    }
                    break;
                }
                ensure!(
                    t + 16 <= deadline,
                    "missing projectile {index} slot {slot} deadline {deadline} state {:?} frame {:?}",
                    m.state,
                    m.animation.frame
                );
            }
            battle.monsters = old;
        }
        // CNPope 使用真实预警 ANI，标记和雷分别以普通和带比例的 15 传送。
        let source = &battle.monsters[8];
        let mut m = Monster::spawn(
            source.data.clone(),
            source.info.clone(),
            [300, 180, 0],
            true,
            0,
        )?;
        peer.monsters = vec![Monster::spawn(
            source.data.clone(),
            source.info.clone(),
            [300, 180, 0],
            true,
            0,
        )?];
        peer.monsters[0].set_master(Some(11), 0);
        m.switch(
            State::Attack(m.data.attack_slot(0).context("pope attack")?),
            0,
        )?;
        peer.monsters[0].receive(&room.collision, ObjectMessage::State(m.state_packet()))?;
        m.native.thunder = Some([320, 180]);
        let old = std::mem::replace(&mut battle.monsters, vec![m]);
        battle.monsters[0].set_master(Some(11), 0);
        battle.summons.created.clear();
        battle.resolve_zealots(&pvf, &room.collision, &mut player, 0)?;
        let p = StationaryObjectPacket::<24>::decode_body(&battle.summons.created[0].body)?;
        assert!(peer.receive_monster_warning(&pvf, 11, &p, &room.collision, 0)?);
        assert!(!peer.receive_monster_warning(&pvf, 11, &p, &room.collision, 0)?);
        let end = battle.monsters[0].objects.instances[0]
            .animation
            .as_ref()
            .unwrap()
            .clip
            .duration_ms()
            + 1;
        battle.update(&mut player, &room.collision, end, &[&other])?;
        let packet =
            dnf_protocol::peer::WarningChild::decode(&battle.summons.created.last().unwrap().body)?;
        assert!(peer.receive_monster_warning_child(11, &packet, end)?);
        assert!(!peer.receive_monster_warning_child(11, &packet, end)?);
        assert!(
            peer.monsters[0]
                .objects
                .instances
                .iter()
                .any(|o| o.definition.index == 30073 && o.level == 3)
        );
        battle.monsters = old;
        // 835830 低血开放原槽 3。两个实例使用同一份 05 和实际 15，远端不重新抽取落点。
        let dark = battle
            .monsters
            .iter()
            .find(|m| m.info.monster_index == 50012)
            .unwrap();
        let spawn = || Monster::spawn(dark.data.clone(), dark.info.clone(), [300, 180, 0], true, 0);
        let mut caster = spawn()?;
        peer.monsters = vec![spawn()?];
        peer.install_control(22, Some(group), 0);
        let attack = caster.data.attack_slot(3).context("dark attack")?;
        assert!(matches!(
            caster.attack_timers[attack],
            AttackTimer::Disabled
        ));
        caster.hp = caster.max_hp() / 2;
        let old = std::mem::replace(&mut battle.monsters, vec![caster]);
        battle.install_control(11, None, 0);
        battle.condition_clock = 0;
        battle.update_conditions(1000);
        let caster = &mut battle.monsters[0];
        assert!(matches!(caster.attack_timers[attack], AttackTimer::Ready));
        caster.switch(State::Ritual(Ritual::TombStoneRain), 1000)?;
        let cast = caster.state_packet();
        assert_eq!((cast.state, cast.arguments.as_slice()), (10, &[3][..]));
        assert!(peer.receive_object(11, ObjectMessage::State(cast), &room.collision)?);
        let end = 1001 + caster.animation.clip.duration_ms();
        battle.summons.created.clear();
        battle.update(&mut player, &room.collision, end, &[&other])?;
        let rain = StationaryObjectPacket::<0>::decode_body(&battle.summons.created[0].body)?;
        assert_eq!(rain.index, 20014);
        assert!(!peer.receive_tombstone(22, &rain, end)?);
        assert!(peer.receive_tombstone(11, &rain, end)?);
        assert!(!peer.receive_tombstone(11, &rain, end)?);
        let mut count = 0;
        for t in (0..=3000).step_by(125) {
            battle.summons.created.clear();
            battle.update(&mut player, &room.collision, end + t, &[&other])?;
            for raw in &battle.summons.created {
                // 雨区持续时传教士能再次投出飞刀。按 15h 公共包头分流后再检查墓碑。
                let header = dnf_protocol::peer::PassiveObjectHeader::decode(&raw.body)?;
                if header.index != 20015 {
                    continue;
                }
                let mut p = StationaryObjectPacket::<0>::decode_body(&raw.body)?;
                let position = p.position;
                p.position[0] = i16::MAX;
                assert!(!peer.receive_tombstone(11, &p, end + t)?);
                p.position = position;
                assert!(peer.receive_tombstone(11, &p, end + t)?);
                assert!(!peer.receive_tombstone(11, &p, end + t)?);
                let o = peer.monsters[0].objects.instances.last().unwrap();
                let a = o.attack.as_ref().unwrap();
                assert_eq!(a.damage, 1375.);
                let curse = &a.active_status[0];
                assert_eq!(
                    (curse.level, curse.duration, curse.parameters.as_slice()),
                    (54, 10000, &[55; 4][..])
                );
                assert_eq!(curse.probability, 193. * 0.1_f32);
                count += 1;
            }
        }
        assert!((1..=25).contains(&count));
        assert!(battle.monsters[0].native.shower.is_none());
        battle.monsters = old;
        battle.install_control(11, None, 14000);
        let before = battle.monsters.len();
        let m = &mut battle.monsters[6];
        m.switch(State::Ritual(Ritual::Sacrifice), 14000)?;
        m.native.sacrifice = true;
        battle.resolve_zealots(&pvf, &room.collision, &mut player, 15000)?;
        assert_eq!(battle.monsters[6].hp, 0);
        assert_eq!(battle.monsters[6].state_packet().arguments, [5]);
        assert_eq!(battle.monsters.len(), before);
        battle.monsters[6].advance_death(15250,&mut Vec::new());
        battle.resolve_zealots(&pvf, &room.collision, &mut player, 15250)?;
        assert!((2..=3).contains(&(battle.monsters.len() - before)));
        assert!(
            battle.monsters[before..]
                .iter()
                .all(|m| matches!(m.info.monster_index, 250 | 252))
        );
        Ok(())
    }

    /// 洛兰投掷哥布林的第 2 帧仍在后摆。检查出手边界、同毫秒更新和长帧。
    #[test]
    fn mob_throw_frame_boundary() -> Result<()> {
        let (pvf, room, mut battle, _) = fixture()?;
        let maps = MapCatalog::load(&pvf)?;
        let mut info = battle.monsters[0].info.clone();
        info.monster_index = 2;
        info.monster_level = 2;
        let data = Arc::new(Template::load(
            &pvf,
            &Doc::paths(&pvf)?,
            &info,
            &maps.monster_tables,
            &maps.monster_resources,
            Origin::Map(room.monster_difficulty, room.start.map_random_seed),
        )?);
        let mut player = actor(&pvf, 11, [500, 180, 0])?;
        for steps in [
            &[(0, 0), (532, 2), (797, 2), (798, 3), (798, 3), (1064, 4)][..],
            &[(0, 0), (1100, 4), (1100, 4)],
        ] {
            battle.monsters[0] =
                Monster::spawn(data.clone(), info.clone(), [250, 180, 0], true, 0)?;
            battle.install_control(11, None, 0);
            battle.monsters[0].switch(State::Attack(0), 0)?;
            for &(now, frame) in steps {
                battle.update(&mut player, &room.collision, now, &[])?;
                let m = &battle.monsters[0];
                assert_eq!(m.animation.frame, Some(frame), "time={now}");
                assert_eq!(
                    m.objects.instances.len(),
                    usize::from(now >= 798),
                    "time={now}"
                );
                if matches!(now, 798 | 1100) {
                    let stone = &m.objects.instances[0];
                    let x = if m.right { 270 } else { 230 };
                    assert_eq!(stone.position(), [x, 180, 60]);
                    assert_eq!(stone.animation.as_ref().unwrap().frame, Some(0));
                }
            }
        }
        Ok(())
    }

    /// 一次投掷使用三份 PTL，验证实际装载的对象没有被折叠到第一项。
    #[test]
    fn mob_multiple_projectiles() -> Result<()> {
        let pvf = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &dnf_pvf::KeyMaterial::default(),
        )?;
        let path = "monster/thief/myojin.mob";
        let doc = Doc::parse(&pvf.read(path)?)?;
        let rows = doc.throws()?;
        let shots = Throw::load(&pvf, path, &rows, 3)?;
        assert_eq!(shots.len(), 3);
        assert!(
            shots
                .iter()
                .all(|s| s.after_frame == 2 && s.offset == [20, 0, 60])
        );
        let mut objects = ObjectWorld::default();
        for shot in shots {
            shot.object
                .fire(&mut objects, 0, shot.offset, true, shot.life, [0; 2])?;
        }
        assert_eq!(objects.instances.len(), 3);
        Ok(())
    }

    /// 哈穆林两种飞蛾和鼠塔从 MOB 的真实 PTL 发射，检查首帧交给绘制器的全部附层。
    #[test]
    fn hameln_projectile_layers() -> Result<()> {
        let pvf = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &dnf_pvf::KeyMaterial::default(),
        )?;
        let owner = "monster/peterthepiper/peterthepiper.mob";
        let doc = Doc::parse(&pvf.read(owner)?)?;
        let rows = doc.throws()?;
        for (attack, id, frame, count) in [(4, 30530, 0, 1), (5, 30531, 3, 1), (8, 30534, 6, 2)] {
            let shots = Throw::load(&pvf, owner, &rows, attack)?;
            let [shot] = shots.as_slice() else {
                anyhow::bail!("attack {attack} expected one projectile");
            };
            assert_eq!(shot.object.definition.index, id);
            assert_eq!(shot.after_frame, frame);
            let mut world = ObjectWorld::default();
            let obj = shot.object.fire(&mut world, 0, shot.offset, true, shot.life, [0; 2])?;
            assert_eq!(obj.object_layers().len(), count);
            assert!(obj.object_layers().iter().all(|a| a.clock.frame == Some(0)));
        }
        Ok(())
    }

    /// 用同版附件检查零帧、重复进入、权重、切换清除和带坐标声明。
    #[test]
    fn mob_act_presentation() -> Result<()> {
        use crate::action::Motion as Presentation;
        use crate::passive_object::AttachedClip;
        let (pvf, _, mut battle, _) = fixture()?;
        let owner = "monster/act8/masaccio/action/backattack.act";
        let doc = crate::action::playback_document(&pvf.read(owner)?)?;
        let view = Presentation::playback(&doc)?;
        let clip = AttachedClip::for_motion(&pvf, owner, &view.sub[0])?.context("missing attachment")?;
        let m = &mut battle.monsters[0];
        let idle = &mut Arc::get_mut(&mut m.data).unwrap().idle;
        idle.attached.push(motion_scale::Layer::action(clip, view.sub[0].offset));
        idle.sounds = view.into_sounds();
        let mut rng = crate::random::SeededRandom { seed: 0 };
        assert_eq!(idle.sounds.as_ref().unwrap().choose(0, &mut rng), Some("MASA_SKILL_01"));
        m.enter_triggers(&[0, 1, 0], 10, false)?;
        assert_eq!(m.attached.len(), 1);
        assert_eq!(m.attached[0].0.layer, 10);
        assert_eq!(m.sound_frames.len(), 3);
        m.switch(State::Attack(0), 20)?;
        assert!(m.attached.is_empty());
        let xy = "monster/newmonsters/dragon/scasa/action/shout_2_loop.act";
        let doc = crate::action::playback_document(&pvf.read(xy)?)?;
        let view = Presentation::playback(&doc)?;
        assert_eq!(view.sub.iter().filter(|sub| sub.offset == [390, -160]).count(), 4);
        let broken = "monster/act8/congcong/action/bubble.act";
        let doc = crate::action::playback_document(&pvf.read(broken)?)?;
        assert!(Presentation::parse(&doc).is_err());
        assert!(Presentation::playback(&doc).is_ok());
        Ok(())
    }

    /// 从真实 ACT 获取指定帧的攻击资料，同时保证条件行为不会被静态化。
    #[test]
    fn mob_frame_attack() -> Result<()> {
        use crate::action::Program;
        let pvf = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &dnf_pvf::KeyMaterial::default(),
        )?;
        let owner = "monster/act8/wooden_doll/action/swordman_attack1.act";
        let doc = crate::action::playback_document(&pvf.read(owner)?)?;
        let changes = Program::frame_attacks(&doc)?.files;
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[&5], "../AttackInfo/Upper_down.atk");
        AttackInfo::from_script(&pvf.read(&relative(owner, &changes[&5])?)?)?;
        let doc = crate::action::playback_document(
            b"[TRIGGER] [FRAME] 1 1 [LIMIT] 1 [DO BEHAVIOR] [ME] 0 [/TRIGGER]
            [BEHAVIOR] [CHANGE ATTACKINFO] `test.atk` [/BEHAVIOR]",
        )?;
        assert!(Program::frame_attacks(&doc)?.files.is_empty());
        let owner = "monster/newmonsters/heaven/mechanicgiselle/mechanicgiselle/action/attack2.act";
        let doc = crate::action::playback_document(&pvf.read(owner)?)?;
        let changes = Program::frame_attacks(&doc)?;
        assert!(changes.resets.contains(&1) && changes.resets.contains(&2));
        Ok(())
    }


    /// 装入投掷哥布林的真实指令。对等端只接受对应实例的控制角色号与活动命令。
    #[test]
    fn mob_message_dispatch() -> Result<()> {
        use dnf_protocol::peer::{SummonCommand, SummonCommandPacket};
        let (pvf, _, mut battle, party) = fixture()?;
        battle.install_control(11, Some(party), 0);
        let mut player = actor(&pvf, 11, [100, 100, 0])?;
        let doc = crate::action::playback_document(
            &pvf.read("monster/newmonsters/goblin/throwgoblin/action/bomb.act")?,
        )?;
        let m = &mut battle.monsters[0];
        Arc::get_mut(&mut m.data).unwrap().idle.messages =
            crate::action::Program::monster_messages(&doc);
        assert_eq!(m.team(), 100);
        m.control.target = Some(crate::action::Key::Character([0x111, 11]));
        m.start_commands(0);
        assert!(m.commands.is_some());
        m.command_frames(&[0, 1]);
        battle.dispatch_commands(&mut player, 0);
        assert!(battle.monsters[0].order.is_none());
        battle.monsters[0].command_frames(&[2]);
        battle.dispatch_commands(&mut player, 100);
        let raw = battle.summons.created.last().context("missing command")?;
        let packet = SummonCommandPacket::decode(&raw.body)?;
        assert_eq!(
            packet.command,
            SummonCommand::Etc {
                command: 1,
                duration: 50000,
                focus: Some([0x111, 11])
            }
        );
        assert_eq!(battle.monsters[0].command_focus(50099), Some([0x111, 11]));
        assert_eq!(battle.monsters[0].command_focus(50100), None);
        assert!(battle.monsters[0].order.is_none());
        battle.monsters[0].set_master(Some(22), 50100);
        assert!(!battle.receive_ai_command(22, packet, 50100));
        assert!(battle.receive_ai_command(
            22,
            SummonCommandPacket {
                controller: 22,
                ..packet
            },
            50100
        ));
        Ok(())
    }

    /// 控制端使用真实 AI 的返回槽位，未到思考间隔时不抽取随机数。
    #[test]
    fn mob_ai_control() -> Result<()> {
        let (pvf, _, mut battle, _) = fixture()?;
        let path = "monster/newmonsters/aganzo/pubman/gang3.mob";
        let doc = Doc::parse(&pvf.read(path)?)?;
        let m = &mut battle.monsters[0];
        let template = Arc::get_mut(&mut m.data).unwrap();
        template.action = ai::Action::load(&pvf, &doc, path, 0, &battle.tables.operating)?;
        template.skills[0].cooltime = 2000;
        let target = m.position();
        let now = m.created.wrapping_add(2000);
        assert_eq!(
            m.decide_attack(target, 0, now, || 50, |_, _| panic!()),
            None
        );
        assert_eq!(
            m.decide_attack(target, 0, now + 499, || panic!(), |_, _| panic!()),
            None
        );
        assert_eq!(
            m.decide_attack(target, 0, now + 500, || 49, |_, _| panic!()),
            Some(0)
        );
        m.switch(State::Attack(0), now + 500)?;
        assert_eq!(
            m.decide_attack(target, 0, now + 2500, || 0, |_, _| panic!()),
            None
        );
        assert_eq!(
            m.decide_attack(target, 0, now + 3000, || 0, |_, _| panic!()),
            Some(0)
        );
        Ok(())
    }

    /// 547660 的两种距离、同 X 分支以及独立的落点定时器。
    #[test]
    fn mob_destination() -> Result<()> {
        let (pvf, room, mut battle, _) = fixture()?;
        let path = "monster/newmonsters/aradman/grim_neuer/grim_neuer.mob";
        let doc = Doc::parse(&pvf.read(path)?)?;
        let m = &mut battle.monsters[0];
        let template = Arc::get_mut(&mut m.data).unwrap();
        template.action = ai::Action::load(&pvf, &doc, path, 0, &battle.tables.operating)?;
        let now = m.created;
        m.position[0] = 200.;
        let target = [400, 93, 0];
        m.decide_attack(target, 0, now, || 0, |_, _| 0);
        assert_eq!(m.destination_mode, Some(1));
        assert_eq!(
            m.destination(Some((target, 45, true)), &room.collision, now, || 0),
            [110, 93, 0]
        );
        m.position[0] = 400.;
        assert_eq!(
            m.destination(Some((target, 45, true)), &room.collision, now + 499, || 0),
            [110, 93, 0]
        );
        assert_eq!(
            m.destination(Some((target, 45, true)), &room.collision, now + 500, || 0),
            [690, 93, 0]
        );
        m.destination_mode = Some(0);
        assert_eq!(
            m.destination(Some((target, 45, true)), &room.collision, now + 1000, || 0),
            [422, 93, 0]
        );
        m.position[0] = 200.;
        assert_eq!(
            m.destination(Some((target, 45, true)), &room.collision, now + 1500, || 0),
            [378, 93, 0]
        );
        Ok(())
    }

    /// 505950 和 505A67 独立抽取。初始全局种子在六次间隔内均未通过原哥布林的 15% 和 1%。
    #[test]
    fn mob_attack_probability() -> Result<()> {
        use super::super::events::AttackTarget;
        use crate::random::{INITIAL_GLOBAL_RANDOM_SEED, SeededRandom};
        let (_, _, battle, _) = fixture()?;
        let m = &battle.monsters[0];
        let skill = &m.data.skills[0];
        let kind = &m.data.attack_kinds[skill.index];
        assert_eq!(kind.parameters, [15., 1., 1.]);
        assert_eq!(kind.ranges, [[54, 0], [0, 0], [10, 0], [10, 0]]);
        let target = AttackTarget {
            position: m.position(),
            size: [0; 2],
            team: 0,
            flags: 0x111,
        };
        let mut rng = SeededRandom {
            seed: INITIAL_GLOBAL_RANDOM_SEED,
        };
        for _ in 0..6 {
            rng.next_value();
            assert!(!m.attack_kind(skill, kind, [&target].into_iter(), || rng.next_value()));
        }
        let trap = AttackTarget {
            flags: 0x221,
            ..target
        };
        let mut draws = [1500, 99].into_iter();
        assert!(
            m.attack_kind(skill, kind, [&target, &trap].into_iter(), || draws
                .next()
                .unwrap())
        );
        assert!(draws.next().is_none());
        assert!(!m.attack_kind(skill, kind, std::iter::empty(), || 100));
        assert!(m.attack_kind(skill, kind, std::iter::empty(), || 99));
        Ok(())
    }

    /// 547660 各模式都经过共用目的地计算，召唤来源缺失时不得改跟随机房主。
    #[test]
    fn mob_destination_modes() -> Result<()> {
        use super::super::apc::movement::Route;
        use dnf_pvf::monster::ai::Operation;
        let (_, room, battle, _) = fixture()?;
        let mut foot = battle.monsters[0].footprint();
        foot.position = [400, 180, 0];
        let actor = ai::Actor {
            position: [600, 180, 0],
            width: 40,
            team: foot.team,
            index: 5,
            kind: 1,
            alive: true,
            right: true,
        };
        let scene = [
            (Some([0x111, 11]), actor),
            (None, ai::Actor { kind: 2, ..actor }),
            (None, ai::Actor { kind: 3, ..actor }),
        ];
        let target = Some((actor.position, actor.width, true));
        for mode in 0..=13 {
            let mut r = Route::new(0);
            r.parameter(Operation::SetFriendCharacter(5));
            r.parameter(Operation::SetFriendObject(5));
            r.parameter(Operation::SetFriendMonster(5));
            r.parameter(Operation::SetTargetMonster(5, 1));
            let range = Some([80, 10, 0, 0]);
            r.select(mode, || 0, range);
            let mut run = false;
            let mut calculate = |confused, source| {
                r.calculate(
                    mode,
                    foot,
                    true,
                    target,
                    source,
                    &scene,
                    &room.collision,
                    0,
                    100,
                    range,
                    0,
                    confused,
                    &mut run,
                    || 0,
                );
                r.destination(foot.position)
            };
            let point = calculate(false, Some([0x111, 11]));
            match mode {
                0 | 5 | 6 | 12 | 13 => assert_eq!(point, [580, 180, 0], "mode {mode}"),
                1 => assert_eq!(point, [500, 180, 0]),
                2 => assert_ne!(point, foot.position),
                10 => assert_eq!(point[0], 600),
                11 => assert_eq!(point, [520, 190, 0]),
                _ => assert!(point[0] >= 0 && point[1] >= 0),
            }
            if mode == 12 {
                assert_eq!(calculate(false, None), foot.position);
            }
            if mode == 1 {
                assert_eq!(calculate(true, None), [300, 180, 0]);
            }
        }
        Ok(())
    }

    /// 原档兔女郎的事件要求正数无色消耗且属于二次转职，狄瑞吉的受击窗口只消费一次。
    #[test]
    fn mob_cube_and_damage_events() -> Result<()> {
        use ai::Event;
        let (pvf, _, mut battle, _) = fixture()?;
        let m = &mut battle.monsters[0];
        let path = "monster/newmonsters/bantu/_rabbitmedusa/rabbitmedusa.mob";
        let doc = Doc::parse(&pvf.read(path)?)?;
        let data = Arc::get_mut(&mut m.data).unwrap();
        data.action = ai::Action::load(&pvf, &doc, path, 0, &battle.tables.operating)?;
        // 整体移动测试槽，避免与洛兰样本的第二个原槽重号而破坏二分查找。
        for skill in &mut data.skills { skill.index += 6; }
        let target = m.position();
        let now = m.created;
        assert!(!m.hit_event(target, 0, Event::Cube(1, false), now, || 0, |_| false)?);
        assert!(m.hit_event(target, 0, Event::Cube(1, true), now, || 0, |_| false)?);
        assert!(!m.hit_event(target, 0, Event::Cube(1, false), now, || 0, |_| false)?);
        let path = "monster/newmonsters/direzie/direzie.mob";
        let doc = Doc::parse(&pvf.read(path)?)?;
        let data = Arc::get_mut(&mut m.data).unwrap();
        data.action = ai::Action::load(&pvf, &doc, path, 0, &battle.tables.operating)?;
        data.skills[0].index = 4;
        m.ai_events.window.start(1000, now);
        m.ai_events.window.add_damage(39999, now);
        assert!(!m.hit_event(target, 0, Event::Hit(true), now, || 0, |_| false)?);
        m.ai_events.window.add_damage(1, now);
        assert!(m.hit_event(target, 0, Event::Hit(true), now, || 0, |_| false)?);
        assert!(!m.hit_event(target, 0, Event::Hit(true), now, || 0, |_| false)?);
        Ok(())
    }

    /// 红哥布林的真实事件在命中时返回原下标 1。入场限制只影响出招，不改变事件结果。
    #[test]
    fn mob_hit_event() -> Result<()> {
        let (pvf, _, mut battle, _) = fixture()?;
        let path = "monster/newmonsters/goblinkingdom/redgoblin/redgoblin.mob";
        let doc = Doc::parse(&pvf.read(path)?)?;
        let m = &mut battle.monsters[0];
        let template = Arc::get_mut(&mut m.data).unwrap();
        template.action = ai::Action::load(&pvf, &doc, path, 0, &battle.tables.operating)?;
        // 整体移动测试槽，避免与洛兰样本的第二个原槽重号而破坏二分查找。
        for skill in &mut template.skills { skill.index += 1; }
        let now = m.created.wrapping_add(2000);
        let target = m.position();
        assert!(!m.hit_event(target, 0, ai::Event::Hit(true), now, || 0, |_| panic!())?);
        assert!(m.hit_event(target, 0, ai::Event::Hit(false), now - 1, || 0, |_| panic!())?);
        assert!(!matches!(m.state, State::Attack(_)));
        assert!(m.hit_event(target, 0, ai::Event::Hit(false), now, || 0, |_| panic!())?);
        assert!(matches!(m.state, State::Attack(0)));
        Ok(())
    }

    /// 同一槽不重复启动，严格超过冷却才开放，跨有符号时钟边界不丢时间。
    #[test]
    fn mob_cooltime() {
        let mut timer = AttackTimer::Ready;
        let now = i32::MAX - 2;
        timer.start(5, now);
        timer.start(5, now.wrapping_add(2));
        assert!(!timer.ready(5, now.wrapping_add(5)));
        assert!(timer.ready(5, now.wrapping_add(6)));
        let mut disabled = AttackTimer::Disabled;
        assert!(!disabled.ready(0, 1));
        assert!(disabled.ready(-1, 2));
    }

    /// 入场视野取占用席位，重复安装不叠加。攻击包携带原脚本号，跳过的空槽不能映射到后一个技能。
    #[test]
    fn mob_sight_and_attack_index() -> Result<()> {
        let (_, room, mut battle, group) = fixture()?;
        battle.install_control(11, Some(group), 0);
        battle.install_control(11, Some(group), 0);
        let m = &mut battle.monsters[0];
        assert_eq!(m.sight, Some(350));
        assert_eq!(m.warlike, m.data.targeting.warlike + 7);
        let template = Arc::get_mut(&mut m.data).context("fixture shares monster template")?;
        // 整体移动测试槽，避免与洛兰样本的第二个原槽重号而破坏二分查找。
        for skill in &mut template.skills { skill.index += 1; }
        m.switch(State::Attack(0), 1)?;
        let mut packet = m.state_packet();
        assert_eq!(packet.arguments, [1]);
        m.switch(State::Waiting, 2)?;
        m.receive(&room.collision, ObjectMessage::State(packet.clone()))?;
        assert_eq!(m.state, State::Attack(0));
        packet.arguments[0] = 0;
        assert!(
            m.receive(&room.collision, ObjectMessage::State(packet))
                .is_err()
        );
        Ok(())
    }

    /// 覆盖普通装备 21 处选敌的全部六种参数组合，检查边界、同距与两个读取同一对象的 HP 分支。
    #[test]
    fn goblin_equipment_targets() -> Result<()> {
        let (_, _, mut battle, _) = fixture()?;
        let first = battle.monsters.remove(0);
        for (id, x, hp) in [
            (1, 100, 5),
            (2, 30, 1),
            (3, -30, 8),
            (4, 299, 9),
            (5, -299, 6),
            (6, 300, 2),
            (7, 500, 1),
            (8, 1, 0),
            (9, 2, 4),
            (10, 3, 5),
        ] {
            let mut info = first.info.clone();
            info.monster_unique_id = id;
            let mut m = Monster::spawn(first.data.clone(), info, [x, 0, 0], id != 10, 0)?;
            m.hp = hp;
            m.acknowledged = id == 9;
            battle.monsters.push(m);
        }
        let select = |kind: &str, radius| {
            battle
                .equipment_targets([0; 3], 0, kind, radius)
                .into_iter()
                .map(|(id, _)| id[1])
                .collect::<Vec<_>>()
        };
        assert_eq!(select("enemy near", 300), [2]);
        assert_eq!(select("enemy far", 300), [4]);
        assert_eq!(select("enemy hp min", 300), [1]);
        assert_eq!(select("enemy hp max", 300), [1]);
        assert_eq!(select("all enemy", 500), [1, 2, 3, 4, 5, 6]);
        assert_eq!(select("all enemy", -1), [1, 2, 3, 4, 5, 6, 7]);
        assert!(
            battle
                .equipment_targets([0; 3], 100, "all enemy", -1)
                .is_empty()
        );
        Ok(())
    }

    /// 本人与远端玩家走同一角色装载路径，按 111 和角色号参与候选查找。
    fn actor(pvf: &Archive, id: u16, pos: [i32; 3]) -> Result<PlayerCharacter> {
        let mut player = PlayerCharacter::load_job(pvf, 0, pos.map(|v| v as f32), 0, 0, 1, 0)?;
        player.runtime.network_identity = Some([0x111, id]);
        // 使即时攻击和普通碰撞都使用可重放的原初始种子，避免系统时钟随机触发 STUCK。
        player.runtime.damage.clock = || 0;
        Ok(player)
    }

    /// 主控破桶，副本只按状态一登记待创建项，随后由角色域 15 创建且不能重放。
    #[test]
    fn breakable_trap_peer() -> Result<()> {
        use crate::{particle_scene::ParticleScene, passive_object::ObjectDefinition};
        use dnf_protocol::peer::{
            MAP_OBJECT_NETWORK, SET_STATE, SetStatePacket, StationaryObjectPacket,
        };
        let (pvf, room, mut battle, party) = fixture()?;
        battle.install_control(11, Some(party), 0);
        let mut host = ObjectWorld::default();
        let mut peer = ObjectWorld::default();
        let mut actor = ObjectWorld::default();
        let mut remote = ObjectWorld::default();
        actor.install_scene([0x111, 11], false, Arc::from([]));
        remote.install_scene([0x111, 11], true, Arc::from([]));
        let point = [180, 60, 0];
        for (world, other) in [(&mut host, false), (&mut peer, true)] {
            world.install_map_control(Arc::from([]), other);
            world.create_stationary(
                ObjectDefinition::load(&pvf, 221)?.into(),
                point,
                true,
                0,
                0,
                (MAP_OBJECT_NETWORK, Some(9)),
            )?;
            world.instances[0].bind_trap(&pvf, 2000, 1)?;
        }
        host.instances[0].damage(1, true, 1)?;
        let msg = host
            .take_messages()
            .into_iter()
            .find(|p| p.opcode == SET_STATE)
            .unwrap();
        peer.receive_object_state(&SetStatePacket::decode_body(&msg.body)?, 1)?;
        assert_eq!(host.take_map_releases(), peer.take_map_releases());
        host.route_map_children(0, &mut actor);
        peer.route_map_children(0, &mut remote);
        ParticleScene::default().advance(&pvf, &mut actor, 1)?;
        let messages = actor.take_messages();
        assert_eq!(messages.len(), 1);
        let p = StationaryObjectPacket::<0>::decode_body(&messages[0].body)?;
        assert_eq!(p.owner, Some([MAP_OBJECT_NETWORK, 9]));
        assert!(remote.awaits_child(&p));
        assert!(remote.receive_child(&pvf, &p, 1)?);
        assert!(!remote.receive_child(&pvf, &p, 1)?);
        assert_eq!(remote.instances[0].definition.index, 2000);
        let mut hidden = battle.monsters[0].info.clone();
        hidden.monster_unique_id += 1;
        hidden.monster_index = 10;
        hidden.monster_level = 2;
        hidden.is_box_monster = 1;
        hidden.box_index = 2;
        let count = battle.monsters.len();
        battle.release_box_monster(&pvf, &room, hidden.clone(), point, 1)?;
        assert_eq!(battle.monsters.len(), count + 1);
        assert!(
            battle
                .release_box_monster(&pvf, &room, hidden, point, 1)
                .is_err()
        );
        Ok(())
    }
    /// 对照桶、宝箱、树和长椅的真实耐久，检查一次性释放和末帧动画。
    #[test]
    fn breakable_durability() -> Result<()> {
        use crate::passive_object::ObjectDefinition;
        use dnf_protocol::peer::MAP_OBJECT_NETWORK;
        let (pvf, _, _, _) = fixture()?;
        for (index, max) in [(221, 1), (222, 1), (223, 1), (770, 500)] {
            let mut map = ObjectWorld::default();
            map.create_stationary(
                ObjectDefinition::load(&pvf, index)?.into(),
                [180, 60, 0],
                true,
                0,
                0,
                (MAP_OBJECT_NETWORK, Some(9)),
            )?;
            assert_eq!(map.instances[0].hp, Some(max));
            if max > 1 {
                map.instances[0].damage(max - 1, true, 0)?;
                assert_eq!(map.instances[0].hp, Some(1));
                assert!(map.take_map_releases().is_empty());
            }
            map.instances[0].damage(10, true, 1)?;
            assert_eq!(map.take_map_releases(), vec![[MAP_OBJECT_NETWORK, 9]]);
            assert_eq!(map.instances[0].dead, index != 223);
            map.instances[0].damage(10, true, 2)?;
            assert!(map.take_map_releases().is_empty());
            assert_eq!(map.map_animations.len(), usize::from(index == 222));
        }
        Ok(())
    }

    /// 真实 CNZealot 从原 MOB 装载，钟声不能使洛兰的非信徒移动或刷新五秒锁定。
    #[test]
    fn breakable_zealot() -> Result<()> {
        let (pvf, room, mut battle, _) = fixture()?;
        let mut info = battle.monsters[0].info.clone();
        info.monster_index = 260;
        info.monster_level = 29;
        info.monster_unique_id += 1;
        info.is_box_monster = 1;
        battle.release_box_monster(&pvf, &room, info, [300, 180, 0], 0)?;
        let i = battle.monsters.len() - 1;
        battle.ring_bell(0, [400, 185, 0], 0);
        assert!(battle.monsters[i].bell.is_none());
        battle.ring_bell(100, [400, 185, 0], 1);
        assert!(battle.monsters[0].bell.is_none());
        assert_eq!(battle.monsters[i].bell_destination(1), Some([400, 180, 0]));
        battle.ring_bell(100, [500, 200, 0], 2000);
        assert_eq!(
            battle.monsters[i].bell_destination(5000),
            Some([500, 200, 0])
        );
        assert_eq!(battle.monsters[i].bell_destination(5001), None);
        let (_, _, mut peer, party) = fixture()?;
        battle.install_control(11, Some(party), 0);
        peer.install_control(22, Some(party), 0);
        peer.release_box_monster(
            &pvf,
            &room,
            battle.monsters[i].info.clone(),
            [300, 180, 0],
            0,
        )?;
        let mut local = actor(&pvf, 11, [180, 60, 0])?;
        let mut remote = actor(&pvf, 22, [170, 60, 0])?;
        let map = &room.collision;
        battle.ring_bell(100, [400, 185, 0], 5002);
        for now in (5002..5300).step_by(16) {
            battle.update(&mut local, map, now, &[&remote])?;
            peer.update(&mut remote, map, now, &[&local])?;
            let mut out = vec![];
            battle.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
            for msg in transfer(0, out)? {
                if matches!(msg.opcode, MOTION | SET_STATE | SET_HP) {
                    let packet =
                        ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| peer.motion(id))?
                            .unwrap();
                    assert!(peer.receive_object(11, packet, map)?);
                }
            }
        }
        for m in [&battle.monsters[i], &peer.monsters[i]] {
            assert!(m.position()[0] > 300, "{:?}", m.position());
            assert_eq!(m.position()[1], 180);
        }
        Ok(())
    }

    /// 真实 MAP 模板配以固定大小的当前帧框，比较友军门、贯穿、目标控制权与七项状态。
    #[test]
    fn map_passive_hit() -> Result<()> {
        use crate::passive_object::ObjectDefinition;
        use dnf_protocol::peer::{MAP_OBJECT_NETWORK, SET_STATE, SetStatePacket};
        let (pvf, _, mut battle, party) = fixture()?;
        battle.install_control(11, Some(party), 0);
        let point = [180, 60, 0];
        let mut player = actor(&pvf, 11, point)?;
        player.runtime.controlling = true;
        player.runtime.attack_enabled = false;
        let mut map = ObjectWorld::default();
        let mut target = ObjectDefinition::load(&pvf, 5000)?;
        target.document.hp_max = Some(10000);
        target.document.hp_destroy = false;
        target.document.allow_friend_hit = false;
        target.document.piercing_tolerance = Some(100);
        map.create_stationary(target.into(), point, true, 0, 0, (MAP_OBJECT_NETWORK, Some(9)))?;
        let victim = &mut map.instances[0];
        victim.team = Some(0);
        let frame = victim.animation.as_mut().unwrap();
        Arc::make_mut(&mut frame.clip).frames[frame.frame.unwrap()].damage_boxes = vec![[0,0,0,20,20,20]];
        player.objects.install_scene([0x111,11],false,Arc::from([]));
        player.objects.create_stationary(ObjectDefinition::load(&pvf, 5000)?.into(),point,true,0,0,(0xf000, Some(17)))?;
        let shot = &mut player.objects.instances[0];
        shot.team = Some(0);
        shot.piercing_power = Some(100);
        let mut atk = AttackInfo::from_script(b"[damage] 50")?;
        atk.attack_friend = false;
        atk.attack_enemy = true;
        shot.attack = Some(atk);
        let frame = shot.animation.as_mut().unwrap();
        Arc::make_mut(&mut frame.clip).frames[frame.frame.unwrap()].attack_boxes = vec![[0,0,0,20,20,20]];
        let mut hits=vec![];
        battle.attack_map_objects(&mut player,&mut map,&mut hits)?;
        assert!(hits.is_empty());
        Arc::get_mut(&mut map.instances[0].definition).unwrap().document.allow_friend_hit=true;
        battle.attack_map_objects(&mut player,&mut map,&mut hits)?;
        assert_eq!(hits.len(),1);
        assert_eq!(hits[0].target,[MAP_OBJECT_NETWORK,9]);
        assert!(player.objects.instances[0].dead);
        let hp=map.instances[0].hp.unwrap();
        assert!(hp<10000);
        let msg=map.take_messages().into_iter().find(|p|p.opcode==SET_STATE).unwrap();
        let state=SetStatePacket::decode_body(&msg.body)?;
        assert_eq!((state.state,state.arguments.len(),state.arguments[1]),(1,7,hp));
        assert_eq!(&state.arguments[5..],&[0x111,11]);
        Ok(())
    }

    /// 钝器跳攻从真实命中包进入怪物倒地流程，检查首次落地才创建 20059。
    #[test]
    fn mastery_actions_blunt_battle() -> Result<()> {
        let (pvf, room, mut battle, _) = fixture()?;
        battle.install_control(11, None, 0);
        let mut player = PlayerCharacter::load_job(&pvf, 0, [180., 60., 60.], 2, 0, 60, 1)?;
        player.install_skills(&pvf, &[[27, 1], [15, 10], [17, 1]])?;
        let owner = [0x111, 11];
        player.runtime.network_identity = Some(owner);
        player.runtime.controlling = true;
        player.runtime.damage.clock = || 0;
        player.receive_state(&crate::character::StateRequest {
            state: crate::character::state::CharacterState::JumpAttack,
            arguments: vec![], priority: 1, sent: true,
        })?;
        assert_eq!(player.runtime.resources.motions.attack.bounce, 1);
        let m = &mut battle.monsters[0];
        m.hp = 100000;
        let target = m.identity();
        let [x, y, z] = m.position();
        let bounds = crate::collision::CollisionBox::from_bounds([x, y, z, 10, 10, 10]);
        let hit = crate::global::network::SendHitObjectPacketWithNoStuck(
            &mut player,
            owner,
            target,
            bounds,
        );
        assert!(m.receive_attack(
            &mut player,
            &hit,
            true,
            &battle.rules,
            &mut battle.effects,
            None
        )?);
        assert!(player.objects.instances.is_empty());
        for now in (0..2000).step_by(10) {
            player.runtime.resources.now_ms = now;
            battle.update(&mut player, &room.collision, now, &[])?;
            let m = &battle.monsters[0];
            if let Some(o) = player.objects.instances.first() {
                assert!(m.landed_after_bounce());
                assert_eq!(o.definition.index, 20059);
                assert_eq!(o.position()[..2], m.position()[..2]);
                assert!(o.excludes_target(target));
                return Ok(());
            }
        }
        anyhow::bail!("missing blunt mastery shockwave")
    }

    /// 用洛兰注册怪物验证角色首击与延迟追击各消费一次，追击不再递归产生延迟攻击。
    #[test]
    fn mastery_actions_dual_battle() -> Result<()> {
        let (pvf, _, mut battle, group) = fixture()?;
        battle.install_control(11, Some(group), 0);
        let mut player = PlayerCharacter::load_job(&pvf, 0, [180., 60., 0.], 5, 0, 1, 1)?;
        player.install_skills(&pvf, &[[67, 1]])?;
        let owner = [0x111, 11];
        player.runtime.network_identity = Some(owner);
        player.runtime.controlling = true;
        player.runtime.damage.clock = || 0;
        player.receive_state(&crate::character::StateRequest {
            state: crate::character::state::CharacterState::NormalAttack,
            arguments: vec![0,67], priority: 1, sent: true,
        })?;
        player.runtime.resources.motions.attack.stuck = -100.;
        let m = &mut battle.monsters[0];
        m.hp = 100000;
        let bounds = crate::collision::CollisionBox::from_bounds([200, 60, 30, 10, 10, 10]);
        let hit = crate::global::network::SendHitObjectPacketWithNoStuck(
            &mut player,
            owner,
            m.identity(),
            bounds,
        );
        assert!(m.receive_attack(
            &mut player,
            &hit,
            true,
            &battle.rules,
            &mut battle.effects,
            None
        )?);
        let before = m.hp;
        assert!(before < 100000);
        let mut messages = vec![];
        player.objects.publish_creations(0, &mut messages)?;
        assert_eq!(messages.len(), 2);
        battle.advance_dual_hit(&mut player, 49, true)?;
        assert_eq!(battle.monsters[0].hp, before);
        battle.advance_dual_hit(&mut player, 50, true)?;
        assert_eq!(battle.hits.len(), 1);
        assert_eq!(battle.score.combo_counts()[0], 1);
        assert!(!battle.hits[0].stuck);
        assert!(battle.monsters[0].hp < before);
        battle.advance_dual_hit(&mut player, 100, true)?;
        assert_eq!(battle.hits.len(), 1);
        Ok(())
    }

    /// 从 ATK 正文经安装、普通目标和控制端资源请求，验证同帧与跨帧交付。
    #[test]
    fn atk_hit_consumption() -> Result<()> {
        let (pvf, _, mut battle, group) = fixture()?;
        battle.install_control(11, Some(group), 0);
        let mut player = actor(&pvf, 11, [180, 60, 0])?;
        player.runtime.controlling = true;
        player.skill_environment.controlling = true;
        player.skill_environment.network_identity = player.runtime.network_identity;
        let m = &mut battle.monsters[0];
        let burn = AttackInfo::from_script(b"[hit info] `[burn]` `[no blood]` 0 1 [damage reaction] `[none]`")?;
        let mana = AttackInfo::from_script(b"[hit info] `[mana burn]` `[blood]` 0 1")?;
        let except = AttackInfo::from_script(b"[damage reaction] `[damage except human]`")?;
        assert!(!except.reacts_to_hit(true) && except.reacts_to_hit(false));
        let r = &mut player.runtime;
        let before = (r.hp.value, player.usage.mp.value, m.hp);
        r.apply_hit_damage(&burn, 11)?;
        r.apply_hit_damage(&mana, 7)?;
        m.apply_damage(11, Some(11), &burn, facing(true), 0, 0)?;
        assert_eq!((r.hp.value, player.usage.mp.value, m.hp), before);
        for (now, hp, mp) in [(500, 5, 3), (500, 5, 3), (999, 10, 6), (1100, 11, 7), (2000, 11, 7)] {
            r.resources.now_ms = now;
            r.advance_hit_damage(&mut player.usage.mp, &mut player.skill_environment)?;
            m.advance_equipment(now, true)?;
            assert_eq!((r.hp.value, player.usage.mp.value, m.hp), (before.0 - hp, before.1 - mp, before.2 - hp));
        }
        assert!(r.damage.delayed.is_empty() && m.sync.delayed.is_empty());
        let attack = AttackInfo::from_script(b"[stuck] 100 [attack type] `[magic]` [stuck prob increase] 1 [damage] 50")?;
        let id = r.network_identity.unwrap();
        let rate = m.stuck_chance(&attack, facing(m.right), 1, id, true, 0., 2000);
        assert_eq!(rate, 105.);
        let stuck = StuckAttackValues::roll(rate, || 9999);
        let packet = crate::global::network::SendHitObjectPacket(
            &mut player,
            id,
            m.identity(),
            CollisionBox {
                origin: [0.; 3],
                size: [1.; 3],
            },
            stuck,
        );
        assert!(packet.stuck);
        let effects = battle.effects.len();
        player.runtime.resources.install_attack(Some(&attack));
        let hp = m.hp;
        assert!(m.receive_attack(&mut player, &packet, true, &battle.rules, &mut battle.effects, None)?);
        assert!(!m.receive_attack(&mut player, &packet, true, &battle.rules, &mut battle.effects, None)?);
        assert_eq!(battle.effects.len(), effects + 1);
        assert!(battle.effects[effects].is_stuck());
        // 反向由怪物攻击角色，走真实防御查询和落空回调。
        let player_hp = player.runtime.hp.value;
        let hit = Contact {
            bounds: CollisionBox::from_bounds([180, 60, 0, 5, 3, 21]),
            direction: facing(true),
            facing: facing(true),
            custom: None,
        };
        assert!(Monster::strike(
            (&m.data, MONSTER, m.attack_stuck_penalty()), &m.data.attacker, m.identity(), m.position(), &mut vec![],
            &mut player, &battle.rules, &attack, 1, hit, &mut battle.effects,
        )?.0);
        assert_eq!(player.runtime.hp.value, player_hp);
        assert_eq!(battle.effects.len(), effects + 2);
        assert!(battle.effects[effects + 1].is_stuck());
        assert_eq!(m.hit_labels().ages(2000), [None; 3]);
        assert_eq!(player.runtime.damage.labels.ages(2000), [None; 3]);
        assert_eq!(m.hp, hp);
        assert!(m.take_damage_reports().is_empty());
        Ok(())
    }

    /// 洛兰双方互击，从 13 与怪物本体结算取受击前快照，不能因受击转身、倒地或重放改变。
    #[test]
    fn hit_labels_both_sides() -> Result<()> {
        use crate::character::state::CharacterState;
        let (pvf, _, mut battle, group) = fixture()?;
        battle.install_control(11, Some(group), 0);
        let mut player = actor(&pvf, 11, [180, 60, 0])?;
        let owner = [0x111, 11];
        player.runtime.controlling = true;
        let m = &mut battle.monsters[0];
        let attack = AttackInfo {
            attack_enemy: true, absolute_damage: 1, stuck: -100., hit_direction: 2,
            ..Default::default()
        };
        let bounds = CollisionBox::from_bounds([180, 60, 0, 5, 3, 21]);
        player.runtime.resources.install_attack(Some(&attack));
        player.runtime.resources.facing = facing(true);
        m.right = false;
        m.switch(State::Attack(0), 0)?;
        let packet = crate::global::network::SendHitObjectPacketWithNoStuck(
            &mut player,
            owner,
            m.identity(),
            bounds,
        );
        assert!(m.receive_attack(
            &mut player,
            &packet,
            true,
            &battle.rules,
            &mut battle.effects,
            None
        )?);
        assert_eq!(m.hit_labels().ages(100), [Some(100), Some(100), None]);
        assert_eq!(player.runtime.damage.labels.ages(100), [None; 3]);
        player.runtime.resources.now_ms = 100;
        assert!(!m.receive_attack(&mut player, &packet, true, &battle.rules, &mut battle.effects, None)?);
        assert_eq!(m.hit_labels().ages(100), [Some(100), Some(100), None]);
        player.runtime.action.state = CharacterState::NormalAttack;
        let contact = Contact {
            bounds, direction: player.runtime.resources.facing.opposite(),
            facing: player.runtime.resources.facing, custom: None,
        };
        let (stuck, _) = Monster::strike(
            (&m.data, MONSTER, m.attack_stuck_penalty()), &m.data.attacker, m.identity(), m.position(), &mut vec![],
            &mut player, &battle.rules, &attack, 1, contact, &mut battle.effects,
        )?;
        assert!(!stuck);
        assert_eq!(player.runtime.damage.labels.ages(200), [Some(100), Some(100), None]);
        assert_eq!(m.hit_labels().ages(900), [None; 3]);
        assert_eq!(battle.score.combo_counts(), [0, 0]);
        let r = &mut player.runtime;
        r.apply_hit_damage(&attack, r.attributes.integer("[hp max]")? + 1)?;
        assert_eq!(r.damage.labels.ages(100)[2], Some(0));
        r.leave_room_objects(101)?;
        assert_eq!(r.damage.labels.ages(101), [None; 3]);
        Ok(())
    }

    /// 队员和 APC 的角色接收端即使没有扣血权，仍能区分正面、背后和动作反击。
    #[test]
    fn hit_labels_character() -> Result<()> {
        use crate::character::state::CharacterState;
        use crate::combat::character_hit::receive_party_hit;
        let (pvf, _, battle, _) = fixture()?;
        let mut source = actor(&pvf, 11, [180, 60, 0])?;
        let mut target = actor(&pvf, 22, [190, 60, 0])?;
        let hp = target.runtime.hp.value;
        target.runtime.controlling = false;
        source.runtime.resources.facing = facing(true);
        source.runtime.resources.install_attack(Some(&AttackInfo {
            absolute_damage: 1, hit_direction: 2, ..Default::default()
        }));
        for (now, back, counter, stuck, ages) in [
            (0, false, false, false, [None, None, None]),
            (10, true, false, false, [None, Some(0), None]),
            (20, false, true, false, [Some(0), Some(10), None]),
            (30, true, true, true, [Some(10), Some(20), None]),
            (40, true, true, false, [Some(0), Some(0), None]),
        ] {
            target.runtime.resources.now_ms = now;
            target.runtime.resources.facing = facing(!back);
            target.runtime.action.state = if counter {
                CharacterState::NormalAttack
            } else {
                CharacterState::Standing
            };
            let packet = crate::global::network::SendHitObjectPacket(
                &mut source, [0x111, 11], [0x111, 22],
                CollisionBox::from_bounds([190, 60, 0, 5, 3, 21]), stuck,
            );
            let result = receive_party_hit(&packet, &mut source, &mut target, &battle.rules, None)?;
            assert!(result.received && result.report.is_none());
            assert_eq!(target.runtime.damage.labels.ages(now), ages);
            assert_eq!(target.runtime.hp.value, hp);
        }
        Ok(())
    }

    /// 远端的 13 能产生两种方向和动作提示，14 只补过量击杀，不能续期或重复加分。
    #[test]
    fn hit_labels_remote() -> Result<()> {
        let (pvf, room, mut battle, group) = fixture()?;
        battle.install_control(22, Some(group), 0);
        let mut source = actor(&pvf, 11, [180, 60, 0])?;
        source.runtime.resources.facing = facing(true);
        source.runtime.resources.install_attack(Some(&AttackInfo {
            absolute_damage: 1, hit_direction: 2, ..Default::default()
        }));
        let m = &mut battle.monsters[0];
        m.right = false;
        m.switch(State::Attack(0), 0)?;
        let target = m.identity();
        let hp = m.hp;
        let p = crate::global::network::SendHitObjectPacket(
            &mut source,
            [0x111, 11],
            target,
            CollisionBox::from_bounds([180, 60, 0, 5, 3, 21]),
            false,
        );
        assert!(battle.receive_hit(&mut source, HitPacket::decode_body(&p.encode_body())?)?);
        assert_eq!(battle.monsters[0].hp, hp);
        assert_eq!(battle.monsters[0].hit_labels().ages(50), [Some(50), Some(50), None]);
        let mut report = HpDamagePacket {
            attacker: p.attacker, target, contact_x_bits: p.contact_x_bits, contact_remaining: p.contact_remaining,
            damage: hp + 1, applied: hp, hp: 0, critical: false, additional: 0, response: 0,
        };
        assert!(!battle.receive_monster_damage(22, report, &room.collision, std::iter::empty(), 50)?);
        assert_eq!(battle.monsters[0].hit_labels().ages(50)[2], None);
        assert!(battle.receive_monster_damage(11, report, &room.collision, std::iter::empty(), 50)?);
        assert_eq!(battle.monsters[0].hit_labels().ages(80), [Some(80), Some(80), Some(30)]);
        report.applied = 0;
        assert!(battle.receive_monster_damage(11, report, &room.collision, std::iter::empty(), 100)?);
        assert_eq!(battle.monsters[0].hit_labels().ages(900), [None, None, Some(850)]);
        assert_eq!(battle.monsters[0].hit_labels().ages(950), [None; 3]);
        assert!(battle.score.pending.is_empty());
        Ok(())
    }

    /// 通过完整的 13 接收回调安装效果。独立的 drain 开关不应改变 hit info 选择的资源。
    #[test]
    fn monster_mp_attack() -> Result<()> {
        for (kind, hp_drain, mp_drain, mana) in [
            ("[mana burn]", 0, 0, true),
            ("[mana burn]", 1, 100, true),
            ("[blow]", 1, 100, false),
        ] {
            let (pvf, _, mut battle, group) = fixture()?;
            battle.install_control(11, Some(group), 0);
            let mut player = actor(&pvf, 11, [180, 60, 0])?;
            player.runtime.controlling = true;
            let raw = format!(
                "[absolute damage] 9 [weapon damage apply] 0 [damage reaction] `[none]` \
                 [HP drain] {hp_drain} [MP drain] {mp_drain} [hit info] `{kind}` `[no blood]` 0 1"
            );
            let attack = AttackInfo::from_script(raw.as_bytes())?;
            player.runtime.resources.install_attack(Some(&attack));
            let m = &mut battle.monsters[0];
            let before = (m.hp, m.mp());
            let id = player.runtime.network_identity.unwrap();
            let packet = crate::global::network::SendHitObjectPacket(
                &mut player,
                id,
                m.identity(),
                CollisionBox {
                    origin: [0.; 3],
                    size: [1.; 3],
                },
                false,
            );
            assert!(m.receive_attack(
                &mut player,
                &packet,
                true,
                &battle.rules,
                &mut battle.effects,
                None
            )?);
            let report = m.take_damage_reports().pop().unwrap();
            assert!(report.damage > 0);
            assert_eq!(m.sync.delayed.len(), usize::from(mana));
            if mana {
                assert_eq!((m.hp, m.mp()), before);
            }
            m.advance_equipment(1000, true)?;
            if mana {
                assert_eq!((m.hp, m.mp()), (before.0, (before.1 - report.damage).max(0)));
            } else {
                assert_eq!((m.hp, m.mp()), ((before.0 - report.damage).max(0), before.1));
            }
        }
        Ok(())
    }

    /// 两次半点进位，非控制时仍扣余额。满血和死亡不能把恢复额度攒到下一次。
    #[test]
    fn mob_hp_regeneration() -> Result<()> {
        let (_, _, mut battle, group) = fixture()?;
        battle.install_control(11, Some(group), 0);
        let m = &mut battle.monsters[0];
        let doc = Doc::parse(b"[level] 30 50 [HP regen speed] 100 300")?;
        let rate = mp::Parameters::hp_regeneration(&doc, 1000, 40)?;
        assert_eq!(rate, 200);
        Arc::get_mut(&mut m.data).unwrap().hp_regeneration = rate;
        let max = m.max_hp();
        m.hp = max - 2;
        for (elapsed, controlled, missing) in [
            (250, true, 2),
            (500, false, 2),
            (750, true, 2),
            (1000, true, 1),
            (1000, true, 1),
            (1500, true, 0),
            (2500, true, 0),
        ] {
            m.advance_resources(m.created.wrapping_add(elapsed), controlled)?;
            assert_eq!(m.hp, max - missing);
        }
        m.hp = 0;
        m.advance_resources(m.created.wrapping_add(4000), true)?;
        assert_eq!(m.hp, 0);
        Ok(())
    }

    /// 恢复时钟从实例生成时开始，小数留到下一帧，已满或没有控制权也会消费整数余额。
    #[test]
    fn monster_mp_regeneration() -> Result<()> {
        let (_, _, mut battle, group) = fixture()?;
        battle.install_control(11, Some(group), 0);
        let m = &mut battle.monsters[0];
        let doc = Doc::parse(b"[level] 30 50 [MP regen speed] 30 40")?;
        let rate = mp::Parameters::regeneration(&doc, 1000, 50)?;
        Arc::get_mut(&mut m.data).unwrap().mp = mp::Parameters::new(1000, rate);
        m.created = 30000;
        assert!(m.receive_mp(998, m.created));
        for (elapsed, controlled, expected) in [
            (250, true, 998), (500, false, 998), (750, true, 998),
            (1000, true, 999), (2000, true, 1000), (2500, true, 1000),
        ] {
            m.advance_equipment(m.created + elapsed, controlled)?;
            assert_eq!(m.mp(), expected);
        }
        assert!(m.receive_mp(900, 32500));
        m.hp = 0;
        m.advance_equipment(33000, true)?;
        assert_eq!(m.mp(), 900);
        assert!(m.sync.outgoing_mp.is_none());
        Ok(())
    }

    /// 5AFC58 先推进已交付量，控制权在效果中途离开再返回时不追扣失控期间的份额。
    #[test]
    fn monster_mp_control() -> Result<()> {
        let (_, _, mut battle, group) = fixture()?;
        battle.install_control(11, Some(group), 0);
        let m = &mut battle.monsters[0];
        let original: serde_json::Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/resources/evidence/monster-mp.json"
        )))?;
        let mana = AttackInfo::from_script(b"[hit info] `[mana burn]` `[blood]` 0 1 [damage reaction] `[none]`")?;
        let mut burn = mana.clone();
        burn.hit_attack_type = 2;
        let before = (m.hp, m.mp());
        m.apply_damage(20, Some(11), &mana, facing(true), 0, 0)?;
        m.apply_damage(20, Some(11), &burn, facing(true), 0, 0)?;
        for sample in original["control"].as_array().unwrap() {
            let (now, controlled, value): (i32, bool, i32) = serde_json::from_value(sample.clone())?;
            m.set_master(Some(if controlled { 11 } else { 22 }), now);
            m.advance_equipment(now, m.master() == Some(11))?;
            let change = value - 100;
            assert_eq!((m.hp, m.mp()), (before.0 + change, before.1 + change));
        }
        assert!(m.sync.delayed.is_empty());
        Ok(())
    }

    /// 两端经过真实 NUDP 可靠队列，验证通知门、数值、身份和换主后的接收权限。
    #[test]
    fn monster_mp_peer() -> Result<()> {
        let (_, room, mut host, group) = fixture()?;
        let (_, _, mut peer, _) = fixture()?;
        host.install_control(11, Some(group), 0);
        peer.install_control(22, Some(group), 0);
        let m = &mut host.monsters[0];
        let identity = m.identity();
        let max = m.max_mp();
        let hp = m.hp;
        assert_eq!(m.mp(), max);
        let mana = AttackInfo::from_script(b"[hit info] `[mana burn]` `[blood]` 0 1 [damage reaction] `[none]`")?;
        m.apply_damage(9, Some(11), &mana, facing(true), 0, 0)?;
        m.apply_damage(7, Some(11), &mana, facing(true), 0, 0)?;
        m.advance_equipment(500, true)?;
        assert_eq!(m.mp(), max - 7);
        m.advance_equipment(1500, true)?;
        assert!(m.sync.outgoing_mp.is_none());
        m.advance_equipment(1501, true)?;
        assert_eq!((m.hp, m.mp()), (hp, max - 16));
        assert_eq!(m.object_candidate().unwrap().mp, Some(max - 16));
        let mut packets = Vec::new();
        host.collect_peer([0x111, 11], [0; 2], 1501, &mut packets)?;
        let packets: Vec<_> = packets.into_iter().filter(|p| p.opcode == SET_MP).collect();
        assert_eq!(packets.len(), 1);
        let raw = transfer(0, packets)?.pop().unwrap();
        let packet = || ObjectMessage::decode(&raw, [0; 2], [0x111, 11], |_| None)
            .unwrap().unwrap();
        let map = &room.collision;
        assert!(!peer.receive_object(22, packet(), map)?);
        assert!(peer.receive_object(11, packet(), map)?);
        assert_eq!(peer.monsters[0].mp(), max - 16);
        assert!(peer.receive_master(11, identity, 22));
        assert!(!peer.receive_object(11, packet(), map)?);
        let m = &mut peer.monsters[0];
        m.advance_equipment(3000, true)?;
        assert!(m.sync.outgoing_mp.is_none());
        m.apply_damage(max, Some(22), &mana, facing(true), 0, 3000)?;
        m.advance_equipment(4000, true)?;
        assert_eq!((m.hp, m.mp()), (hp, 0));
        assert!(m.receive_mp(max + 1, 4000));
        assert_eq!(m.mp(), max + 1);
        assert_eq!(m.mp.synchronization_started_ms, -1);
        Ok(())
    }

    /// 主击已经致死，装备拥有者与目标控制者分居两端。追加段只回报一次显示值。
    #[test]
    fn damage_number_after_lethal_hit() -> Result<()> {
        use crate::character::active_status::StatusAttack;
        let (pvf, room, mut controller, group) = fixture()?;
        let (_, _, mut sender, other_group) = fixture()?;
        controller.install_control(11, Some(group), 0);
        sender.install_control(22, Some(other_group), 0);
        let mut local = actor(&pvf, 22, [180, 60, 0])?;
        let mut remote = actor(&pvf, 22, [180, 60, 0])?;
        local.runtime.controlling = true;
        let owner = local.runtime.network_identity;
        let target = &mut controller.monsters[0];
        target.apply_damage(target.hp, Some(22), &AttackInfo::default(), facing(true), 0, 0)?;
        assert_eq!(target.killer.take(), Some(22));
        let id = target.identity();
        let before = sender.monsters[0].hp;
        assert!(sender.receive_object(11, ObjectMessage::Hp(HpPacket {
            identity: id, requested: 0, decrease: before,
        }), &room.collision)?);
        let p = sender.monsters[0].immediate_packet(StatusAttack::ABSOLUTE, before, owner);
        let (wire, hit) = sender.immediate_hit(&pvf, &mut local, p.clone(), None, None)?.unwrap();
        assert!(!hit.stuck && sender.monsters[0].take_damage_reports().is_empty());
        assert_eq!(sender.score.combo_counts(), [1, 0]);
        let wire = StatusObjectPacket::decode_body(&wire.message().body)?;
        let hit = HitPacket::decode_body(&hit.encode_body())?;
        controller.immediate_hit(&pvf, &mut remote, wire, Some(hit), None)?.unwrap();
        assert_eq!(controller.score.combo_counts(), [0, 0]);
        let m = &mut controller.monsters[0];
        let reports = m.take_damage_reports();
        assert_eq!(reports.len(), 1);
        let report = HpDamagePacket::decode_body(&reports[0].message().body)?;
        assert!(report.damage > 0);
        assert_eq!((report.hp, report.applied, report.additional), (0, 0, 0));
        assert_eq!((m.hp, m.killer, m.overkill, m.state), (0, None, None, State::Down));
        // 可靠队列跨帧拆开时，远端应先取得动作再收到零 HP，追加段不能丢失或重复。
        let mut packets = Vec::new();
        let lethal = HpDamagePacket { applied: before, ..report };
        m.publish_damage_report(lethal, &mut packets);
        m.publish_damage_report(report, &mut packets);
        m.collect([0x111, 11], [0; 2], 0, &mut packets)?;
        assert_eq!(packets.iter().map(|p| p.opcode).collect::<Vec<_>>(),
            [MOTION, SET_STATE, HP_DAMAGE, HP_DAMAGE, SET_HP]);
        assert_eq!(HpDamagePacket::decode_body(&packets[2].body)?, lethal);
        assert_eq!(HpDamagePacket::decode_body(&packets[3].body)?, report);
        packets.clear();
        m.collect([0x111, 11], [0; 2], 1, &mut packets)?;
        assert!(packets.is_empty());
        assert!(controller.effects.is_empty() && controller.equipment_hits.is_empty());
        assert!(local.objects.instances.is_empty() && remote.objects.instances.is_empty());
        assert!(!sender.receive_damage(22, report, &room.collision)?);
        assert!(sender.receive_damage(11, report, &room.collision)?);
        assert_eq!(sender.monsters[0].sync.pending_death, Some(before));
        let mut other = p.clone();
        other.index = StatusAttack::LIGHTNING;
        assert!(sender.immediate_hit(&pvf, &mut local, other, None, None)?.is_none());
        sender.monsters[0].confirm_death()?;
        assert!(sender.immediate_hit(&pvf, &mut local, p, None, None)?.is_none());
        Ok(())
    }

    /// 逐一用实际 OBJ 和 ATK 验证来源。此处直接进入 13 接收层，创建包另有归属校验。
    #[test]
    fn score_immediate_sources() -> Result<()> {
        use crate::character::active_status::StatusAttack;
        let (pvf, _, mut battle, group) = fixture()?;
        battle.install_control(11, Some(group), 0);
        let mut local = actor(&pvf, 11, [180, 60, 0])?;
        local.runtime.controlling = true;
        let mut remote = actor(&pvf, 22, [180, 60, 0])?;
        let owner = local.runtime.network_identity;
        let mut expected = 0;
        for (i, (index, source)) in [
            (StatusAttack::BURN, None),
            (StatusAttack::STONE, None),
            (StatusAttack::LIGHTNING, remote.runtime.network_identity),
            (StatusAttack::LIGHTNING, owner),
            (StatusAttack::STONE, owner),
            (StatusAttack::ABSOLUTE, owner),
        ].into_iter().chain(StatusAttack::THORN.map(|id| (id, owner))).enumerate() {
            let m = &mut battle.monsters[0];
            m.hp = 100000;
            let mut p = m.immediate_packet(index, 5, source);
            p.identity = [dnf_protocol::peer::passive_network(1), i as u16 + 1];
            let [x, y, z, w, d, h] = p.contact.map(f32::from);
            let bounds = CollisionBox {
                origin: [x, y, z],
                size: [w, d, h],
            };
            let hit = crate::global::network::SendHitObjectPacketWithNoStuck(
                &mut remote,
                p.identity,
                p.target,
                bounds,
            );
            battle
                .immediate_hit(&pvf, &mut remote, p, Some(hit), Some(&local))?
                .context("missing immediate contact")?;
            expected += i32::from(source == owner);
            assert_eq!(battle.score.combo_counts()[0], expected, "index {index}");
        }
        Ok(())
    }

    /// 洛兰怪物直接攻击触发逆转反击，验证技能、暂停、状态的次序和换向后的伤害列。
    #[test]
    fn swordman_hit_back() -> Result<()> {
        use crate::jobs::swordman::state::SwordmanState;
        let (pvf, room, mut battle, group) = fixture()?;
        battle.install_control(11, Some(group), 0);
        let (_, _, mut replica, group) = fixture()?;
        replica.install_control(22, Some(group), 0);
        let make = || -> Result<PlayerCharacter> {
            let mut p = PlayerCharacter::load_job(&pvf, 0, [180., 60., 0.], 0, 0, 60, 1)?;
            p.runtime.network_identity = Some([0x111, 11]);
            p.runtime.damage.clock = || 0;
            p.install_skills(&pvf, &[[7, 10]])?;
            Ok(p)
        };
        let mut p = make()?;
        let mut remote = make()?;
        remote.runtime.controlling = false;
        let m = &mut battle.monsters[0];
        let atk = AttackInfo { absolute_damage: 1, ..Default::default() };
        let back = p.runtime.resources.facing.opposite();
        let before = p.usage.mp.value;
        for (flags, dir) in [(0x21, back), (MONSTER, p.runtime.resources.facing), (MONSTER, back)] {
            for _ in 0..32 {
                let contact = Contact {
                    bounds: CollisionBox::from_bounds([10, 50, 12, 20, 10, 30]),
                    direction: dir, facing: dir.opposite(), custom: None,
                };
                let (_, pause) = Monster::strike(
                    (&m.data, flags, m.attack_stuck_penalty()), &m.data.attacker, m.identity(), m.position(), &mut vec![],
                    &mut p, &battle.rules, &atk, 1, contact, &mut battle.effects,
                )?;
                if let Some(ms) = pause {
                    assert_eq!((flags, dir, ms), (MONSTER, back, 200));
                    m.pause_object(ms, 0)?;
                    break;
                }
                assert_eq!(before, p.usage.mp.value);
                // 每次抽样独立，从同一站立状态受击。之前失败的普通受击请求不能覆盖下一组。
                p.runtime.queue.pending = None;
            }
        }
        assert!(p.usage.mp.value < before);
        let mut out = vec![];
        p.apply_notifications(Some(&mut out))?;
        let offset = out.iter().position(|msg| msg.opcode == PAUSE_OBJECT).unwrap();
        assert_eq!(out[offset-1].opcode, USE_SKILL);
        assert_eq!(out[offset+1].opcode, SET_STATE);
        for msg in out {
            if msg.opcode == PAUSE_OBJECT {
                assert_eq!(msg.body.len(), 20);
                assert!(PauseObjectPacket::decode_body(&msg.body[..19]).is_err());
                let mut packet = PauseObjectPacket::decode_body(&msg.body)?;
                assert!(!replica.receive_pause(22, &mut remote, &packet, 0)?);
                packet.0[1].duration += 1;
                assert!(!replica.receive_pause(11, &mut remote, &packet, 0)?);
                assert!(!replica.monsters[0].animation.IsPause());
                packet.0[1].duration -= 1;
                assert!(replica.receive_pause(11, &mut remote, &packet, 0)?);
            } else {
                let packet = ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |_| None)?.unwrap();
                assert!(remote.receive_object(packet, 0, &room.collision, &mut None)?);
            }
        }
        for mob in [m, &mut replica.monsters[0]] {
            assert!(mob.animation.IsPause());
            mob.pause_object(50, 100)?;
            assert_eq!(mob.object_elapsed(199, 99)?, (0, true));
            assert_eq!(mob.object_elapsed(211, 12)?, (11, false));
            assert!(!mob.animation.IsPause());
        }
        for actor in [&mut p, &mut remote] {
            assert_eq!(actor.runtime.action.state.job::<SwordmanState>(), Some(SwordmanState::HitBack),
                "{:?}", actor.runtime.action.state);
            assert_eq!(actor.runtime.resources.facing, back);
            assert_eq!(actor.runtime.resources.motions.attack.damage_bonus, 150);
            assert_eq!(actor.defense_response(1)?.kind, 1);
        }
        Ok(())
    }

    /// 洛兰控制端的裂波斩。通过普通 13 接触确认唯一抓取目标并验证 15 和解抓。
    #[test]
    fn swordman_vane_target() -> Result<()> {
        use crate::character::{StateRequest, state::CharacterState};
        use dnf_protocol::peer::CREATE_PASSIVE_OBJECT;
        for abort in [true, false] {
            let (pvf, room, mut battle, group) = fixture()?;
            battle.install_control(11, Some(group), 0);
            let mut source = actor(&pvf, 11, [180, 60, 0])?;
            let mut peer = actor(&pvf, 11, [180, 60, 0])?;
            peer.objects.remote = true;
            let m = &mut battle.monsters[0];
            m.position = [230., 60., 0.];
            m.hp = 100000;
            m.animation.advance(0)?;
            assert!(
                m.eligible_for_grab(),
                "down={} hit={} frame={:?}",
                m.data.down.is_some(),
                m.data.damage[0].is_some(),
                m.animation.current_frame().map(|f| f.damage_type)
            );
            let mut args = vec![];
            for (p, local) in [(&mut source, true), (&mut peer, false)] {
                p.runtime.controlling = local;
                p.install_skills(&pvf, &[[58, 1], [47, 1]])?;
                let id = p.runtime.network_identity.unwrap();
                let state = CharacterState::JobSpecific(32);
                p.receive_state(&StateRequest {
                    state,
                    arguments: vec![0],
                    priority: 0,
                    sent: true,
                })?;
                assert_eq!(p.runtime.common_skills.wave_mark_count(), 0);
                let packet = crate::global::network::SendHitObjectPacket(
                    p,
                    id,
                    m.identity(),
                    CollisionBox {
                        origin: [220., 60., 40.],
                        size: [4.; 3],
                    },
                    false,
                );
                assert!(m.receive_attack(
                    p,
                    &packet,
                    local,
                    &battle.rules,
                    &mut battle.effects,
                    None
                )?);
                if local {
                    args = p
                        .runtime
                        .pending_request()
                        .context("missing grab request")?
                        .arguments
                        .clone();
                    assert_eq!(args[3..], [222, 42]);
                }
                if local {
                    p.apply_local_notifications()?;
                } else {
                    p.receive_state(&StateRequest {
                        state,
                        arguments: args.clone(),
                        priority: 4,
                        sent: true,
                    })?;
                }
                assert!(!p.runtime.hit_enabled && !p.runtime.attack_enabled);
                let duplicate = StateRequest {
                    state,
                    arguments: args.clone(),
                    priority: 4,
                    sent: true,
                };
                assert_eq!(p.runtime.common_skills.wave_mark_count(), 1);
                assert!(p.receive_state(&duplicate).is_err());
                assert_eq!(p.runtime.common_skills.wave_mark_count(), 1);
                let additions = p.runtime.resources.outputs.iter().filter(|event| matches!(
                    event, crate::character::runtime_resources::ActionOutput::SoundResource(name)
                        if name == "WAVE_CARVING"
                )).count();
                assert_eq!(additions, 1);
                assert!(!p.runtime.hit_enabled && !p.runtime.attack_enabled);
            }
            let mut created = 0;
            let mut released = false;
            for now in (10..4500).step_by(10) {
                source.update(now, &Default::default(), None)?;
                peer.update(now, &Default::default(), None)?;
                if abort && now == 20 {
                    source.leave_room_objects(now)?;
                    assert_eq!(source.runtime.action.state, CharacterState::Standing);
                    assert_eq!(source.grab_target(), None);
                    source.place_in_room(&room, now, [180, 60])?;
                }
                source.apply_local_notifications()?;
                let mut out = vec![];
                source.objects.publish_creations(1, &mut out)?;
                for msg in out.iter().filter(|m| m.opcode == CREATE_PASSIVE_OBJECT) {
                    assert!(peer.receive_mastery_object(&msg.body, 1, now)?);
                    assert!(!peer.receive_mastery_object(&msg.body, 1, now)?);
                    let o = peer.objects.instances.last().unwrap();
                    let atk = o.attack.as_ref().unwrap();
                    assert_eq!(
                        (o.definition.index, atk.damage_bonus, atk.damage),
                        (20022, -23, 14.)
                    );
                    created += 1;
                }
                battle.update(&mut source, &room.collision, now, &[])?;
                let m = &battle.monsters[0];
                if now == 10 {
                    assert!(m.held.is_some());
                    assert_eq!(m.state, State::Held);
                    assert!(m.state_packet().arguments.is_empty());
                }
                if !released && m.held.is_none() {
                    assert_eq!(m.state, State::Damage);
                    assert_eq!(m.reaction.arguments[1..], [0, 1, 500, 200]);
                    released = true;
                }
            }
            assert!(
                released && source.runtime.hit_enabled && source.runtime.attack_enabled,
                "abort={abort} released={released} state={:?} motion={:?} created={created} hit={} atk={}",
                source.runtime.action.state,
                source.runtime.resources.current_motion().map(|(b, a)| (
                    b.index,
                    a.frame,
                    a.finished,
                    a.frame_start_ms
                )),
                source.runtime.hit_enabled,
                source.runtime.attack_enabled
            );
            assert_eq!(created, i32::from(!abort));
            assert!(source.objects.instances.iter().all(|o| o.dead));
        }
        Ok(())
    }

    /// 13 的伤害预估不触发斩铁式，控制端和收到 14 的副本依次减少同一怪物的物理防御。
    #[test]
    fn swordman_critical_defense() -> Result<()> {
        let (pvf, room, mut battle, group) = fixture()?;
        battle.install_control(11, Some(group), 0);
        let (_, _, mut replica, group) = fixture()?;
        replica.install_control(22, Some(group), 0);
        let mut source = actor(&pvf, 11, [180, 60, 0])?;
        let mut remote = actor(&pvf, 11, [180, 60, 0])?;
        let atk = AttackInfo {
            damage: 1.,
            critical_hit: 100.,
            ..Default::default()
        };
        for p in [&mut source, &mut remote] {
            p.install_skills(&pvf, &[[91, 1]])?;
            p.runtime.resources.install_attack(Some(&atk));
        }
        let m = &mut battle.monsters[0];
        let base = m.defense_values().defense;
        let id = source.runtime.network_identity.unwrap();
        let packet = crate::global::network::SendHitObjectPacket(
            &mut source,
            id,
            m.identity(),
            CollisionBox {
                origin: [0.; 3],
                size: [1.; 3],
            },
            false,
        );
        assert!(m.receive_attack(
            &mut source,
            &packet,
            true,
            &battle.rules,
            &mut battle.effects,
            None
        )?);
        let report = HpDamagePacket::decode_body(&m.take_damage_reports()[0].message().body)?;
        assert!(report.critical && report.hp > 0);
        assert_eq!(m.defense_values().defense, [base[0] - 200, base[1]]);
        assert!(!replica.receive_monster_damage(
            22,
            report,
            &room.collision,
            std::iter::once(&mut remote),
            0
        )?);
        assert_eq!(replica.monsters[0].defense_values().defense, base);
        assert!(replica.receive_monster_damage(
            11,
            report,
            &room.collision,
            std::iter::once(&mut remote),
            0
        )?);
        assert_eq!(
            replica.monsters[0].defense_values().defense,
            m.defense_values().defense
        );
        // 第二位剑圣的等级不同。第六次只替换最早的一层，之后按各自起点到期。
        let mut second = actor(&pvf, 22, [180, 60, 0])?;
        second.install_skills(&pvf, &[[91, 2]])?;
        for i in 1..=5 {
            m.critical_change(&mut second, 100 * i);
        }
        assert_eq!(m.defense_values().defense, [base[0] - 1500, base[1]]);
        m.advance_equipment(10100, true)?;
        assert_eq!(m.defense_values().defense, [base[0] - 1200, base[1]]);
        m.disenchant();
        assert_eq!(m.defense_values().defense, base);
        Ok(())
    }

    /// 两个独立来源、跨端生命回写、即时攻击缓存与持续伤害。
    #[test]
    fn damage_number_battle() -> Result<()> {
        use crate::character::active_status::{ActiveStatus, ActiveStatusSource, StatusAttack};
        let (pvf, room, mut battle, group) = fixture()?;
        battle.install_control(11, Some(group), 0);
        let mut player = actor(&pvf, 11, [180, 60, 0])?;
        player.runtime.controlling = true;
        let mut second = actor(&pvf, 22, [180, 60, 0])?;
        let id = battle.monsters[0].identity();
        let before = battle.monsters[0].hp;
        let p = battle.monsters[0].immediate_packet(StatusAttack::ABSOLUTE, 12, Some([0x111, 11]));
        let (object, hit) = battle
            .immediate_hit(&pvf, &mut player, p.clone(), None, None)?
            .unwrap();
        assert!(player.objects.instances.is_empty());
        assert_eq!(battle.immediate_attacks.len(), 1);
        assert_eq!(object.identity, hit.attacker);
        let report = battle.monsters[0].take_damage_reports().pop().unwrap();
        assert_eq!(report.target, id);
        assert_eq!(report.hp, before - report.applied);
        assert!(report.damage > 0);
        let (_, _, mut replica, group) = fixture()?;
        replica.install_control(22, Some(group), 0);
        assert!(!replica.receive_damage(22, report, &room.collision)?);
        assert!(replica.receive_damage(11, report, &room.collision)?);
        assert_eq!(replica.monsters[0].hp, report.hp);
        let mut p = p;
        p.owner = Some([0x111, 22]);
        second.runtime.resources.now_ms = 49;
        battle.immediate_hit(&pvf, &mut second, p, None, None)?.unwrap();
        assert!(battle.monsters[0].take_damage_reports()[0].additional > 0);
        let m = &mut battle.monsters[0];
        let source = ActiveStatusSource::character(&player.runtime)?;
        let slot = crate::attack::AttackActiveStatus {
            status: ActiveStatus::Poison as i32,
            level: 1,
            duration: 2000,
            parameters: vec![16],
            ..Default::default()
        };
        m.equipment_status(&pvf, 11, slot, source, 0, 3)?.unwrap();
        m.advance_equipment(499, true)?;
        assert!(m.statuses.as_ref().unwrap().numbers.is_empty());
        m.advance_equipment(500, true)?;
        assert_eq!(m.statuses.as_ref().unwrap().numbers.len(), 1);
        // 远端追加段与中毒的直接扣血都不属于本人的第二次命中。
        assert_eq!(battle.score.combo_counts(), [1, 0]);
        Ok(())
    }

    /// 让两端通过真实 NUDPCore 可靠队列聚合并逐包解码。重复投递数据报不能生成第二组事件。
    fn transfer(sender: u8, packets: Vec<PeerMessage>) -> Result<Vec<PeerMessage>> {
        use dnf_protocol::nudp::{FLUSH_MS, NUDPCore};
        let target = 1 - sender;
        let mut from = NUDPCore::new(sender)?;
        let mut to = NUDPCore::new(target)?;
        from.register(target)?;
        to.register(sender)?;
        let mut datagrams = Vec::new();
        for p in &packets {
            datagrams.extend(from.send(target, &p.encode(), true, 0)?);
        }
        datagrams.extend(from.update(FLUSH_MS + 1)?.into_iter().map(|(_, d)| d));
        for data in datagrams {
            for _ in 0..2 {
                let ack = to.receive(sender, &data)?;
                from.receive(target, &ack)?;
            }
        }
        assert_eq!(from.pending(), 0);
        let received = to
            .drain()
            .map(|(_, p)| PeerMessage::decode(&p))
            .collect::<Result<Vec<_>>>()?;
        assert_eq!(packets, received);
        Ok(received)
    }

    /// 用 4FAC94 原指令写出的 16 运行完整包头、CRC、变长正文解码和编码。
    fn native_summon() -> Result<SummonPacket> {
        let raw: Vec<u8> = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/resources/evidence/summon.json"
        )))?;
        let message = PeerMessage::decode(&raw)?;
        assert_eq!((message.kind, message.opcode), (2, SUMMON_MONSTER));
        let mut packet = SummonPacket::decode_body(&message.body)?;
        assert_eq!(packet.message()?.encode(), raw);
        for len in 0..message.body.len() {
            assert!(SummonPacket::decode_body(&message.body[..len]).is_err());
        }
        assert_eq!(packet.monsters[0].parameters.unwrap().lifetime, 2000);
        assert_eq!(packet.monsters[0].data, [100, 0, 50, 0, 120, 0, 1, 4]);
        let mut extra = message.body.clone();
        extra.push(0);
        assert!(SummonPacket::decode_body(&extra).is_err());
        let original = packet.clone();
        packet.monsters[0].parameters = None;
        packet.monsters.push(original.monsters[0].clone());
        assert_eq!(SummonPacket::decode_body(&packet.message()?.body)?, packet);
        Ok(original)
    }

    /// 对照 EQU 引用清单逐个走创建工厂。使用固定位置和一级输入，仅核对创建与继承，不代替运动和命中测试。
    #[test]
    fn equipment_object_catalog() -> Result<()> {
        let (pvf, _, _, _) = fixture()?;
        let refs: serde_json::Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/pvf-script/evidence/equipment-effects-exe.json"
        )))?;
        let point = [180, 60, 0];
        let mut player = actor(&pvf, 11, point)?;
        player.objects.install_scene([0x111,11], false, Arc::from([]));
        player.runtime.attributes.weapon_attack[0].base = 125;
        player.runtime.attributes.weapon_attack[1].base = 321;
        player.runtime.attributes.armor_ignore_attack = [21,32];
        player.refresh_attributes()?;
        let mut indices = std::collections::BTreeSet::new();
        for entry in refs["references"].as_array().unwrap() {
            if entry["tag"] == "[passive object]" {
                indices.insert(entry["value"].as_u64().unwrap() as u32);
            }
        }
        assert_eq!(indices.len(), 48);
        for index in indices {
            let def = crate::passive_object::ObjectDefinition::load(&pvf, index)?;
            player.objects.create_stationary(def.into(), point, true, 1, 0, (0xf000, None))
                .with_context(|| format!("OBJ {index}"))?;
        }
        player.runtime.attributes.weapon_attack[0].base = 400;
        player.runtime.attributes.armor_ignore_attack = [0;2];
        player.refresh_attributes()?;
        for o in &player.objects.instances {
            let a = AttackerDamageProperties::from_attack_source(&player.runtime, Some(o))?;
            assert_eq!(a.weapon_attack, [125.,321.], "OBJ {}", o.definition.index);
            assert_eq!(a.armor_ignore_attack, [21,32], "OBJ {}", o.definition.index);
        }
        Ok(())
    }

    /// 32290 的火球由 22 发出，命中 11 控制的怪物。15 使用 11 的编号和 22 的武器资料。
    #[test]
    fn equipment_object_contact_child() -> Result<()> {
        use dnf_protocol::peer::StationaryObjectPacket;
        let (pvf, _, mut battle, group) = fixture()?;
        battle.install_control(11, Some(group), 0);
        let m = &mut battle.monsters[0];
        m.set_master(Some(11), 0);
        let pos = m.position();
        let bounds = crate::collision::CollisionBox::from_bounds([200,60,30,11,10,10]);
        let owner = [0x111, 22];
        let mut shooter = actor(&pvf, 22, pos)?;
        let mut mirror = actor(&pvf, 22, pos)?;
        let mut host = actor(&pvf, 11, pos)?;
        let effect = dnf_pvf::equipment::PassiveObjectEffect {
            index: 23008, level: 40, offset: [120,0,90], mode: 0, particle: "Straight.ptl".into(),
        };
        for (p, remote) in [(&mut shooter, false), (&mut mirror, true)] {
            p.runtime.controlling = !remote;
            p.objects.install_scene(owner, false, Arc::from([]));
            p.objects.create_equipment_particle(&pvf, &effect, pos, true, 0, Some((owner,0xf001)))?;
            p.objects.take_messages();
            p.objects.install_scene(owner, remote, Arc::from([]));
            p.runtime.attributes.weapon_attack[1].base = 321;
            p.refresh_attributes()?;
            let source = p.objects.instances[0].local_identity();
            let hit = crate::global::network::SendHitObjectPacketWithNoStuck(
                p,
                source,
                m.identity(),
                bounds,
            );
            assert!(m.receive_attack(p, &hit, remote, &battle.rules, &mut battle.effects, None)?);
            assert_eq!(p.objects.instances.len(), 1);
        }
        let mut messages = vec![];
        mirror.objects.send_contact_children(11, 0xf000, &mut host.objects, 0, &mut messages)?;
        assert_eq!(messages.len(), 1);
        let packet = StationaryObjectPacket::<4>::decode_body(&messages[0].body)?;
        assert_eq!((packet.owner, packet.index, packet.parameter), (Some(owner),23016,0));
        assert_eq!(packet.identity[0], 0xf000);
        assert_eq!(packet.position, [205,65,35]);
        assert_eq!(packet.data, [60,0,0,0]);
        assert!(!shooter.objects.receive_contact_child(22, &packet, 0)?);
        let mut forged = packet.clone();
        forged.data[2] = 1;
        assert!(!shooter.objects.receive_contact_child(11, &forged, 0)?);
        assert!(shooter.objects.receive_contact_child(11, &packet, 0)?);
        assert!(!shooter.objects.receive_contact_child(11, &packet, 0)?);
        for p in [&shooter, &mirror] {
            let o = &p.objects.instances[1];
            assert_eq!(o.body_scale(), 60. * 0.01);
            assert!(o.attack.as_ref().unwrap().weapon_damage_apply);
            assert_eq!(AttackerDamageProperties::from_attack_source(&p.runtime, Some(o))?.weapon_attack[1], 321.);
        }
        // 同一控制端使用本机分配的编号。STUCK 不登记爆炸，成功后 +894 保证后续目标不会重发。
        for stuck in [true, false] {
            shooter.objects.create_equipment_particle(&pvf, &effect, pos, true, 0, Some((owner,0xf001)))?;
            shooter.objects.take_messages();
            let i = shooter.objects.instances.len() - 1;
            let source = shooter.objects.instances[i].local_identity();
            let hit = crate::global::network::SendHitObjectPacket(
                &mut shooter,
                source,
                m.identity(),
                bounds,
                stuck,
            );
            m.set_master(Some(22), 0);
            assert!(m.receive_attack(&mut shooter, &hit, true, &battle.rules, &mut battle.effects, None)?);
            if !stuck {
                shooter.objects.contact_creation(i, &bounds, Some(22), true, 0)?;
            }
            let requests = shooter.objects.take_messages();
            assert_eq!(requests.len(), usize::from(!stuck));
            if !stuck {
                let p = StationaryObjectPacket::<4>::decode_body(&requests[0].body)?;
                assert_eq!(p.identity[0], 0xf001);
                assert_eq!(p.data, packet.data);
            }
        }
        Ok(())
    }

    /// 两株藤蔓命中同一怪物，验证控制端和回放端都直接束缚，第二株离场不能解除第一株。
    #[test]
    fn equipment_object_vine() -> Result<()> {
        use crate::{character::active_status::ActiveStatus, passive_object::ObjectDefinition};
        let (pvf, _, mut battle, group) = fixture()?;
        battle.install_control(11, Some(group), 0);
        let mut p = actor(&pvf, 11, [180, 60, 0])?;
        let m = &mut battle.monsters[0];
        m.hp = 100000;
        let pos = m.position();
        p.objects.install_scene([0x111, 11], false, Arc::from([m.object_candidate().unwrap()]));
        let def = Arc::new(ObjectDefinition::load(&pvf, 1030)?);
        let bounds = crate::collision::CollisionBox::from_bounds([200, 60, 30, 10, 10, 10]);
        for (id, stuck, control) in [(16, true, true), (17, false, false), (18, false, true)] {
            p.objects
                .create_stationary(def.clone(), pos, true, 1, 0, (0xf001, Some(id)))?;
            let hit = crate::global::network::SendHitObjectPacket(
                &mut p,
                [0xf001, id],
                m.identity(),
                bounds,
                stuck,
            );
            assert!(m.receive_attack(
                &mut p,
                &hit,
                control,
                &battle.rules,
                &mut battle.effects,
                None
            )?);
            assert_eq!(m.status_kinds().contains(&ActiveStatus::Hold), !stuck);
        }
        let mut bindings = vec![];
        p.objects.collect_vine_bindings(&mut bindings);
        assert_eq!(bindings.len(), 2);
        for id in [18,17] {
            p.objects.instances.iter_mut().find(|o| o.peer_id == Some([0xf001,id])).unwrap().destroy()?;
            p.objects.advance(1, pos, true)?;
            bindings.clear();
            p.objects.collect_vine_bindings(&mut bindings);
            for b in bindings.iter().copied() {
                m.apply_vine(b, &p.runtime.resources.statuses, 1)?;
                assert_eq!(m.status_kinds().contains(&ActiveStatus::Hold), id == 18);
            }
        }
        assert!(!m.status_kinds().contains(&ActiveStatus::Hold));
        Ok(())
    }

    /// 4AA888 只检查创建来源和当次 ATK。同一物件模板的装备版、普通版和无伤害版分别验证。
    #[test]
    fn equipment_object_attack_success() -> Result<()> {
        use crate::character::equipment_effects::EventContext;
        use crate::passive_object::ObjectDefinition;
        let (pvf, _, battle, _) = fixture()?;
        let mut player = actor(&pvf, 22, [180, 60, 0])?;
        player.runtime.controlling = true;
        let owner = player.runtime.network_identity.unwrap();
        player.objects.install_scene(owner, false, Arc::from([]));
        let m = &battle.monsters[0];
        let def = Arc::new(ObjectDefinition::load(&pvf, 48076)?);
        player.objects.create_equipment_stationary(def.clone(), m.position(), true, 1, 0, None)?;
        player.objects.create_stationary(def, m.position(), true, 1, 0, (0xf001, None))?;
        for (i, o) in player.objects.instances.iter().enumerate() {
            let packet = HitPacket {
                attacker: o.local_identity(), target: m.identity(), stuck: false, random_seed: 0,
                contact_x_bits: 0, contact_remaining: [0; 5],
            };
            let attack = o.attack.as_ref().unwrap();
            assert!(attack.has_damage());
            let test = |a| EventContext::from_attack_hit(&player, Some(o), a, &packet);
            assert_eq!(test(attack).is_some(), i == 1);
            let mut empty = attack.clone();
            empty.weapon_damage_apply = false;
            empty.damage = 0.;
            empty.absolute_damage = 0;
            assert!(test(&empty).is_none());
        }
        Ok(())
    }

    /// 两个独立物件只在同一帧覆盖哥布林。分别使用创建时的武器资料和自己的命中历史。
    #[test]
    fn equipment_object_simultaneous() -> Result<()> {
        use crate::passive_object::ObjectDefinition;
        let (pvf, room, mut battle, group) = fixture()?;
        battle.install_control(22, Some(group), 0);
        let mut p = actor(&pvf, 22, [180, 60, 0])?;
        let other = actor(&pvf, 11, [400, 60, 0])?;
        p.runtime.controlling = true;
        p.objects.install_scene([0x111, 22], false, Arc::from([]));
        let pos = battle.monsters[0].position();
        let before = battle.monsters[0].hp;
        let def = Arc::new(ObjectDefinition::load(&pvf, 48076)?);
        for (id, power) in [(17, 125), (18, 400)] {
            p.runtime.attributes.weapon_attack[0].base = power;
            p.refresh_attributes()?;
            p.objects.create_equipment_stationary(def.clone(), pos, true, 1, 0, Some((0xf001, Some(id))))?;
            let o = p.objects.instances.last_mut().unwrap();
            // 隔离动画时序和贯穿，只覆盖一次真实地图碰撞与 13 收发。
            o.body_target = Some(1);
            o.body_boxes = vec![[-100,-100,0,200,200,200]];
            o.piercing_power = None;
            o.attack_enabled = true;
        }
        battle.update(&mut p, &room.collision, 0, &[&other])?;
        let ids = battle.hits.iter().map(|h| h.attacker).collect::<Vec<_>>();
        assert_eq!(ids, [[0xf001, 17], [0xf001, 18]]);
        assert_eq!(battle.monsters[0].hp, before);
        assert!(battle.equipment_hits.is_empty());
        for (o, power) in p.objects.instances.iter().zip([125., 400.]) {
            assert_eq!(AttackerDamageProperties::from_attack_source(&p.runtime, Some(o))?.weapon_attack[0], power);
            assert!(o.history.objects.contains(&battle.monsters[0].hit_key()));
        }
        battle.hits.clear();
        battle.update(&mut p, &room.collision, 1, &[&other])?;
        assert!(battle.hits.is_empty());
        Ok(())
    }

    /// 4AA360 的父对象副本不受下一次穿戴刷新影响，4FD290 仍取拥有者当前暴击率。
    #[test]
    fn equipment_object_inheritance() -> Result<()> {
        use crate::passive_object::{ObjectDefinition, ObjectSpawn};
        use crate::action::Key;
        let (pvf, _, battle, _) = fixture()?;
        let point = [180, 60, 0];
        let mut player = actor(&pvf, 11, point)?;
        let owner = [0x111, 11];
        player.objects.install_scene(owner, false, Arc::from([]));
        let def = Arc::new(ObjectDefinition::load(&pvf, 5000)?);
        use crate::character::equipment_effects::StatusProjection;
        let mut projection = StatusProjection::default();
        player.runtime.attributes.weapon_attack[0].base = 125;
        player.runtime.attributes.armor_ignore_attack = [21, 32];
        projection.sync(&mut player.runtime.attributes, vec![
            crate::global::status::CreateChangeStatus(6, true, 15.9),
            crate::global::status::CreateChangeStatus(7, true, -3.9),
            crate::global::status::CreateChangeStatus(7, false, 80.),
        ])?;
        player.refresh_attributes()?;
        let first = player.objects.create_stationary(def.clone(), point, true, 0, 0, (0xf000, Some(17)))?;
        projection.sync(&mut player.runtime.attributes, vec![])?;
        player.runtime.attributes.weapon_attack[0].base = 400;
        player.runtime.attributes.armor_ignore_attack = [42, 63];
        player.runtime.attributes.critical_hit[0] = 11.;
        player.refresh_attributes()?;
        player.objects.stationary_with_binding(ObjectSpawn {
            definition: def.clone(), level: 0, master: Some(Key::Passive(Some(owner), first)),
        }, point, true, 1, None)?;
        player.objects.create_stationary(def, point, true, 0, 2, (0xf000, Some(19)))?;
        let mut damages = Vec::new();
        for (i, o) in player.objects.instances.iter().enumerate() {
            let a = AttackerDamageProperties::from_attack_source(&player.runtime, Some(o))?;
            assert_eq!(a.weapon_attack[0], if i < 2 {125.} else {400.});
            assert_eq!(a.attack_bonus_percent, if i < 2 {[15., -3.]} else {[0.; 2]});
            assert_eq!(a.armor_ignore_attack, if i < 2 {[21, 32]} else {[42, 63]});
            assert_eq!(a.critical_hit[0], 11.);
            assert_eq!(a.object_flags, o.object_flags());
            assert_eq!(a.attribute_source_flags, player.runtime.queue.object_flags);
            let damage = DamageCalculationInput {
                attack: AttackInfo { damage: 100., weapon_damage_apply: true, ..Default::default() },
                attacker: a,
                defender: battle.monsters[0].defense_values(),
                event: DamageEvent::initial_character(0, 100, false, false),
                rules: battle.rules.clone(),
            }.calculate(&mut InitialEnvironment)?;
            damages.push(damage.damage);
        }
        assert_eq!(player.objects.instances.len(), 3);
        assert_eq!(damages[0], damages[1]);
        assert!(damages[0] > 0 && damages[2] > damages[0], "{damages:?}");
        Ok(())
    }

    /// 装备创建的 OBJ 62001 的原 ACT 在 0、5、10、15 帧生成 8746、8749，逐包核对直系归属和继承。
    #[test]
    fn equipment_object_inheritance_act() -> Result<()> {
        use crate::{particle_scene::ParticleScene, passive_object::ObjectDefinition};
        use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, DO_BEHAVIOR, BehaviorPacket, ParticleMovement, PassiveObjectPacket};
        let (pvf, _, _, _) = fixture()?;
        let pos = [480, 180, 0];
        let owner = [0x111, 11];
        let mut local = actor(&pvf, 11, pos)?;
        let mut remote = actor(&pvf, 11, pos)?;
        let mut particles = ParticleScene::default();
        let def = Arc::new(ObjectDefinition::load(&pvf, 62001)?);
        for (p, mirror) in [(&mut local, false), (&mut remote, true)] {
            p.objects.install_scene(owner, mirror, Arc::from([]));
            p.runtime.attributes.weapon_attack[0].base = 125;
            p.refresh_attributes()?;
            p.objects.create_stationary(def.clone(), pos, true, 0, 0, (0xf000, Some(17)))?;
            p.runtime.attributes.weapon_attack[0].base = 400;
            p.refresh_attributes()?;
        }
        let mut spawned = Vec::new();
        for now in (0..5000).step_by(16) {
            local.objects.advance(now, pos, true)?;
            remote.objects.advance(now, pos, true)?;
            particles.advance(&pvf, &mut local.objects, now)?;
            for msg in local.objects.take_messages() {
                if msg.opcode == DO_BEHAVIOR {
                    remote.objects.receive_behavior(&BehaviorPacket::decode_body(&msg.body)?, now)?;
                    continue;
                }
                if msg.opcode != CREATE_PASSIVE_OBJECT { continue; }
                let p = PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
                assert_eq!(p.owner, [0xf000, 17]);
                assert!(remote.objects.receive_moving_child(&pvf, &p, now)?, "frame {now} {}", p.index);
                assert!(!remote.objects.receive_moving_child(&pvf, &p, now)?);
                for character in [&local, &remote] {
                    let child = character.objects.instances.iter().find(|o| o.peer_id == Some(p.identity)).unwrap();
                    let a = AttackerDamageProperties::from_attack_source(&character.runtime, Some(child))?;
                    assert_eq!(a.weapon_attack[0], 125.);
                }
                spawned.push(p.index);
            }
        }
        assert_eq!(spawned.iter().filter(|&&id| id == 8746).count(), 6, "{spawned:?}");
        assert_eq!(spawned.iter().filter(|&&id| id == 8749).count(), 4, "{spawned:?}");
        Ok(())
    }

    /// 62001 已经发出 ACT 后强制退场，模拟两次更新之间才收到子对象 15。
    #[test]
    fn equipment_object_inheritance_removed() -> Result<()> {
        use crate::{particle_scene::ParticleScene, passive_object::ObjectDefinition};
        use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, DO_BEHAVIOR, BehaviorPacket, ParticleMovement, PassiveObjectPacket};
        let (pvf, _, _, _) = fixture()?;
        let pos = [480, 180, 0];
        let owner = [0x111, 11];
        let mut local = actor(&pvf, 11, pos)?;
        let mut remote = actor(&pvf, 11, pos)?;
        let def = Arc::new(ObjectDefinition::load(&pvf, 62001)?);
        for (p, mirror) in [(&mut local,false),(&mut remote,true)] {
            p.objects.install_scene(owner,mirror,Arc::from([]));
            p.runtime.attributes.weapon_attack[0].base=125;
            p.refresh_attributes()?;
            p.objects.create_stationary(def.clone(),pos,true,0,0,(0xf000,Some(17)))?;
            p.runtime.attributes.weapon_attack[0].base=400;
            p.refresh_attributes()?;
            p.objects.advance(0,pos,true)?;
        }
        for msg in local.objects.take_messages() {
            if msg.opcode==DO_BEHAVIOR {
                remote.objects.receive_behavior(&BehaviorPacket::decode_body(&msg.body)?,0)?;
            }
        }
        local.objects.instances[0].destroy()?;
        remote.objects.receive_destroy([0xf000,17])?;
        for p in [&mut local,&mut remote] {
            p.objects.advance(1,pos,true)?;
            assert!(p.objects.instances.is_empty());
        }
        ParticleScene::default().advance(&pvf,&mut local.objects,1)?;
        let mut children=0;
        for msg in local.objects.take_messages() {
            if msg.opcode!=CREATE_PASSIVE_OBJECT {continue;}
            let p=PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
            assert!(remote.objects.receive_moving_child(&pvf,&p,1)?);
            assert!(!remote.objects.receive_moving_child(&pvf,&p,1)?);
            for character in [&local,&remote] {
                let o=character.objects.instances.iter().find(|o|o.peer_id==Some(p.identity)).unwrap();
                let values=AttackerDamageProperties::from_attack_source(&character.runtime,Some(o))?;
                assert_eq!(values.weapon_attack[0],125.);
            }
            children+=1;
        }
        assert!(children>0);
        Ok(())
    }

    /// 22120 的 8063 从原始待机动作感知附近角色，等待后通过 attack.act 的第六帧生成 8036。
    #[test]
    fn equipment_object_inheritance_cypher() -> Result<()> {
        use crate::{action::{Candidate,Key,Kind},particle_scene::ParticleScene,passive_object::ObjectDefinition};
        use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, DO_BEHAVIOR, BehaviorPacket, StationaryObjectPacket};
        let (pvf,_,_,_)=fixture()?;
        let pos=[480,180,0];
        let owner=[0x111,11];
        let mut local=actor(&pvf,11,pos)?;
        let mut remote=actor(&pvf,11,pos)?;
        let mut particles=ParticleScene::default();
        let def=Arc::new(ObjectDefinition::load(&pvf,8063)?);
        let candidate=Candidate{
            key:Key::Character(owner),network:Some(owner),kind:Kind::Character(0),team:Some(0),
            position:pos,right:true,level:55,hp:Some(100),max:Some(100),mp:None,alive:true,
            confused:false,master:None,ai_target:None,attack:None,velocity:None,
        };
        for (p,mirror) in [(&mut local,false),(&mut remote,true)] {
            p.objects.install_scene(owner,mirror,Arc::from([candidate]));
            p.runtime.attributes.weapon_attack[0].base=125;
            p.refresh_attributes()?;
            p.objects.create_stationary(def.clone(),pos,true,0,0,(0xf000,Some(17)))?;
            p.runtime.attributes.weapon_attack[0].base=400;
            p.refresh_attributes()?;
        }
        let mut states=Vec::new();
        let mut children=Vec::new();
        for now in (0..14500).step_by(16) {
            local.objects.advance(now,pos,true)?;
            remote.objects.advance(now,pos,true)?;
            particles.advance(&pvf,&mut local.objects,now)?;
            for msg in local.objects.take_messages() {
                match msg.opcode {
                    DO_BEHAVIOR=>remote.objects.receive_behavior(&BehaviorPacket::decode_body(&msg.body)?,now)?,
                    SET_STATE=>{
                        let state=SetStatePacket::decode_body(&msg.body)?;
                        states.push(state.state);
                        remote.objects.receive_object_state(&state,now)?;
                    }
                    CREATE_PASSIVE_OBJECT=>{
                        let p=StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                        assert_eq!((p.owner,p.index,p.parameter),(Some([0xf000,17]),8036,45));
                        assert!(remote.objects.receive_child(&pvf,&p,now)?);
                        assert!(!remote.objects.receive_child(&pvf,&p,now)?);
                        for character in [&local,&remote] {
                            let child=character.objects.instances.iter().find(|o|o.peer_id==Some(p.identity)).unwrap();
                            assert!(child.homing);
                            assert_eq!(AttackerDamageProperties::from_attack_source(&character.runtime,Some(child))?.weapon_attack[0],125.);
                        }
                        children.push((now,p.identity));
                    }
                    _=>{}
                }
            }
            if children.len()>=2 {break;}
        }
        assert_eq!(children.len(),2,"states={states:?} children={children:?}");
        assert!(children[1].0-children[0].0>=4000);
        assert_ne!(children[0].1,children[1].1);
        assert!(!local.objects.instances.iter().any(|o|o.peer_id==Some(children[0].1)));
        Ok(())
    }

    /// 20132 的十五种额外召唤。两端都必须经 15、16 成为可战斗对象，拒绝错阵和重放。
    #[test]
    fn equipment_summon_mage() -> Result<()> {
        use crate::character::equipment_effects::{attack::{AttackInstances, SUMMON_SKILLS}, summon::Summons};
        use dnf_protocol::{peer::{SummonActorPacket, SummonCircleData}, player::EquippedItem};
        let (pvf, room, mut host, group) = fixture()?;
        let (_, _, mut peer, _) = fixture()?;
        let catalog = dnf_pvf::equipment::Catalog::load_runtime(&pvf)?;
        let rules = crate::character::equipment::EquipmentRules::load(&pvf)?;
        let owner = [0x111, 11];
        let mut local = PlayerCharacter::load_job(&pvf, 3, [180., 180., 0.], 0, 0, 60, 2)?;
        local.runtime.network_identity = Some(owner);
        local.install_skills(&pvf, &SUMMON_SKILLS.map(|id| [id as u8, 1]))?;
        let mut other = actor(&pvf, 22, [500, 180, 0])?;
        host.install_control(11, Some(group), 0);
        peer.install_control(22, Some(group), 0);
        let mut equipped = AttackInstances::default();
        equipped.install(&catalog, &[EquippedItem {
            slot: 16, id: 20132, additional: 0, attribute: 0, durability: 1,
            look: 0, enchant: 0, enhance_type: 0, enhance_value: 0, avatar_sockets: vec![],
        }], 0)?;
        let mut pending = Summons::default();
        let mut remote = Summons::default();
        for id in SUMMON_SKILLS {
            assert!(equipped.summon_skill(3, id, || 0));
            let (req, options) = equipped.extra_summon(&mut local, Some(id), None)
                .with_context(||format!("skill {id}"))?;
            assert!(pending.create_at(&pvf, req, 0, 0, true)?);
            pending.0.last_mut().unwrap().bind_equipment(0xf000, false, options, [130, 120])?;
        }
        for now in [0, 5000, 5016] {
            pending.advance(now, &[owner])?;
            remote.advance(now, &[owner])?;
            for msg in pending.publish(&mut local.objects, &[owner, [0x111, 22]], now)? {
                match msg.opcode {
                    dnf_protocol::peer::CREATE_PASSIVE_OBJECT => {
                        let (p, data) = SummonCircleData::decode(&msg.body)?;
                        for (parameter, accepted) in [(1, false), (0, true), (0, false)] {
                            let (req, options) = equipped.extra_summon(&mut local, None, Some(data)).unwrap();
                            let mut packet = p.clone();
                            packet.parameter = parameter;
                            assert_eq!(remote.receive_skill_circle(&pvf, req, options, [130, 120],
                                &packet, data, 0, now)?, accepted);
                        }
                    }
                    dnf_protocol::peer::DESTROY_OBJECT => {
                        let id = dnf_protocol::peer::DestroyObjectPacket::decode_body(&msg.body)?.0;
                        assert!(remote.remove_circle(owner, id));
                    }
                    _ => {
                        let p = SummonActorPacket::decode(msg.opcode, &msg.body)?;
                        assert!(remote.receive_creation(&pvf, owner, p, now)?);
                        assert!(!remote.receive_creation(&pvf, owner, p, now)?);
                    }
                }
            }
            for (battle, list, player) in [(&mut host, &mut pending, &mut local), (&mut peer, &mut remote, &mut other)] {
                battle.install_equipment_summons(&pvf, &room.collision, &room, &catalog, &rules, list, &[], player, now)?;
            }
        }
        assert_eq!(remote.0.len(), SUMMON_SKILLS.len());
        assert!(remote.0.iter().all(|s|s.in_battle));
        assert_eq!(host.monsters.len(), SUMMON_SKILLS.len()+1);
        assert_eq!(host.monsters.len(), peer.monsters.len());
        for (a,b) in host.monsters.iter().zip(&peer.monsters).skip(1) {
            assert_eq!((a.identity(),a.source(),a.hp),(b.identity(),Some(owner),b.hp));
            assert!(a.hp>0);
        }
        Ok(())
    }

    /// 14897 和 26116 的真实召唤参数。回放召唤阵、MOB 与 APC，检查重复包、来源、控制端和回收。
    #[test]
    fn equipment_summon_party() -> Result<()> {
        use crate::character::equipment_effects::summon::{Summons, SummonRequest};
        use dnf_pvf::summon::Kind;
        use dnf_protocol::peer::{SummonActorPacket, SummonOptions, SummonCircleData};
        let (pvf, room, mut host, group) = fixture()?;
        let (_, _, mut peer, _) = fixture()?;
        let catalog = dnf_pvf::equipment::Catalog::load_runtime(&pvf)?;
        let rules = crate::character::equipment::EquipmentRules::load(&pvf)?;
        let mut local = actor(&pvf, 11, [180, 180, 0])?;
        let mut other = actor(&pvf, 22, [500, 180, 0])?;
        let owner = [0x111, 11];
        host.install_control(11, Some(group), 0);
        peer.install_control(22, Some(group), 0);
        let mut pending = Summons::default();
        let mut remote = Summons::default();
        for (kind, index, level, duration) in [
            (Kind::Monster, 1000, 50, 60000), (Kind::Apc, 20405, 55, 30000)
        ] {
            for (list, replica) in [(&mut pending, false), (&mut remote, true)] {
                assert!(list.create(&pvf, SummonRequest {
                    owner, target: [180, 180, 0], right: true, kind, index, level, duration, limit: 1,
                }, 0)?);
                list.0.last_mut().unwrap().bind_equipment(0xf000, replica,
                    SummonOptions::equipment(duration), [130, 120])?;
            }
        }
        for now in [0, 5000, 5016] {
            pending.advance(now, &[owner])?;
            remote.advance(now, &[owner])?;
            for msg in pending.publish(&mut local.objects, &[owner, [0x111, 22]], now)? {
                match msg.opcode {
                    dnf_protocol::peer::CREATE_PASSIVE_OBJECT => {
                        let (p, data) = SummonCircleData::decode(&msg.body)?;
                        assert!(remote.receive_circle(owner, &p, data)?);
                    }
                    dnf_protocol::peer::DESTROY_OBJECT => {
                        let id = dnf_protocol::peer::DestroyObjectPacket::decode_body(&msg.body)?.0;
                        assert!(remote.remove_circle(owner, id));
                    }
                    _ => {
                        let p = SummonActorPacket::decode(msg.opcode, &msg.body)?;
                        let mut altered = p;
                        altered.stat = p.stat.wrapping_add(1);
                        assert!(!remote.receive_creation(&pvf, owner, altered, now)?);
                        assert!(remote.receive_creation(&pvf, owner, p, now)?);
                        assert!(!remote.receive_creation(&pvf, owner, p, now)?);
                    }
                }
            }
            for (battle, list, player) in [(&mut host, &mut pending, &mut local), (&mut peer, &mut remote, &mut other)] {
                battle.install_equipment_summons(&pvf, &room.collision, &room, &catalog, &rules, list, &[], player, now)?;
            }
        }
        for battle in [&host, &peer] {
            assert_eq!(battle.monsters.len(), 2);
            assert_eq!(battle.apcs.len(), 1);
            let m = &battle.monsters[1];
            assert_eq!(m.source(), Some(owner));
            assert_eq!(m.inherited(), Some(130));
            assert_eq!(m.team(), 0);
            assert!(m.hp > 0);
            let a = &battle.apcs[0];
            assert_eq!(a.master, Some(11));
            assert_eq!(a.player.runtime.controlling, battle.local_actor() == 11);
            assert!(a.player.runtime.hp.value > 0 && !a.hostile());
            assert!(!a.summon_finished(true, 29999));
            assert!(a.summon_finished(true, 30000));
            assert!(a.summon_finished(false, 1));
        }
        assert_eq!(host.monsters[1].identity(), peer.monsters[1].identity());
        assert_eq!(host.apcs[0].identity(), peer.apcs[0].identity());
        assert!(host.update(&mut local, &room.collision, 5032, &[&other])?.is_empty());
        // 远端时钟越过持续时间也不能自行销毁 APC。由控制端发起 05，再等待 17。
        remote.advance(30000, &[owner])?;
        peer.install_equipment_summons(
            &pvf, &room.collision, &room, &catalog, &rules, &mut remote, &[], &mut other, 30000,
        )?;
        assert!(!peer.retired_equipment_apc(0));
        assert!(!peer.apcs[0].unsummoning());
        host.apcs[0].player.runtime.action.state = CharacterState::Standing;
        host.install_equipment_summons(
            &pvf, &room.collision, &room, &catalog, &rules, &mut pending, &[], &mut local, 30000,
        )?;
        let id = peer.apcs[0].identity();
        let state = host.apcs[0].outgoing.iter().find(|p| p.opcode == SET_STATE
            && SetStatePacket::decode_body(&p.body).is_ok_and(|s| s.state == Apc::UNSUMMON_STATE))
            .context("missing APC exit")?;
        for first in [true, false] {
            let packet = ObjectMessage::decode(state, [0;2], owner, |_|None)?.unwrap();
            assert_eq!(peer.receive_object(11, packet, &room.collision)?, first);
        }
        assert!(peer.apcs[0].unsummoning());
        assert!(!peer.apcs[0].player.runtime.hit_enabled);
        for (time, alpha) in [(30299, 255), (30575, 127), (30849, 0)] {
            host.install_equipment_summons(
                &pvf, &room.collision, &room, &catalog, &rules, &mut pending, &[], &mut local, time,
            )?;
            assert_eq!(host.apcs[0].player.effects.equipment_alpha, Some(alpha));
            assert!(!host.retired_equipment_apc(0));
        }
        host.install_equipment_summons(
            &pvf, &room.collision, &room, &catalog, &rules, &mut pending, &[], &mut local, 30850,
        )?;
        assert!(host.retired_equipment_apc(0));
        let remove = host.summons.removed.last().context("missing APC destruction")?;
        assert_eq!(remove, &ObjectMessage::Destroy(id).message()?);
        assert!(!peer.receive_object(22, ObjectMessage::Destroy(id), &room.collision)?);
        assert!(peer.receive_object(11, ObjectMessage::Destroy(id), &room.collision)?);
        assert!(!peer.receive_object(11, ObjectMessage::Destroy(id), &room.collision)?);
        peer.install_equipment_summons(
            &pvf, &room.collision, &room, &catalog, &rules, &mut remote, &[], &mut other, 30850,
        )?;
        assert!(peer.retired_equipment_apc(0));
        assert_eq!(remote.0.len(), 1);
        assert_eq!(remote.0[0].network, Some(peer.monsters[1].identity()));
        // 10442 整套效果召唤哥布林。移开角色本体，用普通 MOB 攻击框打中地图怪物。
        for right in [false, true] {
            let (_, _, mut solo, _) = fixture()?;
            solo.install_control(11, None, 0);
            let mut solo_owner = actor(&pvf, 11, [400, 180, 0])?;
            let mut list = Summons::default();
            list.create(&pvf, SummonRequest {
                owner, target: [400, 180, 0], right: true, kind: Kind::Monster,
                index: 1, level: 10, duration: 60000, limit: 1,
            }, 0)?;
            list.0[0].bind_equipment(0xf000, false, SummonOptions::equipment(60000), [130, 120])?;
            list.advance(5000, &[owner])?;
            list.publish(&mut solo_owner.objects, &[owner], 5000)?;
            solo.install_equipment_summons(&pvf, &room.collision, &room, &catalog, &rules, &mut list, &[], &mut solo_owner, 5000)?;
            solo.monsters[0].position = [540., 180., 0.];
            solo.monsters[0].right = right;
            solo.monsters[0].hp = 1;
            let mut kills = Vec::new();
            for now in (5000..15000).step_by(16) {
                solo_owner.runtime.resources.now_ms = now;
                kills.extend(solo.update(&mut solo_owner, &room.collision, now, &[])?);
                assert!(solo.monsters[0].position()[0] > solo.monsters[1].position()[0],
                        "目标朝右={right}，时间={now}");
                if !kills.is_empty() { break; }
            }
            assert_eq!(kills.len(), 1);
            assert_eq!((kills[0].0.monster_unique_id, kills[0].1), (10000, 11));
            assert!(!solo.monsters[1].is_map_monster());
        }
        Ok(())
    }

    /// 对照 578320 的对象范围和 5B1820 的来源去重，验证同队 MOB、无道具 APC 及敌方。
    #[test]
    fn equipment_summon_auras() -> Result<()> {
        use crate::character::equipment_effects::{AuraActor, CNRDAuraModule, EquipmentEffects};
        use dnf_pvf::summon::{Kind, SummonDocument};
        let (pvf, room, mut battle, _) = fixture()?;
        let catalog = dnf_pvf::equipment::Catalog::load_runtime(&pvf)?;
        let rules = crate::character::equipment::EquipmentRules::load(&pvf)?;
        battle.install_control(11, None, 0);
        let pos = [480, 180, 0];
        let mut owner = actor(&pvf, 11, pos)?;
        let packet = SummonActorPacket {
            source: [0x111, 11], identity: [0x111, 29000], index: 20405, team: 0,
            level: 55, right: true, position: pos.map(|v| v as i16), stat: 120,
            options: SummonOptions::equipment(30000), actor: SummonActor::Apc,
        };
        let script = SummonDocument::load(&pvf, Kind::Apc, u32::from(packet.index))?;
        let apc = Apc::from_summon(&pvf, &catalog, &rules, &room, &script.path, packet, 0)?;
        let strength = apc.player.runtime.attributes.integer("[physical attack]")?;
        battle.apcs.push(apc);
        battle.summon(&pvf, &room.collision, &mut owner, native_summon()?, 0)?;
        for m in &mut battle.monsters { m.position = pos.map(|v| v as f32); }
        {
            use crate::character::active_status::{ActiveStatus, ActiveStatusSource};
            let a = &mut battle.apcs[0];
            let m = &battle.monsters[1];
            let source = ActiveStatusSource::character(&owner.runtime)?;
            assert!(a.sees([1179, 180, 0]) && !a.sees([1180, 180, 0]));
            assert!(a.player.runtime.set_active_status(ActiveStatus::Blind, 1, 1000, &[50, 0], source)?);
            assert!(a.sees([493, 180, 0]) && !a.sees([494, 180, 0]));
            a.player.runtime.remove_active_status(ActiveStatus::Blind, false)?;
            assert!(a.sees([495, 180, 0]));
            assert!(!m.enemy_of_character(&a.player, a.team));
            assert!(a.player.runtime.set_active_status(ActiveStatus::Confuse, 1, 1000, &[1], source)?);
            assert!(m.enemy_of_character(&a.player, a.team));
            a.player.runtime.remove_active_status(ActiveStatus::Confuse, false)?;
            assert!(!m.enemy_of_character(&a.player, a.team));
        }
        let actor = AuraActor { identity: packet.source, position: pos, team: 0, excluded: false };
        let mut effects = EquipmentEffects::default();
        for item in [35032, 35032, 27037, 27623, 29928, 26203] {
            let aura = catalog.0[&item].parameters.as_ref().unwrap().ability.item_aura.clone()
                .with_context(|| format!("no aura on {item}"))?;
            effects.auras.push(CNRDAuraModule::new(aura, None, None));
        }
        let m = &mut battle.monsters[1];
        let def = m.defense_values();
        let hp = m.max_hp();
        let mp = m.max_mp();
        let original = m.attack_values().strength;
        m.equipment_stat(&effects.auras[2].aura.change, 2000, 0);
        let enemy = battle.monsters[0].attack_values().strength;
        for (now, delta, inside) in [(0, 300, true), (499, 301, true), (500, 301, false), (1000, 0, true), (1001, 0, false)] {
            let mut actors = vec![actor];
            battle.append_aura_actors(&mut actors);
            if now == 1001 { effects.auras.clear(); }
            effects.advance(now, AuraActor { position: [pos[0] + delta, pos[1], 0], ..actor }, &actors);
            battle.sync_equipment_auras(std::iter::once(&effects), &[])?;
            let n = i32::from(inside);
            let m = &battle.monsters[1];
            assert_eq!(battle.monsters[0].attack_values().strength, enemy);
            assert_eq!(m.attack_values().strength, original + 15. * n as f32);
            assert_eq!(m.max_hp(), hp + 150 * n);
            assert_eq!(m.max_mp(), mp + 200 * n);
            assert_eq!(m.defense_values().defense[0], def.defense[0] + 50 * (1 + n));
            assert_eq!(m.defense_values().elemental_resistance[2], def.elemental_resistance[2] + 20 * n);
            assert_eq!(battle.apcs[0].player.runtime.attributes.integer("[physical attack]")?, strength + 15 * n);
        }
        Ok(())
    }

    /// 26116 的按键由 AIC 自行选择，用两个房间实例回放 05、15 和物件状态。
    #[test]
    fn equipment_summon_apc_driver() -> Result<()> {
        use dnf_pvf::summon::{Kind, SummonDocument};
        use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, StationaryObjectPacket};
        let (pvf, room, mut battle, group) = fixture()?;
        let (_, _, mut peer, _) = fixture()?;
        let catalog = dnf_pvf::equipment::Catalog::load_runtime(&pvf)?;
        let rules = crate::character::equipment::EquipmentRules::load(&pvf)?;
        let mut owner = actor(&pvf, 11, [80, 180, 0])?;
        let other = actor(&pvf, 22, [90, 180, 0])?;
        let packet = SummonActorPacket {
            source: [0x111, 11], identity: [0x111, 29000], index: 20405, team: 0,
            level: 55, right: true, position: [480, 180, 0], stat: 120,
            options: SummonOptions::equipment(30000), actor: SummonActor::Apc,
        };
        let script = SummonDocument::load(&pvf, Kind::Apc, u32::from(packet.index))?;
        for (b,id) in [(&mut battle,11),(&mut peer,22)] {
            b.install_control(id,Some(group),0);
            let mut a = Apc::from_summon(&pvf, &catalog, &rules, &room, &script.path, packet, 0)?;
            a.setMaster(11,id);
            a.player.runtime.damage.clock=||0;
            b.apcs.push(a);
            let m=&mut b.monsters[0];
            m.position=[600.,180.,0.];
            m.hp=1;
            m.right=false;
        }
        let mut states=Vec::new();
        let mut created=0;
        let mut deaths=Vec::new();
        let mut relayed=0;
        let mut lifted = false;
        for now in (0..10000).step_by(16) {
            owner.runtime.resources.now_ms=now;
            peer.apcs[0].player.runtime.resources.now_ms=now;
            deaths.extend(battle.update(&mut owner,&room.collision,now,&[&other])?);
            battle.create_apc_objects(&pvf,&room.collision,&mut owner,&[&other],now)?;
            let a=&mut battle.apcs[0];
            let code=a.player.runtime.action.state.native_code();
            if states.last()!=Some(&code){states.push(code);}
            for msg in std::mem::take(&mut a.outgoing) {
                if msg.opcode==CREATE_PASSIVE_OBJECT {
                    let p=StationaryObjectPacket::<6>::decode_body(&msg.body)?;
                    assert_eq!(p.index,24002);
                    assert_eq!(p.parameter,800);
                    assert_eq!(p.owner,Some(packet.identity));
                    assert!(!peer.receive_apc_skill_object(22,now,p.clone())?);
                    let mut bad=p.clone();
                    bad.data[2]^=1;
                    assert!(!peer.receive_apc_skill_object(11,now,bad)?);
                    assert!(peer.receive_apc_skill_object(11,now,p.clone())?);
                    assert!(!peer.receive_apc_skill_object(11,now,p)?);
                    created+=1;
                } else if msg.opcode==SET_STATE {
                    let state=SetStatePacket::decode_body(&msg.body)?;
                    assert!(peer.receive_object(11,ObjectMessage::State(state),&room.collision)?);
                }
            }
            for hit in std::mem::take(&mut battle.hits) {
                if a.owns(hit.attacker) {
                    assert_ne!(hit.attacker,packet.identity);
                    assert!(peer.receive_hit(&mut owner,hit.clone())?);
                    assert!(!peer.receive_hit(&mut owner,hit)?);
                    relayed+=1;
                }
            }
            lifted |= matches!(battle.monsters[0].state, State::Knockback(_));
            if !a.player.runtime.resources.motions.isCarryWeapon() && lifted && relayed == 1 {break;}
        }
        assert_eq!(created,1,"states={states:?} deaths={deaths:?}");
        for b in [&battle,&peer] {
            let a=&b.apcs[0];
            assert!(!a.player.runtime.resources.motions.isCarryWeapon(),"states={states:?}");
            assert_eq!(a.player.objects.object_auras().count(),1);
        }
        // 6B3992 产生 13，但 WillDriver.atk 没有 4700D0 的三个伤害来源。击杀由后续职业攻击验证。
        assert!(lifted && deaths.is_empty(), "states={states:?} deaths={deaths:?}");
        assert_eq!(relayed,1);
        for b in [&battle, &peer] {
            assert_eq!(b.monsters[0].hp, 1);
            assert!(b.monsters[0].killer.is_none());
            assert!(b.death_contributions(10000).is_empty());
        }
        let obj=&peer.apcs[0].player.objects.instances[0];
        let [x,y,_]=obj.position();
        assert!(obj.driver_contact([x+150,y,0]).is_some());
        assert!(obj.driver_contact([x+151,y,0]).is_none());
        assert!(obj.driver_contact([x,y,1]).is_none());
        let mut point=crate::character::equipment_effects::AuraActor{
            identity:packet.source,position:[x+400,y,0],team:0,excluded:false,
        };
        for (now,dx,inside) in [(2000,400,true),(2249,401,true),(2250,401,false)] {
            point.position[0]=x+dx;
            let changes=battle.object_aura_changes(now,&[point],std::iter::empty());
            assert_eq!(changes.len(),usize::from(inside));
        }
        // 第二段输入沿用 AIC 的实际技能槽。短按重放，长按在第三帧收回。
        let mut devices=crate::input::BindingInputContext::default();
        for (start,hold) in [(12000,false),(24000,true)] {
            let mut effects=0;
            let mut objects=0;
            for now in (start..start+900).step_by(10) {
                let p=&mut battle.apcs[0].player;
                let key=p.skill_environment.bindings.shortcuts[0];
                devices.primary.set_key(key,hold || now==start);
                let held=p.skill_environment.bindings.sample(&mut devices,&mut p.runtime,true);
                p.update(now,&held,Some(&room.collision))?;
                let mut out=Vec::new();
                p.apply_notifications(Some(&mut out))?;
                p.objects.publish_creations(0,&mut out)?;
                peer.apcs[0].player.runtime.resources.now_ms=now;
                for msg in out {
                    match msg.opcode {
                        SET_STATE=>{
                            let state=SetStatePacket::decode_body(&msg.body)?;
                            assert!(peer.receive_object(11,ObjectMessage::State(state),&room.collision)?);
                        }
                        dnf_protocol::peer::CHANGE_SKILL_EFFECT=>{
                            let effect=dnf_protocol::peer::SkillEffectPacket::<1>::decode_body(&msg.body)?;
                            assert_eq!(effect.data,[u8::from(hold)]);
                            assert!(peer.apcs[0].player.receive_skill_effect(effect)?);
                            assert!(!peer.apcs[0].player.receive_skill_effect(effect)?);
                            for side in [&battle, &peer] {
                                let runtime = &side.apcs[0].player.runtime;
                                let colors = &runtime.resources.weapon_colors;
                                assert_eq!(colors.len(), usize::from(hold));
                                if let Some(fade) = colors.last() {
                                    assert_eq!(fade.start, now);
                                    for (dt, alpha) in [(0,Some(0)),(250,Some(127)),(499,Some(254)),(500,None)] {
                                        assert_eq!(fade.alpha(now+dt, 0), alpha);
                                        assert_eq!(fade.render(now+dt, 0), None);
                                    }
                                    assert_eq!(runtime.common_skills.status_changes(now)
                                        .filter(|(_,_,skill)| *skill == Some(13)).count(), 0);
                                }
                            }
                            effects+=1;
                        }
                        CREATE_PASSIVE_OBJECT=>{
                            let q=StationaryObjectPacket::<6>::decode_body(&msg.body)?;
                            assert_eq!(q.data[0],1);
                            assert!(peer.receive_apc_skill_object(11,now,q)?);
                            objects+=1;
                        }
                        _=>{}
                    }
                }
            }
            assert_eq!((effects,objects),(1,usize::from(!hold)));
            for b in [&battle,&peer] {
                assert_eq!(!b.apcs[0].player.runtime.resources.motions.isCarryWeapon(),!hold);
                assert_eq!(b.apcs[0].player.objects.object_auras().count(),usize::from(!hold));
            }
        }
        Ok(())
    }

    /// 26116 的 20405 与洛兰实际怪物相互选敌。只有 APC 控制端受击，装备事件不转给玩家。
    #[test]
    fn equipment_summon_apc_encounter() -> Result<()> {
        // 先保持双方自由走位，再单独覆盖正面接触，不能把是否躲过前摇当成受击判定。
        summon_apc_encounter(false)?;
        summon_apc_encounter(true)
    }

    /// 自主交战时核对绕到身后的挥空，正面样本用原攻击帧驱动伤害、反击和退场。
    fn summon_apc_encounter(frontal: bool) -> Result<()> {
        use dnf_pvf::summon::{Kind, SummonDocument};
        let (pvf, room, mut battle, _) = fixture()?;
        let catalog = dnf_pvf::equipment::Catalog::load_runtime(&pvf)?;
        let rules = crate::character::equipment::EquipmentRules::load(&pvf)?;
        battle.install_control(11, None, 0);
        let mut owner = actor(&pvf, 11, [80, 180, 0])?;
        let packet = SummonActorPacket {
            source: [0x111, 11], identity: [0x111, 29000], index: 20405, team: 0,
            level: 55, right: true, position: [480, 180, 0], stat: 120,
            options: SummonOptions::equipment(30000), actor: SummonActor::Apc,
        };
        let script = SummonDocument::load(&pvf, Kind::Apc, u32::from(packet.index))?;
        let mut apc = Apc::from_summon(&pvf, &catalog, &rules, &room, &script.path, packet, 0)?;
        apc.setMaster(11, 11);
        apc.player.runtime.damage.clock = || 0;
        let hp = apc.player.runtime.hp.value;
        let player_hp = owner.runtime.hp.value;
        battle.apcs.push(apc);
        assert_eq!(battle.attack_owner(packet.identity), Some(packet.identity[1]));
        let m = &mut battle.monsters[0];
        // 5017A0 允许停步时转向。固定控制席的时钟和抽样，让 APC 在出招后才越过哥布林。
        owner.runtime.damage.clock = || 0;
        owner.runtime.damage.random.borrow_mut().seed = if frontal { 7 } else { 5 };
        // 849A7B 的取样会改变追击轨迹。825、830、835 均出现先向右出招，再被 APC 绕到左侧的过程。
        m.position = [if frontal { 675. } else { 830. }, 180., 0.];
        m.right = false;
        m.awake = true;
        // 让自主交战持续到实际命中，反击时再设置一击可击杀的生命值。
        m.hp = 100000;
        let mut attack_facing = None;
        let mut missed = false;
        let mut hits = false;
        let mut placed = false;
        let mut targeted = false;
        let mut counter = false;
        let mut deaths = Vec::new();
        for now in (0..30000).step_by(16) {
            owner.runtime.resources.now_ms = now;
            // 绕后样本先自由交战到出现真实挥空，再和正面样本一样对齐攻击框。后续每次命中仍由战斗判定。
            if (frontal || missed) && targeted && !placed
                && matches!(battle.monsters[0].state, State::Waiting | State::Moving)
            {
                placed = true;
                // 等实际选敌和意念驱动的击退结束，再按 ANI 的首个有效攻击框中心布置正面接触。
                let m = &mut battle.monsters[0];
                let [x, y, _] = battle.apcs[0].player.runtime.position();
                let (frame, bounds) = m.data.skills[0].motion.clip.frames.iter().enumerate()
                    .find_map(|(i, f)| f.attack_boxes.first().map(|b| (i, *b)))
                    .context("哥布林缺少攻击框")?;
                m.position = [(x + bounds[0] + bounds[3] / 2) as f32, y as f32, 0.];
                m.right = false;
                m.switch_at(State::Attack(0), now, Some(frame as i32))?;
            }
            deaths.extend(battle.update(&mut owner, &room.collision, now, &[])?);
            targeted |= battle.monsters[0].control.target == Some(crate::action::Key::Character(packet.identity));
            hits |= battle.apcs[0].player.runtime.hp.value < hp;
            let m = &battle.monsters[0];
            let apc = &battle.apcs[0].player;
            // 必须在同一次攻击中从正面越过出招者；起手就已经站在背后不算。
            if !matches!(m.state, State::Attack(_)) {
                attack_facing = None;
            } else if (apc.runtime.position()[0] > m.position()[0]) == m.right {
                attack_facing = Some(m.right);
            }
            if !frontal && !hits && targeted && attack_facing == Some(m.right)
                && (apc.runtime.position()[0] > m.position()[0]) != m.right
                && let Some(frame) = m.animation.current_frame()
                && !frame.attack_boxes.is_empty()
                && let Some(target) = apc.runtime.resources.motions.current_frame()
                && intersect_animation_boxes(
                    &frame.attack_boxes, m.position(), m.right, &target.damage_boxes,
                    apc.runtime.position(), apc.runtime.resources.facing == MovementDirection::Right,
                ).is_none()
            {
                missed = true;
            }
            // 单独验证受击恢复后的 KEY、职业攻击框和击杀。显式选择 AIC 第 3 条 choping.key。
            if hits && !counter && battle.apcs[0].player.runtime.action.state.native_code() == 0 {
                battle.monsters[0].hp=1;
                counter = battle.apcs[0].ai.select(3, now).is_some();
            }
            assert!(battle.equipment_hits.is_empty());
            if !deaths.is_empty() { break; }
        }
        let a = &battle.apcs[0];
        assert_eq!(owner.runtime.hp.value, player_hp);
        assert!(targeted, "monster did not target APC");
        if !frontal {
            // 挥空只限这一击。之后的正面重叠仍须受击并由 APC 反击。
            assert!(missed, "自主交战未出现绕后挥空");
        }
        assert!(placed, "未能进入正面接触，frontal={frontal}");
        assert!(hits && counter, "受击后未启动反击，frontal={frontal}");
        assert_eq!(deaths.len(), 1, "state={:?}, position={:?}, mob={:?}", a.player.runtime.action.state, a.player.runtime.position(), battle.monsters[0].position());
        assert_eq!(deaths[0].1, packet.identity[1]);
        // 击杀后让 APC 死亡。保留受击动作和死亡时钟，只在 5 到期后由控制端发送 17。
        let a = &mut battle.apcs[0];
        let start = a.player.runtime.resources.now_ms;
        a.player.runtime.hp.value = 0;
        a.player.runtime.hp.dead = true;
        assert!(!a.death_finished(start + 1000)?);
        a.player.runtime.enter_common_action(crate::character::action_entry::ActionEntryRequest {
            state: crate::character::state::CharacterState::Dead, arguments: vec![0],
            reset_state_timer: true, reset_body_motion: false,
        })?;
        let end = start + super::super::death::duration(a.player.runtime.attributes.integer("[hp max]")?, packet.identity[1]);
        let mut list = crate::character::equipment_effects::summon::Summons::default();
        for time in [end - 1, end, end + 1] {
            battle.install_equipment_summons(&pvf, &room.collision, &room, &catalog, &rules, &mut list, &[], &mut owner, time)?;
            assert_eq!(battle.retired_equipment_apc(0), time >= end);
            assert_eq!(battle.summons.removed.len(), usize::from(time >= end));
        }
        Ok(())
    }

    /// 0E 的失明状态只在没有目标时降低恢复。反复刷新不会把缓存连续除以四。
    #[test]
    fn equipment_summon_blind() -> Result<()> {
        use crate::attack::AttackActiveStatus;
        use crate::character::active_status::{ActiveStatus, ActiveStatusSource};
        let (pvf, _, mut battle, _) = fixture()?;
        let owner = actor(&pvf, 11, [500, 180, 0])?;
        battle.install_control(11, None, 0);
        let m = &mut battle.monsters[0];
        let data = Arc::get_mut(&mut m.data).unwrap();
        data.hp_regeneration = 19;
        data.hp_regen_rate = Doc::parse(b"[hp regen rate] 0.125 0.5")?.hp_regen_rate()?;
        let source = ActiveStatusSource::character(&owner.runtime)?;
        let slot = AttackActiveStatus {
            status: ActiveStatus::Blind as i32,
            level: 1,
            duration: 15000,
            parameters: vec![50, 0],
            ..Default::default()
        };
        assert!(m.equipment_status(&pvf, 11, slot, source, 0, 0)?.is_some());
        for kind in 0..=8 {
            m.info.monster_type = kind;
            m.target_regeneration = None;
            m.selected_regeneration = None;
            let max = m.max_hp();
            for target in [false, false, true, false] {
                m.control.target = target.then_some(crate::action::Key::Character([0x111, 11]));
                m.refresh_target_regeneration();
                let expected = match kind {
                    3 | 8 if target => Some(19 + max / 8),
                    3 | 8 => Some((19 + max / 2) / 4),
                    1 | 2 | 6 | 7 => Some(if target { 19 } else { 4 }),
                    _ => None,
                };
                assert_eq!(m.selected_regeneration, expected);
            }
        }
        Ok(())
    }

    /// 离开光环与失去控制期间不补发 HP，零基础恢复也能受种类 14 影响。
    #[test]
    fn equipment_summon_regeneration() -> Result<()> {
        let (_, _, mut battle, _) = fixture()?;
        let m = &mut battle.monsters[0];
        Arc::get_mut(&mut m.data).unwrap().hp_regeneration = 0;
        m.hp = 1;
        for (ms, inside, controlled, expected) in [
            (5000, false, true, 1),
            (5500, true, true, 1),
            (6000, true, true, 2),
            (7000, true, false, 2),
            (11000, false, true, 2),
            (12000, true, true, 3),
        ] {
            m.aura_changes.clear();
            if inside {
                m.aura_changes.push(crate::global::status::CreateChangeStatus(14, false, 100.));
            }
            m.advance_equipment(m.created + ms, controlled)?;
            assert_eq!(m.hp, expected);
        }
        Ok(())
    }

    /// 两席通过 16、05、15、33、17 验证怪物自身 ACT 的静止与移动物件。
    #[test]
    fn equipment_summon_act() -> Result<()> {
        let (pvf, room, mut host, group) = fixture()?;
        let (_, _, mut peer, _) = fixture()?;
        let map = &room.collision;
        let mut owner = actor(&pvf, 11, [180, 180, 0])?;
        let mut controller = actor(&pvf, 22, [500, 180, 0])?;
        host.install_control(11, Some(group), 0);
        peer.install_control(22, Some(group), 0);
        let mut now = 0;
        for (index, slots) in [
            (61729, &[(0, 8483), (1, 8484), (2, 8485), (4, 40008)][..]),
            (61730, &[(0, 8683)][..]),
        ] {
            let mut packet = native_summon()?;
            let row = &mut packet.monsters[0];
            row.parameters.as_mut().unwrap().lifetime = 0;
            row.parameters.as_mut().unwrap().skill_level = 0;
            row.identity[1] = u16::MAX;
            row.index = index;
            row.action = 0;
            row.data.clear();
            let id = host.summon(&pvf, map, &mut owner, packet, now)?[0];
            host.distribute(&owner, &[&controller], now);
            let mut outgoing = vec![];
            host.collect_peer([0x111, 11], [0; 2], now, &mut outgoing)?;
            for msg in transfer(0, outgoing)? {
                if msg.opcode == SUMMON_MONSTER {
                    assert!(peer.receive_summon(
                        &pvf,
                        map,
                        &owner,
                        SummonPacket::decode_body(&msg.body)?,
                        now
                    )?);
                } else if let Some(obj) =
                    ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| peer.motion(id))?
                {
                    peer.receive_object(11, obj, map)?;
                }
            }
            let k = peer.monsters.len() - 1;
            assert_eq!(peer.monsters[k].master(), Some(22));
            // 逐一检查原下标时隔离下一次自主出招，避免上一发飞行中再次切招。
            peer.monsters[k].next_think = i32::MAX;
            for &(slot, obj_index) in slots {
                let m = &mut peer.monsters[k];
                m.right = slot != 2;
                let i = m.data.attack_slot(slot).context("缺少攻击动作")?;
                m.switch(State::Attack(i), now)?;
                let mut created = None;
                let mut removed = false;
                let mut behaviors = 0;
                let mut emitted = false;
                let mut detached_hit = false;
                for _ in 0..150 {
                    controller.runtime.resources.now_ms = now;
                    peer.update(&mut controller, map, now, &[&owner])?;
                    let m = &mut peer.monsters[k];
                    controller.particles.advance_monster_particles(
                        &pvf,
                        &mut m.objects,
                        &mut m.object_particles,
                        now,
                    )?;
                    emitted |= !controller.particles.particles.is_empty();
                    let mut out = Vec::new();
                    peer.collect_peer([0x111, 22], [0; 2], now, &mut out)?;
                    for msg in transfer(1, out)? {
                        if msg.opcode == CREATE_PASSIVE_OBJECT {
                            let (owner_id, identity, idx) = if let Ok(p) =
                                StationaryObjectPacket::<0>::decode_body(&msg.body)
                            {
                                (p.owner.unwrap(), p.identity, p.index)
                            } else {
                                let p = PassiveObjectPacket::<ParticleMovement>::decode_particle(
                                    &msg.body,
                                )?;
                                (p.owner, p.identity, p.index)
                            };
                            if owner_id != id {
                                continue;
                            }
                            assert_eq!(idx, obj_index);
                            assert_eq!(created.replace(identity), None);
                            let mut invalid = msg.clone();
                            *invalid.body.last_mut().unwrap() ^= 1;
                            assert!(!host.receive_summon_creation(11, id, identity, &msg, now)?);
                            assert!(
                                !host.receive_summon_creation(22, id, identity, &invalid, now)?
                            );
                            assert!(
                                host.receive_summon_creation(22, id, identity, &msg, now)?,
                                "{idx} {:?}",
                                host.monsters[k].state
                            );
                            assert!(!host.receive_summon_creation(22, id, identity, &msg, now)?);
                            let o = host.monsters[k].objects.instances.last().unwrap();
                            if obj_index == 40008 {
                                // 移到爆炸范围，下一次碰撞前双方均已收到来源的 17。
                                peer.monsters[0].position = o.position().map(|n| n as f32);
                            }
                            assert_eq!(
                                o.source_level,
                                i32::from(host.monsters[k].info.monster_level)
                            );
                            assert_eq!(
                                o.position(),
                                peer.monsters[k]
                                    .objects
                                    .instances
                                    .last()
                                    .unwrap()
                                    .position()
                            );
                        } else if msg.opcode == DO_BEHAVIOR {
                            let p = BehaviorPacket::decode_body(&msg.body)?;
                            if Some(p.source) == created {
                                assert!(host.receive_monster_behavior(22, &p, now)?);
                                behaviors += 1;
                            }
                        } else if let Some(obj) =
                            ObjectMessage::decode(&msg, [0; 2], [0x111, 22], |id| host.motion(id))?
                        {
                            if let ObjectMessage::Hit(h) = obj {
                                if obj_index == 40008 && Some(h.attacker) == created {
                                    assert!(host.monsters[k].acknowledged);
                                    assert!(host.receive_hit(&mut controller, h.clone())?);
                                    assert!(!host.receive_hit(&mut controller, h)?);
                                    detached_hit = true;
                                } else {
                                    host.receive_hit(&mut controller, h)?;
                                }
                            } else {
                                if matches!(obj,ObjectMessage::Destroy(shot) if Some(shot)==created)
                                {
                                    removed = true;
                                }
                                host.receive_object(22, obj, map)?;
                            }
                        }
                    }
                    now += 16;
                    if removed {
                        break;
                    }
                }
                assert!(created.is_some(), "{obj_index} 未创建");
                assert!(removed, "{obj_index} 未回收");
                if obj_index == 40008 {
                    assert!(emitted);
                    assert!(detached_hit);
                    for b in [&peer, &host] {
                        let source = &b.monsters[k];
                        assert!(source.acknowledged && !source.visible());
                        assert!(source.act_color.is_some());
                        assert_eq!(b.attack_owner(id), Some(11));
                    }
                    peer.retire_summons(&mut controller, &[&owner]);
                    host.retire_summons(&mut owner, &[&controller]);
                    assert!(!host.has_object(id) && !peer.has_object(id));
                }
                // PTL 的 1500 毫秒寿命先于第 12 帧。只会分派第 0、4、8 帧的重置。
                if obj_index == 8485 {
                    assert_eq!(behaviors, 3);
                }
            }
            if index == 61730 {
                // TackleReady 只负责延迟切换，奔跑由 TackleRun 自己的变量、触发开关和时钟结束。
                let mut started = None;
                let mut moving = false;
                let mut stopped = false;
                let m = &mut peer.monsters[k];
                let ready = m.data.attack_slot(2).unwrap();
                let run = m.data.attack_slot(3).unwrap();
                m.right = false;
                m.switch(State::Attack(ready), now)?;
                let x = m.position()[0];
                for _ in 0..350 {
                    controller.runtime.resources.now_ms = now;
                    peer.update(&mut controller, map, now, &[&owner])?;
                    let mut out = vec![];
                    peer.collect_peer([0x111, 22], [0; 2], now, &mut out)?;
                    for msg in transfer(1, out)? {
                        let Some(obj) = ObjectMessage::decode(&msg, [0; 2], [0x111, 22], |id| host.motion(id))?
                            else { continue };
                        if obj.identity() != id { continue; }
                        if let ObjectMessage::Motion(p) = &obj {
                            moving |= p.velocity[0] == -600.;
                        }
                        assert!(host.receive_object(22, obj, map)?);
                    }
                    assert_eq!(peer.monsters[k].state, host.monsters[k].state);
                    if peer.monsters[k].state == State::Attack(run) {
                        let start = *started.get_or_insert(now);
                        assert!(now - start < 1000);
                    } else if let Some(start) = started {
                        assert!((1000..1016).contains(&(now - start)));
                        assert_eq!(peer.monsters[k].state, State::Waiting);
                        assert!(peer.monsters[k].position()[0] < x);
                        stopped = true;
                        break;
                    }
                    now += 16;
                }
                assert!(moving && stopped);
            }
        }
        Ok(())
    }

    /// 同一次更新中两发弹、两个目标。换主后首发遇阻，后一发贯穿，旧发射者仍负责 13。
    #[test]
    fn equipment_summon_projectile_contacts() -> Result<()> {
        use crate::passive_object::ObjectDefinition;
        let (pvf, room, mut b, group) = fixture()?;
        let mut owner = actor(&pvf, 11, [180, 180, 0])?;
        b.install_control(11, Some(group), 0);
        let pos = b.monsters[0].position();
        let mut info = b.monsters[0].info.clone();
        info.monster_unique_id += 1;
        let second = Monster::spawn(b.monsters[0].data.clone(), info, pos, true, 0)?;
        b.monsters.push(second);
        let mut packet = native_summon()?;
        packet.monsters[0].index = 61729;
        packet.monsters[0].action = 0;
        packet.monsters[0].data.clear();
        packet.monsters[0].parameters.as_mut().unwrap().skill_level = 0;
        let id = b.summon(&pvf, &room.collision, &mut owner, packet, 0)?[0];
        for m in &mut b.monsters[..2] {
            m.set_master(Some(22), 0);
            m.animation.advance(0)?;
        }
        let m = &mut b.monsters[2];
        let def = Arc::new(ObjectDefinition::load(&pvf, 8484)?);
        let net = dnf_protocol::peer::passive_network(0);
        let stats = m.attack_values();
        for (uid, power) in [(41, 0), (42, 1000)] {
            m.objects.create_stationary(def.clone(), pos, true, 1, 0, (net, Some(uid)))?;
            let o = m.objects.instances.last_mut().unwrap();
            o.inherit_monster(&stats);
            o.body_target = Some(1);
            o.body_boxes = vec![[-100,-100,0,200,200,200]];
            o.piercing_power = Some(power);
            o.attack_enabled = true;
            m.objects.published.insert([net, uid]);
        }
        m.set_master(Some(22), 0);
        assert_eq!(b.attack_owner(id), Some(11));
        b.resolve_projectiles(2, 2, &mut owner, 0, true)?;
        let actual = b.hits.iter().map(|h| (h.attacker[1],h.target[1])).collect::<Vec<_>>();
        assert_eq!(actual, [(41,10000), (42,10000), (42,10001)]);
        b.resolve_projectiles(2, 2, &mut owner, 1, true)?;
        assert_eq!(b.hits.len(), 3);
        assert!(b.monsters[..2].iter().all(|m| m.hp == m.data.hp));
        Ok(())
    }

    /// 61730 从准备转冲撞和冲撞中途分别换主。第零帧计时不能因 06 从头开始。
    #[test]
    fn equipment_summon_tackle_transfer() -> Result<()> {
        let (pvf, room, mut b, group) = fixture()?;
        let map = &room.collision;
        let mut local = actor(&pvf, 22, [170, 180, 0])?;
        let owner = actor(&pvf, 11, [500, 180, 0])?;
        b.install_control(22, Some(group), 0);
        let mut packet = native_summon()?;
        let row = &mut packet.monsters[0];
        row.index = 61730;
        row.action = 0;
        row.data.clear();
        row.parameters.as_mut().unwrap().skill_level = 0;
        row.parameters.as_mut().unwrap().lifetime = 0;
        let id = row.identity;
        assert!(b.receive_summon(&pvf, map, &owner, packet, 0)?);
        b.monsters[0].confirm_death()?;
        let m = &mut b.monsters[1];
        m.next_think = i32::MAX;
        m.set_master(Some(11), 0);
        let ready = m.data.attack_slot(2).unwrap();
        let run = m.data.attack_slot(3).unwrap();
        m.switch(State::Attack(ready), 0)?;
        let mut start = None;
        let mut resumed = false;
        for now in (0..5000).step_by(16) {
            if start.is_none() && b.monsters[1].animation.finished {
                assert!(b.receive_master(11, id, 22));
            }
            if let Some(t) = start {
                if now - t == 16 {
                    assert!(b.receive_master(11, id, 11));
                }
                if now - t == 512 {
                    assert!(b.receive_master(11, id, 22));
                    assert!(!b.receive_master(11, id, 22));
                    resumed = true;
                }
            }
            local.runtime.resources.now_ms = now;
            b.update(&mut local, map, now, &[&owner])?;
            let m = &b.monsters[1];
            if m.state == State::Attack(run) {
                start.get_or_insert(now);
            } else if let Some(t) = start {
                assert!(resumed && (1000..1016).contains(&(now - t)));
                assert_eq!(m.state, State::Waiting);
                assert_eq!(b.attack_owner(id), Some(11));
                return Ok(());
            }
        }
        anyhow::bail!("接管后动作没有按时结束")
    }

    /// 从装备证据枚举真实 MOB。逐个走普通召唤工厂，检查独立生命、所属队伍和来源。
    #[test]
    fn equipment_summon_templates() -> Result<()> {
        let (pvf, room, mut battle, group) = fixture()?;
        battle.install_control(11, Some(group), 0);
        let refs: serde_json::Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/pvf-script/evidence/equipment-effects-exe.json"
        )))?;
        let mut errors = Vec::new();
        let mut owner = actor(&pvf, 11, [500, 180, 0])?;
        for entry in refs["references"].as_array().unwrap() {
            if entry["tag"] != "[summon monster]" { continue; }
            let mut packet = native_summon()?;
            let row = &mut packet.monsters[0];
            let index = entry["value"].as_u64().unwrap() as u16;
            row.index = index;
            row.identity[1] = u16::MAX;
            row.action = 0;
            row.data.clear();
            row.parameters.as_mut().unwrap().skill_level = 0;
            match battle.summon(&pvf, &room.collision, &mut owner, packet, 0) {
                Ok(ids) => {
                    let m = battle.monsters.last().unwrap();
                    assert!(m.hp > 0 && !m.is_map_monster());
                    assert_eq!(m.data.action.is_some(), matches!(index, 61729 | 61730));
                    if index == 61729 {
                        for i in [0, 1, 2, 4] {
                            let slot = m.data.attack_slot(i).context("缺少 ACT 攻击槽")?;
                            assert_eq!(m.data.skills[slot].motion.creations.len(), 1);
                        }
                    }
                    assert_eq!(m.team(), 0);
                    assert_eq!(battle.attack_owner(ids[0]), Some(11));
                }
                Err(e) => errors.push(format!("{index}: {e:#}")),
            }
        }
        assert!(errors.is_empty(), "{errors:#?}");
        Ok(())
    }

    /// 在更新之前发送 16h。901 等级与角色不同，倍率必须按角色登记行取两次整数结果。
    #[test]
    fn apc_tower_summon_health() -> Result<()> {
        let (pvf, room, mut battle, group) = fixture()?;
        battle.install_control(11, Some(group), 0);
        let mut player = actor(&pvf, 11, [500, 180, 0])?;
        let mut packet = native_summon()?;
        packet.monsters[0].index = 901;
        packet.monsters[0].level = 19;
        packet.monsters[0].identity[1] = u16::MAX;
        let script = dnf_pvf::town::dungeon::DungeonScript::load(&pvf, 11000)?;
        let table = dnf_pvf::parameter::TowerEqualization::load(&pvf, &script)?;
        let level = i32::from(player.runtime.level);
        let rate = table.rate(level, 2, packet.team, 0x211);
        battle.tower = Some(table);
        let ids = battle.summon(&pvf, &room.collision, &mut player, packet, 0)?;
        let m = battle.monsters.last().unwrap();
        assert_eq!(battle.tower_level(ids[0]), level);
        let mut value = m.data.hp_attribute;
        value.base = (f64::from(value.base) * f64::from(rate)) as i32;
        value.base = (f64::from(value.base) * f64::from(0.2_f32)) as i32;
        assert_eq!(m.hp, value.integer());
        assert_eq!(m.max_hp(), m.hp);
        Ok(())
    }

    /// 同一房间交错收到不同继承值、等级和技能等级，只有相同输入才允许复用模板。
    #[test]
    fn summon_template_parameters() -> Result<()> {
        let (pvf, room, mut battle, group) = fixture()?;
        battle.install_control(11, Some(group), 0);
        let mut player = actor(&pvf, 11, [500, 180, 0])?;
        let mut packet = native_summon()?;
        let mut templates = Vec::new();
        for (inherited, level, skill) in [(100,19,6), (0,19,6), (100,20,6), (100,19,1), (100,19,6)] {
            packet.inherited = inherited;
            let row = &mut packet.monsters[0];
            row.index = 901;
            row.identity[1] = u16::MAX;
            row.level = level;
            row.parameters.as_mut().unwrap().skill_level = skill;
            battle.summon(&pvf, &room.collision, &mut player, packet.clone(), 0)?;
            templates.push(battle.monsters.last().unwrap().data.clone());
        }
        for other in &templates[1..4] {
            assert!(!Arc::ptr_eq(&templates[0], other));
        }
        assert!(Arc::ptr_eq(&templates[0], &templates[4]));
        Ok(())
    }

    /// 901 使用真实召唤技能属性表。以 502F70 原指令的十项输出核对基础资料和最终模板。
    #[test]
    fn summon_sandor_attributes() -> Result<()> {
        let (pvf, room, mut battle, group) = fixture()?;
        let expected: [i32; 10] = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/resources/evidence/summon-attributes.json"
        )))?;
        let mut player = actor(&pvf, 11, [500, 180, 0])?;
        battle.install_control(11, Some(group), 0);
        let mut packet = native_summon()?;
        packet.inherited = 100;
        let row = &mut packet.monsters[0];
        row.index = 901;
        row.level = 19;
        row.parameters.as_mut().unwrap().skill_level = 6;
        let (_, doc) = Doc::load(&pvf, &Doc::paths(&pvf)?, row.index)?;
        let mut values = battle.tables.row(doc.ability_table()?, row.level.into())?;
        let rates =
            dnf_pvf::parameter::EtcParameterDocument::parse(&pvf.read("etc/etcparameter.etc")?)?
                .summoned_monster_status_up_rate()?;
        summon::Growth {
            inherited: 100,
            rates: Some(rates),
            level: 6,
        }
        .apply(&doc, &mut values)?;
        health::apply_abilities(&doc, &mut values, false)?;
        assert_eq!(values[1..], expected);
        let mut base = row.clone();
        base.identity[1] = u16::MAX;
        base.parameters.as_mut().unwrap().skill_level = 1;
        packet.monsters.push(base);
        battle.summon(&pvf, &room.collision, &mut player, packet, 0)?;
        let m = &battle.monsters[1];
        assert_eq!(m.hp, expected[4]);
        assert_eq!(
            m.data.attacker.weapon_attack,
            [expected[6] as f32, expected[8] as f32]
        );
        assert_ne!(m.hp, battle.monsters[2].hp);
        Ok(())
    }

    /// 原八字节出场动作在空中换主时继续使用 04 的当前速度，而非重新应用最初高度。
    #[test]
    fn summon_launch_transfer() -> Result<()> {
        let (pvf, room, mut host, group) = fixture()?;
        let (_, _, mut peer, _) = fixture()?;
        let mut local = actor(&pvf, 11, [500, 180, 0])?;
        let mut remote = actor(&pvf, 22, [170, 180, 0])?;
        let map = &room.collision;
        host.install_control(11, Some(group), 0);
        peer.install_control(22, Some(group), 0);
        let packet = native_summon()?;
        let id = host.summon(&pvf, map, &mut local, packet.clone(), 0)?[0];
        assert!(peer.receive_summon(&pvf, map, &local, packet, 0)?);
        for b in [&mut host, &mut peer] {
            b.monsters[0].confirm_death()?;
        }
        assert!(peer.receive_master(11, id, 11));
        for now in [0, 200, 500] {
            host.update(&mut local, map, now, &[&remote])?;
            peer.update(&mut remote, map, now, &[&local])?;
            let mut out = vec![];
            host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
            for msg in out.into_iter().filter(|p| p.opcode == MOTION) {
                let motion =
                    ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| peer.motion(id))?
                        .unwrap();
                assert!(peer.receive_object(11, motion, map)?);
            }
        }
        let z = peer.monsters[1].position()[2];
        assert!(z > 0 && peer.motion(id).unwrap().velocity[2] < 0.);
        assert!(peer.receive_master(11, id, 22));
        peer.update(&mut remote, map, 600, &[&local])?;
        assert!(peer.monsters[1].position()[2] < z);
        peer.update(&mut remote, map, 1000, &[&local])?;
        assert_eq!(peer.monsters[1].position()[2], 0);
        assert_eq!(peer.attack_owner(id), Some(11));
        Ok(())
    }

    /// 用真实 MOB 比较到期前后状态。与地图怪物同号时不能触发 42、等待 38 或影响门。
    #[test]
    fn summon_lifetime() -> Result<()> {
        let (pvf, room, mut battle, group) = fixture()?;
        battle.install_control(11, Some(group), 0);
        let mut player = actor(&pvf, 11, [500, 180, 0])?;
        let other = actor(&pvf, 22, [500, 180, 0])?;
        let map = &room.collision;
        let packet = native_summon()?;
        let mut invalid = packet.clone();
        invalid.monsters.push(invalid.monsters[0].clone());
        assert!(battle.summon(&pvf, map, &mut player, invalid, 0).is_err());
        assert_eq!(battle.monsters.len(), 1);
        let id = battle.summon(&pvf, map, &mut player, packet.clone(), 0)?[0];
        assert_eq!(id, [0xf000, 10000]);
        assert_eq!(battle.monsters[1].position(), [500, 180, 0]);
        assert_eq!(battle.monsters[1].source(), Some([0x111, 11]));
        assert_eq!(battle.monsters[1].inherited(), Some(0));
        assert!(!battle.receive_summon(&pvf, map, &other, packet.clone(), 0)?);
        battle.monsters[0].confirm_death()?;
        assert!(battle.open());
        assert!(battle.update(&mut player, map, 1999, &[&other])?.is_empty());
        assert_eq!(battle.monsters[1].master(), Some(11));
        assert!(battle.monsters[1].hp > 0);
        let mut out = Vec::new();
        battle.collect_peer([0x111, 11], [0; 2], 1999, &mut out)?;
        assert_eq!(out[0], packet.message()?);
        assert_eq!(out[1].opcode, SET_MASTER);
        out.clear();
        assert!(battle.update(&mut player, map, 2000, &[&other])?.is_empty());
        battle.collect_peer([0x111, 11], [0; 2], 2000, &mut out)?;
        assert_eq!(
            out.iter().map(|m| m.opcode).collect::<Vec<_>>(),
            [SET_STATE, SET_HP, DESTROY_OBJECT]
        );
        assert_eq!(SetStatePacket::decode_body(&out[0].body)?.state, 13);
        assert_eq!(HpPacket::decode_body(&out[1].body)?.requested, 0);
        assert!(battle.monsters[1].acknowledged);
        assert_eq!(out[2], ObjectMessage::Destroy(id).message()?);
        for now in [2016, 2032] {
            assert!(battle.update(&mut player, map, now, &[&other])?.is_empty());
        }
        assert_eq!(battle.monsters.len(), 1);
        assert!(player.objects.summon_ids.contains(&id[1]));
        assert!(battle.summon(&pvf, map, &mut player, packet, 2048).is_err());
        assert!(battle.open());
        Ok(())
    }

    /// 16 在 06 后到。两层来源、断开与换主分别检查，父实例先移除时子实例继承根角色。
    #[test]
    fn summon_sources() -> Result<()> {
        let (pvf, room, mut battle, mut group) = fixture()?;
        battle.install_control(22, Some(group), 0);
        let owner = actor(&pvf, 11, [500, 180, 0])?;
        let mut local = actor(&pvf, 22, [500, 180, 0])?;
        let map = &room.collision;
        let mut packet = native_summon()?;
        let parent = packet.monsters[0].identity;
        assert!(!battle.receive_master(11, parent, 22));
        assert!(battle.receive_summon(&pvf, map, &owner, packet.clone(), 0)?);
        assert_eq!(battle.monsters[1].master(), Some(22));
        assert!(!battle.receive_summon(&pvf, map, &owner, packet.clone(), 0)?);
        packet.source = parent;
        packet.monsters[0].identity = [u16::MAX; 2];
        packet.monsters[0].parameters.as_mut().unwrap().lifetime = 0;
        let mut convert = packet.monsters[0].clone();
        convert.parameters.as_mut().unwrap().on_source_lost = 1;
        packet.monsters.push(convert);
        let ids = battle.summon(&pvf, map, &mut local, packet, 10)?;
        assert_ne!(ids[0], ids[1]);
        assert_eq!(ids[0][0], 0xf001);
        assert_eq!(battle.attack_owner(ids[0]), Some(11));
        battle.monsters[0].confirm_death()?;
        assert!(!battle.receive_object(11, ObjectMessage::Destroy(parent), map)?);
        assert!(!battle.receive_object(11, ObjectMessage::Destroy([0x211, 10000]), map)?);
        assert!(battle.receive_master(11, parent, 11));
        assert!(battle.receive_object(11, ObjectMessage::Destroy(parent), map)?);
        assert!(!battle.receive_object(11, ObjectMessage::Destroy(parent), map)?);
        battle.retire_summons(&mut local, &[&owner]);
        assert!(!battle.receive_object(11, ObjectMessage::Destroy(parent), map)?);
        assert!(!battle.receive_summon(&pvf, map, &owner, native_summon()?, 10)?);
        assert_eq!(battle.monsters[1].identity(), ids[0]);
        assert_eq!(battle.monsters[1].source(), Some([0x111, 11]));
        assert_eq!(battle.attack_owner(ids[0]), Some(11));
        assert!(battle.receive_master(11, ids[0], 22));
        group.members[0] = None;
        group.leader = 1;
        battle.retain_control(Some(group));
        assert_eq!(battle.monsters[1].master(), Some(22));
        assert_eq!(battle.attack_owner(ids[0]), None);
        assert_eq!(battle.monsters[2].team(), 0x65);
        assert!(battle.update(&mut local, map, 20, &[])?.is_empty());
        assert_eq!(battle.monsters[1].hp, 0);
        assert!(battle.monsters[2].hp > 0 && !battle.open());
        Ok(())
    }

    /// 501F15 与 7AB2DF 读取伪装开关，启用当帧尚未淡出也要从选敌候选中移除。
    #[test]
    fn equipment_summon_visibility() -> Result<()> {
        use crate::character::equipment_effects::buff::EquipmentBuffs;
        use crate::action::Key;
        let (pvf,room,mut battle,group)=fixture()?;
        // 两人均在追击方向的前方，保持 11 的距离优势，排除 50FE10 分配及 502080 前方加分干扰。
        let mut local=actor(&pvf,11,[620,180,0])?;
        let other=actor(&pvf,22,[780,180,0])?;
        battle.install_control(11,Some(group),0);
        battle.monsters[0].position=[500.,180.,0.];
        let mut effects=EquipmentBuffs::default();
        // 先取得近端目标，再在重选间隔内开启伪装，检查 501892 立即复查当前目标。
        for (now,expected) in [(999,None),(1000,Some(11)),(1001,Some(22)),(2000,Some(22)),(2001,Some(22)),(3001,Some(11))] {
            // 848590 在 [2,0] 时偏好低 HP，同值取后登记者。解除伪装后验证同值，再降低首席生命。
            if now == 3001 { local.runtime.hp.value -= 1; }
            if now == 1001 { effects.apply("camoflage", now, 1000); }
            effects.sync(&mut local,&pvf,now)?;
            assert_eq!(local.effects.camouflaged,(1001..2001).contains(&now));
            battle.update(&mut local,&room.collision,now,&[&other])?;
            let m = &battle.monsters[0];
            assert_eq!(m.master(), Some(11));
            assert_eq!(m.control.target,expected.map(|id| Key::Character([0x111,id])), "t={now}");
            if now == 2001 {
                assert_eq!(m.ai_condition(), Some([2, 0]));
                assert_eq!(m.control.target_time, now);
            }
        }
        let m=&mut battle.monsters[0];
        m.position=[500.,180.,0.];
        m.sight=Some(10);
        assert!(m.sees([513,180,0]));
        assert!(!m.sees([514,180,0]));
        Arc::get_mut(&mut m.data).unwrap().keep_distance=Some(500);
        assert!(m.sees([1199,180,0]) && !m.sees([1200,180,0]));
        Ok(())
    }

    /// 与客户端队伍分派一致，在普通 ObjectMessage 之前解出控制端的 20h，接收端不得回发。
    fn relay_monster_target(
        receiver: &mut Battle, sender: u16, message: &PeerMessage,
        actors: &[&PlayerCharacter], now: i32,
    ) -> Result<bool> {
        if (message.kind, message.opcode) != (2, MONSTER_TARGET) {
            return Ok(false);
        }
        let packet = MonsterTargetPacket::decode_body(&message.body)?;
        assert!(receiver.receive_monster_target(sender, packet, actors, now));
        let m = receiver.monsters.iter().find(|m| m.identity() == packet.identity).unwrap();
        assert_eq!(m.control.target, Some(crate::action::Key::Monster(packet.target)));
        assert!(m.sync.targets.is_empty());
        Ok(true)
    }

    /// 装备的 0E 令地图怪物互击。控制席与受击席分离，42 保留上次角色或初值 FFFF。
    #[test]
    fn equipment_summon_confuse() -> Result<()> {
        use crate::character::active_status::{ActiveStatus,ActiveStatusSource};
        use crate::attack::AttackActiveStatus;
        for prior in [None, Some(11)] {
            let (pvf, room, mut host, group) = fixture()?;
            let (_, _, mut peer, _) = fixture()?;
            let mut owner = actor(&pvf, 11, [180, 180, 0])?;
            let mut controller = actor(&pvf, 22, [800, 180, 0])?;
            let map = &room.collision;
            let source = ActiveStatusSource::character(&owner.runtime)?;
            for (b, local) in [(&mut host, 11), (&mut peer, 22)] {
                let m=&mut b.monsters[0];
                // 首次选敌 1008，攻击检查 3008，按两秒追击路程和 Attack1.ani 的攻击框布置目标。
                m.position=[621.,180.,0.];
                m.hp=1;
                m.control.attacker=prior;
                let mut info=m.info.clone();
                info.monster_unique_id=10001;
                let attacker=Monster::spawn(m.data.clone(), info, [500,180,0], true, 0)?;
                b.monsters.push(attacker);
                b.install_control(local,Some(group),0);
                b.monsters[0].set_master(Some(11),0);
                b.monsters[1].set_master(Some(22),0);
                assert!(!b.monsters[1].opposes(&b.monsters[0]));
            }
            let slot=AttackActiveStatus {
                status:ActiveStatus::Confuse as i32, level:1, duration:15000,
                parameters:vec![1], ..Default::default()
            };
            let status=peer.monsters[1].equipment_status(&pvf,22,slot,source,0,0)?.unwrap();
            let status=ActiveStatusPacket::decode_body(&status.message()?.body)?;
            assert!(!host.receive_monster_status(&pvf,11,&status,source,0)?);
            assert!(host.receive_monster_status(&pvf,22,&status,source,0)?);
            for b in [&host,&peer] {
                assert!(b.monsters[1].opposes(&b.monsters[0]));
                assert!(!b.monsters[1].opposes(&b.monsters[1]));
                assert!(!b.monsters[0].opposes(&b.monsters[1]));
            }
            // 501DD4 的混乱反向也消费随机数。原样本 79 在第一段即反向，间隔内不能重抽。
            let mut rng = crate::random::SeededRandom { seed: 79 };
            let m = &mut peer.monsters[1];
            let reversed = m.tracking_walk(map, [621, 180, 0], 0, || rng.next_value());
            assert_eq!(reversed, Walk::Direction([-1, 0]));
            assert_eq!(m.pending_walk(505), Some(reversed));
            m.control.heading = None;
            // 固定时钟下四次混乱取余 65、85、61、62。3008 毫秒抽取间隔后 1301 < 1500。
            controller.runtime.damage.random.borrow_mut().seed=44;
            let mut time=None;
            for now in (0..12000).step_by(16) {
                controller.runtime.resources.now_ms=now;
                assert!(peer.update(&mut controller,map,now,&[&owner])?.is_empty());
                let mut out=vec![];
                peer.collect_peer([0x111,22],[0;2],now,&mut out)?;
                for msg in transfer(1,out)? {
                    if relay_monster_target(&mut host, 22, &msg, &[&owner, &controller], now)? { continue; }
                    let Some(obj)=ObjectMessage::decode(&msg,[0;2],[0x111,22],|id|host.motion(id))? else {continue};
                    if let ObjectMessage::Hit(h)=obj {
                        assert_eq!((h.attacker,h.target),([0x211,10001],[0x211,10000]));
                        assert!(!host.receive_hit(&mut owner,h.clone())?);
                        assert!(host.receive_hit(&mut controller,h.clone())?);
                        assert!(!host.receive_hit(&mut controller,h)?);
                    } else {
                        host.receive_object(22,obj,map)?;
                    }
                }
                if host.monsters[0].hp==0 { time=Some(now); break; }
            }
            let now=time.context("confused monster did not hit")?;
            assert_eq!(peer.monsters[0].hp,1);
            assert_eq!(host.monsters[0].killer,Some(prior.unwrap_or(u16::MAX)));
            assert_eq!(host.score.combo_counts(),[0,0]);
            let rows=host.death_contributions(10000);
            assert!(matches!(rows.as_slice(),[(0x211,10001,1..,1)]),"{rows:?}");
            assert!(host.update(&mut owner,map,now,&[&controller])?.is_empty());
            let deaths=host.update(&mut owner,map,now+250,&[&controller])?;
            assert_eq!(deaths.len(),1);
            assert_eq!(deaths[0].1,prior.unwrap_or(u16::MAX));
            assert!(host.update(&mut owner,map,now+266,&[&controller])?.is_empty());
        }
        Ok(())
    }

    /// 角色 11 召唤，22 控制，11 控制地图目标。使用 MOB 自身 ANI、ATK 和 AI 产生 13。
    #[test]
    fn summon_party_kill() -> Result<()> {
        summon_kill(1, 540)
    }

    /// 投石哥布林从 PTL 创建 OBJ 30001。命中来源必须是 15 的实例，归属仍为原召唤角色。
    #[test]
    fn summon_projectile_kill() -> Result<()> {
        summon_kill(2, 660)
    }

    /// 61729 只由脚本选招，不指定攻击状态。飞行命中必须由席位 22 发出，死亡归 11。
    #[test]
    fn equipment_summon_act_kill() -> Result<()> {
        summon_kill(61729, 750)
    }

    /// 近身与投掷使用同一双端驱动、NUDP、受击判定与地图死亡队列。
    fn summon_kill(index: u16, target_x: i32) -> Result<()> {
        let (pvf, room, mut host, group) = fixture()?;
        let (_, _, mut peer, _) = fixture()?;
        let mut owner = actor(&pvf, 11, [180, 180, 0])?;
        let mut controller = actor(&pvf, 22, [500, 180, 0])?;
        let map = &room.collision;
        host.install_control(11, Some(group), 0);
        peer.install_control(22, Some(group), 0);
        let mut packet = native_summon()?;
        packet.monsters[0].parameters.as_mut().unwrap().lifetime = 0;
        packet.monsters[0].index = index;
        packet.monsters[0].action = 0;
        let id = host.summon(&pvf, map, &mut owner, packet.clone(), 0)?[0];

        for b in [&mut host, &mut peer] {
            b.monsters[0].position = [target_x as f32, 180., 0.];
            b.monsters[0].hp = 1;
        }
        host.distribute(&owner, &[&controller], 0);
        assert_eq!(host.monsters[1].master(), Some(22));
        let mut outgoing = vec![];
        host.collect_peer([0x111, 11], [0; 2], 0, &mut outgoing)?;
        for msg in transfer(0, outgoing)? {
            if msg.opcode == SUMMON_MONSTER {
                assert!(peer.receive_summon(
                    &pvf,
                    map,
                    &owner,
                    SummonPacket::decode_body(&msg.body)?,
                    0
                )?);
            } else {
                let obj = ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| peer.motion(id))?
                    .unwrap();
                assert!(peer.receive_object(11, obj, map)?);
            }
        }
        assert_eq!(peer.monsters[1].master(), Some(22));
        for b in [&host, &peer] {
            assert_eq!(b.monsters[1].control.target_time, -1000);
            assert_eq!(b.monsters[0].control.target_time, 0);
        }
        let mut hit = None;
        let mut shot = None;
        if matches!(index, 2 | 61729) {
            for b in [&mut host, &mut peer] {
                for (kind, value, percent) in [(4, 70., false), (31, 90., false), (6, 12., true)] {
                    b.monsters[1].aura_changes.push(crate::global::status::CreateChangeStatus(
                        kind,
                        percent,
                        value,
                    ));
                }
            }
        }
        for now in (0..10000).step_by(16) {
            // 实际收包读取发送角色执行器的当前帧时钟，隔离测试也要推进该时钟。
            controller.runtime.resources.now_ms = now;
            assert!(
                peer.update(&mut controller, map, now, &[&owner])?
                    .is_empty()
            );
            let mut out = Vec::new();
            peer.collect_peer([0x111, 22], [0; 2], now, &mut out)?;
            for msg in transfer(1, out)? {
                if relay_monster_target(&mut host, 22, &msg, &[&owner, &controller], now)? { continue; }
                if msg.opcode == MONSTER_AI_CONDITION {
                    let rows = MonsterAICondition::decode_body(&msg.body)?;
                    assert!(host.receive_monster_ai_condition(22, &rows));
                    continue;
                }
                if index == 61729 && msg.opcode == CREATE_PASSIVE_OBJECT {
                    let p = PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
                    assert_eq!((p.index, p.owner), (8484, id));
                    assert!(host.receive_summon_creation(22, id, p.identity, &msg, now)?);
                    shot = Some(p.identity);
                    continue;
                }
                if msg.opcode == DO_BEHAVIOR {
                    assert!(host.receive_monster_behavior(22, &BehaviorPacket::decode_body(&msg.body)?, now)?);
                    continue;
                }
                let obj = ObjectMessage::decode(&msg, [0; 2], [0x111, 22], |id| host.motion(id))?
                    .with_context(|| format!("缺少消息处理 {:x} at {now}",msg.opcode))?;
                if let ObjectMessage::Hit(h) = obj {
                    assert_eq!(h.attacker, shot.unwrap_or(id));
                    assert_eq!(h.target, [0x211, 10000]);
                    if let Some(shot) = shot {
                        for b in [&mut host, &mut peer] {
                            let m = &mut b.monsters[1];
                            m.aura_changes.clear();
                            let obj = m.objects.instances.iter().find(|o| o.peer_id == Some(shot)).unwrap();
                            let mut current = m.attack_values();
                            current.critical_hit = [7., 9.];
                            let saved = current.monster_projectile(obj);
                            assert_eq!(saved.weapon_attack, [current.weapon_attack[0] + 70., current.weapon_attack[1] + 90.]);
                            assert_eq!(saved.attack_bonus_percent[0], current.attack_bonus_percent[0] + 12.);
                            assert_eq!(saved.critical_hit, current.critical_hit);
                            assert_eq!((saved.object_flags, saved.attribute_source_flags), (0x21, MONSTER));
                        }
                    }
                    assert!(!host.receive_hit(&mut owner, h.clone())?);
                    assert!(host.receive_hit(&mut controller, h.clone())?);
                    assert!(!host.receive_hit(&mut controller, h.clone())?);
                    hit = Some(now);
                } else {
                    if let ObjectMessage::Create(p) = &obj {
                        assert_eq!((p.index, p.owner), (30001, id));
                        assert_eq!(peer.monsters[1].animation.frame, Some(3));
                        shot = Some(p.identity);
                    }
                    if !matches!(obj, ObjectMessage::Destroy(_)) {
                        assert!(host.receive_object(22, obj, map)?);
                    } else {
                        host.receive_object(22, obj, map)?;
                    }
                }
            }
            if now == 0 {
                // 504B68 令 0 队在首拍就选敌。16 和 06 已抵达，两端应持有同一个 20h 目标。
                for b in [&host, &peer] {
                    assert_eq!(b.monsters[1].control.target, Some(crate::action::Key::Monster([0x211, 10000])));
                    assert_eq!(b.monsters[1].control.target_time, 0);
                }
            }
            if hit.is_some() {
                break;
            }
        }
        assert_eq!(shot.is_some(), matches!(index, 2 | 61729), "state={:?} pos={:?}", peer.monsters[1].state, peer.monsters[1].position());
        // 怪物本体及投射物均只计到召唤者。重投和实际控制者不得另外累加。
        assert_eq!(host.score.combo_counts(), [1, 0]);
        assert_eq!(peer.score.combo_counts(), [0, 0]);
        let now = hit.context("MOB AI produced no contact")?;
        assert_eq!(peer.monsters[0].hp, 1);
        assert_eq!(host.monsters[0].hp, 0);
        assert_eq!(host.monsters[0].master(), Some(11));
        // 50E979 到期前不能报告。原 50F605 生成的时长上限为 250 毫秒。
        assert!(
            host.update(&mut owner, map, now, &[&controller])?
                .is_empty()
        );
        let now = now + 250;
        let deaths = host.update(&mut owner, map, now, &[&controller])?;
        assert_eq!(deaths.len(), 1);
        assert_eq!((deaths[0].0.monster_unique_id, deaths[0].1), (10000, 11));
        assert!(
            host.update(&mut owner, map, now + 16, &[&controller])?
                .is_empty()
        );
        assert!(!host.open());
        host.monsters[0].confirm_death()?;
        assert!(host.open());
        Ok(())
    }

    /// 双领主只有最后一击启动终幕。收到 127 后只清除本人控制的敌人，保留装饰和友方召唤物。
    #[test]
    fn last_boss_sweep() -> Result<()> {
        let (pvf, room, mut battle, group) = fixture()?;
        let mut local = actor(&pvf, 11, [500, 180, 0])?;
        let mut info = battle.monsters[0].info.clone();
        for (uid, kind, hostile) in [
            (10001, 3, true),
            (10002, 3, true),
            (10003, 0, false),
            (10004, 0, true),
        ] {
            info.monster_unique_id = uid;
            info.monster_type = kind;
            let m = Monster::spawn(
                battle.monsters[0].data.clone(),
                info.clone(),
                [500, 180, 0],
                hostile,
                0,
            )?;
            battle.monsters.push(m);
        }
        battle.install_control(11, Some(group), 0);
        let summon = battle.summon(&pvf, &room.collision, &mut local, native_summon()?, 0)?[0];
        battle.monsters[4].set_master(Some(22), 0);
        battle.monsters[1].confirm_death()?;
        battle.boss_checked(10001, false)?;
        assert!(battle.final_strike(0).is_none());
        assert!(battle.monsters[0].hp > 0);
        battle.monsters[2].last = Some(5);
        battle.monsters[2].contact = Some([504, 180, 38]);
        battle.monsters[2].confirm_death()?;
        assert_eq!(battle.final_strike(5), Some([504, 180, 38]));
        assert!(battle.boss_checked(10000, true).is_err());
        battle.boss_checked(10002, true)?;
        assert_eq!(battle.monsters[0].killer, Some(u16::MAX));
        assert_eq!(battle.monsters[0].hp, 0);
        assert!(!battle.open());
        for m in &battle.monsters[3..] {
            assert!(m.hp > 0);
        }
        assert_eq!(battle.monsters[5].identity(), summon);
        let deaths = battle.update(&mut local, &room.collision, 300, &[])?;
        assert_eq!(deaths.len(), 1);
        assert_eq!(deaths[0].1, u16::MAX);
        battle.boss_checked(10002, true)?;
        assert!(
            battle
                .update(&mut local, &room.collision, 320, &[])?
                .is_empty()
        );
        Ok(())
    }

    /// 控制者可代报队友分数，空席、离队者和本机回送都不能再累计。
    #[test]
    fn review_score_seats() -> Result<()> {
        let (_, _, mut battle, mut group) = fixture()?;
        group.members[3] = Some(33);
        battle.install_control(22, Some(group), 0);
        let points = |actor| ScorePacket {
            actor,
            category: 3,
            amount: 1,
        };
        assert!(battle.receive_score(11, points(22)));
        assert!(battle.receive_score(11, points(33)));
        assert!(!battle.receive_score(11, points(44)));
        assert!(!battle.receive_score(33, points(22)));
        assert!(!battle.receive_score(22, points(22)));
        group.members[3] = None;
        battle.retain_control(Some(group));
        assert!(!battle.receive_score(11, points(33)));
        assert!(!battle.receive_score(33, points(33)));
        Ok(())
    }

    /// 非房主及已退出的控制者不能改写对象。已委派的怪物在换房主时保留归属。
    #[test]
    fn master_authority() -> Result<()> {
        let (_, room, mut battle, mut group) = fixture()?;
        group.members[2] = Some(33);
        battle.install_control(22, Some(group), 0);
        let map = &room.collision;
        let id = battle.monsters[0].identity();
        let assign = |actor| ObjectMessage::SetMaster { object: id, actor };
        assert!(!battle.receive_object(33, assign(33), map)?);
        assert!(!battle.receive_object(11, assign(44), map)?);
        assert!(!battle.receive_master(11, [id[0], id[1] + 1], 33));
        assert!(!battle.receive_master(11, [0x111, id[1]], 33));
        let full = battle.monsters[0].hp;
        let hp = |requested| {
            ObjectMessage::Hp(HpPacket {
                identity: id,
                requested,
                decrease: full - requested,
            })
        };
        assert!(battle.receive_object(11, hp(full - 1), map)?);
        battle.monsters[0].last = Some(32);
        battle.monsters[0].switch(State::Attack(0), 32)?;
        battle.monsters[0].consumed = true;
        assert!(battle.receive_object(11, assign(33), map)?);
        let resume = battle.monsters[0].state_packet();
        assert!(battle.receive_object(33, ObjectMessage::State(resume), map)?);
        assert!(battle.monsters[0].consumed);
        let repeat = battle.monsters[0].state_packet();
        assert!(battle.receive_object(33, ObjectMessage::State(repeat), map)?);
        assert!(!battle.monsters[0].consumed);
        assert!(!battle.receive_object(11, assign(33), map)?);
        assert!(!battle.receive_object(11, hp(0), map)?);
        let mut down = battle.monsters[0].state_packet();
        down.state = CharacterState::Dead.native_code() as u8;
        assert!(!battle.receive_object(11, ObjectMessage::State(down), map)?);
        assert_eq!(battle.monsters[0].hp, full - 1);
        assert_ne!(battle.monsters[0].state, State::Down);
        assert!(battle.receive_object(33, hp(full - 2), map)?);
        group.members[0] = None;
        group.leader = 1;
        assert!(battle.retain_control(Some(group)));
        assert_eq!(battle.monsters[0].master(), Some(33));
        assert!(!battle.receive_object(11, assign(22), map)?);
        assert!(battle.receive_object(33, hp(full - 3), map)?);
        group.members[2] = None;
        assert!(!battle.retain_control(Some(group)));
        assert_eq!(battle.monsters[0].master(), None);
        assert!(!battle.receive_object(33, hp(0), map)?);
        Ok(())
    }

    /// 13 产生击杀后同一批消息紧跟 06。保留致死时已确定的击杀者，只报告一次。
    #[test]
    fn death_at_transfer() -> Result<()> {
        let (pvf, room, mut battle, group) = fixture()?;
        battle.install_control(22, Some(group), 0);
        let mut local = actor(&pvf, 22, [180, 60, 0])?;
        let id = battle.monsters[0].identity();
        assert!(battle.receive_master(11, id, 22));
        battle.monsters[0].hp = 0;
        battle.monsters[0].killer = Some(11);
        battle.monsters[0].switch(State::Down, 16)?;
        assert!(battle.receive_master(11, id, 11));
        assert!(
            battle
                .update(&mut local, &room.collision, 32, &[])?
                .is_empty()
        );
        let deaths = battle.update(&mut local, &room.collision, 266, &[])?;
        assert_eq!(deaths.len(), 1);
        assert_eq!((deaths[0].0.monster_unique_id, deaths[0].1), (id[1], 11));
        assert!(
            battle
                .update(&mut local, &room.collision, 282, &[])?
                .is_empty()
        );
        assert!(!battle.open());
        battle.monsters[0].confirm_death()?;
        assert!(!battle.receive_master(11, id, 22));
        assert!(battle.open());
        Ok(())
    }

    /// 原状态门、两秒检查周期、变更通知顺序与新控制者完整基准。
    #[test]
    fn master_timing() -> Result<()> {
        let (pvf, _, mut battle, group) = fixture()?;
        battle.install_control(11, Some(group), 0);
        let p = battle.monsters[0].position();
        let local = actor(&pvf, 11, [p[0] + 100, p[1], 0])?;
        let remote = actor(&pvf, 22, p)?;
        let mut out = vec![];
        battle.distribute(&local, &[&remote], 1999);
        assert_eq!(battle.monsters[0].master(), Some(11));
        battle.monsters[0].state = State::Attack(0);
        battle.distribute(&local, &[&remote], 2000);
        assert_eq!(battle.monsters[0].master(), Some(11));
        battle.monsters[0].state = State::Waiting;
        // 模拟本帧选人前来自 13 的非致死扣血，不能被换主清空基准吞掉。
        battle.monsters[0].sync.hp = Some(battle.monsters[0].hp);
        battle.monsters[0].hp -= 1;
        battle.distribute(&local, &[&remote], 2000);
        assert_eq!(battle.monsters[0].master(), Some(22));
        battle.collect_peer([0x111, 11], [0; 2], 2000, &mut out)?;
        assert_eq!(
            out.iter().map(|m| m.opcode).collect::<Vec<_>>(),
            [SET_HP, SET_MASTER]
        );
        let last = HpPacket::decode_body(&out[0].body)?;
        assert_eq!((last.requested, last.decrease), (battle.monsters[0].hp, 1));
        out.clear();
        battle.distribute(&local, &[], 3999);
        assert_eq!(battle.monsters[0].master(), Some(22));
        battle.distribute(&local, &[], 4000);
        battle.collect_peer([0x111, 11], [0; 2], 4000, &mut out)?;
        assert_eq!(
            out.iter().map(|m| m.opcode).collect::<Vec<_>>(),
            [SET_MASTER, MOTION, SET_STATE, SET_HP]
        );
        out.clear();
        battle.distribute(&local, &[], 6000);
        battle.publish_masters(&mut out)?;
        assert!(out.is_empty());
        battle.distribute(&local, &[&remote], 6001);
        assert_eq!(battle.monsters[0].master(), Some(11));
        Ok(())
    }

    /// 旧式怪物即使本次没有攻击目标也推进检查时间。首次检查、取余边界和回绕独立验证。
    #[test]
    fn goblin_attack_clock() -> Result<()> {
        let (_, _, mut battle, _) = fixture()?;
        let m = &mut battle.monsters[0];
        assert_eq!(m.data.delay, Some(1500));
        assert!(m.data.action.is_none());
        let start = i32::MAX - 3001;
        m.created = start;
        m.next_attack = start;
        assert!(!m.attack_check(start + 2999, || panic!()));
        assert!(m.attack_check(start + 3000, || 0));
        assert_eq!(m.next_attack, start.wrapping_add(4350));
        assert!(!m.attack_check(m.next_attack - 1, || panic!()));
        assert!(m.attack_check(m.next_attack, || 599));
        assert_eq!(m.next_attack, start.wrapping_add(5999));
        Ok(())
    }

    /// 用真实怪物和地图的虚拟通行区制造左墙。受阻后不能因下一次位移不足半像素反复起步。
    #[test]
    fn monster_walk_wall() -> Result<()> {
        let (_, mut room, mut battle, _) = fixture()?;
        let m = &mut battle.monsters[0];
        let [x, y, _] = m.position();
        room.collision.virtual_movable_area = vec![[x, y - 20, 100, 80]];
        let mut switches = 0;
        let mut retreats = 0;
        for now in 1..=1000 {
            let before = m.state;
            m.move_to(&room.collision, [x - 30, y, 0], 1, now)?;
            switches += usize::from(m.state != before);
            retreats += usize::from(m.position()[0] != x);
        }
        assert_eq!((switches, retreats), (0, 0));
        assert_eq!(m.walking_velocity, [0.; 2]);
        // 斜向沿墙行走时仅保留可通行轴，转身离开墙面应立即恢复水平速度。
        for now in 1001..=1500 {
            m.move_to(&room.collision, [x - 30, y + 40, 0], 1, now)?;
            assert_eq!((m.position()[0], m.walking_velocity[0], m.state), (x, 0., State::Moving));
        }
        assert!(m.position()[1] > y);
        m.move_to(&room.collision, [x + 30, y, 0], 100, 1600)?;
        assert!(m.position()[0] > x);
        Ok(())
    }

    /// 信徒状态 4 选择停步后冻结方向，到期后切到 5。中间更新不得重复抽取随机数。
    #[test]
    fn monster_walk_direction_clock() -> Result<()> {
        let (pvf, room, mut battle, _) = fixture()?;
        let mut info = battle.monsters[0].info.clone();
        info.monster_index = 260;
        info.monster_level = 29;
        info.monster_unique_id += 1;
        info.is_box_monster = 1;
        let origin = [300, 180, 0];
        battle.release_box_monster(&pvf, &room, info, origin, 0)?;
        let m = battle.monsters.last_mut().unwrap();
        let map = &room.collision;
        let target = [600, 280, 0];
        let mut draws = [80, 0, 0, 0].into_iter();
        m.change_native_ai_mode(4, 334)?;
        assert_eq!(m.native_mode_walk(map, Some(target), 334, || draws.next().unwrap())?, Walk::Direction([0; 2]));
        assert!(m.pending_walk(635).is_none());
        for now in 334..=634 {
            assert_eq!(m.native_mode_walk(map, Some(target), now, || panic!())?, Walk::Direction([0; 2]));
        }
        m.advance_pursuit_mode(true, 668, 1, || 0)?;
        assert_eq!(m.native_mode_walk(map, Some(target), 668, || 0)?, Walk::Direction([1, 1]));
        assert!(m.pending_walk(1069).is_none());
        assert_eq!(m.native_mode_walk(map, Some(origin), 1068, || panic!())?, Walk::Direction([1, 1]));
        Ok(())
    }

    /// 目标移动间歇与怪物短暂同格，间隔内不重选方向、不因经过旧坐标而换成待机。
    #[test]
    fn monster_walk_tracking() -> Result<()> {
        let (_, room, mut battle, _) = fixture()?;
        let m = &mut battle.monsters[0];
        let map = &room.collision;
        let [x, y, _] = m.position();
        let next = (x / 16 + 1) * 16;
        let mut previous = 0;
        for now in [0, 1, 50, 120, 230, 280, 300, 333, 350, 350, 399, 400] {
            let mut draws = 0;
            let step = m.tracking_walk(map, [next, y, 0], now, || {
                draws += 1;
                0
            });
            assert_eq!(draws, if now == 0 { 3 } else { 0 });
            assert_eq!(step, Walk::Direction([1, 0]));
            m.animation.advance(now)?;
            m.move_to(map, step, now - previous, now)?;
            assert_eq!(m.state, State::Moving);
            assert_eq!(m.animation.frame, Some((now / 333) as usize));
            previous = now;
        }
        assert!(m.position()[0] > next);
        let stop = m.tracking_walk(map, m.position(), 401, || 0);
        assert_eq!(stop, Walk::Direction([0, 0]));
        m.move_to(map, stop, 1, 401)?;
        assert_eq!(m.state, State::Waiting);
        assert_eq!(m.tracking_walk(map, [x, y, 0], 1401, || panic!()), stop);
        assert_eq!(m.tracking_walk(map, [x, y, 0], 1402, || 0), Walk::Direction([-1, 0]));
        m.set_master(Some(22), 1402);
        assert!(m.pending_walk(1402).is_none());
        m.tracking_walk(map, [x, y, 0], 1402, || 0);
        m.switch(State::Attack(0), 1402)?;
        assert!(m.pending_walk(1402).is_none());
        Ok(())
    }

    /// 固定 501D15 的方向命令，排除模式 4 的 20% 停步分支，仍由正式时钟推进移动和换模式。
    fn commit_goblin_walk(m: &mut Monster, now: i32) -> Result<()> {
        m.change_native_ai_mode(4, now)?;
        assert_eq!(m.movement_rate(), 330);
        let walk = m.choose_walk(walking::Mode::Approach, [1, 0], now, || 999);
        assert_eq!(walk, Walk::Direction([1, 0]));
        Ok(())
    }

    /// 丢失目标时保持已提交的方向，只有 5018D5 再次到期后 849A6D 才转入巡逻。
    #[test]
    fn monster_walk_vision() -> Result<()> {
        let (pvf, room, mut battle, _) = fixture()?;
        battle.install_control(11, None, 0);
        let [x, y, _] = battle.monsters[0].position();
        let mut player = actor(&pvf, 11, [x + 120, y, 0])?;
        player.runtime.attack_enabled = false;
        let map = &room.collision;
        battle.update(&mut player, map, 999, &[])?;
        assert!(battle.monsters[0].control.target.is_none());
        commit_goblin_walk(&mut battle.monsters[0], 1000)?;
        battle.update(&mut player, map, 1000, &[])?;
        let m = &battle.monsters[0];
        assert_eq!(m.state, State::Moving);
        assert!(m.control.target.is_some());
        let limit = m.sight.unwrap() * 2;
        player.runtime.physics.axes[0].position = (x + limit) as f32;
        for now in [0, 16, 16, 332, 332] {
            battle.update(&mut player, map, 1000 + now, &[])?;
            let m = &battle.monsters[0];
            assert!(m.control.target.is_none());
            assert_eq!(m.native_ai_mode.mode, 4);
            assert_eq!(m.state, State::Moving);
            assert_eq!(m.animation.frame, Some((now / (10000 / 33)) as usize));
        }
        battle.update(&mut player, map, 1333, &[])?;
        assert_eq!(battle.monsters[0].native_ai_mode.mode, 13);
        assert_eq!(battle.monsters[0].movement_rate(), 291);
        Ok(())
    }

    /// 未声明攻击间隔时，动作冷却尚未结束就算在前方攻击范围内也不能反复抽取、停步。
    #[test]
    fn monster_walk_cooldown() -> Result<()> {
        let (pvf, room, mut battle, _) = fixture()?;
        battle.install_control(11, None, 0);
        let m = &mut battle.monsters[0];
        Arc::get_mut(&mut m.data).unwrap().delay = None;
        // 以首次选敌为起点保留一秒动作冷却。
        m.next_attack = 2000;
        commit_goblin_walk(m, 1000)?;
        let [x, y, _] = m.position();
        let mut player = actor(&pvf, 11, [x + 40, y, 0])?;
        player.runtime.attack_enabled = false;
        for now in 0..=400 {
            for _ in 0..2 {
                battle.update(&mut player, &room.collision, 1000 + now, &[])?;
                let m = &battle.monsters[0];
                assert_eq!(m.state, State::Moving, "t={now}");
                assert_eq!(m.animation.frame, Some((now / (10000 / 33)) as usize));
            }
        }
        Ok(())
    }

    /// 7ABC10 的目的地更新和 501948 的重选方向独立。新命令替代未到期的方向，近轴依接令点裁剪。
    #[test]
    fn monster_walk_script() -> Result<()> {
        let (pvf, room, mut battle, _) = fixture()?;
        let path = "monster/newmonsters/aradman/grim_neuer/grim_neuer.mob";
        let doc = Doc::parse(&pvf.read(path)?)?;
        let m = &mut battle.monsters[0];
        Arc::get_mut(&mut m.data).unwrap().action =
            ai::Action::load(&pvf, &doc, path, 0, &battle.tables.operating)?;
        m.destination_mode = Some(0);
        let map = &room.collision;
        m.position = [500., 180., 0.];
        let goal = m.destination(Some(([523, 179, 0], 0, true)), map, 0, || 0);
        assert_eq!(goal, [523, 179, 0]);
        let right = m.tracking_walk(map, goal, 0, || 299);
        assert_eq!(right, Walk::Direction([1, 0]));
        m.move_to(map, right, 400, 400)?;
        assert_eq!(m.position(), [517, 180, 0]);
        assert_eq!(m.tracking_walk(map, goal, 499, || panic!()), right);
        let goal = m.destination(Some(([480, 180, 0], 0, true)), map, 500, || 0);
        let left = m.tracking_walk(map, goal, 500, || 0);
        assert_eq!(left, Walk::Direction([-1, 0]));
        assert_eq!(m.pending_walk(800), Some(left));
        assert_eq!(m.pending_walk(801), None);
        Ok(())
    }

    /// 同样的经过时间切成不同长度，检查斜走转直行、停步和动画帧，包括同毫秒多次重绘。
    #[test]
    fn monster_walk_cadence() -> Result<()> {
        let (_, room, battle, _) = fixture()?;
        let base = &battle.monsters[0];
        let [x, y, _] = base.position();
        let mut reference = None;
        for fps in [1000, 30, 60, 144, 600, 2000] {
            let mut m = Monster::spawn(base.data.clone(), base.info.clone(), base.position(), true, 0)?;
            let mut samples = Vec::new();
            let mut previous = 0;
            for n in 0..=fps * 3 {
                let now = n * 1000 / fps;
                m.animation.advance(now)?;
                m.move_to(&room.collision, [x + 100, y + 13, 0], now - previous, now)?;
                previous = now;
                if n % (fps / 2) == 0 {
                    samples.push((m.position(), m.state, m.animation.frame, m.walking_velocity));
                }
            }
            assert_eq!(m.position(), [x + 100, y + 13, 0]);
            assert_eq!(m.state, State::Waiting);
            assert_eq!(&samples, reference.get_or_insert_with(|| samples.clone()), "fps={fps}");
        }
        Ok(())
    }

    /// 505E20 完整函数的最终方向。同格停止，跨越相邻格即能移动，保持距离先调整目标列。
    #[test]
    fn monster_approach_path() -> Result<()> {
        let (_, room, mut battle, _) = fixture()?;
        let m = &mut battle.monsters[0];
        for (x, tx, ty, keep, expected) in [
            (500, 511, 180, None, [0, 0]), (500, 512, 180, None, [1, 0]),
            (527, 512, 180, None, [0, 0]), (528, 512, 180, None, [-1, 0]),
            (500, 500, 179, None, [0, -1]), (500, 500, 191, None, [0, 0]),
            (500, 500, 192, None, [0, 1]), (500, 512, 180, Some(40), [-1, 0]),
            (500, 556, 180, Some(40), [-1, 0]), (500, 557, 180, Some(40), [0, 0]),
            (500, 444, 180, Some(40), [1, 0]), (500, 443, 180, Some(40), [0, 0]),
        ] {
            m.position = [x as f32, 180., 0.];
            Arc::get_mut(&mut m.data).unwrap().keep_distance = keep;
            let step = m.approach_direction(&room.collision, [tx, ty, 0]);
            assert_eq!(step, expected, "{x} {tx} {ty} {keep:?}");
        }
        Ok(())
    }

    /// 洛兰移动 ANI 的 100 毫秒帧在模式 4 按 33% 播放。模拟一毫秒更新两次，检查位置与帧进度。
    #[test]
    fn goblin_same_millisecond_walk() -> Result<()> {
        let (pvf, room, mut battle, _) = fixture()?;
        battle.install_control(11, None, 0);
        let [x, y, _] = battle.monsters[0].position();
        let mut player = actor(&pvf, 11, [x + 120, y, 0])?;
        player.runtime.controlling = true;
        player.runtime.attack_enabled = false;
        player.runtime.damage.clock = || 0;
        player.runtime.damage.random.borrow_mut().seed = 123;
        let map = &room.collision;
        commit_goblin_walk(&mut battle.monsters[0], 1000)?;
        battle.update(&mut player, map, 1000, &[])?;
        let mut switches = 0;
        let mut frames = Vec::new();
        for now in 1..=1999 {
            battle.update(&mut player, map, 1000 + now, &[])?;
            let m = &battle.monsters[0];
            let before = (m.state, m.animation.frame, m.position, m.walking_velocity);
            battle.update(&mut player, map, 1000 + now, &[])?;
            let m = &battle.monsters[0];
            if before != (m.state, m.animation.frame, m.position, m.walking_velocity) {
                switches += 1;
            }
            if (now - 1) % 333 == 0 {
                frames.push(m.animation.frame);
            }
        }
        let m = &battle.monsters[0];
        assert_eq!(switches, 0, "frames={frames:?} state={:?}", m.state);
        assert_eq!(m.state, State::Moving);
        assert_eq!(m.animation.speed_percent, 33.);
        assert_eq!(frames, [0, 1, 2, 3, 4, 5, 0].map(Some));
        assert!((m.walking_velocity[0] - 47.19).abs() < 0.001);
        assert_eq!(m.position()[0], x + crate::physics::round_coordinate(47.19 * 1.999));
        Ok(())
    }

    /// 04 的平面速度在 ±5 以内仍然待机。相同走路状态不能重置已经进入的帧。
    #[test]
    fn goblin_peer_walk_clock() -> Result<()> {
        let (pvf, room, mut peer, group) = fixture()?;
        peer.install_control(22, Some(group), 0);
        let mut local = actor(&pvf, 22, [180, 60, 0])?;
        let map = &room.collision;
        let m = &peer.monsters[0];
        let standing = m.state_packet();
        let mut packet = MotionPacket {
            object: m.identity(),
            owner: [0x111, 11],
            room: [0; 2],
            position: m.position,
            velocity: [-42.9, 0., 0.],
            acceleration: [0; 3],
            remaining: [0; 3],
            direction: 0,
        };
        assert!(peer.receive_object(11, ObjectMessage::Motion(packet), map)?);
        assert_eq!(peer.monsters[0].animation.speed_percent, 30.);
        peer.update(&mut local, map, 334, &[])?;
        packet.velocity = [35.7, 28.5, 0.];
        assert!(peer.receive_object(11, ObjectMessage::Motion(packet), map)?);
        assert!(peer.receive_object(11, ObjectMessage::State(standing), map)?);
        assert_eq!(peer.monsters[0].animation.frame, Some(1));
        packet.velocity = [5., -5., 0.];
        assert!(peer.receive_object(11, ObjectMessage::Motion(packet), map)?);
        assert_eq!(peer.monsters[0].state, State::Waiting);
        assert_eq!(peer.monsters[0].animation.speed_percent, 100.);
        packet.velocity = [0., -5.1, 0.];
        assert!(peer.receive_object(11, ObjectMessage::Motion(packet), map)?);
        assert_eq!(peer.monsters[0].state, State::Moving);
        Ok(())
    }

    /// 状态 0 以移动倍率推进直行和斜行，状态 8 按攻击倍率播放，切换受击不能继承攻击速率。
    #[test]
    fn goblin_action_rates() -> Result<()> {
        let (_, room, mut battle, _) = fixture()?;
        let m = &mut battle.monsters[0];
        let start = m.position();
        let [x, y, _] = start;
        assert!(m.follow(&room.collision, [x + 50, y, 0], 100)?);
        assert!((m.walking_velocity[0] - 42.9).abs() < 0.001);
        assert_eq!(m.position()[0], x + 4);
        assert!(m.follow(&room.collision, [x + 50, y + 20, 0], 100)?);
        assert!((m.walking_velocity[0] - 35.7).abs() < 0.001);
        assert!((m.walking_velocity[1] - 28.5).abs() < 0.001);
        m.switch(State::Attack(0), 200)?;
        assert_eq!(m.animation.speed_percent, 40.);
        m.switch(State::Knockback(0), 210)?;
        assert_eq!(m.animation.speed_percent, 100.);
        Ok(())
    }

    /// 对真实的 467 条指定敌人的异常执行同一构造和 0E 回放，施法无目标时单独计数。
    #[test]
    fn goblin_equipment_status_catalog() -> Result<()> {
        use crate::character::{
            StateRequest,
            active_status::{ActiveStatus::{Sleep, Stun}, ActiveStatusSource},
            equipment_effects::{EquipmentEffects, status_request},
        };
        use dnf_pvf::equipment::{Catalog, EquipmentEffect as Effect, EquipmentTest};
        let (pvf, _, mut battle, group) = fixture()?;
        battle.install_control(11, Some(group), 0);
        let mut player = actor(&pvf, 11, [180, 60, 0])?;
        player.runtime.controlling = true;
        let source = ActiveStatusSource::character(&player.runtime)?;
        let catalog = Catalog::load_runtime(&pvf)?;
        let m = &mut battle.monsters[0];
        let mut counts = [0; 3];
        let mut random = EquipmentEffects::default();
        let states = &player.runtime.resources.statuses;
        for (&id, item) in &catalog.0 {
            if !(9..=18).contains(&item.slot) {
                continue;
            }
            let Some(p) = &item.parameters else {
                continue;
            };
            for ability in
                std::iter::once(&p.ability).chain(p.set.abilities.values().map(|s| &s.ability))
            {
                for c in &ability.conditions {
                    let mut duration = 0;
                    let mut timing = crate::character::equipment_effects::EffectDuration::default();
                    let mut enemy = false;
                    for effect in &c.effects {
                        match effect {
                            Effect::Target(name, _) => enemy = name == "enemy",
                            Effect::Duration(n) => duration = *n,
                            Effect::ActiveStatus(name, ..) if enemy => {
                                if c.tests
                                    .iter()
                                    .any(|t| matches!(t, EquipmentTest::Casting(_)))
                                {
                                    counts[0] += 1;
                                    continue;
                                }
                                counts[if name == "any" { 1 } else { 2 }] += 1;
                                let kind = random.equipment_status_kind(name).unwrap();
                                let effective = timing.resolve(duration, m.human_armor());
                                let slot =
                                    status_request(effect, kind, &states.table, MONSTER, effective)
                                        .unwrap();
                                if name == "any" && slot.duration == 0 {
                                    continue;
                                }
                                m.statuses = Some(Box::new(states.empty_like()));
                                let packet = m
                                    .equipment_status(&pvf, 11, slot, source, 0, 3)?
                                    .with_context(|| format!("未安装 {id} {kind:?}"))?;
                                let decoded =
                                    ActiveStatusPacket::decode_body(&packet.message()?.body)?;
                                assert_eq!(decoded, packet);
                                let applied = m
                                    .statuses
                                    .as_ref()
                                    .unwrap()
                                    .get(kind)
                                    .instances
                                    .first()
                                    .unwrap();
                                assert_eq!(applied.duration, i32::from(packet.duration), "{id}");
                                assert_eq!(
                                    applied.parameters,
                                    packet
                                        .parameters
                                        .iter()
                                        .copied()
                                        .map(i32::from)
                                        .collect::<Vec<_>>(),
                                    "{id}"
                                );
                                let duration = applied.duration;
                                if matches!(kind, Sleep | Stun) {
                                    // 补齐战斗更新的动作切换。睡眠进入四，眩晕进入九后才开始计时。
                                    m.advance_equipment(0, true)?;
                                    if kind == Sleep {
                                        m.advance_sleep(0)?;
                                        assert_eq!(m.state, State::Damage);
                                    } else {
                                        m.sync_hold(0, true)?;
                                        assert_eq!(m.state, State::Held);
                                    }
                                    m.advance_equipment(0, false)?;
                                    m.advance_equipment(duration - 1, false)?;
                                    assert!(m.status_kinds().contains(&kind), "{id} {kind:?}");
                                }
                                m.advance_equipment(duration, false)?;
                                assert!(m.status_kinds().is_empty(), "{id} {kind:?}");
                                if kind == Sleep {
                                    m.switch(State::Waiting, duration)?;
                                } else if kind == Stun {
                                    m.sync_hold(duration, true)?;
                                    assert_eq!(m.state, State::Waiting);
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        assert_eq!(counts, [2, 6, 459]);
        let id = player.z_skill();
        player.install_skills(&pvf, &[[id.try_into()?, 1]])?;
        player.receive_skill_use(&crate::character::skill_use::SkillUseNotification {
            skill: id.try_into()?,
            level: 1,
            remaining_mp: player.usage.mp.value,
            run_skill_hooks: false,
        })?;
        assert_eq!(player.runtime.action.getCurrentSkillIndex(), id);
        let level = player.runtime.skills.skills[&id].level;
        player.equipment_skill_level("fighter", id, 5);
        assert_eq!(player.runtime.skills.skills[&id].level, level);
        player.equipment_skill_level("swordman", id, 5);
        assert!(player.runtime.skills.skills[&id].level > level);
        player.receive_state(&StateRequest {
            state: CharacterState::Standing,
            arguments: vec![],
            priority: 0,
            sent: false,
        })?;
        assert_eq!(player.runtime.skills.skills[&id].level, level);
        assert!(player.runtime.character.temporary_skill_levels.is_empty());
        Ok(())
    }

    /// 逐件用登记条件核验本击的增伤、暴击、减伤与怪物属性，并检查没有修改共享模板。
    #[test]
    fn goblin_equipment_modifiers() -> Result<()> {
        use crate::character::equipment_effects::{EffectSource, damage::HitConditions};
        use dnf_pvf::equipment::{Catalog, EquipmentEffect as Effect, EquipmentTest as Test};
        let (pvf, _, mut battle, _) = fixture()?;
        let player = actor(&pvf, 11, [180, 60, 0])?;
        let r = &player.runtime;
        let m = &mut battle.monsters[0];
        let base = DamageCalculationInput {
            attack: AttackInfo {
                damage: 1000.,
                critical_hit: 100.,
                ..Default::default()
            },
            attacker: AttackerDamageProperties::initial_character(
                &r.attributes,
                r.queue.object_flags,
                r.level,
            )?,
            defender: DefenderDamageProperties::initial_character(
                &r.attributes,
                r.queue.object_flags,
                r.level,
            )?,
            event: DamageEvent::initial_character(0, 100, true, true),
            rules: battle.rules.clone(),
        };
        let catalog = Catalog::load_runtime(&pvf)?;
        let mut totals = [0; 4];
        for (&item, equ) in &catalog.0 {
            if !(9..=18).contains(&equ.slot) {
                continue;
            }
            let Some(p) = &equ.parameters else { continue };
            for c in std::iter::once(&p.ability)
                .chain(p.set.abilities.values().map(|a| &a.ability))
                .flat_map(|a| &a.conditions)
            {
                let mut enemy = false;
                for e in &c.effects {
                    match e {
                        Effect::Target(kind, _) => {
                            enemy = kind == "enemy";
                            continue;
                        }
                        Effect::Stat(change) if enemy => {
                            let initial = m.defense_values();
                            m.equipment_stat(change, 10000, 0);
                            let changed = m.defense_values();
                            match change.kind {
                                5 => assert_eq!(changed.defense[0], initial.defense[0] - 2500),
                                32 => assert_eq!(changed.defense[1], initial.defense[1] - 2500),
                                24 => assert_eq!(
                                    changed.elemental_resistance,
                                    initial.elemental_resistance.map(|v| v - 6)
                                ),
                                _ => panic!("未验证的怪物属性 {item}"),
                            }
                            m.advance_equipment(10000, true)?;
                            assert_eq!(m.defense_values().defense, initial.defense);
                            assert_eq!(
                                m.defense_values().elemental_resistance,
                                initial.elemental_resistance
                            );
                            totals[3] += 1;
                            continue;
                        }
                        Effect::IncreaseDamage(..)
                        | Effect::IncreaseCriticalDamage(..)
                        | Effect::AddAbsoluteDefense(..) => {}
                        _ => continue,
                    }
                    let rules = HitConditions::collect(
                        &[EffectSource {
                            enchant: None,
                            item,
                            slot: equ.slot,
                            set: None,
                            aura: None,
                            conditions: vec![c.clone()],
                        }],
                        0,
                    );
                    let mut input = base.clone();
                    if c.tests
                        .iter()
                        .any(|t| matches!(t, Test::AttackType(s) if s == "magical"))
                    {
                        input.attack.attack_type = 1;
                    }
                    rules.attack(&mut input, [0; 3], [150, 0, 0], 3);
                    rules.defend(&mut input, 19, 3, || Ok(100))?;
                    match e {
                        Effect::IncreaseDamage(_, n) => {
                            totals[0] += 1;
                            assert_eq!(
                                input.attacker.final_damage_bonus_percent, *n as f32,
                                "{item}"
                            );
                        }
                        Effect::IncreaseCriticalDamage(_, n) => {
                            totals[1] += 1;
                            assert_eq!(
                                input.attacker.critical_damage_multiplier,
                                1. + *n as f32 / 100.,
                                "{item}"
                            );
                        }
                        Effect::AddAbsoluteDefense(kind, _, n) => {
                            totals[2] += 1;
                            let mut expected = base.defender.flat_reduction;
                            for (i, name) in ["physical", "magical"].iter().enumerate() {
                                if kind == "all" || kind == name {
                                    expected[i] += *n as f32;
                                }
                            }
                            assert_eq!(input.defender.flat_reduction, expected, "{item}");
                            let mut unchanged = base.clone();
                            unchanged.attack.critical_hit = 0.;
                            unchanged.event.back_attack = false;
                            unchanged.event.counter_attack = false;
                            if c.tests.len() > 1 {
                                rules.defend(&mut unchanged, 20, 3, || Ok(100))?;
                                assert_eq!(
                                    unchanged.defender.flat_reduction, base.defender.flat_reduction,
                                    "{item}"
                                );
                            }
                        }
                        _ => unreachable!(),
                    }
                }
            }
        }
        assert_eq!(totals, [15, 2, 25, 3]);
        Ok(())
    }

    /// 用真实 EQU 的参数走本次伤害封送，并用哥布林检测解除、击退与反伤模板。
    #[test]
    fn goblin_equipment_damage() -> Result<()> {
        use crate::character::{
            active_status::StatusAttack,
            equipment_effects::{EffectSource, EquipmentEffects, damage::HitConditions},
        };
        use dnf_pvf::equipment::Catalog;
        let (pvf, _, mut battle, group) = fixture()?;
        battle.install_control(11, Some(group), 0);
        let mut player = actor(&pvf, 11, [180, 60, 0])?;
        player.runtime.controlling = true;
        let catalog = Catalog::load_runtime(&pvf)?;
        let source = |id| {
            let item = catalog.get(id).unwrap();
            EffectSource {
                enchant: None,
                item: id,
                slot: item.slot,
                set: None,
                aura: None,
                conditions: {
                    let p = item.parameters.as_ref().unwrap();
                    std::iter::once(&p.ability)
                        .chain(p.set.abilities.values().map(|s| &s.ability))
                        .flat_map(|a| a.conditions.iter().cloned())
                        .collect()
                },
            }
        };
        let r = &player.runtime;
        let mut input = DamageCalculationInput {
            attack: AttackInfo {
                damage: 1000.,
                critical_hit: 100.,
                ..Default::default()
            },
            attacker: AttackerDamageProperties::initial_character(
                &r.attributes,
                r.queue.object_flags,
                r.level,
            )?,
            defender: DefenderDamageProperties::initial_character(
                &r.attributes,
                r.queue.object_flags,
                r.level,
            )?,
            event: DamageEvent::initial_character(0, 100, false, false),
            rules: battle.rules.clone(),
        };
        let baseline = input.calculate(&mut InitialEnvironment)?;
        assert!(baseline.critical && baseline.damage > 0);
        let mut initial = input.clone();
        HitConditions::collect(&[source(20133), source(32007)], 0).attack(
            &mut input,
            [0; 3],
            [20, 0, 0], 3,
        );
        assert_eq!(input.attacker.final_damage_bonus_percent, 8.);
        assert_eq!(input.attacker.critical_damage_multiplier, 1.4);
        assert!(input.calculate(&mut InitialEnvironment)?.damage > baseline.damage);
        assert_eq!(initial.calculate(&mut InitialEnvironment)?, baseline);
        let defense = HitConditions::collect(&[source(10492), source(10889)], 0);
        let original = initial.defender.flat_reduction;
        defense.defend(&mut initial, 100, 3, || Ok(100))?;
        assert_eq!(initial.defender.flat_reduction, original.map(|v| v + 40.));
        let reduced = initial.calculate(&mut InitialEnvironment)?;
        assert!(reduced.critical && reduced.damage < baseline.damage);
        let mut effects = EquipmentEffects::default();
        let maximum = player.runtime.attributes.integer("[hp max]")?;
        player.runtime.hp.value = maximum / 2;
        effects.restore("HP", "%", 10, 1000, 0, &player)?;
        effects.advance_restores(&mut player, 1000)?;
        assert_eq!(player.runtime.hp.value, maximum / 2 + maximum / 10);
        let m = &mut battle.monsters[0];
        let base = m.defense_values().defense;
        let change = crate::global::status::CreateChangeStatus(5, false, -5.);
        m.equipment_stat(&change, 100, 0);
        m.attach_stat(&change, 100, 0, true);
        assert_eq!(m.defense_values().defense[0], base[0] - 10);
        m.disenchant();
        assert_eq!(m.defense_values().defense[0], base[0] - 5);
        m.advance_equipment(100, true)?;
        assert_eq!(m.defense_values().defense, base);
        m.equipment_knockback(22, false, 100)?;
        assert!(!matches!(m.state, State::Knockback(_)));
        m.equipment_knockback(11, false, 100)?;
        assert!(matches!(m.state, State::Knockback(_)));
        assert_eq!(m.state_packet().arguments.get(5), Some(&1));
        for index in StatusAttack::THORN {
            let m = &mut battle.monsters[0];
            m.hp = m.data.hp;
            let p = m.immediate_packet(index, 5, Some([0x111, 11]));
            let (_, packet) = battle.immediate_hit(&pvf, &mut player, p, None, None)?.unwrap();
            assert!(!packet.stuck);
            assert_eq!(battle.monsters[0].take_damage_reports().len(), 1);
        }
        Ok(())
    }

    /// 本体与投掷物共用受击入口；真实角色、目标控制端、远端回放与状态到期共用洛兰夹具。
    #[test]
    fn goblin_equipment_receiver() -> Result<()> {
        use crate::character::active_status::{ActiveStatus, ActiveStatusSource};
        let (pvf, _, mut battle, group) = fixture()?;
        battle.install_control(11, Some(group), 0);
        let mut player = actor(&pvf, 11, [100, 60, 0])?;
        player.runtime.controlling = true;
        let m = &mut battle.monsters[0];
        let id = m.identity();
        let attack = AttackInfo {
            absolute_damage: 5,
            damage_reaction: 0,
            ..Default::default()
        };
        let contact = || Contact {
            bounds: CollisionBox::from_bounds([0; 6]),
            direction: facing(true),
            facing: facing(true),
            custom: None,
        };
        let mut events = vec![];
        for controlling in [false, true] {
            player.runtime.controlling = controlling;
            Monster::strike(
                (&m.data, MONSTER, m.attack_stuck_penalty()),
                &m.attack_values(),
                id,
                m.position(),
                &mut events,
                &mut player,
                &battle.rules,
                &attack,
                1,
                contact(),
                &mut battle.effects,
            )?;
            assert_eq!(events.len(), if controlling { 2 } else { 0 });
        }
        assert_eq!(events[0].0.code(), 1);
        assert_eq!(events[1].0.code(), 6);
        assert_eq!(events[0].1.target, Some(id));
        assert!(events[1].1.damage > 0);
        let source = ActiveStatusSource::character(&player.runtime)?;
        let slot = crate::attack::AttackActiveStatus {
            status: ActiveStatus::Curse as i32,
            level: 33,
            duration: 20000,
            parameters: vec![20; 4],
            ..Default::default()
        };
        assert!(
            m.equipment_status(&pvf, 22, slot.clone(), source, 0, 3)?
                .is_none()
        );
        let packet = m.equipment_status(&pvf, 11, slot, source, 0, 3)?.unwrap();
        assert_eq!(m.status_kinds(), [ActiveStatus::Curse]);
        assert_eq!(m.attack_values().strength, m.data.attacker.strength - 20.);
        let raw = packet.message()?;
        let decoded = ActiveStatusPacket::decode_body(&raw.body)?;
        let (_, _, mut replica, group) = fixture()?;
        replica.install_control(22, Some(group), 0);
        assert!(!replica.receive_monster_status(&pvf, 22, &decoded, source, 0)?);
        assert!(replica.receive_monster_status(&pvf, 11, &decoded, source, 0)?);
        assert_eq!(replica.monsters[0].status_kinds(), [ActiveStatus::Curse]);
        // 4BFA9A 的单精度 0.01 略小于百分之一，原 20000 经 CRT 截断到 19999。
        assert_eq!(packet.duration, 19999);
        m.advance_equipment(19998, true)?;
        assert_eq!(m.status_kinds(), [ActiveStatus::Curse]);
        m.advance_equipment(19999, true)?;
        assert!(m.status_kinds().is_empty());
        assert_eq!(m.attack_values().strength, m.data.attacker.strength);
        let pos = m.position();
        let n = battle.equipment_targets(pos, 0, "enemy near", 1);
        assert_eq!(n[0].0, id);
        assert!(
            battle
                .equipment_targets([pos[0] + 1, pos[1], pos[2]], 0, "enemy near", 1)
                .is_empty()
        );
        Ok(())
    }

    /// 洛兰哥布林的命中通知驱动两件真实 EQU，经可靠队列在另一端查回相同元素和持续时间。
    #[test]
    fn goblin_equipment_attack() -> Result<()> {
        use crate::character::equipment_effects::{
            EffectSource, EquipmentEffects, EquipmentEvent, probability_draw,
        };
        use dnf_pvf::equipment::{Catalog, EquipmentEffect};
        let (pvf, _, mut battle, group) = fixture()?;
        battle.install_control(22, Some(group), 0);
        let mut player = actor(&pvf, 22, [180, 60, 0])?;
        player.runtime.controlling = true;
        let target = &mut battle.monsters[0];
        let before = target.hp;
        let mut packet = HitPacket {
            attacker: [0x111, 22],
            target: target.identity(),
            contact_x_bits: 0,
            contact_remaining: [0; 5],
            random_seed: 0,
            stuck: true,
        };
        let mut attack = AttackInfo {
            weapon_damage_apply: true,
            ..Default::default()
        };
        attack.elemental_properties.insert(1);
        // 当前角色控制攻击，怪物由另一端控制。本端既不能写怪物生命，也不能在闪避或重放时触发。
        for (fresh, stuck, received, count) in [
            (true, true, true, 0),
            (true, false, true, 2),
            (false, false, false, 2),
        ] {
            if fresh {
                player.runtime.resources.install_attack(Some(&attack));
            }
            packet.stuck = stuck;
            let local = hit::LocalHit {
                score: &mut battle.score,
                equipment: &mut battle.equipment_hits,
                now: 0,
            };
            assert_eq!(
                target.receive_attack(
                    &mut player,
                    &packet,
                    false,
                    &battle.rules,
                    &mut battle.effects,
                    Some(local)
                )?,
                received
            );
            assert_eq!(battle.equipment_hits.len(), count);
            assert_eq!(target.hp, before);
        }
        assert_eq!(battle.equipment_hits[0].0.code(), 4);
        assert_eq!(battle.equipment_hits[1].0.code(), 0);
        let ctx = &battle.equipment_hits[1].1;
        assert_eq!(ctx.target, Some(target.identity()));
        assert_eq!(ctx.elements, [1]);
        let catalog = Catalog::load_runtime(&pvf)?;
        for (id, name, probability) in [(22131, "light", 3), (26183, "fire", 1)] {
            let item = dnf_protocol::player::EquippedItem {
                id,
                slot: catalog.get(id)?.slot,
                durability: 1,
                additional: 0,
                attribute: 0,
                look: 0,
                enchant: 0,
                enhance_type: 0,
                enhance_value: 0,
                avatar_sockets: vec![],
            };
            let sources = EffectSource::collect(&catalog, &[item], &[])?;
            let mut sender = EquipmentEffects::default();
            let mut receiver = EquipmentEffects::default();
            let seed = (0..10000)
                .find(|&s| probability_draw(s, 0) < probability * 100)
                .unwrap();
            sender.enter(seed, 0, &sources);
            receiver.enter(seed, 0, &sources);
            let mut trigger = |time| {
                sender.trigger(
                    packet.attacker,
                    EquipmentEvent::AttackSuccess,
                    ctx,
                    time,
                    &mut Default::default(),
                )
            };
            let activated = trigger(0)?;
            assert_eq!(activated.len(), 1);
            assert!(trigger(1)?.is_empty());
            let messages = transfer(1, vec![activated[0].packet.message()?])?;
            assert_eq!(messages.len(), 1);
            let decoded = EquipmentEffectPacket::decode_body(&messages[0].body)?;
            assert_eq!(decoded, activated[0].packet);
            let remote = receiver.receive(decoded, 3)?.unwrap();
            for activation in [&activated[0], &remote] {
                assert!(activation.timed_effects().any(
                    |(e, duration)| matches!(e, EquipmentEffect::ElementalWeapon(n) if n == name)
                        && duration == 30000
                ));
            }
        }
        Ok(())
    }

    /// 4C221C 的加值只用于打断攻击的那一次。再击同一已浮空目标仍读原 ATK。
    #[test]
    fn goblin_counter_launch() -> Result<()> {
        let (_, _, mut host, group) = fixture()?;
        host.install_control(11, Some(group), 0);
        let m = &mut host.monsters[0];
        let attack = AttackInfo {
            damage_reaction: 2,
            lift_up: 400,
            hit_integer: 0,
            ..Default::default()
        };
        m.switch(State::Attack(0), 0)?;
        for (now, expected) in [(0, 450), (16, 400)] {
            m.apply_damage(1, Some(11), &attack, MovementDirection::Left, 0, now)?;
            let packet = m.state_packet();
            assert_eq!(packet.state, 4);
            assert_eq!(packet.arguments[4], expected);
        }
        Ok(())
    }

    /// 洛兰 1 级哥布林使用真实恢复值。暂停结束才开始计时，连击切换主体并从本次命中重新计时。
    #[test]
    fn goblin_hit_recovery() -> Result<()> {
        let (pvf, room, mut host, group) = fixture()?;
        host.install_control(11, Some(group), 0);
        let mut player = actor(&pvf, 11, [180, 60, 0])?;
        let attack = AttackInfo {
            hit_scale: 1.,
            hit_integer: 90,
            hit_attack_type: 0,
            ..Default::default()
        };
        let m = &mut host.monsters[0];
        m.apply_damage(1, Some(11), &attack, MovementDirection::Left, 0, 0)?;
        let State::Knockback(i) = m.state else {
            panic!("missing knockback")
        };
        assert_eq!(m.reaction.runtime.knockback_duration_ms, 375);
        let pos = m.position();
        for now in [89, 90, 106] {
            host.update(&mut player, &room.collision, now, &[])?;
            let m = &host.monsters[0];
            assert_eq!(m.position() == pos, now <= 90);
            assert_eq!(m.state, State::Knockback(i));
        }
        let m = &mut host.monsters[0];
        m.apply_damage(1, Some(11), &attack, MovementDirection::Left, 0, 106)?;
        assert_eq!(m.state, State::Knockback(1 - i));
        for now in [196, 465, 570, 571] {
            host.update(&mut player, &room.collision, now, &[])?;
            let m = &host.monsters[0];
            assert_eq!(
                m.state,
                if now < 571 {
                    State::Knockback(1 - i)
                } else {
                    State::Waiting
                }
            );
            assert_eq!(m.reaction.axes.is_some(), now < 571);
            assert!(!host.open());
        }
        Ok(())
    }

    /// 原控制者在硬直中掉线，继任者沿 04 的实时位置、速度和剩余时间继续，不能重新开始 375 毫秒。
    #[test]
    fn goblin_takeover_during_hit() -> Result<()> {
        let (pvf, room, mut peer, group) = fixture()?;
        peer.install_control(22, Some(group), 0);
        let mut local = actor(&pvf, 22, [180, 60, 0])?;
        let map = &room.collision;
        let m = &mut peer.monsters[0];
        let id = m.identity();
        let pos = m.position;
        let mut motion = MotionPacket {
            object: id,
            owner: [0x111, 11],
            room: [0; 2],
            position: pos,
            velocity: [400., 0., 0.],
            acceleration: [-2666, 0, 0],
            remaining: [150, 0, 0],
            direction: 0,
        };
        let hit = || {
            ObjectMessage::State(SetStatePacket {
                network_id: id[0],
                object_id: id[1],
                state: 3,
                arguments: vec![0, 100, 0, 0, 0],
            })
        };
        assert!(peer.receive_object(11, hit(), map)?);
        assert!(peer.receive_object(11, ObjectMessage::Motion(motion), map)?);
        peer.update(&mut local, map, 100, &[])?;
        motion.position[0] += 26.;
        motion.velocity[0] = 133.4;
        motion.remaining[0] = 50;
        assert!(peer.receive_object(11, ObjectMessage::Motion(motion), map)?);
        peer.reset_peer();
        assert!(peer.receive_object(11, hit(), map)?);
        assert!(peer.receive_object(11, ObjectMessage::Motion(motion), map)?);
        assert!(peer.retain_control(None));
        peer.update(&mut local, map, 150, &[])?;
        let m = &peer.monsters[0];
        assert_eq!(m.master(), Some(22));
        assert!(m.position[0] > motion.position[0]);
        assert_eq!(m.reaction.axes.unwrap()[0].velocity, 0.);
        peer.update(&mut local, map, 374, &[])?;
        assert_eq!(peer.monsters[0].state, State::Knockback(0));
        peer.update(&mut local, map, 375, &[])?;
        assert_eq!(peer.monsters[0].state, State::Waiting);
        Ok(())
    }

    /// 双端从真实洛兰地图加载。经过可靠报文的重复投递，站立受击、浮空、着地、起身都由原控制端推进。
    #[test]
    fn goblin_reaction_sync() -> Result<()> {
        check_reaction_sync(3, 0, 1, 1, &[0, 1, 2, 2, 3, 4])
    }

    /// 丛林僵尸、饥饿僵尸、骨狱息和卡尔扎克共用 838A60，反弹和躺地都要跳过前段。
    #[test]
    fn zombie_reaction_sync() -> Result<()> {
        for (map, row, index) in [(2801, 0, 210), (2811, 0, 211), (2826, 3, 212), (2811, 4, 50001)] {
            check_reaction_sync(map, row, 18, index, &[0, 1, 2, 2, 3, 4])?;
        }
        Ok(())
    }

    /// 龙人、教徒和人偶师的反弹入口不同，尤其 7FC3C0 的 3、2 仍应按 4CCA45 前进一帧。
    #[test]
    fn dungeon_reaction_sync() -> Result<()> {
        check_reaction_sync(1601, 4, 18, 70, &[0, 1, 2, 2, 3, 4])?;
        check_reaction_sync(3001, 0, 28, 260, &[0, 1, 2, 1, 2, 3])?;
        check_reaction_sync(1802, 4, 20, 37, &[0, 1, 2, 3, 4, 4])
    }

    /// 控制端和接收端使用同一份地图，检查 05 到达时两端实际选中的阶段起始帧。
    fn check_reaction_sync(map_index: u16, row: u8, level: u8, index: u16, frames: &[usize; 6]) -> Result<()> {
        let (pvf, room, mut host, group) = placement_fixture(map_index, row, level)?;
        let (_, _, mut peer, _) = placement_fixture(map_index, row, level)?;
        assert_eq!(host.monsters[0].info.monster_index, index);
        host.install_control(11, Some(group), 0);
        peer.install_control(22, Some(group), 0);
        let mut local = actor(&pvf, 11, [180, 60, 0])?;
        let mut remote = actor(&pvf, 22, [170, 60, 0])?;
        let map = &room.collision;
        let mut airborne = false;
        let mut states = vec![];
        let mut sequences = [Vec::new(), Vec::new()];
        for now in (0..=4000).step_by(16) {
            if now == 0 || now == 400 {
                let attack = AttackInfo {
                    damage_reaction: if now == 0 { 1 } else { 2 },
                    hit_scale: 1.,
                    hit_attack_type: 0,
                    hit_integer: 0,
                    lift_up: 400,
                    ..Default::default()
                };
                host.monsters[0].apply_damage(
                    1,
                    Some(22),
                    &attack,
                    MovementDirection::Left,
                    0,
                    now,
                )?;
            }
            host.update(&mut local, map, now, &[&remote])?;
            peer.update(&mut remote, map, now, &[&local])?;
            let mut out = vec![];
            host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
            for msg in transfer(0, out)? {
                if !matches!(msg.opcode, MOTION | SET_STATE | SET_HP) {
                    continue;
                }
                let packet =
                    ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| peer.motion(id))?
                        .unwrap();
                if let ObjectMessage::State(p) = &packet {
                    states.push(p.state);
                    if p.state == 3 || p.state == 4 {
                        assert_eq!(p.arguments.len(), 5);
                    }
                }
                assert!(peer.receive_object(11, packet, map)?);
                if msg.opcode == SET_STATE {
                    assert_eq!(host.monsters[0].animation.frame, peer.monsters[0].animation.frame);
                }
            }
            let (a, b) = (&host.monsters[0], &peer.monsters[0]);
            assert_eq!(a.state, b.state, "{now}");
            assert_eq!(a.reaction.arguments, b.reaction.arguments);
            // 04 在本轮 update 后到达，接收端在下一轮按新速度选下降帧。
            for (m, sequence) in [a, b].into_iter().zip(&mut sequences) {
                if m.state == State::Damage {
                    let sample = (m.reaction.arguments[1], m.animation.frame.unwrap());
                    if sequence.last() != Some(&sample) {
                        sequence.push(sample);
                    }
                }
            }
            assert_eq!(a.hp, b.hp);
            airborne |= b.position()[2] > 0;
            if now > 400 && matches!(a.state, State::Waiting | State::Moving) {
                assert_eq!(b.position()[2], 0);
                break;
            }
        }
        assert!(airborne);
        for sequence in sequences {
            let expected: Vec<_> = [0, 0, 0, 1, 1, 2].into_iter().zip(frames.iter().copied()).collect();
            assert_eq!(sequence, expected, "MOB {index}");
        }
        assert!(states.starts_with(&[3, 0, 4]), "{states:?}");
        assert!(states.ends_with(&[1, 0]), "{states:?}");
        Ok(())
    }

    /// 05、0C 沿同一死亡时钟驱动一次尸块。频道 38 无论早晚到达都不能重新显示主体或再次发射。
    #[test]
    fn death_effect_once() -> Result<()> {
        for hp_first in [true, false] {
            let (pvf, room, mut battle, group) = fixture()?;
            battle.install_control(22, Some(group), 0);
            let map = &room.collision;
            let mut player = actor(&pvf, 22, [180, 60, 0])?;
            let identity = battle.monsters[0].identity();
            let hp = ObjectMessage::Hp(HpPacket {
                identity,
                requested: 0,
                decrease: battle.monsters[0].hp,
            });
            let state = ObjectMessage::State(SetStatePacket {
                network_id: identity[0],
                object_id: identity[1],
                state: CharacterState::Dead.native_code() as u8,
                arguments: vec![4],
            });
            let messages = if hp_first { [hp, state] } else { [state, hp] };
            for message in messages {
                assert!(battle.receive_object(11, message, map)?);
            }
            if hp_first {
                battle.monsters[0].confirm_death()?;
            }
            assert!(battle.monsters[0].visible());
            assert!(battle.update(&mut player, map, 250, &[])?.is_empty());
            assert_eq!(battle.death_effects.len(), 1);
            assert_eq!(battle.death_effects[0].action, 4);
            assert!(!battle.monsters[0].visible());
            assert_eq!(battle.open(), hp_first);
            battle.monsters[0].confirm_death()?;
            assert!(battle.open());
            assert!(battle.update(&mut player, map, 500, &[])?.is_empty());
            assert!(battle.death_effects.is_empty());
            assert!(!battle.monsters[0].visible());
        }
        Ok(())
    }

    /// 38 可先于整个对等批次，也可夹在零 HP 和 05 之间。浮空末帧只校正一次死亡的显示。
    #[test]
    fn death_effect_late_packets() -> Result<()> {
        for confirm_first in [true, false] {
            let (pvf, room, mut battle, group) = fixture()?;
            let map = &room.collision;
            battle.install_control(22, Some(group), 0);
            let mut player = actor(&pvf, 22, [180, 60, 0])?;
            let id = battle.monsters[0].identity();
            let hp = battle.monsters[0].hp;
            let state = |action| ObjectMessage::State(SetStatePacket {
                network_id: id[0],
                object_id: id[1],
                state: CharacterState::Dead.native_code() as u8,
                arguments: vec![action],
            });
            let motion = |z| ObjectMessage::Motion(MotionPacket {
                object: id,
                owner: [0x111, 11],
                room: [0; 2],
                position: [244., 261., z],
                velocity: [0.; 3],
                acceleration: [0; 3],
                remaining: [0; 3],
                direction: 1,
            });
            if confirm_first {
                battle.monsters[0].confirm_death()?;
            } else {
                assert!(battle.receive_object(11, ObjectMessage::Hp(HpPacket {
                    identity: id, requested: 0, decrease: hp,
                }), map)?);
            }
            assert!(battle.update(&mut player, map, 32, &[])?.is_empty());
            assert!(battle.receive_object(11, motion(-1.), map).is_err());
            assert!(battle.receive_object(11, motion(16.), map)?);
            battle.monsters[0].confirm_death()?;
            assert!(!battle.receive_object(11, ObjectMessage::Hp(HpPacket {
                identity: id, requested: hp, decrease: -hp,
            }), map)?);
            assert!(!battle.receive_object(22, state(0), map)?);
            assert!(!battle.receive_object(11, state(6), map)?);
            assert!(battle.receive_object(11, state(4), map)?);
            let at = death::duration(battle.monsters[0].max_hp(), id[1]);
            assert!(battle.update(&mut player, map, at, &[])?.is_empty());
            assert_eq!(battle.death_effects.len(), 1);
            let effect = &battle.death_effects[0];
            assert_eq!((effect.identity, effect.position, effect.action), (id, [244, 261, 16], 4));
            assert!(!battle.receive_object(11, motion(0.), map)?);
            assert!(!battle.receive_object(11, state(3), map)?);
            assert!(battle.update(&mut player, map, at + 32, &[])?.is_empty());
            assert!(battle.death_effects.is_empty());
            assert!(battle.open());
        }
        Ok(())
    }

    /// 召唤物的零 HP 和 17 同一帧抵达，保留死亡时钟至首次到期。直接注销的活体立即清理。
    #[test]
    fn summon_death_and_destroy() -> Result<()> {
        for killed in [true, false] {
            let (pvf, room, mut battle, group) = fixture()?;
            let map = &room.collision;
            battle.install_control(22, Some(group), 0);
            let owner = actor(&pvf, 11, [500, 180, 0])?;
            let mut player = actor(&pvf, 22, [180, 60, 0])?;
            let packet = native_summon()?;
            let identity = packet.monsters[0].identity;
            assert!(battle.receive_summon(&pvf, map, &owner, packet, 0)?);
            assert!(battle.receive_master(11, identity, 11));
            let has_effect = battle.monsters[1].data.die_effect.is_some();
            if killed {
                let hp = ObjectMessage::Hp(HpPacket {
                    identity,
                    requested: 0,
                    decrease: battle.monsters[1].hp,
                });
                assert!(battle.receive_object(11, hp, map)?);
            }
            assert!(battle.receive_object(11, ObjectMessage::Destroy(identity), map)?);
            assert!(!battle.receive_object(11, ObjectMessage::Destroy(identity), map)?);
            for now in [32, 250, 500] {
                assert!(battle.update(&mut player, map, now, &[&owner])?.is_empty());
                assert_eq!(
                    battle.death_effects.len(),
                    usize::from(killed && has_effect && now == 250)
                );
                assert_eq!(battle.monsters.len(), 1 + usize::from(killed && now < 500));
            }
        }
        Ok(())
    }

    /// 频道与对等包分两条连接抵达。用洛兰的实际怪物验证两次零 HP、路由重建、换主和迟到的 38。
    #[test]
    fn take_over_during_death() -> Result<()> {
        let (pvf, room, mut battle, mut group) = fixture()?;
        battle.install_control(22, Some(group), 0);
        let identity = battle.monsters[0].identity();
        let remaining = battle.monsters[0].hp / 2;
        assert!(remaining > 0);
        let lethal = || {
            ObjectMessage::Hp(HpPacket {
                identity,
                requested: 0,
                decrease: remaining,
            })
        };
        assert!(battle.receive_object(
            11,
            ObjectMessage::Hp(HpPacket {
                identity,
                requested: remaining,
                decrease: remaining
            }),
            &room.collision
        )?);
        for _ in 0..2 {
            assert!(battle.receive_object(11, lethal(), &room.collision)?);
        }
        battle.reset_peer();
        assert_eq!(battle.monsters[0].hp, 0);
        assert!(!battle.open());
        let mut player = actor(&pvf, 22, [180, 60, 0])?;
        group.members[0] = None;
        group.leader = 1;
        assert!(battle.retain_control(Some(group)));
        assert_eq!(battle.monsters[0].master(), None);
        assert!(
            battle
                .update(&mut player, &room.collision, 32, &[])?
                .is_empty()
        );
        assert_eq!(battle.monsters[0].master(), Some(22));
        assert_eq!(battle.monsters[0].hp, remaining);
        assert_ne!(battle.monsters[0].state, State::Down);
        assert!(!battle.receive_object(11, lethal(), &room.collision)?);
        battle.monsters[0].confirm_death()?;
        battle.reset_peer();
        battle.monsters[0].take_control(64)?;
        assert_eq!(battle.monsters[0].hp, 0);
        assert!(battle.open());
        Ok(())
    }
}
