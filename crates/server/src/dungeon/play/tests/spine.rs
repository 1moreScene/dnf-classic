//! 第一、第二脊椎的任务迷宫、封印门和出生身份。只使用内存事件表。
use super::*;

/// 验证两种领主坐标、任务专用图、入口、封印门、敌对 APC 及跨房保留的护送身份。
#[test]
fn spine_layouts_and_spawns() -> Result<()> {
    let pvf = archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let world = WorldMap::load(&pvf, 4)?;
    let db = crate::db::Connection::open_in_memory()?;
    db.execute_batch("CREATE TABLE dnf_event_log(event_type INTEGER PRIMARY KEY,start_time INTEGER,end_time INTEGER);")?;
    for (dungeon_index, maze_index, boss_position, mode) in [
        (25, 0u8, [1, 2], 0),
        (25, 0, [1, 2], 1),
        (25, 0, [2, 2], 0),
        (25, 0, [2, 2], 1),
        (25, 1, [1, 2], 0),
        (26, 0, [1, 0], 0),
        (26, 0, [1, 0], 1),
    ] {
        let mut entry = DungeonEntry::select(
            &pvf,
            &world,
            60,
            SelectDungeon {
                dungeon_index,
                dungeon_difficulty: 1,
                mode,
            },
        )?;
        let first = dungeon_index == 25;
        let (seal_door_position, seal) = if first {
            ([1, 1], 60012)
        } else {
            ([0, 3], 60013)
        };
        let script = entry.script();
        assert_eq!(
            script.seal(maze_index.into()),
            Some((seal_door_position, seal))
        );
        assert_eq!(script.hit_count, [50; 4]);
        assert_eq!(script.seal_door_appear_rate, 5);
        assert_eq!(
            script.event_monster.as_ref().unwrap().header,
            [2, if first { 8000 } else { 20000 }]
        );
        assert_eq!(
            script.event_monster2.as_ref().unwrap().header,
            [2, if first { 6000 } else { 7000 }]
        );
        if first {
            assert_eq!(script.mazes[1].quest_connection, Some((0, 4329, Some(1))));
            assert_eq!(script.mazes[1].escape_hell, Some(1));
        }
        let info = DungeonInfo {
            dungeon_index,
            dungeon_difficulty: 1,
            maze_index,
            boss_position,
            seal_door_position,
        };
        entry.notify(&pvf, &maps, &Notification::DungeonInfo(info).frame()?)?;
        let mut combat = Combat::default();
        if mode == 1 {
            combat.plan_hell(&pvf, &entry, &maps, 0, true, 100)?;
        }
        let layout = entry.layout().unwrap();
        let cell = |pos| {
            &layout
                .rooms
                .iter()
                .find(|r| r.position == pos)
                .unwrap()
                .maps
        };
        assert_eq!(layout.starts.len(), 1);
        let (start, templates) = &layout.starts[0];
        if first {
            assert_eq!(*start, [3, 0]);
            assert_eq!(templates, &[3801]);
        } else {
            assert_eq!(*start, [3, 1]);
            assert_eq!(templates, &[4001, 4002]);
        }
        if mode == 1 {
            assert_eq!(cell(seal_door_position), &[seal]);
            let data =
                combat.prepare_room(&pvf, &entry, &maps, seal, 2, seal_door_position, &db, 0)?;
            assert_eq!(data.hell_enabled, 1);
            let waves: Vec<_> = data.monsters.iter().filter(|m| m.prefix != 0).collect();
            assert!(!waves.is_empty());
            assert!(
                waves.iter().all(
                    |m| m.is_box_monster == 1 && m.monster_level == if first { 35 } else { 37 }
                )
            );
        } else if !first {
            assert_eq!(cell([0, 3]), &[4033]);
            let rows = combat.spawn(&entry, &maps, 4033, 1, [0, 3])?;
            let enemy = rows.iter().find(|m| m.is_apc()).unwrap();
            assert_eq!((enemy.monster_index, enemy.monster_level), (11400, 37));
            assert!(!combat.companions.contains(&enemy.monster_unique_id));
            combat.alive.retain(|_, m| m.is_apc());
            assert!(combat.has_required_monsters());
        }
        let mut escort = None;
        if maze_index == 1 {
            assert_eq!(cell([2, 0]), &[3821]);
            assert_eq!(cell(boss_position), &[3820]);
            let rows = combat.spawn(&entry, &maps, 3821, 2, [2, 0])?;
            let girl = rows.iter().find(|m| m.is_apc()).unwrap();
            assert_eq!((girl.monster_index, girl.monster_level), (15404, 20));
            assert!(combat.companions.contains(&girl.monster_unique_id));
            assert!(!combat.alive.contains_key(&girl.monster_unique_id));
            escort = Some(girl.monster_unique_id);
        }
        if !first {
            assert_eq!(cell(boss_position), &[4037]);
        }
        for &map in cell(boss_position) {
            let rows = combat.spawn(&entry, &maps, map, 2, boss_position)?;
            assert_eq!(combat.bosses.len(), 1);
            let boss = rows.iter().find(|m| m.monster_type == 3).unwrap();
            assert_eq!(
                (boss.monster_index, boss.monster_level),
                (if first { 251 } else { 3002 }, 37)
            );
            assert!(combat.bosses.contains_key(&boss.monster_unique_id));
            if let Some(uid) = escort {
                assert_eq!(combat.map_apcs.get(&uid), Some(&15404));
            }
        }
        combat.plan_event_monsters(&pvf, &entry, &db, |_| panic!("活动关闭时不抽取"))?;
        assert!(combat.event_monster_plan.is_empty());
        db.execute("INSERT INTO dnf_event_log VALUES(36,0,0)", [])?;
        let mut events = Combat::default();
        if first {
            events.plan_event_monsters(&pvf, &entry, &db, |_| 0)?;
            assert!(!events.event_monster_plan.is_empty());
            assert!(
                events
                    .event_monster_plan
                    .values()
                    .all(|row| row.monster == 61727)
            );
        } else {
            // 第二脊椎的原文 20000 超出 ReadEventMonsterRules 上限，在抽签之前失败。
            let error = events
                .plan_event_monsters(&pvf, &entry, &db, |_| panic!("非法表头不抽取"))
                .unwrap_err();
            assert_eq!(error.to_string(), "invalid event monster header");
            assert!(!events.event_monster_plan_known && events.event_monster_plan.is_empty());
        }
        db.execute("DELETE FROM dnf_event_log", [])?;
    }
    Ok(())
}
