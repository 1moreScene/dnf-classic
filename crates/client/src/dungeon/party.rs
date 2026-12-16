//! 首房角色对象按频道座次安装，对等通知只交给发送座位的角色。
use super::*;
use dnf_game::character::{
    StateRequest, movement::MovementDirection, player_skill_environment::PlayerSkillOutput,
    skill_use::SkillUseNotification, state::CharacterState,
};
use dnf_protocol::{nudp::PeerMessage, party::Party, peer::*, player::PlayerData};
use std::collections::BTreeMap;

pub(super) struct Member {
    pub active: ActiveCharacter,
    pub(super) last_hit: Option<i32>,
    damage_report: Option<HpDamagePacket>,
    pub(super) pending_attack: Option<StatusObjectPacket>,
    pub(super) equipment_objects: Vec<dnf_pvf::equipment::PassiveObjectEffect>,
    pub(super) last_status_object: Option<u16>,
    pub(super) last_stuck: i32,
    pub view: ActorView,
    pub(super) details: dnf_protocol::player::CharacterDetails,
    pub(super) seat: u8,
    name: String,
    motion: Option<MotionPacket>,
}

/// 本机与队友共用原首房的种子、角色足迹、三轴位置和动作时钟。
pub(super) fn spawn(room: &Room, active: &mut ActiveCharacter, now: i32) -> Result<[i32; 2]> {
    active.enter_equipment(room.start.map_random_seed, now)?;
    let actor = &mut active.player;
    actor.runtime.resources.statuses.room_seed = room.start.map_random_seed;
    let point = room.spawn(active.actor_id, actor.runtime.footprint)?;
    for (axis, coordinate) in actor
        .runtime
        .physics
        .axes
        .iter_mut()
        .zip([point[0], point[1], 0])
    {
        axis.position = coordinate as f32;
    }
    actor.runtime.resources.motions.advance(now)?;
    Ok(point)
}

impl DungeonScene {
    /// A46F6A 的副本队员必须有活动角色。与收包和场景移除按同一个 ActorId 查找。
    pub(crate) fn member_status(&self, actor: u16) -> Option<crate::game_ui::PlayerStatus<'_>> {
        self.others
            .iter()
            .find(|m| m.active.actor_id == actor)
            .map(|m| m.active.status())
    }

    /// 通知 28/29 后依次装入非控制角色。基础资料与详细资料必须属于同一个 ActorId。
    pub fn install_party(
        &mut self,
        assets: &mut Assets,
        party: Option<Party>,
        local: u16,
        characters: &BTreeMap<u16, Character>,
        data: &PlayerData,
        now: i32,
    ) -> Result<()> {
        let Some(party) = party else { return Ok(()) };
        let room = self.entry.room().context("missing room")?;
        self.local_seat = party.seat(local);
        for id in party.actors().filter(|id| *id != local) {
            let mut character = characters
                .get(&id)
                .context("missing USERINFO0 for party member")?
                .clone();
            character.slot = id;
            crate::town::presence::town_appearance(&mut character)?;
            let details = data
                .details
                .iter()
                .find(|v| v.actor_id == id)
                .context("missing USERINFO1 for party member")?;
            let mut active =
                ActiveCharacter::enter(assets.equipment()?, &assets.pvf, &character, details, now)?;
            active.player.runtime.controlling = false;
            active.player.runtime.physics.locally_controlled = false;
            active.player.skill_environment.controlling = false;
            spawn(room, &mut active, now)?;
            active.player.objects.install_scene(
                active
                    .player
                    .runtime
                    .network_identity
                    .context("missing remote object owner")?,
                true,
                std::sync::Arc::from([]),
            );
            let name = character.name.clone();
            let view = ActorView::prepare(assets, &mut active.player, character)?;
            self.others.push(Member {
                details: details.clone(),
                damage_report: None,
                pending_attack: None,
                equipment_objects: Vec::new(),
                last_status_object: None,
                last_hit: None,
                last_stuck: -1,
                seat: party.seat(id).context("missing party seat")?,
                active,
                view,
                name,
                motion: None,
            });
        }
        Ok(())
    }
    /// 退队或掉线同时撤销渲染、收包和脚步声，不能影响房间内其余角色。
    pub fn retain_members(
        &mut self,
        party: Option<Party>,
        audio: &mut crate::audio::SceneAudio,
        local: Option<&mut ActiveCharacter>,
    ) {
        let mut departed = Vec::new();
        self.others.retain(|m| {
            let actor = m.active.actor_id;
            let keep = party.is_some_and(|p| p.seat(actor).is_some());
            if !keep {
                audio.stop_actor_loops(actor.into());
                departed.extend(m.active.player.runtime.network_identity);
                departed.extend(
                    m.active
                        .player
                        .objects
                        .instances
                        .iter()
                        .map(|o| o.local_identity()),
                );
            }
            keep
        });
        for active in local
            .into_iter()
            .chain(self.others.iter_mut().map(|m| &mut m.active))
        {
            for &id in &departed {
                active.player.runtime.resources.statuses.forget(id);
            }
        }
    }
    /// 在公共本地接收入口排空请求之前，按 4EE9E0 和 4FD040 的原顺序复制发送正文。
    pub(super) fn collect_actions(&mut self, active: &ActiveCharacter) -> Result<()> {
        if self.others.is_empty() {
            return Ok(());
        }
        let player = &active.player;
        let [network_id, object_id] = player
            .runtime
            .network_identity
            .context("missing player identity")?;
        for output in &player.skill_environment.outputs {
            let (kind, opcode, body) = match output {
                PlayerSkillOutput::Used(n) => (
                    2,
                    USE_SKILL,
                    UseSkillPacket {
                        network_id,
                        object_id,
                        skill: n.skill,
                        level: n.level,
                        remaining_mp: n.remaining_mp,
                        run_skill_hooks: n.run_skill_hooks,
                    }
                    .encode_body(),
                ),
                PlayerSkillOutput::Mp(p) => (1, SET_MP, p.encode_body()),
                _ => continue,
            };
            self.outgoing.push(PeerMessage { kind, opcode, body });
        }
        if let Some(request) = player.runtime.pending_request() {
            self.outgoing.push(PeerMessage {
                kind: 2,
                opcode: SET_STATE,
                body: SetStatePacket {
                    network_id,
                    object_id,
                    state: request.state.native_code().try_into()?,
                    arguments: request.arguments.clone(),
                }
                .encode_body()?,
            });
        }
        Ok(())
    }
    /// 双进程测试只预置同一落石父对象。其行为、销毁、子对象都走正式收发。
    #[cfg(test)]
    pub(crate) fn fixture_object(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
        send: bool,
    ) -> Result<()> {
        let (actor, seat) = if send {
            (local, self.local_seat.context("missing seat")?)
        } else {
            let member = self.others.first_mut().context("missing member")?;
            (&mut member.active, member.seat)
        };
        let r = &actor.player.runtime;
        let [x, y, _] = r.position();
        actor.player.objects.create_stationary(
            dnf_game::passive_object::ObjectDefinition::load(pvf, 8854)?.into(),
            [x, y, 3],
            true,
            4,
            r.resources.now_ms,
            (0xf000 + u16::from(seat), Some(5)),
        )?;
        Ok(())
    }
    /// 7A7E60 按控制者原席位确定对象网络号，状态通知先于其生成的对象。
    pub(super) fn collect_objects(&mut self, active: &mut ActiveCharacter) -> Result<()> {
        let messages = active.player.objects.take_messages();
        let Some(seat) = self.local_seat else {
            return Ok(());
        };
        for obj in &mut active.player.objects.instances {
            if let Some(packet) = obj.take_creation(0xf000 + u16::from(seat))
                && !self.others.is_empty()
            {
                self.outgoing.push(PeerMessage {
                    kind: 2,
                    opcode: CREATE_PASSIVE_OBJECT,
                    body: packet.encode_body()?,
                });
            }
        }
        if !self.others.is_empty() {
            self.outgoing.extend(messages);
        }
        Ok(())
    }
    /// 对等路由就绪时重新发送控制对象的基准，避免刚连通的队友从增量开始解码。
    pub fn refresh_peer_state(&mut self) {
        self.previous = None;
    }
    /// 首次进入和路由重建时用原 0C、0D 正文发送当前值，成长期间的 HP 钳制不能被远端初始化回满覆盖。
    pub fn collect_status(&mut self, active: &ActiveCharacter) -> Result<()> {
        if self.previous.is_some() || self.others.is_empty() {
            return Ok(());
        }
        let player = &active.player;
        let identity = player
            .runtime
            .network_identity
            .context("missing player identity")?;
        self.outgoing.push(PeerMessage {
            kind: 1,
            opcode: SET_HP,
            body: HpPacket {
                identity,
                requested: player.runtime.hp.value,
                decrease: 0,
            }
            .encode_body(),
        });
        self.outgoing.push(PeerMessage {
            kind: 1,
            opcode: SET_MP,
            body: MpPacket {
                identity,
                value: player.usage.mp.value,
            }
            .encode_body(),
        });
        Ok(())
    }
    /// 5228A0 共享运动前缀。保留周期完整校正，其间按 521CA0 的逐轴标记编码。
    pub(super) fn collect_motion(&mut self, active: &ActiveCharacter, now: i32) -> Result<()> {
        if self.others.is_empty() {
            return Ok(());
        }
        let r = &active.player.runtime;
        let object = r.network_identity.context("missing player identity")?;
        let axes = r.physics.axes;
        let motion = MotionPacket {
            object,
            owner: object,
            room: self.entry.room().context("missing room")?.start.position,
            position: axes.map(|a| a.position),
            velocity: axes.map(|a| a.velocity),
            acceleration: axes.map(|a| a.acceleration),
            remaining: axes.map(|a| a.acceleration_remaining_ms),
            direction: r.resources.facing as u8,
        };
        let (body, baseline_time) = match self.previous {
            Some((last, at)) if now.wrapping_sub(at) < 500 => {
                if motion == last {
                    return Ok(());
                }
                (motion.encode_after(&last), at)
            }
            _ => (motion.encode_body(), now),
        };
        self.outgoing.push(PeerMessage {
            kind: 1,
            opcode: MOTION,
            body,
        });
        self.previous = Some((motion, baseline_time));
        Ok(())
    }
    /// 942550 按对象分派。网络槽位、当前房间、控制者或角色不符时不允许写入任何对象。
    pub fn receive(
        &mut self,
        sender: u16,
        message: PeerMessage,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
    ) -> Result<bool> {
        if !self.ready() {
            return Ok(false);
        }
        if (message.kind, message.opcode) == (2, HIT) {
            return self.receive_hit(sender, &message.body, local, pvf);
        }
        if (message.kind, message.opcode) == (2, EQUIPMENT_EFFECT) {
            return self.receive_equipment(
                sender,
                EquipmentEffectPacket::decode_body(&message.body)?,
                local,
                pvf,
            );
        }
        if message.kind == 2 && matches!(message.opcode, CREATE_MONSTER | CREATE_APC | SEND_MESSAGE)
        {
            let Some(member) = self.others.iter().find(|m| m.active.actor_id == sender) else {
                return Ok(false);
            };
            let owner = member
                .active
                .player
                .runtime
                .network_identity
                .context("missing summon owner")?;
            let now = local.player.runtime.resources.now_ms;
            if message.opcode == SEND_MESSAGE {
                let p = SummonCommandPacket::decode(&message.body)?;
                return self.summons.receive_command(pvf, owner, p, now);
            }
            let p = SummonPacket::decode(message.opcode, &message.body)?;
            let net = if message.opcode == CREATE_APC {
                APC_NETWORK
            } else {
                0xf000 + u16::from(member.seat)
            };
            ensure!(p.identity[0] == net, "summon network mismatch");
            if std::iter::once(&*local)
                .chain(self.others.iter().map(|m| &m.active))
                .any(|a| {
                    a.player.runtime.network_identity == Some(p.identity)
                        || a.player
                            .objects
                            .instances
                            .iter()
                            .any(|o| o.local_identity() == p.identity)
                })
            {
                return Ok(false);
            }
            if !self.summons.receive_creation(pvf, owner, p, now)? {
                return Ok(false);
            }
            // 下一条 0x33 可以在同一轮收包中引用刚生成的对象。
            self.update_auras(local, pvf, now)?;
            return Ok(true);
        }
        if (message.kind, message.opcode) == (2, CREATE_PASSIVE_OBJECT)
            && self
                .summons
                .occupied(PassiveObjectHeader::decode(&message.body)?.identity)
        {
            return Ok(false);
        }
        let status = if (message.kind, message.opcode) == (1, SET_ACTIVE_STATUS) {
            let packet = ActiveStatusPacket::decode_body(&message.body)?;
            ensure!(
                packet.target == [0x111, sender],
                "status ownership mismatch"
            );
            let source = self.status_source(local, &packet)?;
            Some((packet, source))
        } else {
            None
        };
        let Some(member) = self.others.iter_mut().find(|m| m.active.actor_id == sender) else {
            return Ok(false);
        };
        let player = &mut member.active.player;
        let identity = player
            .runtime
            .network_identity
            .context("missing remote identity")?;
        match (message.kind, message.opcode) {
            (2, INPUT_SHAKE) => {
                let packet = InputShakePacket::decode_body(&message.body)?;
                ensure!(packet.identity == identity, "shake ownership mismatch");
                player.runtime.resources.statuses.shake();
                return Ok(true);
            }
            (1, SET_ACTIVE_STATUS) => {
                let (packet, source) = status.context("missing active status")?;
                return player.runtime.receive_active_status(&packet, source);
            }
            (1, ADD_ATTACK_ACTIVE_STATUS) => {
                let packet = AddAttackActiveStatusPacket::decode_body(&message.body)?;
                ensure!(
                    packet.identity == identity,
                    "attack status ownership mismatch"
                );
                return Ok(player
                    .runtime
                    .resources
                    .motions
                    .attack
                    .add_active_status(packet));
            }
            (2, HP_DAMAGE) => {
                let packet = HpDamagePacket::decode_body(&message.body)?;
                ensure!(
                    packet.target == identity
                        && packet.hp >= 0
                        && packet.hp <= player.runtime.attributes.integer("[hp max]")?,
                    "invalid damage target or HP"
                );
                player.runtime.assign_hp(packet.hp, true);
                member.damage_report = Some(packet);
            }
            (2, DECREASE_DURABILITY) => {
                let packet = DurabilityPacket::decode_body(&message.body)?;
                ensure!(packet.identity == identity, "wear ownership mismatch");
                if member
                    .details
                    .decrease_durability(packet.slot)
                    .context("invalid remote durability")?
                {
                    member.active.install_details(
                        pvf,
                        &member.view.character,
                        &member.details,
                        true,
                    )?;
                }
            }
            (1, MOTION) => {
                let p = MotionPacket::decode_after(&message.body, member.motion.as_ref())?;
                ensure!(
                    p.object == identity
                        && p.owner == identity
                        && self
                            .entry
                            .room()
                            .is_some_and(|r| r.start.position == p.room),
                    "motion ownership mismatch"
                );
                // 复用 4905E0 对地图中心的边界检查，接收端不允许外部坐标溢出屏幕换算。
                let point = dnf_game::world::CollisionFootprint {
                    position: p.position.map(dnf_game::physics::round_coordinate),
                    width: 0,
                    depth: 0,
                    team: 0,
                    bounded_by_map: true,
                };
                ensure!(
                    self.world.collision_map().can_place(&point) && point.position[2] >= 0,
                    "motion outside room"
                );
                member.motion = Some(p);
                for (i, a) in player.runtime.physics.axes.iter_mut().enumerate() {
                    a.position = p.position[i];
                    a.velocity = p.velocity[i];
                    a.acceleration = p.acceleration[i];
                    a.acceleration_remaining_ms = p.remaining[i];
                }
                player.runtime.resources.facing = if p.direction == 0 {
                    MovementDirection::Left
                } else {
                    MovementDirection::Right
                };
            }
            (1 | 2, DO_BEHAVIOR) => {
                let p = BehaviorPacket::decode_body(&message.body)?;
                ensure!(
                    (p.trigger == u16::MAX) == (message.kind == 2),
                    "invalid ACT delivery type"
                );
                ensure!(
                    p.source[0] == 0xf000 + u16::from(member.seat),
                    "ACT ownership mismatch"
                );
                player
                    .objects
                    .receive_behavior(&p, local.player.runtime.resources.now_ms)?;
                // 顺序交付指令。后续的召唤阵、召唤消息或攻击通知必须能找到本次声明。
                if player.objects.directed.iter().any(|(_, _, c)| {
                    matches!(
                        c,
                        dnf_game::action::Command::SpawnSummon(_)
                            | dnf_game::action::Command::Message(_)
                    )
                }) {
                    self.apply_object_actions(local, pvf, local.player.runtime.resources.now_ms)?;
                }
            }
            (2, SET_PARTICLE) => {
                let p = SetParticlePacket::decode_body(&message.body)?;
                ensure!(
                    p.identity[0] == 0xf000 + u16::from(member.seat),
                    "particle ownership mismatch"
                );
                return player
                    .objects
                    .receive_particle_change(&p, local.player.runtime.resources.now_ms);
            }
            (2, DESTROY_OBJECT) => {
                let p = DestroyObjectPacket::decode_body(&message.body)?;
                ensure!(
                    p.0[0] == 0xf000 + u16::from(member.seat),
                    "destroy ownership mismatch"
                );
                if self.summons.remove_circle(identity, p.0) {
                    return Ok(true);
                }
                player.objects.receive_destroy(p.0)?;
            }
            (2, SET_STATE) => {
                let p = SetStatePacket::decode_body(&message.body)?;
                if [p.network_id, p.object_id] != identity {
                    ensure!(
                        p.network_id == 0xf000 + u16::from(member.seat),
                        "state ownership mismatch"
                    );
                    player
                        .objects
                        .receive_object_state(&p, local.player.runtime.resources.now_ms)?;
                    return Ok(true);
                }
                player.receive_state(&StateRequest {
                    state: CharacterState::from_native(p.state.into()),
                    arguments: p.arguments,
                    priority: 0,
                    sent: true,
                })?;
            }
            (2, CREATE_PASSIVE_OBJECT) if WarningChild::decode(&message.body).is_ok() => {
                let packet = WarningChild::decode(&message.body)?;
                let net = match &packet {
                    WarningChild::Moving(p) => p.identity[0],
                    WarningChild::Stationary(p) => p.identity[0],
                };
                ensure!(
                    net == 0xf000 + u16::from(member.seat),
                    "warning child ownership mismatch"
                );
                return player
                    .objects
                    .receive_warning_child(&packet, local.player.runtime.resources.now_ms);
            }
            (2, CREATE_PASSIVE_OBJECT) if StatusObjectPacket::stationary(&message.body) => {
                if let Ok((p, data)) = SummonCircleData::decode(&message.body) {
                    ensure!(
                        p.identity[0] == 0xf000 + u16::from(member.seat),
                        "circle ownership mismatch"
                    );
                    if player
                        .objects
                        .instances
                        .iter()
                        .any(|o| o.local_identity() == p.identity)
                    {
                        return Ok(false);
                    }
                    return self.summons.receive_circle(identity, &p, data);
                }
                // 46DD32、46DDA2 先核对装备声明，再安装预警。
                if let Ok(p) = StationaryObjectPacket::<127>::decode_body(&message.body) {
                    return receive_warning(
                        &mut player.objects,
                        &mut member.equipment_objects,
                        identity,
                        member.seat,
                        pvf,
                        &p,
                        local.player.runtime.resources.now_ms,
                    );
                }
                if let Ok(p) = StationaryObjectPacket::<24>::decode_body(&message.body) {
                    return receive_warning(
                        &mut player.objects,
                        &mut member.equipment_objects,
                        identity,
                        member.seat,
                        pvf,
                        &p,
                        local.player.runtime.resources.now_ms,
                    );
                }
                if let Ok(p) = StationaryObjectPacket::<0>::decode_body(&message.body) {
                    if p.owner != Some(identity) || player.objects.awaits_child(&p) {
                        ensure!(
                            p.identity[0] == 0xf000 + u16::from(member.seat),
                            "child ownership mismatch"
                        );
                        return player.objects.receive_child(
                            pvf,
                            &p,
                            local.player.runtime.resources.now_ms,
                        );
                    }
                    ensure!(
                        p.owner == Some(identity)
                            && p.direction.horizontal()
                            && p.identity[0] == 0xf000 + u16::from(member.seat),
                        "equipment object ownership mismatch"
                    );
                    let Some(n) = member.equipment_objects.iter().position(|e| {
                        e.mode == 0
                            && e.particle.is_empty()
                            && e.index == u32::from(p.index)
                            && e.level == p.parameter
                    }) else {
                        return Ok(false);
                    };
                    if player
                        .objects
                        .instances
                        .iter()
                        .any(|o| o.local_identity() == p.identity)
                    {
                        return Ok(false);
                    }
                    let effect = member.equipment_objects.remove(n);
                    let position = p.position.map(i32::from);
                    let d = dnf_game::passive_object::ObjectDefinition::load(pvf, effect.index)?;
                    player.objects.create_stationary(
                        d.into(),
                        position,
                        p.direction.initial_right(),
                        effect.level,
                        local.player.runtime.resources.now_ms,
                        (p.identity[0], Some(p.identity[1])),
                    )?;
                    return Ok(true);
                }
                let p = StatusObjectPacket::decode_body(&message.body)?;
                use dnf_game::character::active_status::StatusAttack;
                ensure!(
                    p.identity[0] == 0xf000 + u16::from(member.seat) && p.parameter >= 0,
                    "invalid status object identity"
                );
                match p.index {
                    StatusAttack::STONE | StatusAttack::LIGHTNING => {
                        ensure!(p.target == identity, "status object target mismatch")
                    }
                    StatusAttack::BURN => {
                        let burning = player
                            .runtime
                            .resources
                            .statuses
                            .get(dnf_game::character::active_status::ActiveStatus::Burn);
                        ensure!(p.target!=identity&&burning.instances.iter().any(|s|s.parameters[2]==0&&s.parameters[1]==p.parameter),
                            "unauthorized burn damage");
                    }
                    _ => return Ok(false),
                }
                // 6BE9D0 在创建时直接请求一次 13，单次绑定不能被下一次命中复用。
                member.pending_attack = Some(p);
            }
            (2, CREATE_PASSIVE_OBJECT) => {
                let moving =
                    PassiveObjectPacket::<ParticleMovement>::decode_particle(&message.body)?;
                ensure!(
                    moving.identity[0] == 0xf000 + u16::from(member.seat),
                    "particle ownership mismatch"
                );
                if moving.data.is_empty() {
                    let now = local.player.runtime.resources.now_ms;
                    if player.objects.receive_moving_child(pvf, &moving, now)? {
                        return Ok(true);
                    }
                    if moving.owner == identity {
                        for (i, effect) in member.equipment_objects.iter().enumerate() {
                            if player
                                .objects
                                .receive_equipment_particle(pvf, &moving, effect, now)?
                            {
                                member.equipment_objects.remove(i);
                                return Ok(true);
                            }
                        }
                    }
                    return Ok(false);
                }
                let p = PassiveObjectPacket::decode_body(&message.body)?;
                ensure!(
                    p.owner == identity && p.identity[0] == 0xf000 + u16::from(member.seat),
                    "passive ownership mismatch"
                );
                let point = dnf_game::world::CollisionFootprint {
                    position: p.motion.position,
                    width: 0,
                    depth: 0,
                    team: 0,
                    bounded_by_map: true,
                };
                if point.position[2] < 0 || !self.world.collision_map().can_place(&point) {
                    return Ok(false);
                }
                player.receive_passive(p)?;
            }
            (2, USE_SKILL) => {
                let p = UseSkillPacket::decode_body(&message.body)?;
                ensure!(
                    [p.network_id, p.object_id] == identity,
                    "skill ownership mismatch"
                );
                player.receive_skill_use(&SkillUseNotification {
                    skill: p.skill,
                    level: p.level,
                    remaining_mp: p.remaining_mp,
                    run_skill_hooks: p.run_skill_hooks,
                })?;
                player.receive_mp(&MpPacket {
                    identity,
                    value: p.remaining_mp,
                })?;
            }
            (1, SET_HP | SET_MP) => return member.active.receive(message.opcode, &message.body),
            _ => return Ok(false),
        }
        Ok(true)
    }
    /// 各角色的声音事件按 ActorId 定位并在本帧清空。
    pub fn member_audio(&mut self, audio: &mut crate::audio::SceneAudio) {
        for m in &mut self.others {
            audio.actor(m.active.actor_id.into(), &mut m.active.player);
        }
    }
    /// 离屏回放只观察已创建的远端执行器，同一成员必须同时满足动作、高度和技能条件。
    pub fn matches_members(&self, expected: &serde_json::Value) -> bool {
        self.others
            .iter()
            .filter(|m| {
                let p = &m.active.player;
                let r = &p.runtime;
                expected["member_status_object"]
                    .as_u64()
                    .is_none_or(|v| m.last_status_object.map(u64::from) == Some(v))
                    && expected["member_damage"]
                        .as_bool()
                        .is_none_or(|v| v == m.damage_report.is_some())
                    && expected["member_status"].as_str().is_none_or(|name| {
                        r.resources.statuses.active().any(|(k, _)| k.name() == name)
                    })
                    && expected["member_hp"]
                        .as_i64()
                        .is_none_or(|hp| i64::from(r.hp.value) == hp)
                    && expected["member_durability"].as_u64().is_none_or(|value| {
                        m.details
                            .equipment
                            .iter()
                            .any(|i| i.slot == 9 && u64::from(i.durability) == value)
                    })
                    && expected["member_summon"].as_u64().is_none_or(|index| {
                        self.summons.0.iter().any(|s| {
                            Some(s.owner) == p.runtime.network_identity
                                && s.network.is_some()
                                && s.waiting.is_some()
                                && u64::from(s.index) == index
                        })
                    })
                    && expected["member_object"].as_u64().is_none_or(|index| {
                        p.objects
                            .instances
                            .iter()
                            .any(|o| !o.dead && u64::from(o.definition.index) == index)
                    })
                    && expected["member_state"]
                        .as_str()
                        .is_none_or(|v| v == format!("{:?}", r.action.state))
                    && expected["member_skill"].as_bool().is_none_or(|v| {
                        v == r
                            .skills
                            .skills
                            .get(&p.z_skill())
                            .is_some_and(|s| s.is_in_cool_time(r.resources.now_ms))
                    })
                    && expected["member_airborne"]
                        .as_bool()
                        .is_none_or(|v| v == (r.position()[2] > 0))
                    && expected["member_moving"]
                        .as_bool()
                        .is_none_or(|v| v != r.action.waiting)
            })
            .count() as u64
            >= expected["members"].as_u64().unwrap_or(1)
    }
    /// 自动化等待和截图都读取实际收包角色，避免用本机请求代替远端结果。
    pub fn member_states(&self) -> Vec<serde_json::Value> {
        self.others.iter().map(|m|{
            let p=&m.active.player;
            let r=&p.runtime;
            serde_json::json!({"name":m.name,"actor":m.active.actor_id,"state":format!("{:?}",r.action.state),
            "z_cooling":r.skills.skills.get(&p.z_skill()).is_some_and(|v|v.is_in_cool_time(r.resources.now_ms)),
            "passive_objects":p.objects.instances.iter().filter(|o|!o.dead).map(|o|o.definition.index).collect::<Vec<_>>(),
            "motion":r.resources.motions.current_path(),"position":r.position(),"facing":r.resources.facing,
            "statuses":r.resources.statuses.active().map(|(k,s)|(k.name(),&s.instances)).collect::<BTreeMap<_,_>>(),
            "status_object":m.last_status_object,"damage_report":m.damage_report,"equipment":m.details.equipment,"velocity":r.physics.axes.map(|a|a.velocity),"mp":p.usage.mp.value,"hp":r.hp.value})
        }).collect()
    }
}

/// 48012 使用同一份登记表，只有通过完整头部和运动模板检查后才移除一条声明。
fn receive_warning<const N: usize>(
    world: &mut dnf_game::passive_object::ObjectWorld,
    pending: &mut Vec<dnf_pvf::equipment::PassiveObjectEffect>,
    identity: [u16; 2],
    seat: u8,
    pvf: &dnf_pvf::Archive,
    p: &StationaryObjectPacket<N>,
    now: i32,
) -> Result<bool> {
    ensure!(
        p.identity[0] == 0xf000 + u16::from(seat),
        "warning ownership mismatch"
    );
    if world.receive_act_warning(pvf, p, now)? {
        return Ok(true);
    }
    ensure!(p.owner == Some(identity), "unregistered warning owner");
    let data = WarningData::header(&p.data)?;
    let mode = if N == 127 { 1 } else { 2 };
    let Some(n) = pending
        .iter()
        .position(|e| e.mode == mode && e.index == u32::from(data.index) && e.level == data.level)
    else {
        return Ok(false);
    };
    world.receive_equipment_warning(pvf, p, &pending[n], now)?;
    pending.remove(n);
    Ok(true)
}
