//! 炼狱的两个领主位置、任务替换、封印门与事件计划均从正式目录展开。
use super::*;

/// 地图指定只约束普通房间，任务 26 与 51 选另一端，不能覆盖夜叉王或把暗之传道师当领主。
#[test]
fn purgatory_rooms() -> Result<()> {
    let pvf = archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let world = WorldMap::load(&pvf, 4)?;
    let db = crate::db::Connection::open_in_memory()?;
    db.execute_batch("CREATE TABLE dnf_event_log(event_type INTEGER PRIMARY KEY,start_time INTEGER,end_time INTEGER);")?;
    for (boss_position, boss, opposite, normal) in
        [([0, 2], 3424, [4, 3], 3422), ([4, 3], 3423, [0, 2], 3416)]
    {
        for mode in [0, 1] {
            let mut entry = DungeonEntry::select(
                &pvf,
                &world,
                60,
                SelectDungeon {
                    dungeon_index: 23,
                    dungeon_difficulty: 0,
                    mode,
                },
            )?;
            let script = entry.script();
            assert_eq!(script.seal(0), Some(([0, 0], 60010)));
            assert_eq!(script.hit_count, [50; 4]);
            assert_eq!(script.seal_door_appear_rate, 5);
            assert_eq!(script.event_monster.as_ref().unwrap().header, [2, 10000]);
            assert_eq!(script.event_monster2.as_ref().unwrap().header, [2, 9000]);
            let info = DungeonInfo {
                dungeon_index: 23,
                dungeon_difficulty: 0,
                maze_index: 0,
                boss_position,
                seal_door_position: [0, 0],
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
            assert_eq!(
                layout.starts.iter().map(|s| s.0).collect::<Vec<_>>(),
                [[2, 2], [2, 3]]
            );
            assert_eq!(cell([2, 0]), &[3418]);
            assert_eq!(cell([2, 5]), &[3420]);
            assert_eq!(cell(boss_position), &[boss]);
            assert_eq!(cell(opposite), &[normal]);
            assert_eq!(cell([0, 0]).contains(&60010), mode == 1);
            assert_eq!(
                layout
                    .quest_rooms
                    .iter()
                    .map(|r| r.quest)
                    .collect::<BTreeSet<_>>(),
                BTreeSet::from([26, 51])
            );
            assert!(layout.rooms.iter().all(|r| !r.maps.contains(&3425)));
            for rule in &layout.quest_rooms {
                assert_eq!(
                    (rule.position, rule.map, rule.chance),
                    (opposite, 3425, 100)
                );
                let rows = combat.spawn(&entry, &maps, rule.map, 1, opposite)?;
                assert_eq!(rows.len(), 15);
                assert_eq!((rows[8].monster_index, rows[8].monster_level), (50012, 35));
                assert!(combat.bosses.is_empty());
            }
            let rows = combat.spawn(&entry, &maps, 3418, 4, [2, 0])?;
            let apc = rows.iter().find(|m| m.is_apc()).unwrap();
            assert_eq!((apc.monster_index, apc.monster_level), (1400, 32));
            combat.alive.retain(|_, m| m.is_apc());
            assert!(combat.has_required_monsters());
            for members in [1, 4] {
                let rows = combat.spawn(&entry, &maps, boss, members, boss_position)?;
                assert_eq!(combat.bosses.len(), 1);
                let master = rows.iter().find(|m| m.monster_type == 3).unwrap();
                assert_eq!((master.monster_index, master.monster_level), (202, 34));
                assert!(combat.bosses.contains_key(&master.monster_unique_id));
            }
            combat.plan_event_monsters(&pvf, &entry, &db, |_| panic!("活动关闭时不抽取"))?;
            assert!(combat.event_monster_plan.is_empty());
            db.execute("INSERT INTO dnf_event_log VALUES(36,0,0)", [])?;
            let mut events = Combat::default();
            events.plan_event_monsters(&pvf, &entry, &db, |_| 0)?;
            assert!(!events.event_monster_plan.is_empty());
            assert!(
                events
                    .event_monster_plan
                    .values()
                    .all(|r| r.monster == 61727)
            );
            db.execute("DELETE FROM dnf_event_log", [])?;
        }
    }
    Ok(())
}
