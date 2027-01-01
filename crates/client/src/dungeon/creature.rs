//! 4EE661 的本机宠物键、534180 的技能选择及宠物动作回调。
use super::*;
mod attack;
mod fetch;
mod support;
use crate::creature::{Pet, local};
use dnf_game::{
    character::{
        active_status::{ActiveStatus, ActiveStatusSource},
        equipment_effects::summon::{SummonRequest, Summons},
        input::LogicalKey,
        movement::MovementDirection,
    },
    creature::{Attack, Transformation, Volley, ready, recovery, skill_mp, skill_value},
    global::{
        animation::{CreateAnimation, IsEnd, ProcAnimation},
        object::IsMyControlObject,
    },
    inventory::ArtifactBonuses,
};
use dnf_protocol::peer::{CREATURE_NETWORK, ObjectMessage, SetStatePacket, passive_network};
use dnf_pvf::{
    Archive,
    equipment::{ChangeStatus, EquipmentEffect as Effect, change_status as stat},
};
use support::apply_party_skill;

impl DungeonScene {
    /// A59513 由发言者查找宠物，城镇分支从 TownScene 的随行表取同一对象。
    pub(crate) fn chat_pet(&mut self, actor: u16) -> Option<&mut Pet> {
        self.creatures.get_mut(&actor)
    }

    /// 移动端只展示当前存活出战实例。技能准备状态由战斗使用的两段时钟提供。
    pub(crate) fn creature_key(
        &self,
        owner: &ActiveCharacter,
        data: &dnf_protocol::player::PlayerData,
    ) -> Option<crate::touch_pad::CreatureKey> {
        let [item, uid] = local(data)?;
        let pet = self.creatures.get(&owner.actor_id)?;
        if self.pvp.is_some()
            || owner.player.runtime.hp.dead
            || pet.item() != item
            || !(0..=1).any(|i| {
                supported(pet.species, i)
                    && !pet.info.passive[i]
                    && !pet.info.motions[i + 3].is_empty()
                    && (i == 0 || i32::from(pet.level) >= pet.info.learn)
            })
        {
            return None;
        }
        let available = !pet.casting() && pet.extra.is_none() && pet.transformation.is_none();
        let ready = available
            && pet.charge.is_some_and(|(age, times, _)| {
                ready(&pet.info, i32::from(pet.level), age, times)
                    .is_some_and(|tier| supported(pet.species, tier))
            });
        let charge = pet
            .charge
            .and_then(|(age, times, learned)| crate::game_ui::creature_charge(age, times, learned));
        Some(crate::touch_pad::CreatureKey {
            uid,
            species: pet.species,
            ready,
            charge,
        })
    }

    /// 534180。跟随、施放和动画结束共用战斗时钟。接收端只推进已确认的动作。
    pub(super) fn advance_creatures(
        &mut self,
        assets: &mut Assets,
        active: &mut ActiveCharacter,
        ui: &mut crate::game_ui::GameUi,
        audio: &mut crate::audio::SceneAudio,
        now: i32,
    ) -> Result<()> {
        let owner = active.actor_id;
        // 观察席、擂台候场席和已由通知 46 撤下的角色都没有场上主人。
        let present = |id| {
            self.pvp
                .as_ref()
                .is_none_or(|p| !p.observes(id) && !p.confirmed_dead(id))
        };
        self.creatures
            .retain(|&id, _| id == owner || self.others.iter().any(|m| m.active.actor_id == id));
        let r = &active.player.runtime;
        Pet::sync(
            &mut self.creatures,
            assets,
            audio,
            now,
            owner,
            local(&ui.data).filter(|_| present(owner)),
            r.position(),
            r.resources.facing == MovementDirection::Right,
        )?;
        if let Some(pet) = self.creatures.get_mut(&owner) {
            attack::restore(
                self.world.collision_map(),
                pet,
                active.player.runtime.resources.facing == MovementDirection::Right,
                now,
            );
            support::finish(pet, active, assets, now)?;
        }
        for member in &mut self.others {
            let actor = member.active.actor_id;
            let item = assets.title_overrides.visible_pet(actor);
            let r = &member.active.player.runtime;
            Pet::sync(
                &mut self.creatures,
                assets,
                audio,
                now,
                actor,
                Some([item, 0]).filter(|_| present(actor)),
                r.position(),
                r.resources.facing == MovementDirection::Right,
            )?;
            if let Some(pet) = self.creatures.get_mut(&actor) {
                // 88B6D8 在挂接被动前检查主人的第 19 槽。身份和明细分包到达时不借旧等级。
                pet.level = if assets.title_overrides.creature_alive(&member.details) {
                    member.details.creature_level
                } else {
                    0
                };
                if self.pvp.is_none() {
                    attack::release(
                        pet,
                        &mut self.combat.battle,
                        &mut member.active,
                        &assets.pvf,
                        true,
                        None,
                        now,
                    )?;
                    self.combat.battle.creature_objects(
                        &mut member.active.player,
                        &assets.pvf,
                        None,
                        now,
                    )?;
                }
                attack::restore(
                    self.world.collision_map(),
                    pet,
                    member.active.player.runtime.resources.facing == MovementDirection::Right,
                    now,
                );
                support::finish(pet, &mut member.active, assets, now)?;
            }
            if let Some(pet) = self.creatures.get_mut(&actor)
                && let Some(form) = pet.transformation.as_mut()
            {
                pet.alpha = form.advance(now).0;
                if form.ended(now) {
                    pet.transformation = None;
                }
            }
        }
        // 890284..890298 直接调用主人的 +4A4，沿用 18h 及现有恢复和属性结算，不扣背包。
        if let Some(item) = self.creatures.get_mut(&owner).and_then(Pet::take_snack)
            && self.pvp.is_none()
            && !active.player.runtime.hp.dead
            && IsMyControlObject(&active.player.runtime)
        {
            self.used_stackable(active, &assets.pvf, item, now, &mut ui.stackable_cool_times)?;
        }
        let record = ui.data.active_creature().filter(|r| r.alive());
        active.player.runtime.sync_creature_counter(
            self.creatures
                .get(&owner)
                .zip(record)
                .map(|(pet, r)| (pet.species, &pet.info, r.level)),
        )?;
        let Some(record) = record else {
            return Ok(());
        };
        if self.pvp.is_none() && self.creatures.get(&owner).is_some_and(|p| p.species == 21) {
            return self.fetch_drop(assets, active, record.level, audio, now);
        }
        let count = self.creatures.len();
        let Some(pet) = self.creatures.get_mut(&owner) else {
            return Ok(());
        };
        // 53418C、5344C5 与 5337F7。场景 4 保留跟随和按等级挂接的被动，
        // 不推进两段蓄力，也不进入主动技能的物件、变身或命中分支。
        if self.pvp.is_some() {
            pet.level = record.level;
            return Ok(());
        }
        let level = i32::from(record.level);
        let seat = self.local_seat.unwrap_or_default();
        if pet.fired
            && let Some(volley) = pet.volley.take()
        {
            let net = (!self.others.is_empty()).then_some(passive_network(seat));
            volley.fire(
                &mut active.player.objects,
                &assets.pvf,
                [CREATURE_NETWORK, owner],
                net,
                pet.follow.position(),
                pet.follow.right,
                now,
            )?;
        }
        if let Some(form) = pet.transformation.as_mut() {
            let (alpha, spawn) = form.advance(now);
            pet.alpha = alpha;
            if spawn {
                summon(
                    &mut self.summons,
                    &assets.pvf,
                    active,
                    seat,
                    false,
                    form,
                    pet.follow.position(),
                    pet.follow.right,
                    level,
                    now,
                )?;
            }
            if form.ended(now) {
                pet.transformation = None;
            }
        }
        let r = &active.player.runtime;
        if r.hp.dead || !IsMyControlObject(r) {
            return Ok(());
        }
        let net = (!self.others.is_empty()).then_some(passive_network(seat));
        attack::release(
            pet,
            &mut self.combat.battle,
            active,
            &assets.pvf,
            false,
            net,
            now,
        )?;
        self.combat
            .battle
            .creature_objects(&mut active.player, &assets.pvf, net, now)?;
        if (pet.ground_impact().is_none() || pet.attack.landed)
            && let Some(mut rush) = pet.rush.take()
        {
            let hits = self.combat.battle.creature_contacts(
                &mut active.player,
                &mut rush,
                pet.follow.position(),
                pet.follow.right,
                pet.rush_boxes(),
                pet.ground_impact(),
                None,
                now,
            )?;
            if pet.ground_impact().is_none() {
                pet.rush = Some(rush);
            } else {
                // 88CA11 → 548E20。落地只有一次，与命中的对象数无关。
                dnf_game::global::effects::SetMyShake(&mut self.shake, now, [10, 200]);
            }
            for hit in hits {
                attack::after_hit(
                    pet,
                    &self.combat.battle,
                    &hit,
                    Some((active, &assets.pvf, net)),
                    now,
                )?;
                if !self.others.is_empty() {
                    self.outgoing.push(ObjectMessage::Hit(hit).message()?);
                }
            }
        }
        let r = &active.player.runtime;
        let wear = &ui
            .data
            .local_details()
            .context("missing local equipment")?
            .equipment;
        if pet.level != record.level || pet.wear != *wear {
            pet.bonuses = ArtifactBonuses::collect(
                &active.catalog,
                &assets.pvf,
                &pet.info,
                record.level,
                wear,
            )?;
            pet.wear.clone_from(wear);
            pet.level = record.level;
        }
        let times = recovery(&pet.info, ui.data.creature_feed_rate(), &pet.bonuses);
        // 88CB7B 在最后一个追加动作结束时才退出技能状态，期间不积累下一轮时间。
        let elapsed = if pet.casting() || pet.extra.is_some_and(|(_, end)| end.is_none()) {
            0
        } else {
            now - pet.charge_started
        };
        update_charge(pet, assets, now, elapsed, times)?;
        if pet.casting()
            || pet.extra.is_some()
            || pet.transformation.is_some()
            || !r.checker.key_down(LogicalKey::Creature as i32, true)
        {
            return Ok(());
        }
        let Some(tier) = ready(&pet.info, level, elapsed, times) else {
            return Ok(());
        };
        if !supported(pet.species, tier) {
            return Ok(());
        }
        let owner_level = i32::from(r.level);
        let cost = skill_mp(
            &assets.pvf,
            &pet.info,
            tier,
            level,
            owner_level,
            &pet.bonuses,
        )?;
        let player = &mut active.player;
        if player.usage.mp.value < cost {
            ui.chatting.system_notice_color(
                0x1f,
                assets.strings.getStr(0x356)?.to_owned(),
                Some(0xff9bc8e6u32.to_le_bytes()),
            );
            return Ok(());
        }
        if cost > 0
            && !player.usage.mp.sendSetMpPacket(
                player.usage.mp.value - cost,
                true,
                &mut player.skill_environment,
            )?
        {
            return Ok(());
        }
        if !self.others.is_empty() {
            self.outgoing.push(
                ObjectMessage::State(SetStatePacket {
                    network_id: CREATURE_NETWORK,
                    object_id: owner,
                    state: 4 + tier as u8,
                    arguments: Vec::new(),
                })
                .message()?,
            );
        }
        if !prepare(
            self.world.collision_map(),
            &assets.pvf,
            pet,
            tier,
            count,
            player.runtime.level,
            player.runtime.position(),
            player.runtime.resources.facing == MovementDirection::Right,
            now,
        )? {
            return Ok(());
        }
        if let Some(pair) = pet.mantis.take() {
            let [x, y, _] = player.runtime.position();
            pair.create(
                &mut player.objects,
                &assets.pvf,
                [CREATURE_NETWORK, owner],
                (!self.others.is_empty()).then_some(passive_network(seat)),
                [x, y, pet.follow.position()[2]],
                pet.follow.right,
                now,
            )?;
        }
        pet.start(assets, 3 + tier, now)?;
        pet.advance(owner, audio, now)?;
        attack::release(
            pet,
            &mut self.combat.battle,
            active,
            &assets.pvf,
            false,
            net,
            now,
        )?;
        pet.charge = None;
        apply_party_skill(active, &mut self.others, owner, pet, tier, owner_level, now)?;
        Ok(())
    }

    /// 942D5D→537490。05h 不重复扣蓝，施放动作在下次取得 ANI 资源时开始。
    pub(super) fn receive_creature_skill(
        &mut self,
        pvf: &Archive,
        active: &mut ActiveCharacter,
        sender: u16,
        packet: &SetStatePacket,
        now: i32,
    ) -> Result<bool> {
        if self.pvp.is_some()
            || packet.network_id != CREATURE_NETWORK
            || packet.object_id != sender
            || !packet.arguments.is_empty()
            || !matches!(packet.state, 4 | 5)
        {
            return Ok(false);
        }
        let count = self.creatures.len();
        let Some(pet) = self.creatures.get_mut(&sender) else {
            return Ok(false);
        };
        let Some(member) = self.others.iter().find(|m| m.active.actor_id == sender) else {
            return Ok(false);
        };
        let tier = usize::from(packet.state - 4);
        let level = member.details.creature_level;
        // 亚米的 4、5 是追踪和拾取事件，接收席只消费动作，绝不重复提交 GET_ITEM。
        if pet.species == 21
            && level > 0
            && member
                .details
                .equipment
                .iter()
                .any(|e| e.slot == 19 && e.id == pet.item())
        {
            pet.pending = Some(tier);
            return Ok(true);
        }
        if !supported(pet.species, tier)
            || pet.casting()
            || pet.pending.is_some()
            || pet.extra.is_some()
            || pet.transformation.is_some()
            || level == 0
            || pet.info.passive[tier]
            || pet.info.motions[3 + tier].is_empty()
            || tier == 1 && i32::from(level) < pet.info.learn
        {
            return Ok(false);
        }
        let wear = &member.details.equipment;
        if !wear.iter().any(|e| e.slot == 19 && e.id == pet.item()) {
            return Ok(false);
        }
        let caster = &member.active;
        let owner_level = caster.player.runtime.level;
        pet.level = level;
        pet.bonuses = ArtifactBonuses::collect(&caster.catalog, pvf, &pet.info, level, wear)?;
        if !prepare(
            self.world.collision_map(),
            pvf,
            pet,
            tier,
            count,
            owner_level,
            caster.player.runtime.position(),
            caster.player.runtime.resources.facing == MovementDirection::Right,
            now,
        )? {
            return Ok(true);
        }
        if let Some(form) = &pet.transformation {
            // 16h 可与 05h 在同一批到达。先登记预期的怪物和队伍，位置由控制席的无阵召唤包确定。
            summon(
                &mut self.summons,
                pvf,
                caster,
                member.seat,
                true,
                form,
                pet.follow.position(),
                pet.follow.right,
                i32::from(level),
                now,
            )?;
        }
        pet.pending = Some(tier);
        pet.expect_snack(tier);
        apply_party_skill(
            active,
            &mut self.others,
            sender,
            pet,
            tier,
            i32::from(owner_level),
            now,
        )?;
        Ok(true)
    }

    /// 13h 直接攻击。来源必须是报文席位当前正在施放的宠物。
    pub(super) fn receive_creature_hit(
        &mut self,
        sender: u16,
        packet: &dnf_protocol::peer::HitPacket,
        now: i32,
    ) -> Result<bool> {
        if self.pvp.is_some() || packet.attacker != [CREATURE_NETWORK, sender] {
            return Ok(false);
        }
        let Some(member) = self.others.iter_mut().find(|m| m.active.actor_id == sender) else {
            return Ok(false);
        };
        let Some(pet) = self.creatures.get_mut(&sender) else {
            return Ok(false);
        };
        let impact = pet.ground_impact();
        let Some(rush) = &mut pet.rush else {
            return Ok(false);
        };
        let hits = self.combat.battle.creature_contacts(
            &mut member.active.player,
            rush,
            pet.follow.position(),
            pet.follow.right,
            &[],
            impact,
            Some(packet),
            now,
        )?;
        for hit in &hits {
            attack::after_hit(pet, &self.combat.battle, hit, None, now)?;
        }
        Ok(!hits.is_empty())
    }

    /// 15h 抛射物必须来自本次动作。销毁后的爆炸只接受已有父物件登记的后继。
    pub(super) fn receive_creature_object(
        &mut self,
        pvf: &Archive,
        sender: u16,
        message: &dnf_protocol::nudp::PeerMessage,
        now: i32,
    ) -> Result<bool> {
        use dnf_protocol::peer::{
            ParticleMovement, PassiveObjectHeader, PassiveObjectPacket, StationaryObjectPacket,
        };
        let Some(member) = self.others.iter_mut().find(|m| m.active.actor_id == sender) else {
            return Ok(false);
        };
        let world = &mut member.active.player.objects;
        let header = PassiveObjectHeader::decode(&message.body)?;
        if matches!(header.index, 60020 | 60026)
            && !header.moving
            && header.identity[0] == passive_network(member.seat)
        {
            if header.index == 60020
                && self
                    .combat
                    .battle
                    .creature_target([(header.parameter >> 16) as u16, header.parameter as u16])
                    .is_none()
            {
                return Ok(false);
            }
            return world.receive_creature_child(
                pvf,
                &StationaryObjectPacket::<0>::decode_body(&message.body)?,
                now,
            );
        }
        let expected = if matches!(header.index, 60022 | 60023) {
            member.active.player.runtime.network_identity
        } else {
            Some([CREATURE_NETWORK, sender])
        };
        if expected.is_none()
            || header.owner != expected
            || header.identity[0] != passive_network(member.seat)
        {
            return Ok(false);
        }
        if !header.moving {
            let p = StationaryObjectPacket::<0>::decode_body(&message.body)?;
            if p.index == 60002
                && let Some(pair) = self
                    .creatures
                    .get_mut(&sender)
                    .and_then(|pet| pet.mantis.as_mut())
            {
                return pair.receive(world, pvf, &p, now);
            }
            if let Some(pet) = self.creatures.get_mut(&sender)
                && pet.attack.receive(world, pvf, &p, now)?
            {
                return Ok(true);
            }
            return if world.awaits_child(&p) {
                world.receive_child(pvf, &p, now)
            } else {
                Ok(false)
            };
        }
        let Some(volley) = self
            .creatures
            .get_mut(&sender)
            .and_then(|pet| pet.volley.as_mut())
        else {
            return Ok(false);
        };
        let packet = PassiveObjectPacket::<ParticleMovement>::decode_particle(&message.body)?;
        volley.receive(world, pvf, &packet, now)
    }
}

/// 5342B9、534391。每个门槛只挂一次恢复动画，施放后重新蓄积。
fn update_charge(
    pet: &mut Pet,
    assets: &mut Assets,
    now: i32,
    elapsed: i32,
    times: [i32; 2],
) -> Result<()> {
    let learned = i32::from(pet.level) >= pet.info.learn;
    let visible = std::array::from_fn(|i| {
        if pet.info.passive[i] || pet.info.motions[i + 3].is_empty() {
            0
        } else {
            times[i]
        }
    });
    let old = pet
        .charge
        .and_then(|(age, t, _)| ready(&pet.info, i32::from(pet.level), age, t));
    pet.charge = Some((elapsed, visible, learned));
    if let Some(tier) = ready(&pet.info, i32::from(pet.level), elapsed, times)
        && Some(tier) != old
        && !pet.casting()
    {
        let path = [
            "creature/common/animation/recoverskilleffect.ani",
            "creature/common/animation/recoveroverskilleffect.ani",
        ][tier];
        pet.recovered = Some((path, CreateAnimation(assets.game_animation(path)?, now)?));
    }
    if let Some((_, clock)) = &mut pet.recovered {
        ProcAnimation(clock, now)?;
        if IsEnd(clock) {
            pet.recovered = None;
        }
    }
    Ok(())
}

/// 537490 的普通和终结状态交给同一物件工厂。05h 收发端各准备一次，只有控制席能发射。
fn prepare(
    map: &dnf_game::world::CNRDMap,
    pvf: &Archive,
    pet: &mut Pet,
    tier: usize,
    count: usize,
    owner_level: i8,
    owner_position: [i32; 3],
    owner_right: bool,
    now: i32,
) -> Result<bool> {
    let source = Attack {
        level: pet.level.try_into()?,
        owner_level,
        bonuses: pet.bonuses,
    };
    pet.attack = Default::default();
    pet.attack.source = Some(source);
    pet.attack.tier = tier;
    pet.attack.start = now;
    if (pet.species, tier) == (41, 1) {
        pet.rush = Some(dnf_game::creature::Rush::contact(
            pvf,
            &pet.info,
            source,
            pet.species,
            tier,
            &mut pet.follow,
            owner_position,
            now,
        )?);
    }
    pet.aura = dnf_game::dungeon::battle::CreatureAura::begin(
        pet.species,
        tier,
        &pet.info,
        i32::from(pet.level),
        i32::from(owner_level),
        now,
    )?;
    if pet.aura.is_some() {
        // 889B80、891DA0 → 4A61A0。先在主人前方找落脚点，失败时立即退出施放。
        use dnf_game::world::{CNRDMap, CollisionFootprint};
        let limit = *pet
            .info
            .integers
            .first()
            .context("missing CRE field offset")?;
        let target = [
            owner_position[0] + if owner_right { limit } else { -limit },
            owner_position[1],
        ];
        let old = pet.follow.position();
        let Some([x, y]) = CNRDMap::find_position_horizontal(target, limit, 3, |x, y| {
            map.can_place(&CollisionFootprint {
                position: [x, y, 0],
                width: pet.info.width[0],
                depth: pet.info.width[1],
                team: 0,
                bounded_by_map: true,
            })
        }) else {
            pet.aura = None;
            pet.charge = None;
            pet.charge_started = now;
            return Ok(false);
        };
        pet.pre_action_position = Some(old);
        pet.follow = dnf_game::creature::Follow::new([x, y, 0], owner_right, old[2], now);
    }
    pet.follow.right = owner_right;
    pet.mantis = None;
    attack::prepare(pvf, pet, source, tier, owner_position, now)?;
    if matches!(pet.species, 7 | 9) {
        pet.pre_action_position = Some(pet.follow.position());
        if tier == 0 {
            pet.rush = Some(dnf_game::creature::Rush::claw(
                pvf,
                &pet.info,
                source,
                &mut pet.follow,
                owner_position,
                owner_right,
                now,
            )?);
            let pos = attack::claw_point(map, pet, pet.follow.position());
            pet.follow = dnf_game::creature::Follow::new(pos, owner_right, pos[2], now);
        } else if pet.species == 7 {
            pet.mantis = Some(dnf_game::creature::MantisPair::new(source));
        }
    }
    if tier == 0 && matches!(pet.species, 1..=3) {
        pet.rush = Some(dnf_game::creature::Rush::start(
            pvf,
            &pet.info,
            source,
            &mut pet.follow,
            owner_right,
            now,
        )?);
    }
    pet.volley = Volley::load(
        pvf,
        &pet.info,
        pet.species,
        tier,
        source,
        pet.follow.right,
        now,
    )?;
    if tier == 0 {
        pet.transformation = Transformation::start(pet.species, &pet.info, count, now);
    }
    Ok(true)
}

/// 8932B6 从主人 +2DC 创建，取宠物位置、方向、等级。普通角色召唤共用 16h 及超时注销。
fn summon(
    summons: &mut Summons,
    pvf: &Archive,
    active: &ActiveCharacter,
    seat: u8,
    remote: bool,
    form: &Transformation,
    [x, y, _]: [i32; 3],
    right: bool,
    level: i32,
    now: i32,
) -> Result<()> {
    let r = &active.player.runtime;
    let req = SummonRequest {
        owner: r.network_identity.context("missing creature owner")?,
        target: [x, y, 0],
        right,
        kind: dnf_pvf::summon::Kind::Monster,
        index: form.monster,
        level,
        limit: 0,
        duration: form.duration,
    };
    if summons.create_at(pvf, req, now, 0, false)? {
        let stats = r.attributes.primary_stats()?;
        summons
            .0
            .last_mut()
            .context("missing creature summon")?
            .bind_equipment(
                passive_network(seat),
                remote,
                dnf_protocol::peer::SummonOptions::equipment(form.duration),
                [stats[0], stats[1]],
            )?;
    }
    Ok(())
}

/// 只有接上生成或结算消费者的状态才允许开始施放，不能为未执行的技能扣蓝。
fn supported(species: u32, tier: usize) -> bool {
    matches!(
        (species, tier),
        (1..=3 | 7 | 9, 0) | (1 | 7, 1) | (11, 0) | (15..=17, 0) | (25..=31 | 33 | 34, 0)
    ) || support::supports(species, tier)
        || dnf_game::creature::attack::supports(species, tier)
}

#[cfg(test)]
pub(in crate::dungeon) mod tests;

#[cfg(test)]
mod rat_test;
