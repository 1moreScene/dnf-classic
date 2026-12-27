//! CNRDUdpModule 发送时保留本机消费，接收端按 51CC50 的完整身份分派。职业只产生动作与对象。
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

impl ObjectWorld {
    /// 4FA610 把角色原座位分给新实例。只在控制端实际发送时登记一次。
    pub fn publish_creations(&mut self, seat: u8, out: &mut Vec<PeerMessage>) -> Result<()> {
        self.publish_from(seat, out, 0, None)
    }

    /// 4FA528、51E7F0 在跨席创建时从发射席取号，登记与后续 17 仍在原来源物件表。
    pub(crate) fn publish_from(&mut self, seat: u8, out: &mut Vec<PeerMessage>,
        start: usize, mut allocator: Option<&mut ObjectWorld>) -> Result<()> {
        let first = out.len();
        let mut precedes_exit = false;
        let mut burst=Vec::new();
        for i in start..self.instances.len() {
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
            let o = &mut self.instances[i];
            if let Some(creation) = o.stationary_creation.take() {
                use crate::passive_object::StationaryCreation;
                let id = [passive_network(seat), uid];
                ensure!(self.published.insert(id), "duplicate stationary object");
                o.peer_id = Some(id);
                o.bind_warning_identity(id);
                o.action_requests.get_or_insert_with(Vec::new);
                out.push(match *creation {
                    StationaryCreation::ShockWaveArea(mut p, target) => {
                        p.identity=id;
                        p.message_with_secondary(target)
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
                        // 6E0D24、6E3895、6E3FA9 的创建先于该角色随后提交的退出或阶段切换。
                        if matches!(p.index,21013|21018|21028){
                            precedes_exit |= out[..first].last().filter(|msg|msg.opcode==SET_STATE)
                                .and_then(|msg|SetStatePacket::decode_body(&msg.body).ok())
                                .is_some_and(|s|Some([s.network_id,s.object_id])==p.owner);
                        }
                        p.identity=id;
                        p.message_with_additional_data(&data)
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
                });
            }
            o.publish_dual_hits(out);
            if let Some(mut p)=o.particle_creation.take(){
                // 6E2E4F 的出手层和施法时钟可能在一次更新内同时结束，先登记念气波再退出施法。
                precedes_exit |= p.index == 21002 && owner_returns_to_standing(&out[..first], Some(p.owner));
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
                out.push(PeerMessage{kind:2,opcode:CREATE_PASSIVE_OBJECT,body:p.encode_particle()?});
            }
            if let Some(p)=&mut o.creation {p.identity[1]=uid;}
            if let Some(p) = o.take_creation(passive_network(seat)) {
                // 78A9F8 直接发 15h，78F7DF、78F863、78F8F0 只排队请求状态。
                // 一帧内同时发射并收招时，接收端仍需在原动作中安装该投射物。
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
        if allocator.is_none() { self.publish_actions(out)?; }
        if precedes_exit && first>0 {
            out[first-1..].rotate_left(1);
        }
        Ok(())
    }

    /// AEDA81 和 AE7A27 通过 +2A0、+2A4 请求 ACT 动作。控制者以对象自身的身份逐项转发。
    fn publish_actions(&mut self, out: &mut Vec<PeerMessage>) -> Result<()> {
        for o in &mut self.instances {
            if let (Some([network_id, object_id]), Some(queue)) =
                (o.peer_id, &mut o.action_requests)
            {
                for state in queue.drain(..) {
                    out.push(
                        ObjectMessage::State(SetStatePacket {
                            network_id,
                            object_id,
                            state,
                            arguments: Vec::new(),
                        })
                        .message()?,
                    );
                }
            }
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
        if !self.remote
            || id[0] != passive_network(seat)
            || !self
                .instances
                .iter()
                .any(|o| !o.dead && o.peer_id == Some(id))
        {
            return Ok(false);
        }
        match message {
            ObjectMessage::Destroy(_) => {
                self.receive_destroy(id)?;
                self.received_removals += 1;
            }
            ObjectMessage::State(p) if p.state==2 && matches!(p.arguments.as_slice(),[2|5|11]) &&
                self.instances.iter().any(|o|o.peer_id==Some(id)&&o.rasa_binding().is_some())=>{
                self.receive_state_with_source(&p,now,source)?;
            }
            ObjectMessage::State(p) if self.instances.iter().any(|o|o.peer_id==Some(id)
                && (o.accepts_chaser_state(p.state,&p.arguments) || o.accepts_enhanced_state(p.state,&p.arguments) || o.accepts_energy_burst(p.state,&p.arguments)
                    || o.accepts_typhoon_finish(p.state,&p.arguments)
                    || o.accepts_dragon_turn(p.state,&p.arguments)))=>{
                self.receive_object_state(&p,now)?;
            }
            ObjectMessage::State(_) if self.instances.iter().any(|o|o.peer_id==Some(id)&&o.mage_chaser.is_some())=>return Ok(false),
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
                r.action.state,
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
        for message in self.take_wave_spin_effects() {
            if let Some(queue) = out.as_deref_mut() {queue.push(message);}
        }
        for p in self.take_frenzy_heals(){
            if let Some(queue)=out.as_deref_mut(){queue.push(p.message());}
        }
        for p in self.take_absorptions() {
            if let Some(queue)=out.as_deref_mut(){queue.push(p.message());}
        }
        if let Some(p)=self.take_nen_effect() && let Some(queue)=out.as_deref_mut(){queue.push(p.message());}
        for p in self.take_venom_effects(){if let Some(queue)=out.as_deref_mut(){queue.push(p);}}
        if let Some(p)=self.take_random_kick() && let Some(queue)=out.as_deref_mut(){queue.push(p.message());}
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
                    if let Some(queue) = out.as_deref_mut() {
                        queue.push(ObjectMessage::Mp(p.clone()).message()?);
                    }
                    self.receive_mp(&p)?;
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
        if let Some(request) = self.runtime.pending_request().cloned() {
            if let Some(queue) = out.as_deref_mut() {
                let [network_id, object_id] = self.runtime.network_identity.context("missing state owner")?;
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
            self.runtime.queue.mark_sent();
            self.receive_state(&request)?;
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
        if self.runtime.controlling {
            return Ok(false);
        }
        if packet.identity()[0] == passive_network(seat) {
            if let ObjectMessage::Motion(p)=&packet
                && let Some(accepted)=self.objects.receive_native_motion(owner[1],seat,p)? {return Ok(accepted);}
            return self
                .objects
                .receive_instance(seat, packet, self.runtime.resources.now_ms, Some(crate::skill::SkillSource {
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
            }
            ObjectMessage::State(p) => self.receive_state_on_map(&StateRequest {
                state: CharacterState::from_native(p.state.into()),
                arguments: p.arguments,
                priority: 0,
                sent: true,
            }, map)?,
            ObjectMessage::Create(p) => {
                if p.identity[0] != passive_network(seat)
                    || !inside(p.motion.position)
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
