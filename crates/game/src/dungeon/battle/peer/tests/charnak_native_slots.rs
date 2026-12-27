//! 5602、5611、5801、5802 的怪物从原 MAP 行进场。只移动角色和投递命中事件，禁止直接指定攻击槽。
use super::*;
use std::collections::{BTreeMap, BTreeSet};

/// 保留 MAP 原始放置和领主类型。双领主测试额外按本图的 1014 行加载鲁乌格。
fn native_room(pvf: &Archive, maps: &MapCatalog, id: u16, trainer: bool) -> Result<(Room, Battle)> {
    let (map, row) = match id {
        1016 => (5602, 0),
        1017 => (5611, 0),
        600 => (5801, 0),
        1030 => (5802, 2),
        _ => unreachable!(),
    };
    let (mut room, _, _) = placement_with_maps(pvf, maps, map, row, 43)?;
    let MapInfo::Create(ref mut info) = room.start.info else {
        unreachable!()
    };
    assert_eq!(info.monsters[0].monster_index, id);
    if matches!(id, 1017 | 1030) {
        info.monsters[0].monster_type = 3;
    }
    if trainer {
        let mut looger = info.monsters[0].clone();
        looger.list_index = (0..=255u8)
            .find(|&n| {
                maps.maps[&map]
                    .map
                    .dungeon
                    .placement(n)
                    .is_some_and(|p| p.index == 1014)
            })
            .context("5611 缺少鲁乌格")?;
        looger.monster_index = 1014;
        looger.monster_unique_id += 1;
        info.monsters.push(looger);
    }
    let mut b = Battle::load(pvf, maps, &room, false, 0)?;
    b.install_control(11, None, 0);
    Ok((room, b))
}

/// 在目标范围内移动角色。角色无敌便于连续观察选招，怪物使用原移动、视野和冷却。
fn move_hero(p: &mut PlayerCharacter, m: &Monster, room: &Room, dx: i32, dy: i32) {
    let [x, y, _] = m.position();
    let target = [
        (x + if m.right { dx } else { -dx }).clamp(0, room.collision.columns() as i32 * 16 - 1),
        (y + dy).clamp(0, room.collision.rows() as i32 * 12 - 1),
        0,
    ];
    for (axis, value) in p.runtime.physics.axes.iter_mut().zip(target) {
        axis.position = value as f32;
    }
}

/// 仅识别由战斗状态机已经提交的 05 攻击参数。
fn active_slot(m: &Monster) -> Option<usize> {
    if let State::Attack(slot) = m.state {
        Some(m.data.skills[slot].index)
    } else {
        None
    }
}

/// 86C2E0 在同一次思考中读父类写回的模式。只给目标，不指定模式或攻击。
#[test]
fn native_slot_tiger_modes() -> Result<()> {
    let (pvf, maps) = catalog()?;
    for (id, role, initial, first, line) in [
        (1016, 0, true, 13, false),
        (1017, 3, true, 4, false),
        (1017, 0, true, 4, true),
        (1017, 3, false, 15, false),
        (1017, 0, false, 13, false),
    ] {
        let (_, mut b) = native_room(&pvf, &maps, id, false)?;
        let m = &mut b.monsters[0];
        // 原领主行另以普通类型作对照，确认 500D20 的两条分支。
        m.info.monster_type = role;
        let target = Some(Key::Character([0x111, 11]));
        if initial {
            m.assign_ai_target(target, 0, false);
        }
        assert_eq!(m.native_ai_mode.mode, 0);
        assert_eq!(m.native_ai_mode.pattern, i32::from(id == 1017));
        m.take_speech(|| 99);
        m.ridge_mode(334, || panic!("初始模式不抽取攻击或发言"))?;
        assert_eq!(m.native_ai_mode.mode, first);
        let text = m.take_speech(|| 99);
        if line {
            assert!(
                matches!(text, Some(dnf_pvf::character::TextValue::Reference { table: 7, key })
                if key == "speech_on_situation_1704")
            );
        } else {
            assert!(text.is_none());
        }
        assert!(!m.native.sounds.contains(&"ICETIGER"));
        m.assign_ai_target(target, 335, false);
        m.ridge_mode(668, || 99)?;
        // 5611 的 [zone defence] (0,0) 已安装。初次未获目标时，下一轮
        // 50B180 先令 13 或 15 转 27，再一轮才转 4，期间无冰虎发现音。
        if id == 1017 && !initial {
            assert_eq!(m.native_ai_mode.mode, 27);
            assert!(!m.native.sounds.contains(&"ICETIGER"));
            assert!(m.take_speech(|| 99).is_none());
            m.ridge_mode(1002, || 99)?;
        }
        assert_eq!(m.native_ai_mode.mode, 4);
        assert_eq!(m.native.sounds.contains(&"ICETIGER"), id == 1016);
        assert!(m.take_speech(|| 99).is_none());
    }
    Ok(())
}

/// 逐帧记录已选动作、攻击框、物件、跳跃和实际状态切换，不预置攻击槽或技能计时器。
#[test]
fn native_slot_chase() -> Result<()> {
    let (pvf, maps) = catalog()?;
    for (id, want) in [(1016, &[0, 1][..]), (1017, &[0, 4, 5]), (600, &[0, 1])] {
        let (room, mut b) = native_room(&pvf, &maps, id, false)?;
        let mut hero = actor(&pvf, 11, b.monsters[0].position())?;
        hero.runtime.hit_enabled = false;
        hero.runtime.damage.random.borrow_mut().seed = 123;
        let mut entries = BTreeMap::new();
        let mut boxes = BTreeSet::new();
        let mut objects = BTreeSet::new();
        let mut height = 0;
        for now in (0..=90000).step_by(20) {
            let dx = match id {
                1016 => [32, 100, 180][now as usize / 5000 % 3],
                1017 => [30, 140, 250][now as usize / 6000 % 3],
                _ => [30, 220][now as usize / 5000 % 2],
            };
            move_hero(&mut hero, &b.monsters[0], &room, dx, 0);
            advance(&mut b, &room, &mut hero, now)?;
            b.resolve_zealots(&pvf, &room.collision, &mut hero, now)?;
            let m = &b.monsters[0];
            if let Some(slot) = active_slot(m) {
                entries.entry(slot).or_insert(now);
                if m.animation
                    .current_frame()
                    .is_some_and(|f| !f.attack_boxes.is_empty())
                {
                    boxes.insert(slot);
                }
                if slot == 5 {
                    height = height.max(m.position()[2]);
                }
            }
            objects.extend(m.objects.instances.iter().map(|o| o.definition.index));
            if entries.len() == want.len()
                && now > 30000
                && (id != 600 || objects.contains(&30094))
                && (id != 1017 || height > 0)
            {
                break;
            }
        }
        eprintln!("AI {id} 进入 {entries:?} 攻击框 {boxes:?} 物件 {objects:?} 最高 {height}");
        assert_eq!(entries.keys().copied().collect::<Vec<_>>(), want, "{id}");
        for s in want {
            if (id, *s) != (600, 1) {
                assert!(boxes.contains(s), "{id}/{s} {boxes:?}");
            }
        }
        if id == 600 {
            assert!(objects.contains(&30094));
        }
        if id == 1017 {
            assert!(height > 0);
        }
    }
    Ok(())
}

/// 查理必须通过六次召唤实际解除固定和保护。清除每轮的召唤物后继续自然选招。
#[test]
fn native_slot_cold_boy() -> Result<()> {
    let (pvf, maps) = catalog()?;
    let (room, mut b) = native_room(&pvf, &maps, 1030, false)?;
    let mut hero = actor(&pvf, 11, b.monsters[0].position())?;
    hero.runtime.hit_enabled = false;
    hero.runtime.damage.random.borrow_mut().seed = 123;
    let mut entries = BTreeMap::new();
    let mut objects = BTreeSet::new();
    let mut scene = crate::particle_scene::ParticleScene::default();
    let mut waves = 0;
    let mut released = None;
    let mut dash = false;
    for now in (0..=200000).step_by(20) {
        let (dx, dy) = if released.is_none() {
            (170, 0)
        } else {
            [(80, 0), (210, 0), (350, 0), (180, 80)][(now as usize / 10000) % 4]
        };
        move_hero(&mut hero, &b.monsters[0], &room, dx, dy);
        advance(&mut b, &room, &mut hero, now)?;
        b.resolve_monster_summons(&pvf, &room.collision, &mut hero, &mut scene, now)?;
        b.resolve_zealots(&pvf, &room.collision, &mut hero, now)?;
        let m = &b.monsters[0];
        if !m.cold_protected() {
            released.get_or_insert(now);
        }
        if let Some(slot) = active_slot(m) {
            assert!(released.is_some() || slot == 1);
            entries.entry(slot).or_insert(now);
            if slot == 3 && m.attack_body().body.ends_with("/dash.ani") {
                dash = true;
            }
        }
        objects.extend(m.objects.instances.iter().map(|o| o.definition.index));
        if b.monsters.len() >= 11 && b.monster_circles().is_empty() {
            assert_eq!(
                b.monsters[1..]
                    .iter()
                    .filter(|m| matches!(m.info.monster_index, 1031..=1033))
                    .count(),
                10
            );
            for m in &mut b.monsters[1..] {
                m.confirm_death()?;
            }
            b.monsters.truncate(1);
            waves += 1;
        }
        if entries.len() >= 5
            && objects.contains(&30510)
            && objects.contains(&30508)
            && objects.contains(&48053)
            && dash
        {
            break;
        }
    }
    eprintln!(
        "查理解放 {released:?} 召唤 {waves} 次 进入 {entries:?} 物件 {objects:?} 冲锋 {dash}"
    );
    assert_eq!(waves, 6);
    assert!(released.is_some());
    assert_eq!(entries.keys().copied().collect::<Vec<_>>(), [0, 1, 2, 3, 5]);
    assert!(dash);
    assert!(objects.is_superset(&BTreeSet::from([48012, 30508, 30510, 48053, 50590])));
    Ok(())
}

/// 七份 DGN 的两个事件表各自解析。只将活动 36 的第一种规则送入现有的房间规划器。
#[test]
fn native_slot_event_declarations() -> Result<()> {
    use crate::dungeon::event_monsters::{EventMonsterRules, declared, rooms};
    use dnf_pvf::town::dungeon::DungeonScript;
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for (id, chance, other) in [
        (40, 10000, 8000),
        (41, 1500, 1500),
        (42, 10000, 8000),
        (43, 9000, 7000),
        (44, 9000, 7000),
        (45, 10000, 7000),
        (141, 1000, 1000),
    ] {
        let dgn = DungeonScript::load(&pvf, id)?;
        let first = dgn.event_monster.as_ref().unwrap();
        let second = dgn.event_monster2.as_ref().unwrap();
        assert_eq!(first.header, [1, chance]);
        assert_eq!(second.header, [1, other]);
        assert_eq!(first.entries, [[61728, 1, 300, 80, 1]]);
        assert_eq!(second.entries, [[61459, 1, 300, 1, 1]]);
        assert!(declared(&dgn, 61728) && declared(&dgn, 61459));
        let rules = EventMonsterRules::read(first)?;
        assert!(!dgn.mazes.is_empty());
        for maze in &dgn.mazes {
            let plan = rules.plan(&rooms(maze)?, |_| 0);
            assert_eq!(
                plan.values().map(|r| r.monster).collect::<Vec<_>>(),
                [61728],
                "{id}"
            );
        }
    }
    Ok(())
}

/// 用两份原始 MAP 行重建领主和驯兽师。只注入已经判定的受击回调，选招和后续跳跃交给实际 AI。
#[test]
fn native_slot_shavante() -> Result<()> {
    use crate::character::runtime_resources::ActionOutput;
    let (pvf, maps) = catalog()?;
    for case in ["近身", "驯兽师", "远程", "累计"] {
        let (room, mut b) = native_room(&pvf, &maps, 1017, matches!(case, "近身" | "驯兽师"))?;
        let mut p = actor(&pvf, 11, b.monsters[0].position())?;
        p.runtime.damage.random.borrow_mut().seed = 123;
        p.runtime
            .attributes
            .set_base("[stuck resistance]", -100000)?;
        p.runtime.attributes.set_base("[hp max]", 1000000)?;
        p.runtime.assign_hp(1000000, true);
        let mut entries = BTreeMap::new();
        let mut jump = 0;
        let mut impact = false;
        let mut audio = Vec::new();
        let mut groups = Vec::new();
        let mut land = false;
        for now in (0..=120000).step_by(20) {
            p.update(now, &Default::default(), Some(&room.collision))?;
            let m = &mut b.monsters[0];
            p.runtime.hit_enabled = active_slot(m) == Some(6);
            let dx = if p.runtime.hit_enabled { 12 } else { 60 };
            move_hero(&mut p, m, &room, dx, 0);
            let hp = p.runtime.hp.value;
            match case {
                "近身" if jump == 0 && active_slot(m).is_none() => {
                    m.shavante_contact(false, now, || panic!("近身不可在命中时抽取"))?
                }
                "驯兽师" if now == 20 => b.monsters[1].looger_contact(
                    Key::Passive(Some([0x111, 11]), 1),
                    p.runtime.position(),
                    true,
                    now,
                    || 9,
                ),
                "远程" if now == 20 => m.shavante_contact(true, now, || 9)?,
                "累计" if now == 20 => m.shavante_damage(m.max_hp() * 15 / 100, now),
                "累计" if now == 60 => m.shavante_damage(1, now),
                _ => {}
            }
            advance(&mut b, &room, &mut p, now)?;
            let t = &b.monsters[0];
            if let Some(slot) = active_slot(t) {
                entries.entry(slot).or_insert(now);
                if matches!(slot, 7 | 8) {
                    jump = jump.max(t.position()[2]);
                }
                if slot == 6 {
                    impact |= p.runtime.hp.value < hp;
                }
            }
            if jump > 0 && t.position()[2] == 0 {
                land = true;
            }
            groups.extend(
                b.take_object_audio()
                    .into_iter()
                    .filter(|(_, _, group, _)| *group == 0x408)
                    .map(|(_, _, _, s)| s.map(str::to_owned)),
            );
            for output in std::mem::take(&mut p.runtime.resources.outputs) {
                if let ActionOutput::SoundResource(tag) = output {
                    audio.push(tag);
                }
            }
            if (case == "近身" && land) || (impact && groups.contains(&None)) {
                break;
            }
        }
        eprintln!("沙凡特 {case} {entries:?} 最高 {jump} 着地 {land} 命中 {impact} {groups:?}");
        match case {
            "近身" => assert!(entries.contains_key(&7) && land && jump >= 115),
            "驯兽师" => assert!(
                entries.contains_key(&8)
                    && land
                    && jump >= 115
                    && entries.get(&6) > entries.get(&8)
            ),
            "远程" => assert_eq!(entries.get(&6), Some(&20)),
            _ => assert_eq!(entries.get(&6), Some(&60)),
        }
        if case != "近身" {
            assert!(impact);
            assert!(groups.starts_with(&[Some("R_ICETIGER_DASHATK".to_owned()), None]));
            assert!(audio.iter().any(|tag| tag == "ICETIGER_DASH"));
            assert!(!audio.iter().any(|tag| tag == "ICETIGER_DASH_HIT"));
        }
    }
    Ok(())
}
