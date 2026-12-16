//! 首房角色对象按频道座次安装，对等通知只交给发送座位的角色。
use super::*;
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
    pub(super) name: String,
    pub(super) motion: Option<MotionPacket>,
}

impl Member {
    /// 过图后网络槽位可以重用，前一房间的命中时钟、声明和差分运动不能继续匹配。
    pub(super) fn reset_room(&mut self) {
        self.motion = None;
        self.damage_report = None;
        self.pending_attack = None;
        self.equipment_objects.clear();
        self.last_status_object = None;
        self.last_hit = None;
        self.last_stuck = -1;
    }
}

/// 本机与队友共用原首房的种子、角色足迹、三轴位置和动作时钟。
pub(super) fn spawn(room: &Room, active: &mut ActiveCharacter, now: i32) -> Result<[i32; 2]> {
    let point = room.spawn(active.actor_id, active.player.runtime.footprint)?;
    place(room, active, now, point)?;
    Ok(point)
}

/// 过图与首房共用实际角色的物理坐标和动作时钟。
pub(super) fn place(
    room: &Room,
    active: &mut ActiveCharacter,
    now: i32,
    point: [i32; 2],
) -> Result<()> {
    active.enter_equipment(room.start.map_random_seed, now)?;
    let actor = &mut active.player;
    actor.runtime.resources.statuses.room_seed = room.start.map_random_seed;
    actor.objects = Default::default();
    actor.objects.install_scene(
        actor
            .runtime
            .network_identity
            .context("missing object owner")?,
        !actor.runtime.controlling,
        std::sync::Arc::from([]),
    );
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
    Ok(())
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
        self.combat.battle.install_control(local, Some(party), now);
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
    /// 944006…9440EA 先更新对应的非控制角色，再发出等级提示。此处不修改本机资料。
    pub(crate) fn member_level(&mut self, assets: &Assets, change: LevelPacket) -> Result<bool> {
        let Some(member) = self
            .others
            .iter_mut()
            .find(|m| m.active.player.runtime.network_identity == Some(change.identity))
        else {
            return Ok(false);
        };
        let r = &member.active.player.runtime;
        if r.level != change.previous as i8
            || change.level <= change.previous
            || change.level > dnf_game::character::experience::CHARACTER_LEVEL_LIMIT
        {
            return Ok(false);
        }
        let growth = r.attributes.grow_type;
        // 耐久归零会重新安装 USERINFO1，保留原体力并同步用于重算的基础属性。
        let (_, document) =
            dnf_pvf::character::Document::for_job(&assets.pvf, member.view.character.job)?;
        let record = dnf_game::character::attribute_record::AttributeRecord::for_level(
            &document,
            change.level.try_into()?,
            growth,
        )?;
        let stamina = *member.details.stats.raw.last().context("missing stamina")?;
        let stats = dnf_protocol::player::CharacterStats::new(record.wire(stamina))?;
        member
            .active
            .sync_level(&assets.pvf, change.level, growth)?;
        member.view.character.level = change.level;
        member.details.stats = stats;
        Ok(true)
    }

    /// 退队或掉线同时撤销渲染、收包和脚步声，不能影响房间内其余角色。
    pub fn retain_members(
        &mut self,
        party: Option<Party>,
        audio: &mut crate::audio::SceneAudio,
        local: Option<&mut ActiveCharacter>,
    ) {
        let mut departed = Vec::new();
        let previous = self.others.len();
        if self.combat.battle.retain_control(party) {
            self.refresh_peer_state();
            if self.combat.battle.is_host() && self.combat.cleared && self.combat.reward.is_none() {
                self.commands
                    .push((dnf_protocol::dungeon::SET_PLAY_RESULT, self.report.body()));
            }
        }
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
        if previous != self.others.len() && self.combat.battle.is_host() && !self.combat.cleared {
            self.resume_deaths();
        }
        for active in local
            .into_iter()
            .chain(self.others.iter_mut().map(|m| &mut m.active))
        {
            for &id in &departed {
                active.player.runtime.resources.statuses.forget(id);
            }
        }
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
            (passive_network(seat), Some(5)),
        )?;
        Ok(())
    }
    /// 7A7E60 按控制者原席位确定对象网络号，状态通知先于其生成的对象。
    pub(super) fn collect_objects(&mut self, active: &mut ActiveCharacter) -> Result<()> {
        let world = &mut active.player.objects;
        if let Some(seat) = self.local_seat
            && !self.others.is_empty()
        {
            world.publish_creations(seat, &mut self.outgoing)?;
            self.outgoing.extend(world.take_messages());
        } else {
            world.take_messages();
        }
        Ok(())
    }
    /// 对等路由就绪时重新发送控制对象的基准，避免刚连通的队友从增量开始解码。
    pub fn refresh_peer_state(&mut self) {
        self.previous = None;
        self.combat.battle.reset_peer();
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
        self.outgoing.push(
            ObjectMessage::Hp(HpPacket {
                identity,
                requested: player.runtime.hp.value,
                decrease: 0,
            })
            .message()?,
        );
        self.outgoing.push(
            ObjectMessage::Mp(MpPacket {
                identity,
                value: player.usage.mp.value,
            })
            .message()?,
        );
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
        motion.collect(&mut self.previous, now, &mut self.outgoing);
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
            let p = HitPacket::decode_body(&message.body)?;
            if self.combat.battle.has_object(p.attacker) || self.combat.battle.has_object(p.target)
            {
                let Some(m) = self.others.iter_mut().find(|m| m.active.actor_id == sender) else {
                    return Ok(false);
                };
                return self.combat.battle.receive_hit(&mut m.active.player, p);
            }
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
            if message.opcode == SUMMON_MONSTER {
                let batch = SummonPacket::decode_body(&message.body)?;
                if batch
                    .monsters
                    .iter()
                    .any(|m| self.summons.occupied(m.identity))
                {
                    return Ok(false);
                }
                // 0x16 既可来自装备/ACT 的已登记召唤，也可由房间战斗控制者建立普通召唤。
                if !self.summons.expects_creation(owner, batch.source) {
                    if self.combat.cleared {
                        return Ok(false);
                    }
                    return self.combat.battle.receive_summon(
                        pvf,
                        self.world.collision_map(),
                        &member.active.player,
                        batch,
                        now,
                    );
                }
            }
            let p = SummonActorPacket::decode(message.opcode, &message.body)?;
            if self.combat.battle.has_object(p.identity) {
                return Ok(false);
            }
            let net = if message.opcode == CREATE_APC {
                APC_NETWORK
            } else {
                passive_network(member.seat)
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
        let special_creation = if (message.kind, message.opcode) == (2, CREATE_PASSIVE_OBJECT) {
            let header = PassiveObjectHeader::decode(&message.body)?;
            if self.summons.occupied(header.identity)
                || self.combat.battle.has_object(header.identity)
            {
                return Ok(false);
            }
            !header.moving
                || (header.secondary == [u16::MAX, 0]
                    && PassiveObjectPacket::<ParticleMovement>::decode_particle(&message.body)?
                        .data
                        .is_empty())
        } else {
            false
        };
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
        if (message.kind, message.opcode) == (2, DUNGEON_SCORE) {
            let delta = ScorePacket::parse(&message.body)?;
            return Ok(!self.combat.cleared && self.combat.battle.receive_score(sender, delta));
        }
        let Some(member) = self.others.iter_mut().find(|m| m.active.actor_id == sender) else {
            return Ok(false);
        };
        let player = &mut member.active.player;
        let identity = player
            .runtime
            .network_identity
            .context("missing remote identity")?;
        let owner = identity;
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
            (1 | 2, DO_BEHAVIOR) => {
                let p = BehaviorPacket::decode_body(&message.body)?;
                ensure!(
                    (p.trigger == u16::MAX) == (message.kind == 2),
                    "invalid ACT delivery type"
                );
                ensure!(
                    p.source[0] == passive_network(member.seat),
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
                    p.identity[0] == passive_network(member.seat),
                    "particle ownership mismatch"
                );
                return player
                    .objects
                    .receive_particle_change(&p, local.player.runtime.resources.now_ms);
            }
            (2, DESTROY_OBJECT)
                if self.summons.remove_circle(
                    identity,
                    DestroyObjectPacket::decode_body(&message.body)?.0,
                ) =>
            {
                return Ok(true);
            }
            (2, CREATE_PASSIVE_OBJECT) if WarningChild::decode(&message.body).is_ok() => {
                let packet = WarningChild::decode(&message.body)?;
                let net = match &packet {
                    WarningChild::Moving(p) => p.identity[0],
                    WarningChild::Stationary(p) => p.identity[0],
                };
                ensure!(
                    net == passive_network(member.seat),
                    "warning child ownership mismatch"
                );
                return player
                    .objects
                    .receive_warning_child(&packet, local.player.runtime.resources.now_ms);
            }
            (2, CREATE_PASSIVE_OBJECT) if StatusObjectPacket::stationary(&message.body) => {
                if let Ok((p, data)) = SummonCircleData::decode(&message.body) {
                    ensure!(
                        p.identity[0] == passive_network(member.seat),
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
                            p.identity[0] == passive_network(member.seat),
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
                            && p.identity[0] == passive_network(member.seat),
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
                    p.identity[0] == passive_network(member.seat) && p.parameter >= 0,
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
            (2, CREATE_PASSIVE_OBJECT) if special_creation => {
                let moving =
                    PassiveObjectPacket::<ParticleMovement>::decode_particle(&message.body)?;
                ensure!(
                    moving.identity[0] == passive_network(member.seat),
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
                return Ok(false);
            }
            _ => {
                let battle = &mut self.combat.battle;
                let Some(packet) =
                    ObjectMessage::decode(&message, self.combat.position, owner, |id| {
                        if id == owner {
                            member.motion
                        } else {
                            battle.motion(id)
                        }
                    })?
                else {
                    return Ok(false);
                };
                let map = self.world.collision_map();
                return match packet {
                    ObjectMessage::Hit(hit) => battle.receive_hit(player, hit),
                    p @ ObjectMessage::SetMaster { .. } => battle.receive_object(sender, p, map),
                    ObjectMessage::Create(p)
                        if battle.has_object(p.identity)
                            || player
                                .objects
                                .instances
                                .iter()
                                .any(|o| o.local_identity() == p.identity) =>
                    {
                        Ok(false)
                    }
                    p if battle.has_object(p.identity()) => battle.receive_object(sender, p, map),
                    p if p.identity() == owner
                        || p.identity()[0] == passive_network(member.seat) =>
                    {
                        player.receive_object(p, member.seat, map, &mut member.motion)
                    }
                    p => battle.receive_object(sender, p, map),
                };
            }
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
            serde_json::json!({"level":r.level,"max_hp":r.attributes.integer("[hp max]").ok(),"name":m.name,"actor":m.active.actor_id,"state":format!("{:?}",r.action.state),
            "z_cooling":r.skills.skills.get(&p.z_skill()).is_some_and(|v|v.is_in_cool_time(r.resources.now_ms)),
            "received_removals":p.objects.received_removals,"passive_objects":p.objects.instances.iter().filter(|o|!o.dead).map(|o|o.definition.index).collect::<Vec<_>>(),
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
        p.identity[0] == passive_network(seat),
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
