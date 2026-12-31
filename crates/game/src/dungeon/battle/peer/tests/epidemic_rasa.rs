//! 洛兰地图的怪物由本机管理，从实际快捷键发起到 13 命中及异常结算。
use super::*;

/// 三十四号实际进入怪物受击恢复，三十号独立保存而不改变受击和攻击方命中停顿。
#[test]
fn noirpera_fighter_monster_change_status_recovery() -> Result<()> {
    use crate::character::attributes::AttributeValue;
    let (_, _, mut battle, _) = fixture()?;
    let m = &mut battle.monsters[0];
    m.enter_reaction(State::Knockback(0), vec![4, 100, 0, 0, 0], 0)?;
    let base = m.reaction.runtime.recovery;
    m.equipment_stat(&crate::global::status::CreateChangeStatus(30, false, -0.2), 1000, 0);
    m.enter_reaction(State::Knockback(0), vec![4, 100, 0, 0, 0], 0)?;
    assert_eq!(m.reaction.runtime.recovery, base);
    let source = m.data.skills.iter().find_map(|s| s.attack.clone()).context("missing actual MOB ATK")?;
    m.equipment_stat(&crate::global::status::CreateChangeStatus(34, true, -20.), 1000, 0);
    m.enter_reaction(State::Knockback(0), vec![4, 100, 0, 0, 0], 0)?;
    let expected = AttributeValue {base, multiplier: 0.8}.integer();
    assert_eq!(m.reaction.runtime.recovery, expected);
    assert_eq!(m.data.skills.iter().find_map(|s| s.attack.as_ref()).unwrap().hit_integer, source.hit_integer);
    m.advance_equipment(1000, true)?;
    m.enter_reaction(State::Knockback(0), vec![4, 100, 0, 0, 0], 1000)?;
    assert_eq!(m.reaction.runtime.recovery, base);

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let evidence: serde_json::Value = serde_json::from_slice(&std::fs::read(
        root.join("docs/pvf-script/evidence/monster-attributes.json"),
    )?)?;
    for row in evidence["recovery_changes"].as_array().context("missing native recovery rows")? {
        let change = crate::global::status::CreateChangeStatus(
            34,
            row["percent"].as_bool().unwrap(),
            row["value"].as_f64().unwrap() as f32,
        );
        m.equipment_stat(&change, 1, 1000);
        let expected = AttributeValue {base: row["base"].as_i64().unwrap() as i32,
            multiplier: row["multiplier"].as_f64().unwrap() as f32, ..Default::default()}.integer();
        assert_eq!(m.equipment_value(34, row["initial"].as_i64().unwrap() as i32), expected, "{row}");
        m.advance_equipment(1001, true)?;
    }
    Ok(())
}

/// 同一房间登记 128 个独立目标，测量四个阵同时存在时的角色更新、选敌、范围扫描和投影收集。
#[test]
fn soulbringer_fields_128_targets() -> Result<()> {
    use crate::{
        action::Key, character::equipment_effects::AuraActor, passive_object::ObjectDefinition,
    };
    use std::time::Instant;
    let (pvf, _, mut battle, party) = fixture()?;
    battle.install_control(11, Some(party), 0);
    let owner = [0x111, 11];
    let mut p = PlayerCharacter::load_job(&pvf, 0, [180., 60., 0.], 1, 0, 60, 2)?;
    p.runtime.network_identity = Some(owner);
    p.install_skills(&pvf, &[[25, 1], [36, 1], [41, 1], [75, 1]])?;
    let mut targets = Vec::new();
    let mut actors = vec![AuraActor {
        identity: owner,
        position: [180, 60, 0],
        team: 0,
        excluded: false,
    }];
    let source = battle.monsters[0].object_candidate().unwrap();
    for n in 1..=128u16 {
        let id = [0x211, n];
        let team = n % 2;
        let position = [302 + i32::from(n), 60, 0];
        targets.push(crate::action::Candidate {
            key: Key::Monster(id),
            network: Some(id),
            position,
            team: Some(i32::from(team)),
            hp: Some(i32::from(n)),
            ..source
        });
        actors.push(AuraActor {
            identity: id,
            position,
            team,
            excluded: false,
        });
    }
    p.objects.install_scene(owner, false, targets.into());
    for index in [20011, 20012, 20013, 20040] {
        let def = Arc::new(ObjectDefinition::load(&pvf, index)?);
        let id = p
            .objects
            .create_at_level(def, [302., 60., 0.], true, 0, 1)?;
        p.objects
            .bind_equipment(id, [dnf_protocol::peer::passive_network(1), index as u16])?;
        let o = p.objects.instances.last_mut().unwrap();
        match index {
            20012 => o.install_saya(250, 70, 1000, 20000)?,
            20040 => o.install_rasa_field(20000, 250. / 233., 1000)?,
            _ => o.install_khazan(250, 3, 1290, 20000, &p.runtime.attributes, 3)?,
        }
    }
    let mut ticks = Vec::new();
    let mut scans = Vec::new();
    let mut attacks = 0;
    let mut warnings = 0;
    for now in (0..=5000).step_by(20) {
        let start = Instant::now();
        p.update(now, &Default::default(), None)?;
        p.apply_local_notifications()?;
        let scan = Instant::now();
        let effects = battle.object_aura_changes(now, &actors, std::iter::once(&mut p));
        let saya = p
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == 20012)
            .unwrap();
        if saya.area_due() {
            attacks += actors
                .iter()
                .filter(|a| a.team == 1 && saya.area_contact(a.position, false).is_some())
                .count();
        }
        scans.push(scan.elapsed().as_nanos());
        ticks.push(start.elapsed().as_nanos());
        assert_eq!(effects.len(), 129 * 2);
        for (target, change) in effects {
            if target == owner || target[1] % 2 == 0 {
                assert!(matches!(change.kind, 0 | 1));
            } else {
                assert!(matches!(change.kind, 26 | 32));
            }
        }
        for m in p.objects.take_messages() {
            if m.opcode == dnf_protocol::peer::CREATE_PASSIVE_OBJECT
                && dnf_protocol::peer::PassiveObjectHeader::decode(&m.body)?.index == 48012
            {
                warnings += 1;
                let warning =
                    dnf_protocol::peer::StationaryObjectPacket::<36>::decode_body(&m.body)?;
                assert_eq!(warning.position, [429, 60, 0]);
            }
        }
    }
    assert_eq!((attacks, warnings), (64 * 6, 5));
    for (name, values) in [("update", &mut ticks), ("scan", &mut scans)] {
        values.sort_unstable();
        println!(
            "fields-128 {name} frames={} median={} ns p95={} ns mean={} ns",
            values.len(),
            values[values.len() / 2],
            values[values.len() * 95 / 100],
            values.iter().sum::<u128>() / values.len() as u128
        );
    }
    Ok(())
}

/// 只固定怪物落点及 STUCK 抽取，使用真实攻击框和目标的真实异常抗性。
#[test]
fn epidemic_rasa_monster_hit() -> Result<()> {
    use crate::character::active_status::ActiveStatus;
    let (pvf, room, mut battle, party) = fixture()?;
    let owner = [0x111, 11];
    battle.install_control(11, Some(party), 0);
    let mut p = PlayerCharacter::load_job(&pvf, 0, [180., 60., 0.], 1, 0, 60, 2)?;
    p.runtime.network_identity = Some(owner);
    p.install_skills(&pvf, &[[75, 1]])?;
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 73,
            id: 3037,
            additional: 1,
            ..Default::default()
        });
    let entries = &mut p.runtime.skill_input.entries;
    let index = entries
        .iter()
        .position(|s| *s == Some(75))
        .context("missing Rasa shortcut")?;
    entries.swap(0, index);
    let mut dev = crate::input::BindingInputContext::default();
    let mut seen = std::collections::BTreeSet::new();
    let mut attached = false;
    let mut direct = false;
    for now in (10..=7500).step_by(10) {
        let m = &mut battle.monsters[0];
        m.hp = 100000;
        m.position = [302., 60., 0.];
        m.set_master(Some(11), now);
        let target = m.identity();
        p.objects
            .install_scene(owner, false, Arc::from([m.object_candidate().unwrap()]));
        let b = &mut p.skill_environment.bindings;
        dev.primary.set_key(b.shortcuts[0], now == 10);
        let keys = b.sample(&mut dev, &mut p.runtime, true);
        p.update(now, &keys, None)?;
        p.apply_local_notifications()?;
        if p.skill_environment.inventory.take_request().is_some() {
            p.end_limit_control();
        }
        for o in &mut p.objects.instances {
            seen.insert(o.definition.index);
            if o.definition.index == 20042 {
                o.attack.as_mut().unwrap().stuck = -100.;
                if o.rasa_binding().is_some() {
                    attached = true;
                    direct |= o
                        .rasa_contact(target, m.position(), m.hit_height())
                        .is_some();
                }
            }
        }
        if seen.contains(&20042) {
            battle.update(&mut p, &room.collision, now, &[])?;
            if battle.monsters[0].status_kinds().iter().any(|v| {
                matches!(
                    v,
                    ActiveStatus::Poison | ActiveStatus::Blind | ActiveStatus::Bleeding
                )
            }) {
                assert!(attached && direct);
                let effects = battle.object_aura_changes(now, &[], std::iter::once(&mut p));
                assert!(
                    effects
                        .iter()
                        .any(|(id, v)| *id == target && v.kind == 5 && v.value < 0.)
                );
                battle.sync_equipment_auras(std::iter::empty(), &effects)?;
                let m = &battle.monsters[0];
                assert!(m.equipment_value(34, 1000) < 1000);
                assert!(m.equipment_value(10, 1000) < 1000);
                return Ok(());
            }
        }
    }
    anyhow::bail!("missing Rasa status, objects={seen:?}, attached={attached}, direct={direct}")
}
