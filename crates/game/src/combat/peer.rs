//! CNRDUdpModule 发送时保留本机消费，接收端按 51CC50 的完整身份分派。职业只产生动作与对象。
use crate::global::object::{GetState, IsMyControlObject};
use crate::{
    character::{
        StateRequest, movement::MovementDirection, player_skill_environment::PlayerSkillOutput,
        skill_use::SkillUseNotification, state::CharacterState,
    },
    jobs::player::PlayerCharacter,
    passive_object::ObjectWorld,
    world::{CNRDMap, CollisionFootprint},
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::{nudp::PeerMessage, peer::*};

/// A1242 对应 4F8E50 的空附加区。按原身份登记到调用方的待发槽，公共提交点统一编码。
#[allow(non_snake_case)]
pub(crate) fn SendChangeSkillEffectPacket(
    source: Option<[u16; 2]>,
    skill: u8,
    pending: &mut Option<SkillEffectPacket<0>>,
) {
    *pending = source.map(|identity| SkillEffectPacket { identity, skill, data: [] });
}

/// 4FA3A0 立即创建，+2A0 的站立请求后提交。跨帧时仅对当前批次之前、同一创建者的退出恢复原顺序。
fn owner_returns_to_standing(out: &[PeerMessage], owner: Option<[u16; 2]>) -> bool {
    out.last()
        .filter(|msg| msg.opcode == SET_STATE)
        .and_then(|msg| SetStatePacket::decode_body(&msg.body).ok())
        .is_some_and(|s| {
            Some([s.network_id, s.object_id]) == owner
                && CharacterState::from_native(s.state.into()) == CharacterState::Standing
        })
}

impl crate::passive_object::PassiveObject {
    /// 4FD040 先发布状态。若 05h 回调本身产生 15h，提交到该状态为止，保留后续请求的顺序。
    pub(crate) fn publish_action_requests(&mut self, out: &mut Vec<PeerMessage>, through: Option<u8>) -> Result<()> {
        let (Some([network_id, object_id]), Some(queue)) = (self.peer_id, &mut self.action_requests) else {
            return Ok(());
        };
        let count = match through {
            None => queue.len(),
            Some(state) => queue.iter().position(|&s| s == state).map_or(0, |i| i + 1),
        };
        for state in queue.drain(..count) {
            out.push(ObjectMessage::State(SetStatePacket {
                network_id, object_id, state, arguments: Vec::new(),
            }).message()?);
        }
        Ok(())
    }
}

impl ObjectWorld {
    /// 69F610 的墙体需要等父亲取到网络号才写定点创建，首帧即失效的直线弹另在回收表中。
    pub(crate) fn pending_creations(&self) -> bool {
        !self.retired_shots.is_empty() || self.instances.iter().any(|o| {
            o.rose_state_pending() || o.stationary_creation.is_some() || o.creation.is_some() || o.particle_creation.is_some()
                || (o.definition.index == 23022 && !self.remote && !o.dead && o.peer_id.is_none())
        })
    }

    /// 4FA610 把角色原座位分给新实例。只在控制端实际发送时登记一次。
    pub fn publish_creations(&mut self, seat: u8, out: &mut Vec<PeerMessage>) -> Result<()> {
        self.publish_from(seat, out, 0, None)
    }

    /// 4FA528、51E7F0 在跨席创建时从发射席取号，登记与后续 17 仍在原来源物件表。
    pub(crate) fn publish_from(&mut self, seat: u8, out: &mut Vec<PeerMessage>,
        start: usize, mut allocator: Option<&mut ObjectWorld>) -> Result<()> {
        let first = out.len();
        let mut precedes_exit = false;
        let mut before_state = Vec::new();
        // 4FA610 已创建、但在第一次遍历中撞墙的直线弹仍须先于地形子物件和 17h 上网。
        if start == 0 && allocator.is_none() {
            for (mut p, order) in std::mem::take(&mut self.retired_shots) {
                p.identity[0] = passive_network(seat);
                if self.summon_ids.contains(&p.identity[1]) || self.reserved_summons.contains(&p.identity[1]) {
                    p.identity[1] = self.allocate_id()?;
                }
                ensure!(self.published.insert(p.identity), "duplicate retired passive object");
                let message = ObjectMessage::Create(p).message()?;
                if let Some(at) = order {
                    before_state.push((at, message));
                } else {
                    out.push(message);
                }
            }
        }
        // 66164B 的首发可能与开火阶段在同一帧。已登记的队伍在队员弹丸之前发 05。
        for o in &mut self.instances[start..] {
            if o.rose_firing() { o.publish_rose(out)?; }
        }
        let mut burst=Vec::new();
        for i in start..self.instances.len() {
            if matches!(self.instances[i].definition.index,22250|22252) {self.bind_g_manager(i)?;}
            if self.instances[i].definition.index==22248 && self.instances[i].particle_creation.is_some(){self.publish_g_shot(out);}
            if self.instances[i].definition.index==23022 {self.publish_wall_piece(i);}
            let o = &self.instances[i];
            let mut uid = o.id as u16;
            // 物件已经进入动作表，改动本地编号会让待发命令找不到来源。只为冲突的网络号另行分配。
            if let Some(pool) = allocator.as_deref_mut() {
                uid = pool.allocate_id()?;
                self.instances[i].bind_separate_controller(true);
            } else if (o.stationary_creation.is_some() || o.creation.is_some() || o.particle_creation.is_some())
                && (self.summon_ids.contains(&uid) || self.reserved_summons.contains(&uid)) {
                uid = self.allocate_id()?;
            }
            if self.instances[i].stationary_creation.is_some()
                && matches!(self.instances[i].definition.index,22279..=22281) {
                self.bind_emp_publication(i,[passive_network(seat),uid],out)?;
            }
            if self.instances[i].definition.index==24020 {self.publish_baekho_request(i,out);}
            let o = &mut self.instances[i];
            if let Some(creation) = o.stationary_creation.take() {
                use crate::passive_object::StationaryCreation;
                let id = [passive_network(seat), uid];
                ensure!(self.published.insert(id), "duplicate stationary object");
                o.peer_id = Some(id);
                o.bind_warning_identity(id);
                o.action_requests.get_or_insert_with(Vec::new);
                let message = match *creation {
                    StationaryCreation::ShockWaveArea(mut p, target) => {
                        p.identity=id;
                        p.message_with_secondary(target)
                    }
                    // 701259、4FA49B 的第二归属同为施放角色。
                    StationaryCreation::VeiledCut(mut p, owner) => {
                        p.identity = id;
                        p.message_with_secondary(owner)
                    }
                    StationaryCreation::WaveSpinArea(mut p) => { p.identity=id; p.message() }
                    StationaryCreation::WillDriver(mut p) => {
                        // 一次更新跨过第 3、5 帧时，76281F 的创建仍须早于 767D3A 的退出。
                        precedes_exit |= p.data[0] == 0 && owner_returns_to_standing(&out[..first], p.owner);
                        p.identity = id;
                        p.message()
                    }
                    StationaryCreation::EarthBreak(mut p) => {
                        // 6E49C6 和 6E4A7F 的两次定点创建都在 6EB79B 申请站立前完成。
                        precedes_exit |= owner_returns_to_standing(&out[..first], p.owner);
                        p.identity = id;
                        p.message()
                    }
                    StationaryCreation::Empty(mut p, secondary) => {
                        p.identity = id;
                        p.message_with_secondary(secondary)
                    }
                    StationaryCreation::KallaFire(mut p) => { p.identity = id; p.message() }
                    StationaryCreation::Additional(mut p,data) => {
                        if matches!(p.index, 24004 | 24005 | 24023 | 24026) {
                            precedes_exit |= owner_returns_to_standing(&out[..first], p.owner);
                        }
                        // 7203E3、72060D、7209F5、728263 末发先于同帧退出，714DD0 的跳射则在进入时立即创建。
                        if matches!(p.index, 22273..=22276) && let Some(msg)=out[..first].last()
                            && msg.opcode==SET_STATE && let Ok(q)=SetStatePacket::decode_body(&msg.body)
                            && p.owner==Some([q.network_id,q.object_id]) {
                            precedes_exit = true;
                        }
                        // 71FC4F 的双枪可在一次长帧内同时跨过投掷帧和末帧，先登记两件 15 再退出角色。
                        if matches!(p.index,22254|24009|24010|24011|24019|24020|24033) {precedes_exit |= owner_returns_to_standing(&out[..first],p.owner);}
                        // 6E0D24、6E3895、6E3FA9 的创建先于该角色随后提交的退出或阶段切换。
                        // 719A1D 的 22278 由进入施法 [1] 创建，必须保留该次 05h 在母弹及 22279 之前。
                        if matches!(p.index,21013|21018|21028|dnf_protocol::peer::GAEBOLG_PUNCH|22237|22253|24030){
                            precedes_exit |= out[..first].last().filter(|msg|msg.opcode==SET_STATE)
                                .and_then(|msg|SetStatePacket::decode_body(&msg.body).ok())
                                .is_some_and(|s|Some([s.network_id,s.object_id])==p.owner);
                        }
                        p.identity=id;
                        o.additional_creation_message(&p, &data)
                    }
                    StationaryCreation::SunBurst(mut p,owner) => { p.identity=id; p.message_with_secondary(owner) }
                    StationaryCreation::Vane(mut p, owner) => {
                        p.identity = id;
                        p.message_with_secondary(owner)
                    }
                    StationaryCreation::GhostDrive(mut p, owner) => {
                        p.identity = id;
                        p.message_with_secondary(owner)
                    }
                    StationaryCreation::Hop(mut p) => {
                        p.identity=id;
                        p.message()
                    }
                    StationaryCreation::Scaled(mut p) => {
                        p.identity = id;
                        p.message()
                    }
                    StationaryCreation::BlacheSwamp(mut p) => { p.identity=id; p.message() }
                    StationaryCreation::Blache(mut p) => { p.identity=id; p.message() }
                    StationaryCreation::OutRageFloor(mut p) => { p.identity=id; p.message() }
                    StationaryCreation::OutRageBlood(mut p) => { p.identity=id; p.message() }
                    StationaryCreation::Hellbenter(mut p) => { p.identity=id; p.message() }
                    StationaryCreation::GuardWave(mut p) => {
                        p.identity = id;
                        p.message()
                    }
                    StationaryCreation::WaveEyeClaw(mut p) => { p.identity=id; p.message() }
                    StationaryCreation::WaveEyeSpear(mut p) => { p.identity=id; p.message() }
                    StationaryCreation::Actor(mut p, owner) => {
                        p.identity = id;
                        p.message_with_secondary(owner)
                    }
                    StationaryCreation::Target(mut p) | StationaryCreation::Explosion(mut p) => {
                        p.identity = id;
                        p.message()
                    }
                };
                if let Some(at) = o.emitted_before_state.take() {
                    before_state.push((at, message));
                } else {
                    out.push(message);
                }
            }
            o.publish_chaser_states(out)?;
            o.publish_dual_hits(out);
            if let Some(mut p)=o.particle_creation.take(){
                // 6E2E4F 的出手层和施法时钟可能在一次更新内同时结束，先登记念气波再退出施法。
                // 764163 的投掷同样早于 769805 的站立请求，观察席退出状态 38 时会撤销本次资格。
                precedes_exit |= matches!(p.index, 21002 | 24014 | 24022) && owner_returns_to_standing(&out[..first], Some(p.owner));
                p.identity=[passive_network(seat),uid];
                ensure!(self.published.insert(p.identity),"duplicate moving object");
                o.peer_id=Some(p.identity);
                o.action_requests.get_or_insert_with(Vec::new);
                if let Some(group)=o.particle_batch.take(){
                    burst.push(*p);
                    if self.instances.get(i+1).is_some_and(|next|next.particle_batch==Some(group)){
                        continue;
                    }
                    out.push(PeerMessage{kind:2,opcode:CREATE_PASSIVE_OBJECT,
                        body:PassiveObjectPacket::encode_burst(&burst)?});
                    burst.clear();
                    continue;
                }
                out.push(crate::global::projectile::SendCreatePassiveObjectPacketParticleInfo(&p)?);
            }
            if let Some(p)=&mut o.creation {p.identity[1]=uid;}
            if let Some(p) = o.take_creation(passive_network(seat)) {
                // 78A9F8 直接发 15h，78F7DF、78F863、78F8F0 只排队请求状态。
                // 一帧内同时发射并收招时，接收端仍需在原动作中安装该投射物。
                // 71BBD3、71CF4F、71DD38、71E753 的末发必须仍在原动作中安装。
                // 按实际登记顺序区分帧内发射和 05h 入口发射，不能把新动作的第一发一起提前。
                if let Some(at) = o.emitted_before_state.take() {
                    ensure!(self.published.insert(p.identity), "duplicate live passive object");
                    before_state.push((at, ObjectMessage::Create(p).message()?));
                    continue;
                }
                if matches!(p.index, 20045 | 20046)
                    && let Some(msg) = out[..first].last()
                    && msg.opcode == SET_STATE
                    && let Ok(s) = SetStatePacket::decode_body(&msg.body)
                    && [s.network_id, s.object_id] == p.owner
                    && matches!(
                        (p.index, CharacterState::from_native(s.state.into()), s.arguments.as_slice()),
                        (20045, CharacterState::Standing, []) | (20046, CharacterState::Jump, [1 | 2, 0, 0])
                    )
                {
                    precedes_exit = true;
                }
                let id = p.identity;
                let message = ObjectMessage::Create(p).message()?;
                ensure!(self.published.insert(id), "duplicate live passive object");
                out.push(message);
            }
        }
        for o in &mut self.instances[start..] { o.publish_rose(out)?; }
        if allocator.is_none() { self.publish_actions(out)?; }
        if precedes_exit && first>0 {
            out[first-1..].rotate_left(1);
        }
        // 同一批次可以连续进入不同动作。按请求入队位置倒序插入，保留每个动作中各发的原顺序。
        before_state.sort_by_key(|(at, _)| *at);
        for (at, message) in before_state.into_iter().rev() {
            out.insert(at.min(first), message);
        }
        for o in &mut self.instances[start..] {if o.definition.index==22237 {o.publish_extruder(out)?;}}
        Ok(())
    }

    /// AEDA81 和 AE7A27 通过 +2A0、+2A4 请求 ACT 动作。发送本次创建回调后尚未提交的状态。
    fn publish_actions(&mut self, out: &mut Vec<PeerMessage>) -> Result<()> {
        for o in &mut self.instances {
            o.publish_action_requests(out, None)?;
        }
        Ok(())
    }

    /// 4A5DD0 的已发送标志随实例生命周期清除。先发命中，再回收本帧消亡或已从场景移除的对象。
    pub fn publish_removals(&mut self, out: &mut Vec<PeerMessage>) -> Result<()> {
        self.publish_actions(out)?;
        if !self.remote && !self.published.is_empty() {
            self.publish_frost_contacts(out)?;
        }
        self.retire_published(Some(out))
    }

    /// 单人也要清掉旧登记，存活的父对象仍用 published 选择后继行为。
    pub(crate) fn retire_published(&mut self, mut out: Option<&mut Vec<PeerMessage>>) -> Result<()> {
        if self.published.is_empty() {
            return Ok(());
        }
        let live = &mut self.live_peer_ids;
        live.clear();
        for o in &self.instances {
            if let Some(id) = o.peer_id {
                if !o.dead {
                    live.push(id);
                } else if o.disarmed() {
                    // 13h 可能晚于本帧场景更新。5EFBE0 在两席各自停用，不经 +170。
                    self.published.remove(&id);
                }
            }
        }
        live.sort_unstable();
        for id in self.published.extract_if(.., |id| live.binary_search(id).is_err()) {
            if let Some(messages) = out.as_deref_mut() {
                messages.push(ObjectMessage::Destroy(id).message()?);
            }
        }
        Ok(())
    }

    /// 9459A1 只注销命中的那个对象，已过期、错误席位和重复通知没有副作用。
    fn receive_instance(&mut self, seat: u8, message: ObjectMessage, now: i32, source: Option<crate::skill::SkillSource<'_>>) -> Result<bool> {
        let id = message.identity();
        // 本机装备对象也可以没有动作队列，控制权以场景归属为准。
        if !self.remote || id[0] != passive_network(seat) {
            return Ok(false);
        }
        let Some(instance) = self.instances.iter().find(|o| !o.dead && o.peer_id == Some(id)) else {
            return Ok(false);
        };
        // 66A97C 的地爆标记和 7126DB 的发射参数由各自物件在通用空参分派前校验。
        if let ObjectMessage::State(p) = &message
            && let Some(valid) = instance.accepts_g0_state(p.state, &p.arguments)
                .or_else(|| instance.accepts_extruder_state(p.state, &p.arguments))
                .or_else(|| instance.accepts_priest_field_state(p.state, &p.arguments))
                .or_else(|| instance.accepts_priest_magic_state(p.state, &p.arguments))
                .or_else(|| instance.accepts_crusader_state(p.state, &p.arguments))
        {
            if valid { self.receive_object_state(p, now)?; }
            return Ok(valid);
        }
        match message {
            ObjectMessage::Destroy(_) => {
                self.receive_destroy(id)?;
                self.received_removals += 1;
            }
            // 65D6E0 由 22270 自己校验当前阶段，不能让非法 05 误入通用状态 1 或重复触发主炮。
            ObjectMessage::State(p) if self.instances.iter().any(|o| o.peer_id == Some(id)
                && o.definition.index == 22270 && !o.accepts_ancient_state(p.state, &p.arguments)) => return Ok(false),
            // 66EC15、725DC2、672E40。拒绝向 22250 单独放电及参数宽度不符的主件通知。
            ObjectMessage::State(p) if self.instances.iter().any(|o|o.peer_id==Some(id)
                && matches!(o.definition.index,22247..=22252)&&!o.accepts_g_state(p.state,&p.arguments))=>return Ok(false),
            ObjectMessage::State(p) if self.instances.iter().any(|o| o.peer_id==Some(id)
                && o.definition.index==22278 && (!p.arguments.is_empty() || !o.accepts_emp_state(p.state))) => return Ok(false),
            ObjectMessage::State(p) if p.state==2 && matches!(p.arguments.as_slice(),[2|5|11]) &&
                self.instances.iter().any(|o|o.peer_id==Some(id)&&o.rasa_binding().is_some())=>{
                self.receive_state_with_source(&p,now,source)?;
            }
            ObjectMessage::State(p) if self.instances.iter().any(|o|o.peer_id==Some(id)
                && (o.accepts_gunhawk_state(p.state,&p.arguments) || o.g_actor() && p.state!=1 || o.accepts_black_rose(p.state,&p.arguments) || o.accepts_chaser_state(p.state,&p.arguments) || o.accepts_enhanced_state(p.state,&p.arguments) || o.accepts_energy_burst(p.state,&p.arguments)
                    || o.accepts_typhoon_finish(p.state,&p.arguments)
                    || o.accepts_c4_state(p.state, &p.arguments)
                    || o.accepts_dragon_turn(p.state,&p.arguments)))=>{
                self.receive_object_state(&p,now)?;
            }
            ObjectMessage::State(_) if self.instances.iter().any(|o|o.peer_id==Some(id)&&(o.mage_chaser.is_some()||o.definition.index==22254))=>return Ok(false),
            ObjectMessage::State(p) if (p.arguments.is_empty() && p.state != 1) || (p.state == 1 && p.arguments.len() == 7) => {
                self.receive_object_state(&p, now)?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}

impl PlayerCharacter {
    /// 4EE9E0、4FD040 先取待发送参数，再走原本机接收。所有职业使用同一份请求，不另轮询技能或消费两次。
    pub fn apply_notifications(
        &mut self,
        mut out: Option<&mut Vec<PeerMessage>>,
    ) -> Result<Option<i32>> {
        let mp = self.apply_action_notifications(out.as_deref_mut())?;
        self.apply_state_notification(out)?;
        Ok(mp)
    }

    /// 4CC623…4CCC34、4EE2FD 和异常结束只排队。碰撞仍看旧的受击阶段，51E1F9 再提交。
    pub fn apply_before_collisions(
        &mut self,
        out: Option<&mut Vec<PeerMessage>>,
    ) -> Result<Option<i32>> {
        let r = &self.runtime;
        if r.regeneration_scene.pvp_elapsed_ms.is_some()
            && matches!(
                GetState(&r.action),
                CharacterState::Damage | CharacterState::Down | CharacterState::Knockback
            )
        {
            return self.apply_action_notifications(out);
        }
        self.apply_notifications(out)
    }

    /// 技能、消耗与停顿照常提交，不提前执行 05h 的状态入口。
    fn apply_action_notifications(
        &mut self,
        mut out: Option<&mut Vec<PeerMessage>>,
    ) -> Result<Option<i32>> {
        let mut skill_mp = None;
        let identity = self.runtime.network_identity;
        for packet in self.take_g0_marks() {
            if let Some(queue) = out.as_deref_mut() {
                queue.push(packet.message());
            }
        }
        for message in self.take_wave_spin_effects() {
            if let Some(queue) = out.as_deref_mut() {queue.push(message);}
        }
        for p in self.take_frenzy_heals(){
            if let Some(queue)=out.as_deref_mut(){queue.push(p.message());}
        }
        for p in self.runtime.take_protection_notifications() {
            if let Some(queue) = out.as_deref_mut() {queue.push(p);}
        }
        for p in self.take_absorptions() {
            if let Some(queue)=out.as_deref_mut(){queue.push(p.message());}
        }
        if let Some(p)=self.take_nen_effect() && let Some(queue)=out.as_deref_mut(){queue.push(p.message());}
        if let Some(p)=self.take_tactical_effect() && let Some(queue)=out.as_deref_mut(){queue.push(p.message());}
        for p in self.take_venom_effects(){if let Some(queue)=out.as_deref_mut(){queue.push(p);}}
        if let Some(p)=self.take_cannon_release() && let Some(queue)=out.as_deref_mut(){queue.push(p.message());}
        if let Some(p)=self.take_napalm_release() && let Some(queue)=out.as_deref_mut(){queue.push(p.message());}
        if let Some(p)=self.take_desperado_speed() && let Some(queue)=out.as_deref_mut(){queue.push(p.message());}
        if let Some(p)=self.take_machine_jab() && let Some(queue)=out.as_deref_mut(){queue.push(p.message());}
        if let Some(p)=self.take_random_kick() && let Some(queue)=out.as_deref_mut(){queue.push(p.message());}
        if let Some(p)=self.gunner_actions.ordnance.as_mut().and_then(|o|o.mechanic.release.take())
            && let Some(queue)=out.as_deref_mut(){queue.push(p.message());}
        for message in self.take_exorcist_effects(){if let Some(queue)=out.as_deref_mut(){queue.push(message);}}
        for p in self.take_mage_effects(){if let Some(queue)=out.as_deref_mut(){queue.push(p.message());}}
        for p in self.take_chaser_effects(){if let Some(queue)=out.as_deref_mut(){queue.push(p.message());}}
        for p in self.take_teana_effects(){if let Some(queue)=out.as_deref_mut(){queue.push(p);}}
        for p in self.take_broom_effects(){if let Some(queue)=out.as_deref_mut(){queue.push(p);}}
        for p in self.take_device_effects(){if let Some(queue)=out.as_deref_mut(){queue.push(p);}}
        for p in self.runtime.common_skills.stock_notifications.drain(..) {
            if let Some(queue)=out.as_deref_mut(){queue.push(p.message());}
        }
        let nen=self.take_nen_notifications();
        if let Some(queue)=out.as_deref_mut(){queue.extend(nen);}
        for p in self.take_strongest_speeds() {
            if let Some(queue) = out.as_deref_mut() { queue.push(p.message()); }
        }
        if let Some(p) = self.take_overheat_effect()
            && let Some(queue) = out.as_deref_mut()
        {
            queue.push(p.message());
        }
        if let Some(p)=self.gunner_actions.ranger_rapid.as_mut().and_then(|s|s.notification.take())
            && let Some(queue)=out.as_deref_mut(){ queue.push(p.message()); }
        if let Some(p) = self.take_fighting_aura()
            && let Some(queue) = out.as_deref_mut()
        {
            queue.push(p.message());
        }
        if let Some(p) = self.take_swordman_effect()
            && let Some(queue) = out.as_deref_mut()
        {
            queue.push(p.message());
        }
        if let Some(effect)=self.will_driver.as_mut().and_then(|s|s.notification.take())
            && let Some(queue)=out.as_deref_mut() {
            queue.push(effect.message());
        }
        for output in self.skill_environment.drain_outputs() {
            match output {
                PlayerSkillOutput::Used(n) => {
                    if let Some(queue) = out.as_deref_mut() {
                        let [network_id, object_id] = identity.context("missing skill owner")?;
                        queue.push(
                            ObjectMessage::UseSkill(UseSkillPacket {
                                network_id,
                                object_id,
                                skill: n.skill,
                                level: n.level,
                                remaining_mp: n.remaining_mp,
                                run_skill_hooks: n.run_skill_hooks,
                            })
                            .message()?,
                        );
                    }
                    skill_mp = Some(n.remaining_mp);
                    self.receive_skill_use(&n)?;
                }
                PlayerSkillOutput::Alert => self.runtime.resources.alert(),
                PlayerSkillOutput::CoolTimeFailure => self.runtime.resources.cool_time_failure(),
                PlayerSkillOutput::ResourceFailure => self.runtime.resources.resource_failure(),
                PlayerSkillOutput::Mp(p) => {
                    // 4BED1B 发送后，4BED6A 在同次请求中已由 MpState::sendSetMpPacket 写入控制者。
                    // 不能在帧尾重放旧的 0D，945C63 只给非控制者写入之后 19 携带的剩余 MP。
                    if let Some(queue) = out.as_deref_mut() {
                        queue.push(ObjectMessage::Mp(p).message()?);
                    }
                }
                _ => {}
            }
        }
        // 786170..78626F 暂停通知在使用技能之后、反击状态之前发送。
        for packet in self.runtime.damage.pauses.drain(..) {
            if let Some(queue) = out.as_deref_mut() {
                queue.push(packet.message()?);
            }
        }
        Ok(skill_mp)
    }

    /// 4FD040 单独发送状态并本机回放。附加对象的即时抓取与释放不排空技能、MP 等其它通知。
    pub fn apply_state_notification(&mut self, mut out: Option<&mut Vec<PeerMessage>>) -> Result<()> {
        // 764BB8、76A3CA 的帧事件先于 76A3D8 请求的站立。进入新状态生成的名单仍在 05 后发送。
        let pending = self.take_blessing_packets();
        if let Some(queue) = out.as_deref_mut() { queue.extend(pending); }
        let request = self.runtime.queue.flushSetStatePacket(|request| {
            if let Some(queue) = out.as_deref_mut() {
                let [network_id, object_id] = self.runtime.network_identity.context("missing state owner")?;
                // 4FA610 在原动作内同步发射。这里尚未调用新状态入口，踏射等在入口生成的弹仍排在 05h 后。
                for o in &mut self.objects.instances {
                    // 6E09B6 命中回调内已经产生四字节 CNBodyHit，新状态会清空该次命中的受体表。
                    let body = matches!(o.stationary_creation.as_deref(),
                        Some(crate::passive_object::StationaryCreation::Additional(p, data))
                        if p.index == 48028 && data.len() == 4 && p.owner == Some([network_id, object_id]));
                    if body || o.creation.as_ref().is_some_and(|p| p.owner == [network_id, object_id]) {
                        o.emitted_before_state.get_or_insert(queue.len());
                    }
                }
                for (p, order) in &mut self.objects.retired_shots {
                    if p.owner == [network_id, object_id] {
                        order.get_or_insert(queue.len());
                    }
                }
                queue.push(
                    ObjectMessage::State(SetStatePacket {
                        network_id,
                        object_id,
                        state: request.state.native_code().try_into()?,
                        arguments: request.arguments.clone(),
                    })
                    .message()?,
                );
            }
            Ok(())
        })?;
        if let Some(request) = request {
            self.receive_state(&request)?;
        }
        // 707800 在 05 的拔枪入口取本轮追加序号，先于主弹和附加攻击发布。
        if let Some(message) = self.take_advanced_shots()
            && let Some(queue) = out.as_deref_mut()
        {
            queue.push(message);
        }
        // 718018 在 05 确认出手后发送所选目标和准星坐标，观察席不重新选点。
        if let Some((packet,point))=self.runtime.common_skills.detonation_packet.take()
            && let Some(queue)=out.as_deref_mut() {
            queue.push(packet.detonation_message(point)?);
        }
        for message in self.take_blessing_packets() {
            if let Some(queue)=out.as_deref_mut() {queue.push(message);}
        }
        // 79EEF9 在施法出手段产生 1A，先发状态，再发按本次场景顺序组成的目标表。
        if let Some(packet)=self.runtime.common_skills.area_packet.take()
            && let Some(queue)=out {
            queue.push(packet.message()?);
        }
        Ok(())
    }

    /// 按完整身份分派 0C、0D。只修改角色已有的 HP 和 MP，接收端不回发。
    pub fn receive_resource(&mut self, packet: ObjectMessage) -> Result<bool> {
        if self.runtime.network_identity != Some(packet.identity()) {
            return Ok(false);
        }
        match packet {
            ObjectMessage::Hp(p) => {
                self.runtime.receive_hp(&p)?;
            }
            ObjectMessage::Mp(p) => {
                self.receive_mp(&p)?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// 角色运动、状态、技能、生命、魔力和生成物都绑定发送席位，远端执行器没有控制权限。
    pub fn receive_object(
        &mut self,
        packet: ObjectMessage,
        seat: u8,
        map: &CNRDMap,
        motion: &mut Option<MotionPacket>,
    ) -> Result<bool> {
        let owner=self.runtime.network_identity.context("missing remote identity")?;
        self.receive_controlled(packet,seat,map,motion,owner)
    }

    /// 角色本体与地图 APC 共用投递入口，运动包的控制者由房间注册表指定。
    pub(crate) fn receive_controlled(&mut self,packet:ObjectMessage,seat:u8,map:&CNRDMap,
        motion:&mut Option<MotionPacket>, owner:[u16;2])->Result<bool>{
        self.receive_controlled_at(packet, seat, map, motion, owner, self.runtime.resources.now_ms)
    }

    /// 投掷物在房间推进前就可能收到控制席的落地状态。物理采样使用收件时刻，角色动作仍用自己的时钟。
    pub(crate) fn receive_controlled_at(&mut self,packet:ObjectMessage,seat:u8,map:&CNRDMap,
        motion:&mut Option<MotionPacket>, owner:[u16;2], received_at:i32)->Result<bool>{
        if IsMyControlObject(&self.runtime) {
            return Ok(false);
        }
        // 房间已经核对 sender 是此角色的控制席。跨席命中物件的网络域属于分配者。
        if let ObjectMessage::Destroy(id) = &packet
            && id[0] != passive_network(seat)
            && let Some(source) = self.runtime.network_identity
            && self.objects.receive_contact_end(source, *id)?
        {
            return Ok(true);
        }
        if packet.identity()[0] == passive_network(seat) {
            if let ObjectMessage::Destroy(id) = &packet
                && !self
                    .objects
                    .instances
                    .iter()
                    .any(|o| o.network_identity() == Some(*id))
                && self.cancel_equipment_identity(*id)
            {
                return Ok(true);
            }
            if let ObjectMessage::Motion(p)=&packet
                && let Some(accepted)=self.objects.receive_native_motion(owner[1],seat,p)? {return Ok(accepted);}
            let now = if let ObjectMessage::State(p) = &packet
                && self.objects.instances.iter().any(|o| o.network_identity()==Some(packet.identity()) && o.grenade_transition(p.state))
            {
                received_at
            } else {
                self.runtime.resources.now_ms
            };
            return self
                .objects
                .receive_instance(seat, packet, now, Some(crate::skill::SkillSource {
                    skills: &self.runtime.skills, modifier: &mut self.skill_environment.modifier,
                }));
        }
        let identity = self
            .runtime
            .network_identity
            .context("missing remote identity")?;
        if packet.identity() != identity {
            return Ok(false);
        }
        let inside = |position: [i32; 3]| {
            position[2] >= 0
                && map.can_place(&CollisionFootprint {
                    position,
                    width: 0,
                    depth: 0,
                    team: 0,
                    bounded_by_map: true,
                })
        };
        match packet {
            ObjectMessage::Motion(p) => {
                ensure!(
                    p.owner == owner && inside(p.position.map(crate::physics::round_coordinate)),
                    "invalid character motion"
                );
                *motion = Some(p);
                for (i, a) in self.runtime.physics.axes.iter_mut().enumerate() {
                    a.position = p.position[i];
                    a.velocity = p.velocity[i];
                    a.acceleration = p.acceleration[i];
                    a.acceleration_remaining_ms = p.remaining[i];
                }
                self.runtime.resources.facing = if p.direction == 0 {
                    MovementDirection::Left
                } else {
                    MovementDirection::Right
                };
                self.sync_strike_origin();
            }
            ObjectMessage::State(p) => self.receive_state_on_map(&StateRequest {
                state: CharacterState::from_native(p.state.into()),
                arguments: p.arguments,
                priority: 0,
                sent: true,
            }, map)?,
            ObjectMessage::Create(p) => {
                if p.identity[0] != passive_network(seat)
                    || (!inside(p.motion.position) && !self.permits_area_emission(map, &p)?)
                    || self
                        .objects
                        .instances
                        .iter()
                        .any(|o| o.peer_id == Some(p.identity))
                {
                    return Ok(false);
                }
                self.receive_passive(p)?;
            }
            ObjectMessage::UseSkill(p) => {
                self.receive_skill_use(&SkillUseNotification {
                    skill: p.skill,
                    level: p.level,
                    remaining_mp: p.remaining_mp,
                    run_skill_hooks: p.run_skill_hooks,
                })?;
                self.receive_mp(&MpPacket {
                    identity,
                    value: p.remaining_mp,
                })?;
            }
            ObjectMessage::Hp(_) | ObjectMessage::Mp(_) => return self.receive_resource(packet),
            _ => return Ok(false),
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::passive_object::ObjectDefinition;
    use dnf_pvf::{Archive, KeyMaterial};

    /// 用 8260 的第 4 帧真实触发 CUSTOM 0。远端即使先跑到同一帧，也必须等待对象所有者的 05。
    #[test]
    fn passive_actions_follow_creator() -> Result<()> {
        let pvf = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &KeyMaterial::default(),
        )?;
        let def = std::sync::Arc::new(ObjectDefinition::load(&pvf, 8260)?);
        let (mut local, mut remote) = (ObjectWorld::default(), ObjectWorld::default());
        let id = [passive_network(1), 1];
        for (w, controlled) in [(&mut local, false), (&mut remote, true)] {
            w.install_scene([0x111, 1], controlled, std::sync::Arc::from([]));
            w.create(def.clone(), [0.; 3], true, 0)?;
            w.instances[0].peer_id = Some(id);
        }
        // 本机直接绑定网络号的装备对象没有动作队列，也不能从对端接收销毁。
        assert!(!local.receive_instance(1, ObjectMessage::Destroy(id), 0, None)?);
        assert!(!local.instances[0].dead);
        local.instances[0].action_requests = Some(Vec::new());
        local.published.insert(id);
        for w in [&mut local, &mut remote] {
            for ms in [319, 320, 400] {
                w.advance(ms, [0; 3], true)?;
            }
        }
        assert_eq!(local.instances[0].received_state, Some(2));
        assert_eq!(remote.instances[0].received_state, None);
        let mut messages = Vec::new();
        local.publish_creations(1, &mut messages)?;
        local.instances[0].destroy()?;
        local.publish_removals(&mut messages)?;
        local.publish_removals(&mut messages)?;
        assert_eq!(messages.len(), 2);
        assert_eq!(
            (messages[0].opcode, messages[1].opcode),
            (SET_STATE, DESTROY_OBJECT)
        );
        let decode = |m: &PeerMessage| {
            ObjectMessage::decode(m, [0; 2], [0x111, 1], |_| None)?.context("missing object packet")
        };
        for m in &messages {
            assert!(!remote.receive_instance(0, decode(m)?, 400, None)?);
            assert!(!local.receive_instance(1, decode(m)?, 400, None)?);
            assert!(remote.receive_instance(1, decode(m)?, 400, None)?);
        }
        assert_eq!(remote.instances[0].received_state, Some(2));
        assert!(remote.instances[0].dead);
        assert!(!remote.receive_instance(1, decode(&messages[1])?, 400, None)?);
        assert_eq!(remote.received_removals, 1);
        messages.clear();
        remote.publish_creations(1, &mut messages)?;
        remote.publish_removals(&mut messages)?;
        assert!(messages.is_empty());
        assert!(remote.take_messages().is_empty());
        Ok(())
    }
}
