//! 按选图和房间登记覆盖普通、隐藏与任务地图，逐个模板测试受击主体。
use super::*;
use crate::dungeon::DungeonEntry;
use dnf_protocol::dungeon::{DungeonInfo, SelectDungeon};
use dnf_pvf::{appearance::numbered_paths, town::WorldMap};
use std::collections::BTreeSet;

/// 和 dungeon_catalog 一样展开隐藏图 116、203 以及所有首领位置，每个房间只取一次。
fn rooms(
    pvf: &Archive,
    maps: &MapCatalog,
) -> Result<BTreeMap<u16, (MonsterDifficulty, Vec<MapMonster>)>> {
    let mut result = BTreeMap::new();
    for id in numbered_paths(&pvf.read("worldmap/worldmap.lst")?)?.into_keys() {
        let world = WorldMap::load(pvf, id.try_into()?)?;
        for d in world.visible_dungeons(pvf, |quest| matches!(quest, 116 | 203))? {
            if !d.normal_entry {
                continue;
            }
            let dungeon_index = d.id.try_into()?;
            let request = SelectDungeon {
                dungeon_index,
                dungeon_difficulty: 0,
                mode: 0,
            };
            let entry =
                DungeonEntry::select(pvf, &world, d.minimum_required_level.try_into()?, request)?;
            let script = entry.script();
            let difficulty = MonsterDifficulty::new(script, 0)?;
            for (i, maze) in script.mazes.iter().enumerate() {
                if maze.quest_connection.is_some() {
                    continue;
                }
                for &[x, y] in &maze.boss_map {
                    let layout = maps.layout(
                        script,
                        DungeonInfo {
                            dungeon_index,
                            dungeon_difficulty: 0,
                            maze_index: i.try_into()?,
                            boss_position: [x.try_into()?, y.try_into()?],
                            seal_door_position: Default::default(),
                        },
                    )?;
                    for map in layout
                        .rooms
                        .iter()
                        .flat_map(|r| r.maps.iter().copied())
                        .chain(layout.quest_rooms.iter().map(|r| r.map))
                    {
                        if let std::collections::btree_map::Entry::Vacant(slot) = result.entry(map)
                        {
                            let targets = maps.maps[&map]
                                .map
                                .dungeon
                                .monster_condition
                                .iter()
                                .map(|m| m.index)
                                .collect::<BTreeSet<_>>()
                                .into_iter()
                                .collect::<Vec<_>>();
                            let (rows, _) = maps.monster_rows(&entry, map, 1, 10000, &targets)?;
                            slot.insert((difficulty, rows));
                        }
                    }
                }
            }
        }
    }
    Ok(result)
}

/// 单独驱动存活受击的物理和主体时钟，避免主动攻击、致死或其他怪物掩盖恢复时间。
#[test]
fn monster_down_catalog() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let maps = MapCatalog::load(&pvf)?;
    let paths = Doc::paths(&pvf)?;
    let rooms = rooms(&pvf, &maps)?;
    let mut seen = BTreeSet::new();
    let mut checked = 0;
    let mut longest = (0, 0);
    // 任务 116、203 的原 875 张图加异界 16100..=16110、16200..=16209。
    assert_eq!(rooms.len(), 896);
    for (map, (difficulty, monsters)) in rooms {
        let entry = &maps.maps[&map];
        let rows = &entry.map.dungeon;
        let mut collision = None;
        for info in monsters {
            let index = info.monster_index;
            if info.is_apc() || !seen.insert(index) {
                continue;
            }
            let row = rows.placement(info.list_index).unwrap();
            let template = Template::load(
                &pvf,
                &paths,
                &info,
                &maps.monster_tables,
                &maps.monster_resources,
                Origin::Map(difficulty, 0),
            )
            .with_context(|| format!("MAP {map} MOB {index}"))?;
            if template.down.is_none() {
                continue;
            }
            checked += 1;
            if collision.is_none() {
                collision = Some(CNRDMap::load(&pvf, &entry.path, &entry.map)?);
            }
            let mut m = Monster::spawn(Arc::new(template), info, row.position, true, 0)?;
            m.enter_reaction(State::Damage, vec![4, 0, 0, 0, 100], 0)?;
            let frames = m.reaction.runtime.frames;
            let mut recovery: Option<(i32, i32)> = None;
            let mut bounced = false;
            // 10000 是本版 Down.ani 的滞空长帧。整个样本不应靠等满该帧才起身。
            for now in (16..10000).step_by(16) {
                m.advance_reaction(collision.as_ref().unwrap(), now, 16, true)?;
                m.advance_body(now)?;
                let previous = m.reaction.phase;
                m.finish_reaction(now)?;
                if m.state != State::Damage {
                    let (start, duration) = recovery.expect("未进入躺地阶段");
                    assert_eq!(
                        now - start,
                        ((duration + 15) / 16).max(1) * 16,
                        "MOB {index}"
                    );
                    longest = longest.max((now, index));
                    break;
                }
                if previous == m.reaction.phase {
                    continue;
                }
                let first = match m.reaction.phase {
                    DamagePhase::Motion => {
                        bounced = true;
                        frames.landing_start
                    }
                    DamagePhase::Recovery => {
                        let duration = m.animation.clip.duration_ms()
                            - m.animation.GetFrameStartTime(frames.recovery_start);
                        recovery = Some((now, duration));
                        frames.recovery_start
                    }
                    _ => panic!("MOB {index} 落地后重播起手"),
                };
                let last = m.animation.clip.frames.len() - 1;
                assert_eq!(
                    m.animation.frame,
                    Some((first as usize).min(last)),
                    "MOB {index}"
                );
            }
            assert!(bounced, "MOB {index}");
            if index == 71 && crate::combat::is_boss(m.info.monster_type) {
                // 7FDD70 在躺地阶段结束后直接请求原槽三，不先坐起。
                assert_eq!(m.state, State::Attack(m.data.attack_slot(3).unwrap()));
                assert_eq!(m.state_packet().arguments, [3]);
            } else {
                assert!(matches!(m.state, State::Sitting | State::Waiting), "MOB {index}");
            }
        }
    }
    eprintln!(
        "MOB {} Down {} 最长 {}ms (MOB {})",
        seen.len(),
        checked,
        longest.0,
        longest.1
    );
    assert_eq!((seen.len(), checked), (278, 233));
    Ok(())
}

/// 从实际地图怪物行加载攻击动作，逐帧推进主体时钟。
#[test]
fn monster_attack_catalog() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let maps = MapCatalog::load(&pvf)?;
    let paths = Doc::paths(&pvf)?;
    let rooms = rooms(&pvf, &maps)?;
    // 任务 116、203 的原 875 张图加异界 16100..=16110、16200..=16209。
    assert_eq!(rooms.len(), 896);
    let mut seen = BTreeSet::new();
    let (mut checked, mut enabled, mut dark_slots) = (0, 0, 0);
    let mut dark = BTreeSet::new();
    let mut hall_slots = Vec::new();
    for (map, (difficulty, monsters)) in rooms {
        let entry = &maps.maps[&map];
        for info in monsters {
            let index = info.monster_index;
            if info.is_apc() || !seen.insert(index) {
                continue;
            }
            let row = entry.map.dungeon.placement(info.list_index).unwrap();
            let data = Arc::new(Template::load(
                &pvf,
                &paths,
                &info,
                &maps.monster_tables,
                &maps.monster_resources,
                Origin::Map(difficulty, 0),
            )?);
            let prototype = Monster::spawn(data.clone(), info, row.position, true, 0)?;
            let collision = CNRDMap::load(&pvf, &entry.path, &entry.map)?;
            let mut target = prototype.object_candidate().unwrap();
            target.key = crate::action::Key::Character([0x111, 11]);
            target.kind = crate::action::Kind::Character(0);
            target.team = Some(0);
            target.position[2] = 0;
            for (i, s) in data.skills.iter().enumerate() {
                // 市政厅用攻击动作释放盗匪。显式空路径保留 512F11 的缺省资料，主体没有近战框。
                if prototype.hall().is_some() {
                    let attack = s.attack.as_ref().expect("市政厅缺省攻击资料");
                    assert!(attack.attack_enemy && !attack.weapon_damage_apply);
                    assert_eq!((attack.damage, attack.absolute_damage), (0., 0));
                    let melee = s.motion.clip.frames.iter().any(|f| !f.attack_boxes.is_empty());
                    hall_slots.push((index, s.index, s.enabled, melee));
                }
                checked += 1;
                enabled += usize::from(s.enabled);
                if matches!(index, 12 | 210..=212 | 5002 | 5004 | 50000 | 50001 | 50004) {
                    dark.insert(index);
                    dark_slots += 1;
                }
                for right in [false, true] {
                    // 每次从出生开始。不得沿用上一槽的冷却和动画，再把时钟归零。
                    let mut m = Monster::spawn(data.clone(), prototype.info.clone(), row.position, true, 0)?;
                    let start = m.prepare_attack_replay(i)?;
                    let mut rng = crate::random::SeededRandom { seed: 123 };
                    m.control.target = Some(target.key);
                    m.right = right;
                    m.position = target.position.map(|x| x as f32);
                    m.switch(State::Attack(i), start)?;
                    let mut end = 0;
                    let mut high = 0;
                    let mut landed = None;
                    let mut changed = false;
                    for elapsed in (16..=20000).step_by(16) {
                        let now = start + elapsed;
                        m.advance_act_height(16, true)?;
                        let mut entered = m.advance_body(now).with_context(|| {
                            format!("MAP {map} MOB {index} 槽 {} 朝右 {right} 时刻 {now} 状态 {:?}", s.index, m.state)
                        })?;
                        m.enter_triggers(&entered, now, false)?;
                        let exit = m.advance_attack_motion(
                            &collision,
                            now,
                            16,
                            &mut entered,
                            true,
                            target.position,
                            data.width,
                            &mut rng,
                        )? || m.advance_act_movement(
                            &collision,
                            now,
                            16,
                            &mut entered,
                            true,
                            &[target],
                            &mut rng,
                        )?;
                        // 此测试只推进主体。战斗循环在同帧物件创建后才提交换招。
                        let exit = if let Some(next) =
                            m.act_movement.as_mut().and_then(|e| e.pending.take())
                        {
                            m.switch(next, now)?;
                            true
                        } else {
                            exit
                        };
                        let z = m.position()[2];
                        if high > 0 && z == 0 && landed.is_none() {
                            landed = m.animation.frame;
                        }
                        high = high.max(z);
                        changed |= m.layers()[m.body_layer()] != s.motion.body;
                        assert!(
                            m.animation
                                .frame
                                .is_none_or(|f| f < m.animation.clip.frames.len())
                        );
                        if exit || m.animation.finished {
                            end = elapsed;
                            break;
                        }
                    }
                    let key = (index, s.index);
                    if end == 0 {
                        assert!(
                            // 观察窗只推进主体。循环、外部状态控制和超过窗口的原动画不要求自行退出。
                            s.motion.clip.looping
                                || s.motion.command_only
                                || m.data.seal.is_some()
                                || (s.motion.clip.duration_ms() as f32 * 100.
                                    / m.animation.speed_percent.max(1.)) > 20000.,
                            "MOB {key:?}"
                        );
                        continue;
                    }
                    // 跳跃和空中投弹可在离地时切招。主体退出不能取消重力。
                    if m.position()[2] != 0 {
                        m.switch(State::Waiting, start + end)?;
                        // 自定义动作起跳后仍保留 Z 速度，沿用目录的完整观察时长检查落地。
                        for _ in (0..20000).step_by(16) {
                            if m.position()[2] == 0 {
                                break;
                            }
                            m.advance_act_height(16, true)?;
                        }
                        assert_eq!(m.position()[2], 0, "MOB {key:?}");
                    }
                    match key {
                        (5001..=5004 | 50000, 1..=3) | (5004, 4) => {
                            assert_eq!(
                                landed,
                                Some(if s.index <= 2 { 9 } else { 5 }),
                                "MOB {key:?}"
                            );
                            assert!(end < 4000);
                        }
                        (250..=252, 1) | (420, 0..=2) => {
                            assert!(high > 0 && changed, "MOB {key:?}")
                        }
                        (1017, 6) => assert!(
                            changed && (4000..=4320).contains(&end) && m.state == State::Waiting
                        ),
                        (1017, 5) => assert!(high > 0 && end < 2000),
                        (61806, 6) => assert!(high > 0 && end < 5000),
                        (56501, 7) | (61456, 6) | (61456, 9) | (61456, 23) | (61113, 1) => {
                            let (time, next) = match key {
                                (56501, 7) => (800, 8),
                                (61456, 6) => (2000, 8),
                                (61456, 9) => (8000, 10),
                                (61456, 23) => (16000, 22),
                                _ => (1088, 2),
                            };
                            assert_eq!(
                                (end, m.state),
                                (time, State::Attack(data.attack_slot(next).unwrap()))
                            );
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    assert_eq!(hall_slots, [(1093, 0, true, false)]);
    assert_eq!((seen.len(), checked, enabled), (278, 1034, 966));
    assert_eq!((dark.len(), dark_slots), (9, 28));
    Ok(())
}
