//! Python 装备攻击回归：调用正式会话穿脱、ATK 安装及控制端受击，不创建窗口。
use anyhow::{Context, Result};
use dnf_client::active_character::ActiveCharacter;
use dnf_game::{
    attack::AttackInfo,
    character::{
        action_entry::ActionEntryEnvironment, attribute_record::AttributeRecord,
        equipment_attack::EquipmentAttackAbility, motion_player::AttackSelection,
    },
    combat::{character_hit::receive_initial_character_hit, damage::DamageRules},
    jobs::player::PlayerCharacter,
};
use dnf_protocol::{
    Character,
    peer::HitPacket,
    player::{CharacterDetails, CharacterStats},
};
use dnf_pvf::{Archive, attack::AttackDocument, equipment::Catalog};
use serde_json::{Value, json};
use std::{io::BufRead, sync::Arc};

/// 用真实预警和子对象往返两个独立场景，检查未登记来源、重复包和附加数据篡改。
fn round_trip(
    archive: &Archive,
    instances: &dnf_game::character::equipment_effects::attack::AttackInstances,
    warning: dnf_game::character::equipment_effects::attack::AttackWarning,
) -> Result<Value> {
    use dnf_game::{
        action::{Candidate, Key, Kind},
        passive_object::ObjectWorld,
    };
    use dnf_protocol::peer::*;
    let owner = [0x111, 9];
    let target = [0x112, 17];
    let candidate = Candidate {
        key: Key::Monster(target),
        network: Some(target),
        kind: Kind::Monster(1),
        team: Some(1),
        position: [700, 120, 0],
        right: false,
        level: 55,
        hp: Some(100),
        max: Some(100),
        mp: None,
        confused: false,
        master: None,
        ai_target: None,
        attack: None,
        velocity: None,
        alive: true,
    };
    let mut a = ObjectWorld::default();
    let mut b = ObjectWorld::default();
    a.install_scene(owner, false, Arc::from([candidate]));
    b.install_scene(owner, true, Arc::from([candidate]));
    let msg = a
        .attack_warning(archive, warning, owner, true, Some(0xf000), 0)?
        .unwrap();
    if warning.tracking.is_some() {
        let mut p = StationaryObjectPacket::<52>::decode_body(&msg.body)?;
        assert!(!b.receive_attack_warning(archive, instances, owner, 0xf001, &p, 0)?);
        p.data[51] ^= 1;
        assert!(!b.receive_attack_warning(archive, instances, owner, 0xf000, &p, 0)?);
        p.data[51] ^= 1;
        assert!(b.receive_attack_warning(archive, instances, owner, 0xf000, &p, 0)?);
        assert!(!b.receive_attack_warning(archive, instances, owner, 0xf000, &p, 0)?);
    } else {
        let p = StationaryObjectPacket::<24>::decode_body(&msg.body)?;
        assert!(b.receive_attack_warning(archive, instances, owner, 0xf000, &p, 0)?);
    }
    a.advance(5000, [0; 3], true)?;
    b.advance(5000, [0; 3], true)?;
    let events = a.take_messages();
    let msg = events
        .iter()
        .find(|m| WarningChild::decode(&m.body).is_ok())
        .context("missing warning child")?;
    assert!(WarningChild::decode(&msg.body[..msg.body.len() - 1]).is_err());
    let child = WarningChild::decode(&msg.body)?;
    assert!(b.receive_warning_child(&child, 5000)?);
    assert!(!b.receive_warning_child(&child, 5000)?);
    let mut motion = false;
    let mut bolts = std::collections::BTreeSet::new();
    let mut particles = dnf_game::particle_scene::ParticleScene::default();
    let mut pending = events
        .into_iter()
        .filter(|m| m.opcode != CREATE_PASSIVE_OBJECT)
        .collect::<Vec<_>>();
    let mut boxes = 0;
    for now in (5000..=15100).step_by(50) {
        a.advance(now, [0; 3], true)?;
        b.advance(now, [0; 3], true)?;
        particles.advance(archive, &mut a, now)?;
        pending.extend(a.take_messages());
        for msg in pending.drain(..) {
            match msg.opcode {
                DO_BEHAVIOR => b.receive_behavior(&BehaviorPacket::decode_body(&msg.body)?, now)?,
                DESTROY_OBJECT => {
                    b.receive_destroy(DestroyObjectPacket::decode_body(&msg.body)?.0)?
                }
                CREATE_PASSIVE_OBJECT => {
                    if let Ok(p) = StationaryObjectPacket::<24>::decode_body(&msg.body) {
                        assert!(b.receive_act_warning(archive, &p, now)?);
                    } else {
                        assert!(b.receive_warning_child(&WarningChild::decode(&msg.body)?, now)?);
                    }
                }
                SET_PARTICLE => {
                    let p = SetParticlePacket::decode_body(&msg.body)?;
                    assert!(b.receive_particle_change(&p, now)?);
                    motion = true;
                }
                _ => anyhow::bail!("unexpected object message {msg:?}"),
            }
        }
        for obj in &a.instances {
            if obj.definition.index == 30311 {
                bolts.insert(obj.id);
            }
            if obj.definition.index == 48080 {
                boxes = boxes.max(obj.attack_boxes().len());
                assert_eq!(
                    obj.position(),
                    b.instances
                        .iter()
                        .find(|o| o.definition.index == 48080)
                        .unwrap()
                        .position()
                );
            }
        }
    }
    assert!(!a.instances.iter().any(|o| o.definition.index == 48080));
    assert!(!b.instances.iter().any(|o| o.definition.index == 48080));
    Ok(
        json!({"index":warning.header.index,"words":warning.tracking,"motion":motion,"boxes":boxes,"bolts":bolts.len()}),
    )
}

/// 同一行的多个快照复用活动角色；每次攻击从资源副本安装，随后经真实受击入口扣血。
fn main() -> Result<()> {
    let archive =
        Archive::from_bytes(std::fs::read("dnf-client/Script.pvf")?, &Default::default())?;
    let catalog = Arc::new(Catalog::load(&archive)?);
    let rules = DamageRules::load(&archive)?;
    for line in std::io::stdin().lock().lines() {
        let input: Value = serde_json::from_str(&line?)?;
        if let Some(sources) = input["sources"].as_array() {
            let mut attack = AttackInfo::from_document(&AttackDocument::parse(
                input["script"].as_str().context("ATK script")?.as_bytes(),
            )?)?;
            for source in sources {
                let ability: EquipmentAttackAbility = serde_json::from_value(source.clone())?;
                ability.install(&mut attack);
            }
            if let Some(cases) = input["weakness_targets"].as_array() {
                let mut values = vec![];
                for case in cases {
                    let (seed, hp, monster) = serde_json::from_value(case.clone())?;
                    values.push(attack.weakness_damage(seed, hp, monster));
                }
                println!("{}", json!(values));
                continue;
            }
            println!("{}", serde_json::to_string(&attack)?);
            continue;
        }
        let job = input["job"].as_u64().unwrap_or(0).try_into()?;
        let level = input["level"].as_u64().unwrap_or(60).try_into()?;
        let character = Character {
            slot: 0,
            name: String::new(),
            job,
            growth: 0,
            level,
            pvp_grade: 0,
            appearance: vec![],
        };
        let (_, document) = dnf_pvf::character::Document::for_job(&archive, job)?;
        let mut details = CharacterDetails {
            actor_id: 9,
            experience: 0,
            stats: CharacterStats::new(
                AttributeRecord::for_level(&document, level.try_into()?, 0)?.wire(100),
            )?,
            equipment: vec![],
            skills: if input["skills"].is_array() {
                serde_json::from_value(input["skills"].clone())?
            } else {
                vec![]
            },
            creature_level: 0,
            extensions: [0; 3],
        };
        let mut actor = ActiveCharacter::enter(catalog.clone(), &archive, &character, &details, 0)?;
        actor.player.runtime.damage.clock = || 0;
        let mut results = Vec::new();
        for step in input["steps"].as_array().context("equipment steps")? {
            details.equipment = serde_json::from_value(step["equipment"].clone())?;
            actor.install_details(&archive, &character, &details, true)?;
            if let Some(id) = step["summon"].as_i64() {
                use dnf_protocol::peer::SummonCircleData;
                let id = id as i32;
                let instances = &actor.attack_instances;
                let allowed = instances.summon_skill(job, id, || 14);
                assert!(!instances.summon_skill(job, id, || 15));
                if !allowed {
                    results.push(Value::Null);
                    continue;
                }
                let (req, options) = instances
                    .extra_summon(&mut actor.player, Some(id), None)
                    .context("missing mage summon")?;
                let data = SummonCircleData {
                    index: req.index.try_into()?,
                    level: req.level.try_into()?,
                    team: 0,
                    options,
                };
                assert!(
                    instances
                        .extra_summon(&mut actor.player, None, Some(data))
                        .is_some()
                );
                let mut bad = data;
                bad.options.duration += 1;
                assert!(
                    instances
                        .extra_summon(&mut actor.player, None, Some(bad))
                        .is_none()
                );
                let mut summons =
                    dnf_game::character::equipment_effects::summon::Summons::default();
                assert!(summons.create_at(&archive, req, 0, 0, true)?);
                results.push(json!([
                    data.index,
                    data.level,
                    options.flags,
                    options.duration
                ]));
                continue;
            }
            if let Some(rolls) = step["rolls"].as_array() {
                let mut rows = vec![];
                for row in rolls {
                    let (now, armor, draw): (i32, i16, u32) = serde_json::from_value(row.clone())?;
                    let mut count = 0;
                    let warnings = actor.attack_instances.attack(
                        [0x112, 17],
                        [100, 100, 0],
                        [700, 120, 0],
                        now,
                        armor,
                        || {
                            count += 1;
                            draw
                        },
                    );
                    let mut events = vec![];
                    for w in warnings {
                        events.push(round_trip(&archive, &actor.attack_instances, w)?);
                    }
                    rows.push(json!([count, events]));
                }
                results.push(json!(rows));
                continue;
            }
            if let Some(size) = step["party"].as_u64() {
                let mut changes = vec![];
                actor
                    .attack_instances
                    .party_changes(size as usize, &mut changes);
                results.push(json!(changes));
                continue;
            }
            if step["special"].as_bool() == Some(true) {
                let r = &actor.player.runtime.resources;
                results.push(
                    json!({"wav":r.weapon_wav, "gun":actor.player.gun_parameters(),
                    "axes":r.attributes.axis_modifiers}),
                );
                continue;
            }
            let runtime = &mut actor.player.runtime;
            runtime.action.current_attack_skill =
                step["current_skill"].as_i64().unwrap_or(-1).try_into()?;
            if let Some(values) = step["hp"].as_array() {
                let maximum = runtime.attributes.integer("[hp max]")?;
                let mut snapshots = vec![];
                for v in values {
                    let hp: i32 = serde_json::from_value(v.clone())?;
                    runtime.assign_hp(maximum * hp / 100, true);
                    let speeds = &runtime.resources.attributes;
                    snapshots.push(json!([
                        runtime.hp.value,
                        maximum,
                        speeds.attack_speed,
                        speeds.cast_speed,
                        speeds.movement_speed,
                        runtime.attributes.get("[attack speed]")?.multiplier,
                        runtime.attributes.get("[cast speed]")?.multiplier,
                        runtime.attributes.get("[move speed]")?.multiplier
                    ]));
                }
                results.push(json!(snapshots));
                continue;
            }
            if let Some(status) = step["status"].as_i64() {
                use dnf_game::character::active_status::{ActiveStatus, ActiveStatusSource};
                let source = ActiveStatusSource::character(runtime)?;
                let kind = ActiveStatus::from_id(status.try_into()?)?;
                let mut target =
                    PlayerCharacter::load_job(&archive, 0, [0.; 3], 2, 0, level.try_into()?, 0)?;
                target.runtime.network_identity = Some([0x111, 10]);
                target.runtime.controlling = true;
                target.runtime.request_active_status(
                    &dnf_game::attack::AttackActiveStatus {
                        status: kind as i32,
                        level: 60,
                        duration: 3000,
                        parameters: vec![100; kind.parameter_count()],
                        ..Default::default()
                    },
                    source,
                )?;
                let states = &target.runtime.resources.statuses;
                let packet = states.outgoing.last().context("missing status packet")?;
                let mut remote =
                    PlayerCharacter::load_job(&archive, 0, [0.; 3], 2, 0, level.try_into()?, 0)?;
                remote.runtime.network_identity = target.runtime.network_identity;
                remote.runtime.controlling = false;
                remote.runtime.receive_active_status(packet, source)?;
                let replay = &remote.runtime.resources.statuses;
                assert_eq!(
                    replay.get(kind).instances[0].parameters,
                    states.get(kind).instances[0].parameters
                );
                assert!(replay.outgoing.is_empty());
                results.push(json!([
                    packet.level,
                    packet.duration,
                    packet.parameters,
                    states.get(kind).instances[0].parameters
                ]));
                continue;
            }
            let now = step["now"].as_i64().unwrap_or_default().try_into()?;
            if step["clear"].as_bool() == Some(true) {
                runtime.clear_object_effects()?;
            }
            if let Some(name) = step["enchant"].as_str() {
                runtime.enchant_weapon(
                    dnf_pvf::equipment::condition_element(name),
                    step["duration"].as_i64().context("duration")?.try_into()?,
                    now,
                );
            }
            runtime.resources.now_ms = now;
            runtime.resources.advance_enchantments(now);
            let previous = runtime
                .resources
                .motions
                .attack
                .elemental_properties
                .clone();
            let colors = runtime
                .resources
                .enchantments
                .iter()
                .filter_map(|e| e.color(now))
                .collect::<Vec<_>>();
            if let Some(script) = step["script"].as_str() {
                let attack = AttackInfo::from_document(&AttackDocument::parse(script.as_bytes())?)?;
                runtime.resources.install_attack(Some(&attack));
                results.push(json!({
                    "previous": previous,
                    "elements": runtime.resources.motions.attack.elemental_properties,
                    "attack": runtime.resources.motions.attack,
                    "colors": colors,
                    "count": runtime.resources.enchantments.len(),
                }));
                continue;
            }
            let mut attacks = Vec::new();
            let mut base_attacks = Vec::new();
            for selection in [
                AttackSelection::Normal(0),
                AttackSelection::Jump,
                AttackSelection::Extra(0),
            ] {
                base_attacks.push(
                    actor
                        .player
                        .runtime
                        .resources
                        .motions
                        .attack_resource(&archive, selection)?
                        .cloned()
                        .unwrap_or_default(),
                );
                let handle = actor
                    .player
                    .runtime
                    .resources
                    .load_attack(&archive, selection)?;
                for _ in 0..2 {
                    actor.player.runtime.resources.install_attack_info(handle)?;
                    attacks.push(actor.player.runtime.resources.motions.attack.clone());
                }
            }
            // 再装普攻，既有命中、伤害、HP 请求和协议编码消费者都读取这一实际副本。
            let handle = actor
                .player
                .runtime
                .resources
                .load_attack(&archive, AttackSelection::Normal(0))?;
            actor.player.runtime.resources.install_attack_info(handle)?;
            let mut target =
                PlayerCharacter::load_job(&archive, 0, [0.; 3], 2, 0, level.try_into()?, 0)?;
            target.runtime.network_identity = Some([0x111, 10]);
            target.runtime.controlling = step["controlling"].as_bool().unwrap_or(true);
            if let Some(seed) = step["room_seed"].as_u64() {
                target.runtime.resources.statuses.room_seed = seed.try_into()?;
            }
            target.runtime.damage.clock = || 0;
            for (index, tag) in [
                "[fire resistance]",
                "[water resistance]",
                "[dark resistance]",
                "[light resistance]",
            ]
            .into_iter()
            .enumerate()
            {
                if let Some(value) = input["resistance"][index].as_i64() {
                    target.runtime.attributes.set_base(tag, value.try_into()?)?;
                }
            }
            let packet = HitPacket {
                attacker: [0x111, 9],
                target: [0x111, 10],
                contact_x_bits: 0,
                contact_remaining: [0; 5],
                random_seed: 0,
                stuck: step["stuck"].as_bool().unwrap_or(false),
            };
            let before = target.runtime.hp.value;
            let body = packet.encode_body();
            let packet = HitPacket::decode_body(&body)?;
            let hit =
                receive_initial_character_hit(&packet, &mut actor.player, &mut target, &rules)?;
            let pos = target.runtime.position();
            let r = &mut target.runtime.resources;
            r.statuses.advance_visuals(&archive, &mut target.particles, pos, true, r.now_ms)?;
            let weakness_layers = r.statuses.layers()
                .filter(|l| l.path.contains("/weakness")).map(|l| &l.path).collect::<Vec<_>>();
            results.push(json!({
                "weakness_layers": weakness_layers,
                "attacks": attacks,
                "base_attacks": base_attacks,
                "sources": actor.player.runtime.resources.equipment_attacks,
                "received": hit.received,
                "damage": hit.damage.map(|d| d.damage),
                "hp_before": before,
                "hp_after": target.runtime.hp.value,
                "hp_outputs": target.runtime.hp_outputs.len(),
            }));
        }
        println!("{}", json!(results));
    }
    Ok(())
}
