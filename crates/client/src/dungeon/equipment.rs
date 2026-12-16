//! 角色装备事件只从本机控制端发起。各队员以同一份穿戴声明回放已选中的条目。
use super::*;
use dnf_game::{
    attack::{AttackActiveStatus, AttackInfo},
    character::{
        active_status::{ActiveStatus, ActiveStatusSource},
        equipment_effects::*,
        movement::MovementDirection,
        player_skill_environment::PlayerSkillOutput,
        state::CharacterState,
    },
};
use dnf_protocol::{
    inventory::{CNRDInventory, Material},
    peer::EquipmentEffectPacket,
};
use dnf_pvf::equipment::EquipmentEffect as Effect;
use std::collections::BTreeMap;

#[derive(Default)]
pub(crate) struct Materials {
    available: BTreeMap<u32, u32>,
    slots: BTreeMap<u32, u16>,
    request: Option<Vec<Material>>,
    in_flight: bool,
    pending: Vec<Activation>,
}
impl Materials {
    /// 离屏回放等待频道确认，正常游戏仍可在响应前继续处理输入与移动。
    pub(crate) fn pending(&self) -> bool {
        self.in_flight || !self.pending.is_empty()
    }

    /// 频道按请求顺序回复，上一批耗材的库存更新前不允许发出下一批。
    pub(crate) fn take_request(&mut self) -> Option<Vec<Material>> {
        let rows = self.request.take()?;
        self.in_flight = true;
        Some(rows)
    }

    /// 换房只放弃旧效果。已发送的扣料仍要等回执，避免拿它确认新房间里的触发。
    pub(super) fn change_room(&mut self) {
        self.pending.clear();
        self.request = None;
        self.available.clear();
        self.slots.clear();
    }

    /// 464242 按实际堆叠检查数量，不把多个不足的格子伪装成一个整堆。
    pub(crate) fn refresh(&mut self, bag: &CNRDInventory) {
        self.available.clear();
        self.slots.clear();
        if self.pending() {
            return;
        }
        for item in bag.spaces.get(&0).into_iter().flat_map(|m| m.values()) {
            if item.additional > self.available.get(&item.id).copied().unwrap_or_default() {
                self.available.insert(item.id, item.additional);
                self.slots.insert(item.id, item.slot);
            }
        }
    }

    /// 同帧多个来源可以使用同一堆，按槽合并为一次频道请求，未确认前不创建需付费的对象。
    fn defer(&mut self, activation: Activation) -> Result<()> {
        let rows = self.request.get_or_insert_with(Vec::new);
        for effect in &activation.effects {
            if let Effect::ConsumeItem(id, n) = effect {
                let slot = *self.slots.get(id).context("missing material slot")?;
                if let Some(row) = rows.iter_mut().find(|r| r.slot == slot) {
                    row.amount = row
                        .amount
                        .checked_add((*n).try_into()?)
                        .context("material overflow")?;
                } else {
                    rows.push(Material {
                        slot,
                        id: *id,
                        amount: (*n).try_into()?,
                    });
                }
            }
        }
        self.pending.push(activation);
        Ok(())
    }
}

/// 首房中已安装的角色均为同队，来源和目标始终使用网络对象的两段标识。
fn actor(active: &ActiveCharacter, team: u16) -> Result<AuraActor> {
    let r = &active.player.runtime;
    Ok(AuraActor {
        identity: r.network_identity.context("missing equipment owner")?,
        position: r.position(),
        team,
        excluded: r.hp.dead,
    })
}

/// 按异常表保存的名称构造条件值，去除资源标签外围的方括号。
fn statuses(active: &ActiveCharacter) -> Vec<String> {
    active
        .player
        .runtime
        .resources
        .statuses
        .active()
        .map(|(kind, _)| kind.name().trim_matches(['[', ']']).to_owned())
        .collect()
}

/// 461330 所用的攻击类型、元素和状态均取自已经安装的攻击对象。
pub(super) fn attack_context(other: &ActiveCharacter, attack: &AttackInfo) -> EventContext {
    let mut arguments = EventContext {
        target: other.player.runtime.network_identity,
        target_type: Some("human"),
        attacker: Some(("character", -1)),
        target_died: other.player.runtime.hp.dead,
        target_statuses: statuses(other),
        attack_type: attack.attack_type,
        elements: attack.elemental_properties.iter().copied().collect(),
        ..Default::default()
    };
    arguments.magical = match attack.attack_type {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    };
    arguments
}

impl DungeonScene {
    /// 先统一扫描，再一次性替换每个角色的能力，队伍遍历顺序不影响其他人的距离判断。
    pub(super) fn update_auras(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
        now: i32,
    ) -> Result<()> {
        use dnf_game::action::{Candidate, Key, Kind};
        let seats = std::iter::once(self.local_seat.unwrap_or_default())
            .chain(self.others.iter().map(|m| m.seat))
            .collect::<Vec<_>>();
        let members = std::iter::once(local)
            .chain(self.others.iter_mut().map(|m| &mut m.active))
            .collect::<Vec<_>>();
        let team = members[0].actor_id;
        let actors = members
            .iter()
            .map(|m| actor(m, team))
            .collect::<Result<Vec<_>>>()?;
        self.summons.advance_on_map(
            now,
            &actors.iter().map(|a| a.identity).collect::<Vec<_>>(),
            Some(self.world.collision_map()),
        )?;
        let mut members = members;
        if members.len() > 1 {
            let identities: Vec<_> = actors.iter().map(|a| a.identity).collect();
            self.outgoing.extend(self.summons.publish(
                &mut members[0].player.objects,
                &identities,
                now,
            )?);
        }
        let mut scene = vec![];
        for ((m, point), &seat) in members.iter().zip(&actors).zip(&seats) {
            let r = &m.player.runtime;
            scene.push(Candidate {
                key: Key::Character(point.identity),
                network: Some(point.identity),
                kind: Kind::Character(seat),
                team: Some(0),
                position: point.position,
                right: r.resources.facing == MovementDirection::Right,
                level: i32::from(r.level),
                hp: Some(r.hp.value),
                max: Some(r.attributes.integer("[hp max]")?),
                mp: Some(m.player.usage.mp.value),
                alive: !r.hp.dead,
                confused: r
                    .has_active_status(dnf_game::character::active_status::ActiveStatus::Confuse),
                master: None,
                ai_target: None,
                attack: Some((&r.resources.motions.attack).into()),
                velocity: Some(std::array::from_fn(|i| r.physics.axes[i].velocity)),
            });
            scene.extend(
                m.player
                    .objects
                    .instances
                    .iter()
                    .filter(|o| !o.dead)
                    .map(|o| {
                        let mut c = o.candidate();
                        c.key = Key::Passive(Some(point.identity), o.id);
                        c.team = c.team.or(Some(0));
                        c
                    }),
            );
        }
        for s in self.summons.0.iter().filter(|s| s.waiting.is_some()) {
            let master = scene
                .iter()
                .find(|c| c.network == Some(s.summoner()))
                .map(|c| c.key);
            scene.push(Candidate {
                key: Key::Summon(s.id),
                network: s.network,
                kind: if s.kind == dnf_pvf::summon::Kind::Monster {
                    Kind::Monster(s.index)
                } else {
                    Kind::Apc
                },
                team: Some(s.team),
                position: s.position,
                right: s.right,
                level: s.level,
                hp: None,
                max: None,
                mp: None,
                alive: true,
                confused: false,
                master,
                ai_target: s.ai_target,
                velocity: s.velocity(),
                attack: None,
            });
        }
        // 先在同一份位置快照上计算牵引与疾病，再投递感染，避免遍历顺序改变结果。
        let collision = super::objects::blockers(members.iter().map(|m| &**m));
        let map = self.world.collision_map();
        let mut spread = vec![];
        for (member, point) in members.iter_mut().zip(&actors) {
            let me = scene
                .iter()
                .find(|c| c.key == Key::Character(point.identity))
                .context("missing ACT member")?;
            spread.extend(
                member
                    .player
                    .runtime
                    .advance_appendages(*me, &scene, now, map, &collision)?,
            );
        }
        for summon in &mut self.summons.0 {
            let Some(me) = scene.iter().find(|c| c.key == Key::Summon(summon.id)) else {
                continue;
            };
            let foot = summon.footprint();
            // 5BC0C0 读取类别表 FECC90 的 24，固定物件仍计时但不移动。
            let fixed = summon.document.categories.iter().any(|c| c == "[fixture]");
            let update = summon.appendages.advance(*me, &scene, now, |position| {
                !fixed
                    && map.can_place_character(
                        &dnf_game::world::CollisionFootprint { position, ..foot },
                        summon.document.floating_height.unwrap_or_default(),
                        &collision,
                    )
            });
            summon.appendages.advance_visuals(pvf, now)?;
            if let Some(pos) = update.position {
                summon.position = pos;
            }
            spread.extend(update.spread);
        }
        for s in spread {
            match s.target {
                Key::Character(id) => {
                    if let Some(m) = members
                        .iter_mut()
                        .find(|m| m.player.runtime.network_identity == Some(id))
                    {
                        m.player.runtime.appendages.infect(s, now);
                    }
                }
                Key::Summon(id) => {
                    if let Some(m) = self.summons.0.iter_mut().find(|m| m.id == id) {
                        m.appendages.infect(s, now);
                    }
                }
                _ => {}
            }
        }
        // 当前帧的 ACT 选择器使用已经完成牵引的坐标。
        for candidate in &mut scene {
            match candidate.key {
                Key::Character(id) => {
                    if let Some(m) = members
                        .iter()
                        .find(|m| m.player.runtime.network_identity == Some(id))
                    {
                        let r = &m.player.runtime;
                        candidate.position = r.position();
                        candidate.hp = Some(r.hp.value);
                        candidate.alive = !r.hp.dead;
                    }
                }
                Key::Summon(id) => {
                    if let Some(m) = self.summons.0.iter().find(|m| m.id == id) {
                        candidate.position = m.position;
                    }
                }
                _ => {}
            }
        }
        use dnf_game::passive_object::MovementBody;
        let mut bodies = Vec::new();
        for (m, point) in members.iter().zip(&actors) {
            let r = &m.player.runtime;
            if !r.hp.dead {
                let damage = if r.hit_enabled && r.damage_box_enabled {
                    r.resources
                        .motions
                        .current_frame()
                        .map(|f| f.damage_boxes.clone())
                        .unwrap_or_default()
                } else {
                    vec![]
                };
                bodies.push(MovementBody {
                    key: Key::Character(point.identity),
                    foot: r.collision_footprint(),
                    pass: None,
                    damage,
                });
            }
            bodies.extend(
                m.player
                    .objects
                    .instances
                    .iter()
                    .filter(|o| !o.dead)
                    .map(MovementBody::passive),
            );
        }
        for m in self.summons.0.iter().filter(|m| m.waiting.is_some()) {
            bodies.push(MovementBody {
                key: Key::Summon(m.id),
                foot: m.footprint(),
                pass: None,
                damage: m.damage_boxes().to_vec(),
            });
        }
        let bodies: std::sync::Arc<[_]> = bodies.into();
        let scene: std::sync::Arc<[_]> = scene.into();
        for (i, (a, &point)) in members.iter_mut().zip(&actors).enumerate() {
            a.player
                .objects
                .install_scene(point.identity, i != 0, scene.clone());
            a.player.objects.install_bodies(bodies.clone());
            a.effects.advance(now, point, &actors);
        }
        let triggers = dnf_game::passive_object::ObjectWorld::room_triggers(
            members.iter().map(|m| &m.player.objects),
        );
        for m in &mut members {
            m.player.objects.install_trigger_scene(triggers.clone());
        }
        let mut changes = vec![vec![]; actors.len()];
        for (i, m) in members.iter().enumerate() {
            changes[i].extend(m.player.runtime.appendages.changes().cloned());
            changes[i].extend(m.effects.changes.iter().map(|(c, _)| c.clone()));
            for (a, out) in actors.iter().zip(&mut changes) {
                m.effects.append_changes(a.identity, out);
            }
        }
        for (m, changes) in members.into_iter().zip(changes) {
            m.effects.buffs.sync(&mut m.player, pvf, now)?;
            if m.projection
                .sync(&mut m.player.runtime.attributes, changes)?
            {
                m.player.on_attributes_changed(true, false)?;
            }
        }
        Ok(())
    }

    /// 4E9D66 与 4EEFCE 只读取已提交的技能使用通知。施法时间由 562520 取当前等级。
    pub(super) fn equipment_skills(
        &mut self,
        active: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
        now: i32,
    ) -> Result<()> {
        let skills = active
            .player
            .skill_environment
            .outputs
            .iter()
            .filter_map(|out| match out {
                PlayerSkillOutput::Used(n) => Some((i32::from(n.skill), n.run_skill_hooks)),
                _ => None,
            })
            .collect::<Vec<_>>();
        for (id, hooks) in skills {
            let player = &mut active.player;
            let job = player.skill_environment.job.try_into()?;
            let casting = player
                .runtime
                .skills
                .skills
                .get(&id)
                .is_some_and(|s| s.casting_time(&mut player.skill_environment) > 0);
            let ctx = EventContext {
                skill: Some((job, id)),
                ..Default::default()
            };
            self.event(
                active,
                pvf,
                EquipmentEvent::UseSkill { job, id, casting },
                ctx.clone(),
                now,
            )?;
            if hooks {
                self.event(
                    active,
                    pvf,
                    EquipmentEvent::EventUseSkill { job, id },
                    ctx,
                    now,
                )?;
            }
        }
        let state = active.player.runtime.action.state;
        if self.equipment_state != Some(state) {
            self.equipment_state = Some(state);
            self.event(
                active,
                pvf,
                EquipmentEvent::StateChanged,
                Default::default(),
                now,
            )?;
        }
        if active.player.runtime.hp.dead != self.equipment_dead {
            self.equipment_dead = active.player.runtime.hp.dead;
            if self.equipment_dead {
                self.event(active, pvf, EquipmentEvent::Death, Default::default(), now)?;
            }
        }
        self.event(active, pvf, EquipmentEvent::Timer, Default::default(), now)
    }

    /// 本机事件在选择来源、概率抽取和扣料前检查角色控制权。
    pub(super) fn event(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
        event: EquipmentEvent,
        mut ctx: EventContext,
        now: i32,
    ) -> Result<()> {
        let r = &local.player.runtime;
        if !r.controlling {
            return Ok(());
        }
        let owner = r.network_identity.context("equipment owner missing")?;
        ctx.my_statuses = statuses(local);
        if let Some(target) = ctx.target {
            ctx.distance = self
                .others
                .iter()
                .find(|m| m.active.player.runtime.network_identity == Some(target))
                .map(|m| object_distance(r.position(), m.active.player.runtime.position()));
        }
        ctx.hp_mp = [
            (r.hp.value, r.attributes.integer("[hp max]")?),
            (
                local.player.usage.mp.value,
                r.attributes.integer("[mp max]")?,
            ),
        ];
        ctx.state = match r.action.state {
            CharacterState::Standing => Some("stand"),
            CharacterState::Running => Some("dash"),
            CharacterState::DashAttack => Some("dash attack"),
            CharacterState::JumpAttack => Some("jump attack"),
            CharacterState::NormalAttack => Some("attack"),
            CharacterState::Down => Some("down"),
            _ => None,
        };
        for activation in
            local
                .effects
                .trigger(owner, event, &ctx, now, &mut self.materials.available)?
        {
            if activation
                .effects
                .iter()
                .any(|e| matches!(e, Effect::ConsumeItem(..)))
            {
                self.materials.defer(activation)?;
            } else {
                self.execute_equipment(local, pvf, activation, true)?;
            }
        }
        Ok(())
    }

    /// 频道工人已先安装余量。失败与离场均不能让待处理的付费效果落到其他人身上。
    pub(crate) fn material_result(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
        ok: bool,
    ) -> Result<()> {
        self.materials.in_flight = false;
        for activation in std::mem::take(&mut self.materials.pending) {
            if ok
                && Some(activation.packet.owner) == local.player.runtime.network_identity
                && local.effects.still_equipped(&activation)
            {
                self.execute_equipment(local, pvf, activation, true)?;
            }
        }
        Ok(())
    }

    /// 双端从同一 EQU 取运动声明。仅在测试程序中复制为同一事件的两条必触发条件。
    #[cfg(test)]
    pub(crate) fn fixture_equipment(
        &mut self,
        local: &mut ActiveCharacter,
        assets: &Assets,
        send: bool,
    ) -> Result<()> {
        use dnf_pvf::equipment::{EquipmentCondition, EquipmentTest};
        let item = 33656;
        let equ = assets.equipped_catalog()?.get(item)?;
        let object = equ
            .parameters
            .as_ref()
            .context("missing test EQU")?
            .ability
            .conditions
            .iter()
            .flat_map(|c| &c.effects)
            .find_map(|effect| match effect {
                Effect::PassiveObject(list) => list.iter().find(|o| o.index == 30065),
                _ => None,
            })
            .context("missing Redrock")?;
        let condition = EquipmentCondition {
            tests: vec![EquipmentTest::EventAttackSuccess(1)],
            effects: vec![
                Effect::Target("myself".into(), None),
                Effect::PassiveObject(vec![object.clone()]),
            ],
        };
        let actor = if send {
            &mut *local
        } else {
            &mut self.others.first_mut().context("missing test peer")?.active
        };
        actor.effects.install(&[EffectSource {
            item,
            slot: equ.slot,
            set: None,
            aura: None,
            conditions: vec![condition; 2],
        }]);
        if send {
            self.event(
                local,
                &assets.pvf,
                EquipmentEvent::EventAttackSuccess,
                Default::default(),
                local.player.runtime.resources.now_ms,
            )?;
        }
        Ok(())
    }

    /// 946318 用发送者实际穿戴资料还原效果，消息不能传入能力值或指定其他队员为来源。
    pub(super) fn receive_equipment(
        &mut self,
        sender: u16,
        p: EquipmentEffectPacket,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
    ) -> Result<bool> {
        let Some(m) = self.others.iter_mut().find(|m| m.active.actor_id == sender) else {
            return Ok(false);
        };
        ensure!(
            Some(p.owner) == m.active.player.runtime.network_identity,
            "equipment owner mismatch"
        );
        let Some(activation) = m.active.effects.receive(p)? else {
            return Ok(false);
        };
        m.equipment_objects.clear();
        self.execute_equipment(local, pvf, activation, false)?;
        Ok(true)
    }

    /// 46C270 依序改变目标集合，能力与异常使用同一个持续时间，物件使用发射者的世界。
    fn execute_equipment(
        &mut self,
        local: &mut ActiveCharacter,
        pvf: &dnf_pvf::Archive,
        a: Activation,
        send: bool,
    ) -> Result<()> {
        let packet = &a.packet;
        let now = local.player.runtime.resources.now_ms;
        let owner = std::iter::once(&*local)
            .chain(self.others.iter().map(|m| &m.active))
            .find(|m| m.player.runtime.network_identity == Some(packet.owner))
            .context("missing equipment actor")?;
        let source = ActiveStatusSource::character(&owner.player.runtime)?;
        let right = owner.player.runtime.resources.facing == MovementDirection::Right;
        let origin = owner.player.runtime.position();
        let summon_stats = owner.player.runtime.attributes.primary_stats()?;
        let summon_seat = if send {
            self.local_seat.filter(|_| !self.others.is_empty())
        } else {
            self.others
                .iter()
                .find(|m| m.active.player.runtime.network_identity == Some(packet.owner))
                .map(|m| m.seat)
        };
        let mut targets = Vec::new();
        let mut duration = 0;
        let mut moving_created = false;
        if send && !self.others.is_empty() {
            self.outgoing.push(packet.message()?);
        }
        for effect in &a.effects {
            match effect {
                Effect::Target(kind, _) => {
                    targets.clear();
                    for m in std::iter::once(&*local).chain(self.others.iter().map(|m| &m.active)) {
                        if let Some(id) = m.player.runtime.network_identity
                            && match kind.as_str() {
                                "myself" => id == packet.owner,
                                "enemy" => Some(id) == packet.target && id != packet.owner,
                                "party" => true,
                                _ => false,
                            }
                        {
                            targets.push((id, m.player.runtime.position()));
                        }
                    }
                }
                Effect::Duration(ms) => duration = *ms,
                Effect::SummonMonster(index, level, limit)
                | Effect::SummonApc(index, level, limit) => {
                    use dnf_pvf::summon::Kind;
                    for (_, position) in &targets {
                        let created = self.summons.create(
                            pvf,
                            summon::SummonRequest {
                                owner: packet.owner,
                                target: *position,
                                right,
                                index: *index,
                                kind: if matches!(effect, Effect::SummonMonster(..)) {
                                    Kind::Monster
                                } else {
                                    Kind::Apc
                                },
                                level: if *level == -1 { source.level } else { *level },
                                limit: *limit,
                                duration,
                            },
                            now,
                        )?;
                        if created && let Some(seat) = summon_seat {
                            let summon = self
                                .summons
                                .0
                                .last_mut()
                                .context("missing equipment summon")?;
                            summon.bind_summon(
                                dnf_protocol::peer::passive_network(seat),
                                !send,
                                packet.owner,
                                dnf_protocol::peer::SummonOptions::equipment(duration),
                                [summon_stats[0], summon_stats[1]],
                                None,
                            )?;
                        }
                    }
                }
                Effect::PassiveObject(list) => {
                    for (_, position) in &targets {
                        for obj in list {
                            let stationary = obj.mode == 0 && obj.particle.is_empty();
                            let moving = obj.mode == 0 && !obj.particle.is_empty();
                            if !send && matches!(obj.mode, 0..=2) {
                                if let Some(m) = self.others.iter_mut().find(|m| {
                                    m.active.player.runtime.network_identity == Some(packet.owner)
                                }) {
                                    m.equipment_objects.push(obj.clone());
                                }
                                continue;
                            }
                            let network = self
                                .local_seat
                                .filter(|_| send && stationary && !self.others.is_empty());
                            let movement_net = self
                                .local_seat
                                .filter(|_| send && moving && !self.others.is_empty());
                            let warning_net = self.local_seat.filter(|_| {
                                send && matches!(obj.mode, 1 | 2) && !self.others.is_empty()
                            });
                            let owner = std::iter::once(&mut *local)
                                .chain(self.others.iter_mut().map(|m| &mut m.active))
                                .find(|m| m.player.runtime.network_identity == Some(packet.owner))
                                .context("missing object owner")?;
                            let world = &mut owner.player.objects;
                            let created = if let Some(seat) = movement_net {
                                world.create_equipment_particle(
                                    pvf,
                                    obj,
                                    origin,
                                    right,
                                    now,
                                    Some((packet.owner, dnf_protocol::peer::passive_network(seat))),
                                )
                            } else if let Some(seat) = network {
                                dnf_game::passive_object::ObjectDefinition::load(pvf, obj.index)
                                    .and_then(|d| {
                                        world.create_stationary(
                                            d.into(),
                                            *position,
                                            right,
                                            obj.level,
                                            now,
                                            (dnf_protocol::peer::passive_network(seat), None),
                                        )
                                    })
                            } else {
                                world.create_equipment(pvf, obj, origin, *position, right, now)
                            };
                            match created {
                                Ok(id) => {
                                    moving_created |= movement_net.is_some();
                                    if let Some(seat) = warning_net {
                                        self.outgoing.push(world.register_warning(
                                            id,
                                            packet.owner,
                                            dnf_protocol::peer::passive_network(seat),
                                        )?);
                                    }
                                    if let Some(seat) = network {
                                        let identity =
                                            [dnf_protocol::peer::passive_network(seat), id as u16];
                                        self.outgoing.push(
                                            dnf_protocol::peer::StationaryObjectPacket {
                                                owner: Some(packet.owner),
                                                identity,
                                                index: obj.index.try_into()?,
                                                parameter: obj.level,
                                                position: position.map(|v| v as i16),
                                                direction: right.into(),
                                                data: [],
                                            }
                                            .message(),
                                        );
                                    }
                                }
                                Err(e) => eprintln!("EQU passive object {}: {e:#}", obj.index),
                            }
                        }
                    }
                }
                Effect::Stat(_)
                | Effect::AuraActive(_)
                | Effect::ActiveStatus(..)
                | Effect::Buff(_) => {
                    for t in std::iter::once(&mut *local)
                        .chain(self.others.iter_mut().map(|m| &mut m.active))
                    {
                        let r = &mut t.player.runtime;
                        if !targets
                            .iter()
                            .any(|(id, _)| Some(*id) == r.network_identity)
                        {
                            continue;
                        }
                        if let Effect::ActiveStatus(name, level, parameters) = effect {
                            if r.controlling
                                && let Some(kind) = ActiveStatus::ALL
                                    .into_iter()
                                    .find(|k| k.name().trim_matches(['[', ']']) == name)
                                && parameters.len() == kind.parameter_count()
                            {
                                let slot = AttackActiveStatus {
                                    status: kind as i32,
                                    level: *level,
                                    duration,
                                    parameters: parameters.clone(),
                                    ..Default::default()
                                };
                                r.request_active_status(&slot, source)?;
                            }
                        } else {
                            t.effects.apply_change(effect, duration, now);
                        }
                    }
                }
                _ => {}
            }
        }
        // PTL 的 0x15 由对象世界排队。接收端在下一条 0x2D 时替换声明，
        // 因此必须在本次激活内交付创建和首帧消息，不能等到整帧结束。
        if moving_created {
            self.collect_objects(local)?;
        }
        self.update_auras(local, pvf, now)
    }

    /// 召唤物和角色共用地图脚底排序。APC 的装扮层执行同一套 CHR、EQU 和 LAY 选择。
    pub(super) fn draw_summon(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        index: usize,
    ) -> Result<()> {
        use dnf_pvf::ui::{Control, Parameters};
        let s = &self.summons.0[index];
        if !s.visible_circle() && s.waiting.is_none() {
            return Ok(());
        }
        let position = self.world.screen_position(s.position, Layer::Normal);
        let draw = |scene: &mut Scene,
                    assets: &mut Assets,
                    layer: usize,
                    path: &str,
                    clock: &dnf_game::animation::CNRDAnimation|
         -> Result<()> {
            let id = scene.add_control(
                Control::new(
                    format!("summon-{index}-{layer}"),
                    position,
                    Parameters::Animation {
                        path: path.to_owned(),
                    },
                )?,
                assets,
            )?;
            if s.waiting
                .as_ref()
                .is_some_and(|body| std::ptr::eq(body, clock))
            {
                let color = s.color.and_then(|c| c.sample(s.last));
                scene.states[id.index()].animation_color = color.map(|c| c.0);
                if let Some(alpha) = s.buffs.alpha(s.last, true) {
                    scene.set_alpha(id, alpha)?;
                }
                scene.sync_game_animation(id, clock, !s.right, color.map_or(1., |c| c.1))
            } else {
                scene.sync_game_animation(id, clock, !s.right, 1.)
            }
        };
        for (i, (path, clock)) in s.circle.iter().enumerate().take(2) {
            if !clock.finished {
                draw(scene, assets, i, path, clock)?;
            }
        }
        if let Some(clock) = &s.waiting {
            if let Some(ai) = &s.document.apc {
                let catalog = assets.equipment()?;
                let mut appearance = Vec::new();
                for &[item, _, _] in &ai.equipment {
                    let item = item.try_into()?;
                    let slot = catalog.get(item)?.slot;
                    appearance.push(dnf_protocol::Appearance {
                        slot,
                        item,
                        attribute: 0,
                        look: 0,
                        enchant: 0,
                    });
                }
                let character = Character {
                    slot: index.try_into()?,
                    name: String::new(),
                    job: ai.job,
                    growth: ai.growth,
                    level: s.level.try_into()?,
                    pvp_grade: 0,
                    appearance,
                };
                let motion = crate::appearance::AppearanceMotion::load(
                    assets,
                    &character,
                    "[waiting motion]",
                )?;
                for (i, path) in motion.layers.iter().enumerate() {
                    draw(scene, assets, i + s.circle.len(), path, clock)?;
                }
            } else {
                draw(scene, assets, s.circle.len(), s.animation_path(), clock)?;
            }
        }
        if let Some((path, clock)) = s.circle.get(2)
            && !clock.finished
        {
            draw(scene, assets, 2, path, clock)?;
        }
        for (n, layer) in s.appendages.layers().enumerate() {
            let id = scene.add_control(
                Control::new(
                    format!("summon-appendage-{index}-{n}"),
                    position,
                    Parameters::Animation {
                        path: layer.path.clone(),
                    },
                )?,
                assets,
            )?;
            scene.sync_game_animation(id, &layer.animation, false, 1.)?;
        }
        Ok(())
    }
}
