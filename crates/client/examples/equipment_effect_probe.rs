//! 由 Python 驱动，扫描运行目录中的实际条件，检查装备对象及召唤的创建和寿命。
use anyhow::{Context, Result, ensure};
use dnf_client::{appearance::AppearanceMotion, assets::Assets};
use dnf_game::{
    character::{attributes::CharacterAttributes, equipment_effects::*},
    passive_object::ObjectWorld,
};
use dnf_protocol::{peer::EquipmentEffectPacket, player::EquippedItem};
use dnf_pvf::{
    equipment::{EquipmentEffect as E, EquipmentTest as T},
    summon::Kind,
};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

/// 装扮的耐久字段表示选择项下标，取首项。普通装备保留一点耐久。
fn item(id: u32, equ: &dnf_pvf::equipment::Equipment) -> EquippedItem {
    EquippedItem {
        id,
        slot: equ.slot,
        additional: 0,
        attribute: 0,
        durability: u16::from(equ.avatar.is_none()),
        look: 0,
        enchant: 0,
        enhance_type: 0,
        enhance_value: 0,
        avatar_sockets: vec![],
    }
}

/// 使用场景同一套外观与 IMG 读取器核查所有帧。
fn inspect(assets: &mut Assets, path: &str, missing: &mut BTreeSet<String>) -> Result<()> {
    for f in &assets.animation(path)?.frames {
        if let Some((image, index)) = &f.image
            && assets.sprite(image, *index).is_err()
        {
            missing.insert(image.to_owned());
        }
    }
    Ok(())
}

/// 模拟装备详情刷新、成长、重复通知和光环离开，记录每次交给角色的最终上限。
fn refresh_limits(initial: &CharacterAttributes) -> Result<Vec<[i32; 2]>> {
    use dnf_pvf::equipment::ChangeStatus;
    let mut projection = StatusProjection::default();
    let mut attrs = initial.clone();
    let limits = |a: &CharacterAttributes| -> Result<[i32; 2]> {
        Ok([a.integer("[hp max]")?, a.integer("[mp max]")?])
    };
    let mut trace = vec![limits(&attrs)?];
    let changes = [(13, 50.), (48, 20.)].map(|(kind, value)| ChangeStatus {
        kind,
        percent: false,
        value,
    });
    projection.sync(&mut attrs, changes.to_vec())?;
    trace.push(limits(&attrs)?);
    for delta in [0, 10, 10] {
        attrs = initial.clone();
        attrs.add_base("[hp max]", delta)?;
        attrs.add_base("[mp max]", delta)?;
        projection.rebase(&mut attrs)?;
        trace.push(limits(&attrs)?);
        ensure!(!projection.sync(&mut attrs, changes.to_vec())?);
    }
    projection.sync(&mut attrs, vec![])?;
    trace.push(limits(&attrs)?);
    Ok(trace)
}

/// 逐件装入来源，验证光环成员表、独立计时、通知还原以及真实脚本依赖。
fn main() -> Result<()> {
    let mut assets = Assets::open(std::path::Path::new("dnf-client"))?;
    for manifest in [
        "character-resources.json",
        "appearance-resources.json",
        "job-resources.json",
        "initial-skill-resources.json",
        "character-action-resources.json",
        "active-status-resources.json",
        "dungeon-monsters-resources.json",
        "equipment-effect-resources.json",
        "equipment-warning-resources.json",
        "equipment-buff-resources.json",
        "equipment-object-resources.json",
    ] {
        assets.mount(manifest)?;
    }
    let catalog = assets.equipment()?;
    let mut counts = [0usize; 3];
    let mut auras = 0;
    let mut empty = vec![];
    let mut temporary = 0;
    let mut objects = BTreeSet::new();
    let mut created = BTreeSet::new();
    let mut missing_effects = BTreeMap::new();
    let mut failures = BTreeMap::new();
    let mut summons = BTreeSet::new();
    let mut missing = BTreeSet::new();
    let mut hit_status = None;
    for path in [buff::CAMOUFLAGE, buff::DECAMOUFLAGE] {
        inspect(&mut assets, path, &mut missing)?;
    }
    let owner = AuraActor {
        identity: [273, 1],
        position: [0; 3],
        team: 1,
        excluded: false,
    };
    let mut peer = AuraActor {
        identity: [273, 2],
        position: [300, 0, 900],
        ..owner
    };
    let (_, doc) = dnf_pvf::character::Document::for_job(&assets.pvf, 0)?;
    let mut attrs = CharacterAttributes::from_initial(&doc)?;
    let base = attrs.integer("[physical attack]")?;
    let refreshed = refresh_limits(&attrs)?;
    let mut projection = StatusProjection::default();
    let mut applied = Vec::new();
    for (&id, equ) in &catalog.0 {
        let mut sources = EffectSource::collect(&catalog, &[item(id, equ)], &[])?;
        counts[0] += sources.iter().map(|s| s.conditions.len()).sum::<usize>();
        if let Some(p) = &equ.parameters {
            if p.ability.item_aura.is_some() && sources.iter().all(|s| s.aura.is_none()) {
                empty.push(id);
            }
            for (&n, a) in &p.set.abilities {
                counts[if n == 0 { 1 } else { 2 }] += a.ability.conditions.len();
                sources.push(EffectSource {
                    enchant: None,
                    item: id,
                    slot: equ.slot,
                    set: Some(dnf_game::character::equipment_sets::SetAbilitySelection {
                        slot: equ.slot,
                        item: id,
                        part_set: None,
                        count: n,
                    }),
                    aura: a.ability.item_aura.clone(),
                    conditions: a.ability.conditions.clone(),
                });
            }
        }
        for s in &sources {
            auras += usize::from(s.aura.is_some());
            for c in &s.conditions {
                ensure!(
                    !c.tests.iter().any(|t| matches!(t, T::Unknown(_))),
                    "unknown test {id}"
                );
                let duration = c
                    .effects
                    .iter()
                    .find_map(|e| {
                        if let E::Duration(n) = e {
                            Some(*n)
                        } else {
                            None
                        }
                    })
                    .unwrap_or_default();
                for e in &c.effects {
                    match e {
                        E::Unknown(_) => anyhow::bail!("unknown effect {id}"),
                        E::AuraActive(_) => temporary += 1,
                        E::PassiveObject(list) => {
                            for obj in list {
                                objects.insert(obj.index);
                                let mut world = ObjectWorld::default();
                                let result = (|| -> Result<()> {
                                    let id = world.create_equipment(
                                        &assets.pvf,
                                        obj,
                                        [100, 200, 0],
                                        [210, 200, 0],
                                        true,
                                        0,
                                    )?;
                                    if obj.mode == 0 && obj.particle.is_empty() {
                                        use dnf_protocol::peer::StationaryObjectPacket;
                                        let identity = [0xf000, id as u16];
                                        let wire = StationaryObjectPacket {
                                            identity,
                                            owner: Some(owner.identity),
                                            index: obj.index.try_into()?,
                                            parameter: obj.level,
                                            position: [210, 200, 0],
                                            direction: false.into(),
                                            data: [],
                                        };
                                        let msg = wire.message();
                                        ensure!(
                                            msg.opcode == 0x15 && msg.body.len() == 36,
                                            "invalid EQU object body"
                                        );
                                        ensure!(
                                            StationaryObjectPacket::<0>::decode_body(&msg.body)?
                                                == wire,
                                            "object identity changed"
                                        );
                                        ensure!(
                                            StationaryObjectPacket::<18>::decode_body(&msg.body)
                                                .is_err(),
                                            "incorrect status object"
                                        );
                                        world.bind_equipment(id, identity)?;
                                        ensure!(
                                            world.bind_equipment(id, identity).is_err(),
                                            "duplicate binding"
                                        );
                                    }
                                    let instance =
                                        world.instances.first_mut().context("uncreated object")?;
                                    ensure!(instance.level == obj.level, "object level");
                                    if !instance.definition.missing_effects.is_empty() {
                                        ensure!(
                                            instance.attack.is_some()
                                                && instance.animation.is_some(),
                                            "missing main action"
                                        );
                                        missing_effects.insert(
                                            obj.index,
                                            instance.definition.missing_effects.clone(),
                                        );
                                    }
                                    if !instance.animation_path().is_empty() {
                                        inspect(
                                            &mut assets,
                                            instance.animation_path(),
                                            &mut missing,
                                        )?;
                                    }
                                    if obj.index == 48076 {
                                        instance.hit(0)?;
                                        ensure!(
                                            instance.take_hit_statuses().is_empty(),
                                            "unexpected ACT status without AI target"
                                        );
                                        let slot = &instance
                                            .attack
                                            .as_ref()
                                            .context("missing attack")?
                                            .active_status[0];
                                        ensure!(slot.status==dnf_game::character::active_status::ActiveStatus::Hold as i32,"expected hold");
                                        hit_status =
                                            Some((slot.probability, slot.level, slot.duration));
                                    }
                                    let mut reached = instance.definition.index == obj.index;
                                    for now in [16, 100, 500, 1000, 2000, 3000, 4000, 5000] {
                                        world.advance(now, [100, 200, 0], true)?;
                                        reached |= world
                                            .instances
                                            .iter()
                                            .any(|o| o.definition.index == obj.index);
                                    }
                                    ensure!(reached, "warning failed to create object");
                                    Ok(())
                                })();
                                match result {
                                    Ok(()) => {
                                        created.insert(obj.index);
                                    }
                                    Err(e) => {
                                        failures.insert(
                                            format!("{}-{}", obj.index, obj.mode),
                                            format!("{e:#}"),
                                        );
                                    }
                                }
                            }
                        }
                        E::SummonMonster(index, level, limit)
                        | E::SummonApc(index, level, limit) => {
                            let kind = if matches!(e, E::SummonMonster(..)) {
                                Kind::Monster
                            } else {
                                Kind::Apc
                            };
                            let mut world = summon::Summons::default();
                            let request = || summon::SummonRequest {
                                owner: owner.identity,
                                target: owner.position,
                                right: true,
                                kind,
                                index: *index,
                                level: *level,
                                limit: *limit,
                                duration,
                            };
                            ensure!(world.create(&assets.pvf, request(), 0)?, "summon rejected");
                            if *limit == 1 {
                                ensure!(!world.create(&assets.pvf, request(), 0)?, "limit");
                            }
                            let s = &world.0[0];
                            ensure!(s.position == [100, 0, 0], "wrong summon coordinates");
                            if let Some(ai) = &s.document.apc {
                                let mut appearance = vec![];
                                for &[item, _, _] in &ai.equipment {
                                    let item = item as u32;
                                    appearance.push(dnf_protocol::Appearance {
                                        slot: catalog.get(item)?.slot,
                                        item,
                                        attribute: 0,
                                        look: 0,
                                        enchant: 0,
                                    });
                                }
                                let ch = dnf_protocol::Character {
                                    slot: 0,
                                    name: String::new(),
                                    job: ai.job,
                                    growth: ai.growth,
                                    level: *level as u8,
                                    pvp_grade: 0,
                                    appearance,
                                };
                                let motion =
                                    AppearanceMotion::load(&mut assets, &ch, "[waiting motion]")?;
                                for path in motion.layers {
                                    inspect(&mut assets, &path, &mut missing)?;
                                }
                            } else {
                                inspect(&mut assets, &s.document.waiting, &mut missing)?;
                                for path in summon::CIRCLE {
                                    inspect(&mut assets, path, &mut missing)?;
                                }
                            }
                            world.advance(5000, &[owner.identity])?;
                            ensure!(world.0[0].waiting.is_some(), "summon not active");
                            world.advance(5000 + duration, &[owner.identity])?;
                            ensure!(world.0.is_empty(), "summon lifetime");
                            summons.insert(*index);
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    let source = |id| EffectSource::collect(&catalog, &[item(id, catalog.get(id)?)], &[]);
    let mut runtime = EquipmentEffects::default();
    let permanent = source(35032)?;
    runtime.enter(0, 0, &permanent);
    runtime.install(&permanent);
    let hostile = AuraActor {
        identity: [273, 3],
        team: 2,
        ..owner
    };
    let mut distribution = Vec::new();
    for (now, members) in [
        (0, vec![owner, peer, hostile]),
        (1, vec![owner]),
        (499, vec![owner, peer]),
        (500, vec![owner, peer]),
        (501, vec![owner, peer]),
    ] {
        if now == 501 {
            runtime.install(&[]);
        }
        runtime.advance(now, owner, &members);
        let mut row = vec![];
        for target in [owner, peer, hostile] {
            let mut changes = vec![];
            runtime.append_changes(target.identity, &mut changes);
            projection.sync(&mut attrs, changes)?;
            row.push(attrs.integer("[physical attack]")? - base);
        }
        distribution.push(row);
    }
    use dnf_game::character::state::CharacterState::*;
    let mut buffs = buff::EquipmentBuffs::default();
    buffs.apply("camoflage", 0, 2000);
    buffs.apply("unbreakable", 0, 1500);
    let mut visibility = vec![];
    for (now, state) in [
        (0, Standing),
        (500, Running),
        (1000, Jump),
        (1001, NormalAttack),
        (1500, Standing),
        (2000, Standing),
    ] {
        let transition = buffs.advance(now, state);
        visibility.push((
            buffs.alpha(now, true),
            buffs.alpha(now, false),
            buffs.protected(),
            transition.is_some(),
        ));
    }
    let mut hp = EquipmentEffects::default();
    hp.enter(0, 0, &source(10142)?);
    // 戮蛊的皮残片按单次伤害达到 HP 上限的 10% 触发，决斗场禁用。
    for (mode, damage, expected) in [(4, 101, 0), (3, 99, 0), (3, 100, 1), (3, 101, 1)] {
        let ctx = EventContext {
            mode,
            damage,
            hp_mp: [(50, 1000), (0, 0)],
            ..Default::default()
        };
        let results = hp.trigger(
            owner.identity,
            EquipmentEvent::CheckDamage,
            &ctx,
            0,
            &mut BTreeMap::new(),
        )?;
        ensure!(
            results.len() == expected,
            "wrong damage boundary for 10142: mode={mode}, damage={damage}"
        );
    }
    let sources = source(10914)?;
    let seed = (0..10000)
        .find(|s| probability_draw(*s, 0) < 500)
        .context("draw")?;
    runtime.enter(seed, 0, &sources);
    let ctx = EventContext {
        target: Some(peer.identity),
        elements: vec![1, 3],
        damage: 218,
        ..Default::default()
    };
    let mut inventory = BTreeMap::new();
    let mut acts = runtime.trigger(
        owner.identity,
        EquipmentEvent::AttackSuccess,
        &ctx,
        0,
        &mut inventory,
    )?;
    let activated = acts.pop().context("missing activation")?;
    let message = activated.packet.message()?;
    let packet = EquipmentEffectPacket::decode_body(&message.body)?;
    ensure!(
        packet == activated.packet && runtime.receive(packet.clone(), ctx.mode)?.is_some(),
        "packet mismatch"
    );
    let mut invalid = packet.clone();
    invalid.event = 1;
    ensure!(
        runtime.receive(invalid, ctx.mode)?.is_none(),
        "wrong event accepted"
    );
    for n in 0..message.body.len() {
        ensure!(
            EquipmentEffectPacket::decode_body(&message.body[..n]).is_err(),
            "short packet"
        );
    }
    runtime.install(&sources);
    ensure!(
        runtime
            .trigger(
                owner.identity,
                EquipmentEvent::AttackSuccess,
                &ctx,
                9999,
                &mut inventory
            )?
            .is_empty(),
        "lost cooldown"
    );
    for e in &activated.effects {
        runtime.apply_change(e, 20000, 0);
        runtime.apply_change(e, 20000, 0);
    }
    for (now, pos) in [
        (0, [400, 0, 900]),
        (499, [401, 0, 0]),
        (500, [401, 0, 0]),
        (1000, [0, 116, 0]),
        (1500, [0, 117, 0]),
        (19999, [0, 0, 0]),
        (20000, [0, 0, 0]),
    ] {
        peer.position = pos;
        runtime.advance(now, owner, &[owner, peer]);
        let mut changes = vec![];
        runtime.append_changes(peer.identity, &mut changes);
        projection.sync(&mut attrs, changes)?;
        applied.push(attrs.integer("[physical attack]")? - base);
    }
    let mut timer = EquipmentEffects::default();
    timer.enter(0, 0, &source(20125)?);
    inventory.insert(3037, 1);
    let mut ticks = vec![];
    for now in [59999, 60000, 60001, 120000, 120001, 180000] {
        if now == 120001 {
            inventory.insert(3037, 1);
        }
        let results = timer.trigger(
            owner.identity,
            EquipmentEvent::Timer,
            &Default::default(),
            now,
            &mut inventory,
        )?;
        ticks.push([results.len() as u32, inventory[&3037]]);
        if now == 180000 {
            let activation = results.first().context("expected material activation")?;
            ensure!(timer.still_equipped(activation), "lost source");
            let mut replacement = source(20125)?;
            replacement[0].item = 35032;
            timer.install(&replacement);
            ensure!(
                !timer.still_equipped(activation),
                "stale material activation"
            );
        }
    }
    println!(
        "{}",
        json!({"refreshed":refreshed,"counts":counts,"permanent":auras,"invalid":empty,"temporary":temporary,"registered":objects.len(),"created":created.len(),
        "failures":failures,"missing_effects":missing_effects,"summons":summons.len(),"missing":missing,"applied":applied,"ticks":ticks,"seed":seed,"draw":probability_draw(seed,0),
        "event":packet.event,"args":packet.arguments,"opcode":message.opcode,"kind":message.kind,
        "distribution":distribution,"visibility":visibility,"hit":hit_status})
    );
    Ok(())
}
