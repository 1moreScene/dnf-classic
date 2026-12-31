// 使用 H 实录的职业、空装备栏和原报文。将武器种类、武器魔攻和房间种子分开观察。
use crate::character::equipment::EquipmentRules;
use dnf_pvf::equipment::Catalog;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Gear {
    Original,
    KindOnly,
    DefaultWeapon,
    RemoveMagic,
    MagicOnly,
}

/// 角色来自频道初始装备资料。防具和武器外观不作为实物插入空的穿戴栏。
fn load_seat(
    a: &Archive,
    catalog: &Catalog,
    rules: &EquipmentRules,
    at: [i32; 3],
    owner: [u16; 2],
    states: &[SetStatePacket],
    condition: Gear,
) -> Result<PlayerCharacter> {
    if condition == Gear::Original {
        return mage(a, owner, at, false, states);
    }
    let mut bonuses = rules.collect(a, catalog, 3, &[])?;
    assert_eq!(bonuses.weapon_id, dnf_protocol::default_weapon(3)?);
    let kind = if condition == Gear::MagicOnly {
        4
    } else {
        bonuses.weapon_index()?
    };
    let mut p = PlayerCharacter::load_job(a, 3, at.map(|v| v as f32), kind, 0, 60, 1)?;
    p.runtime.network_identity = Some(owner);
    p.runtime.controlling = false;
    p.runtime.physics.locally_controlled = false;
    p.skill_environment.controlling = false;
    p.skill_environment.network_identity = Some(owner);
    p.runtime.resources.facing = MovementDirection::Left;
    p.runtime.damage.clock = || 0;
    p.objects.install_scene(owner, true, Arc::from([]));
    let previous = p.runtime.attributes.weapon_attack[1];
    if matches!(condition, Gear::DefaultWeapon | Gear::RemoveMagic) {
        let (_, doc) = dnf_pvf::character::Document::for_job(a, 3)?;
        bonuses.install_modifiers(&mut p.skill_environment.modifier);
        p.install_skills_with_equipment(a, &[[17, 1]], &bonuses.common.skills)?;
        bonuses.refresh_mastery(&mut p)?;
        bonuses.install_wear(&mut p.runtime, &doc)?;
        bonuses.install_attacks(&mut p.runtime.resources);
        bonuses.apply(&mut p.runtime.attributes)?;
        EquipmentRules::install_worn_weapon_data(catalog, &[], &mut p)?;
        if condition == Gear::RemoveMagic {
            p.runtime.attributes.weapon_attack[1] = previous;
        }
        p.on_attributes_changed(false, false)?;
    } else {
        p.install_skills(a, &[[17, 1]])?;
        if condition == Gear::MagicOnly {
            let mut attributes = p.runtime.attributes.clone();
            bonuses.apply(&mut attributes)?;
            p.runtime.attributes.weapon_attack[1] = attributes.weapon_attack[1];
            p.on_attributes_changed(false, false)?;
        }
    }
    for state in states {
        p.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments: state.arguments.clone(),
            priority: 1,
            sent: true,
        })?;
    }
    Ok(p)
}

/// 对两种原始房间种子分别固定两条真实 13h，交叉改变装备。始终由怪物控制席给出 14h。
#[test]
fn phase6_followup_h_equipment() -> Result<()> {
    let root = std::path::PathBuf::from(std::env::var("PHASE6_CAPTURE")?).join("live");
    let read = |tag: &str| -> Result<Value> {
        Ok(serde_json::from_slice(&std::fs::read(
            root.join(tag).join("session.json"),
        )?)?)
    };
    let data = read("h-before")?;
    let miss = read("h-after")?;
    let first = &data["frames"][0][1];
    let worn = &first[1]["worn"];
    let actor: u16 = serde_json::from_value(first[0]["others"][0]["actor"].clone())?;
    let master: u16 = serde_json::from_value(first[1]["others"][0]["actor"].clone())?;
    let owner = [0x111, actor];
    let (a, mut room, _, mut team) =
        map_fixture(serde_json::from_value(first[1]["map_index"].clone())?, 1)?;
    team.members = [Some(master), Some(actor), None, None];
    let maps = MapCatalog::load(&a)?;
    let catalog = Catalog::load_runtime(&a)?;
    let rules = EquipmentRules::load(&a)?;
    let mut states = vec![];
    let mut objects = vec![];
    let mut hits = vec![];
    let mut replies = vec![];
    for row in data["packets"].as_array().unwrap() {
        if row[0].as_i64().unwrap() < 0 || row[7] != false {
            continue;
        }
        let b = body(row)?;
        match serde_json::from_value::<u16>(row[4].clone())? {
            SET_STATE if row[1] == 1 => {
                let state = SetStatePacket::decode_body(&b)?;
                if [state.network_id, state.object_id] == owner && state.state == 10 {
                    states.push(state);
                }
            }
            CREATE_PASSIVE_OBJECT => objects.push(b),
            HIT => hits.push((row[0].as_i64().unwrap(), HitPacket::decode_body(&b)?)),
            dnf_protocol::peer::HP_DAMAGE => replies.push(b),
            _ => {}
        }
    }
    assert_eq!(
        (states.len(), objects.len(), hits.len(), replies.len()),
        (2, 3, 2, 2)
    );
    let start = data["frames"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| {
            !r[1][1]["passive_object_states"]
                .as_array()
                .unwrap()
                .is_empty()
        })
        .unwrap();
    let pos: [i32; 3] = serde_json::from_value(start[1][1]["position"].clone())?;
    for src in [&data, &miss] {
        let rows = &src["frames"][0][1];
        assert_eq!(rows[1]["worn"], *worn);
        assert_eq!(rows[0]["others"][0]["worn"], *worn);
        room.start = serde_json::from_value(rows[1]["start"].clone())?;
        let seed = room.start.map_random_seed;
        for ((now, hit), expected) in hits.iter().zip(&replies) {
            let frame = data["frames"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r[0] == *now)
                .unwrap();
            let target = frame[1][1]["battle"]["monsters"]
                .as_array()
                .unwrap()
                .iter()
                .find(|m| m["identity"] == serde_json::json!(hit.target))
                .unwrap();
            let at: [i32; 3] = serde_json::from_value(target["position"].clone())?;
            let mut values = vec![];
            for gear in [
                Gear::Original,
                Gear::KindOnly,
                Gear::DefaultWeapon,
                Gear::RemoveMagic,
                Gear::MagicOnly,
            ] {
                let mut source = Battle::load(&a, &maps, &room, false, 0)?;
                let mut host = Battle::load(&a, &maps, &room, false, 0)?;
                let index = host
                    .monsters
                    .iter()
                    .position(|m| m.identity() == hit.target)
                    .unwrap();
                for (w, id) in [(&mut source, actor), (&mut host, master)] {
                    w.install_control(id, Some(team.clone()), 0);
                    let m = &mut w.monsters[index];
                    m.position = at.map(|x| x as f32);
                    m.set_master(Some(master), 0);
                    m.animation.advance(0)?;
                }
                let mut p = load_seat(&a, &catalog, &rules, pos, owner, &states, gear)?;
                p.runtime.resources.statuses.room_seed = seed;
                for b in &objects {
                    assert!(p.receive_mage_moving(
                        PassiveObjectPacket::<ParticleMovement>::decode_particle(b)?,
                        1,
                        0
                    )?);
                }
                for age in (40..=(*now - start[0].as_i64().unwrap()) as i32).step_by(40) {
                    p.runtime.resources.now_ms = age;
                    p.objects.advance(age, pos, true)?;
                }
                let o = p
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.peer_id == Some(hit.attacker))
                    .unwrap();
                let atk = o.attack.as_ref().unwrap();
                let attr = &p.runtime.attributes;
                let weapon = attr.weapon_attack.map(|v| v.integer());
                let stats = attr.primary_stats()?;
                let kind = p.getWeaponSubType();
                if gear == Gear::DefaultWeapon {
                    assert_eq!(serde_json::json!(weapon), worn["attack"]);
                    assert_eq!(serde_json::json!(stats), worn["stats"]);
                    assert_eq!(kind, worn["weapon"]);
                }
                let (base, bonus, apply) = (atk.damage, atk.damage_bonus, atk.weapon_damage_apply);
                assert!(host.receive_hit(&mut p, hit.clone())?);
                assert!(!host.receive_hit(&mut p, hit.clone())?);
                let reports = host.monsters[index].take_damage_reports();
                assert_eq!(reports.len(), 1);
                let r = reports[0];
                assert_eq!(r.message().body[..22], hit.encode_body()[..22]);
                assert!(!source.receive_damage(actor, r, &room.collision)?);
                assert!(source.receive_damage(master, r, &room.collision)?);
                assert_eq!(source.monsters[index].hp, host.monsters[index].hp);
                println!(
                    "PROBE factor {seed} {now} rnd={} {gear:?} kind={kind} weapon={weapon:?} stats={stats:?} damage={base} bonus={bonus} apply={apply} raw={} loss={} end={} identical={}",
                    hit.random_seed,
                    r.damage,
                    r.applied,
                    r.hp,
                    r.message().body == *expected
                );
                values.push(r.damage);
                if gear == Gear::DefaultWeapon {
                    assert_eq!(r.message().body, *expected);
                }
            }
            assert_eq!(values[0], values[1]);
            assert_eq!(values[0], values[3]);
            assert_eq!(values[2], values[4]);
            assert_eq!(values[2] - values[0], 20);
        }
    }
    Ok(())
}
