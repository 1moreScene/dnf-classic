//! CNVapor 原生发射、场景门和法阵交付。
use super::*;

/// 固定 672 组原帧输入，分别核对静止、完整运动和十字节法阵的最终声明。
#[test]
fn noirpera_vapor_original() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(7106, 0, 58)?;
    let maps = MapCatalog::load(&pvf)?;
    let info = MapMonster {
        monster_index: 1051,
        ..battle.monsters[0].info.clone()
    };
    let data = Arc::new(Template::load(
        &pvf,
        &Doc::paths(&pvf)?,
        &info,
        &maps.monster_tables,
        &maps.monster_resources,
        Origin::Map(room.monster_difficulty, 0),
    )?);
    assert_eq!(data.skills.len(), 6);
    let mut p = actor(&pvf, 11, [700, 300, 0])?;
    let mut map = room.collision.clone();
    map.passive_objects.clear();
    map.virtual_movable_area = vec![[0, 0, 2000, 1000]];
    for row in native_evidence()?["original_vapor_frames"]
        .as_array()
        .unwrap()
    {
        let mut m = Monster::spawn(data.clone(), info.clone(), [321, 230, 0], true, 0)?;
        let slot = row["attack"].as_u64().unwrap() as usize;
        if row["state"] == 8 {
            m.switch(State::Attack(m.data.attack_slot(slot).unwrap()), 0)?;
        }
        m.right = row["right"].as_bool().unwrap();
        m.vapor.basis = 58;
        m.vapor.armed = row["armed"].as_bool().unwrap();
        let frame = row["frame"].as_i64().unwrap();
        m.animation.frame = (frame >= 0).then_some(frame as usize);
        let mut party = PartyFrame {
            map_targets: &[],
            controller: row["controls"].as_bool().unwrap(),
            others: &[],
            before: &[],
            after: &[],
            seat: 0,
            winds: &mut battle.winds,
            summons: &mut battle.summons,
            monster_hit: None,
            player_object_count: 0,
            projectile_count: 0,
            target_hit: &mut battle.target_hit,
            equipment_hits: &mut battle.equipment_hits,
            hits: &mut battle.hits,
            score: &mut battle.score,
        };
        m.advance_vapor(&mut p, &mut party, &map, 0)?;
        m.advance_vapor(&mut p, &mut party, &map, 0)?;
        let expected = row["created"].as_array().unwrap();
        assert_eq!(
            m.objects.instances.len() + m.vapor.circles.len(),
            expected.len(),
            "{row}"
        );
        if let Some(output) = expected.first() {
            let args = output["args"].as_array().unwrap();
            let n = |i: usize| args[i].as_i64().unwrap() as i32;
            if output["slot"] == "2CC" {
                let o = &m.objects.instances[0];
                assert_eq!((o.definition.index, o.level), (n(0) as u32, n(1)), "{row}");
                assert_eq!(
                    o.position(),
                    [321 + if m.right { n(4) } else { -n(4) }, 230 + n(5), n(6)],
                    "{row}"
                );
                assert_eq!(o.particle.is_some(), args[2] == "bubble.ptl", "{row}");
            } else {
                let packet = &m.vapor.circles[0];
                let child = &packet.monsters[0];
                assert_eq!(
                    (packet.source, packet.team, child.index, child.level),
                    (m.identity(), n(1) as u16, n(0) as u16, n(2) as u8)
                );
                assert_eq!(child.position.map(i32::from), [n(3), n(4), n(5)]);
                assert!(child.parameters.is_none());
                assert_eq!(child.factory_argument, 0);
            }
        }
        let reset = !row["timers"].as_array().unwrap().is_empty();
        assert_eq!(
            m.vapor.cooldowns.iter().any(Option::is_some),
            reset,
            "{row}"
        );
    }
    Ok(())
}

/// 原世界四个门逐项复算，含等于距离/冷却边界以及其他创建者的同编号对象。
#[test]
fn noirpera_vapor_gates() -> Result<()> {
    use crate::action::{Candidate, Key, Kind};
    let (pvf, room, battle, _) = placement_fixture(7106, 0, 58)?;
    let maps = MapCatalog::load(&pvf)?;
    let info = MapMonster {
        monster_index: 1051,
        ..battle.monsters[0].info.clone()
    };
    let data = Arc::new(Template::load(
        &pvf,
        &Doc::paths(&pvf)?,
        &info,
        &maps.monster_tables,
        &maps.monster_resources,
        Origin::Map(room.monster_difficulty, 0),
    )?);
    let mut m = Monster::spawn(data, info, [321, 230, 0], true, 0)?;
    for row in native_evidence()?["original_vapor_gates"]
        .as_array()
        .unwrap()
    {
        let n = |s: &str| row[s].as_i64().unwrap() as i32;
        let slot = n("slot") as usize;
        let mut c = m.instance_candidate();
        c.kind = Kind::Passive(n("index") as u32);
        c.key = Key::Passive(None, 1);
        c.position[0] += n("distance");
        let scene: Vec<Candidate> = (0..n("count")).map(|_| c).collect();
        m.vapor.scene = scene.into();
        m.vapor.cooldowns = [Some(0), Some(0)];
        assert_eq!(
            m.vapor_attack_enabled(slot, n("elapsed")),
            row["enabled"].as_bool(),
            "{row}"
        );
    }
    Ok(())
}

/// 实际高位攻击框捕获玩家，经过原七秒时钟只扣最大生命三成，爆破和移除按公共状态队列释放。
#[test]
fn noirpera_bubble_player_lifecycle() -> Result<()> {
    use crate::character::state::CharacterState;
    let (pvf, room, mut battle, _) = placement_fixture(7106, 0, 58)?;
    let maps = MapCatalog::load(&pvf)?;
    let info = MapMonster {
        monster_index: 1051,
        ..battle.monsters[0].info.clone()
    };
    let data = Arc::new(Template::load(
        &pvf,
        &Doc::paths(&pvf)?,
        &info,
        &maps.monster_tables,
        &maps.monster_resources,
        Origin::Map(room.monster_difficulty, 0),
    )?);
    battle.monsters = vec![Monster::spawn(data, info, [500, 300, 0], true, 0)?];
    battle.install_control(11, None, 0);
    let m = &mut battle.monsters[0];
    m.set_master(Some(11), 0);
    m.right = true;
    m.switch(State::Attack(m.data.attack_slot(3).unwrap()), 0)?;
    m.animation.seek_to_frame(2, 0)?;
    m.animation.advance(0)?;
    let mut p = actor(&pvf, 11, [570, 300, 80])?;
    p.update(0, &Default::default(), Some(&room.collision))?;
    let maximum = p.runtime.attributes.integer("[hp max]")?;
    let before = p.runtime.hp.value;
    let mut held = false;
    let mut reports = Vec::new();
    let mut minimum = before;
    let mut released = false;
    let mut changes = Vec::new();
    for now in (0..=9500).step_by(20) {
        p.runtime.resources.now_ms = now;
        if now > 0 {
            p.update(now, &Default::default(), Some(&room.collision))?;
        }
        let c = super::super::candidate_test::character(11, 0, p.runtime.position());
        p.objects.install_scene([0x111, 11], false, Arc::from([c]));
        battle.monsters[0].next_attack = i32::MAX;
        let previous = p.runtime.hp.value;
        battle.update(&mut p, &room.collision, now, &[])?;
        if p.runtime.hp.value != previous {
            changes.push((
                now,
                previous,
                p.runtime.hp.value,
                p.runtime.attributes.integer("[hp max]")?,
                p.runtime.action.state,
            ));
        }
        held |= p.runtime.action.state == CharacterState::Down;
        minimum = minimum.min(p.runtime.hp.value);
        if held && now > 7000 && p.runtime.action.state != CharacterState::Down {
            released = true;
        }
        reports.extend(battle.take_native_damage_reports());
    }
    assert!(held, "bubble never captured at original high attack box");
    assert_eq!(
        before - minimum,
        maximum * 30 / 100,
        "{changes:?}; {reports:?}"
    );
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert_eq!(reports[0].0.damage, maximum * 30 / 100);
    assert!(reports[0].0.critical);
    assert!(released);
    assert!(battle.monsters[0].objects.instances.is_empty());
    Ok(())
}

/// 同一原生抓取回调可绑定地图怪物；零伤害 ATK 只改变姿态，不能先走最低伤害再扣最大生命比例。
#[test]
fn noirpera_bubble_monster_lifecycle() -> Result<()> {
    use crate::collision::CollisionBox;
    use crate::passive_object::ObjectDefinition;
    let (pvf, room, mut battle, _) = placement_fixture(7106, 0, 58)?;
    let maps = MapCatalog::load(&pvf)?;
    let paths = Doc::paths(&pvf)?;
    let original = battle.monsters[0].info.clone();
    battle.monsters.clear();
    for (index, uid, position, team) in [
        (1051, original.monster_unique_id, [500, 300, 0], 100),
        (409, original.monster_unique_id + 1, [570, 300, 80], 0),
    ] {
        let info = MapMonster { monster_index: index, monster_unique_id: uid, monster_type: 0,
            ..original.clone() };
        let mut data = Template::load(&pvf, &paths, &info, &maps.monster_tables,
            &maps.monster_resources, Origin::Map(room.monster_difficulty, 0))?;
        data.hp_regeneration = 0;
        let mut m = Monster::spawn(Arc::new(data), info, position, true, 0)?;
        m.team = team;
        m.next_attack = i32::MAX;
        battle.monsters.push(m);
    }
    battle.install_control(11, None, 0);
    let mut p = actor(&pvf, 11, [900, 300, 0])?;
    p.update(0, &Default::default(), Some(&room.collision))?;
    battle.install_native_targets(&mut p, &[])?;
    let target = battle.monsters[1].identity();
    let before = battle.monsters[1].hp;
    let maximum = battle.monsters[1].max_hp();
    let m = &mut battle.monsters[0];
    let owner = m.identity();
    let def = Arc::new(ObjectDefinition::load(&pvf, 30513)?);
    m.objects.create_stationary(def, [560, 300, 80], true, 0, 0, (owner[0], Some(owner[1])))?;
    let source = [dnf_protocol::peer::passive_network(0), 400];
    m.objects.instances.last_mut().unwrap().peer_id = Some(source);
    let packet = crate::global::network::SendHitObjectPacket(
        &mut p,
        source,
        target,
        CollisionBox {
            origin: [570., 300., 80.],
            size: [1.; 3],
        },
        false,
    );
    assert!(battle.monster_hit_at(&mut p, 11, &packet, 0, None)?);
    battle.resolve_native_target_commands(&mut p, &room.collision, 0)?;
    assert_eq!(battle.monsters[1].hp, before);
    assert_eq!(battle.monsters[1].state, State::Held);
    let mut minimum = before;
    let mut reports = Vec::new();
    for now in (20..=9500).step_by(20) {
        p.runtime.resources.now_ms = now;
        p.update(now, &Default::default(), Some(&room.collision))?;
        for m in &mut battle.monsters { m.next_attack = i32::MAX; }
        battle.update(&mut p, &room.collision, now, &[])?;
        minimum = minimum.min(battle.monsters[1].hp);
        reports.extend(battle.take_native_damage_reports());
    }
    assert_eq!(before - minimum, maximum * 30 / 100);
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].0.target, target);
    assert!(reports[0].0.critical);
    assert_ne!(battle.monsters[1].state, State::Held);
    assert!(battle.monsters[0].objects.instances.is_empty());
    Ok(())
}
