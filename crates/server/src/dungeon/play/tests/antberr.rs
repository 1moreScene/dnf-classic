//! 天界的任务迷宫、普通和封印房及救援角色登记。
use super::*;

/// 遍历每个布局的候选 MAP，按 1 至 4 名成员生成实际的通知 29 行。
#[test]
fn antberr_layouts() -> Result<()> {
    let pvf = archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let world = WorldMap::load(&pvf, 12)?;
    let db = crate::db::Connection::open_in_memory()?;
    db.execute_batch("CREATE TABLE dnf_event_log(event_type INTEGER PRIMARY KEY,start_time INTEGER,end_time INTEGER);")?;
    let mut seen = BTreeSet::new();
    let mut monsters = BTreeSet::new();
    let mut actors = BTreeSet::new();
    for (dungeon_index, maze_index, boss_position, expected, quest) in [
        (80, 0u8, [0, 2], 61709, None),
        (80, 0, [4, 2], 61709, None),
        (81, 0, [4, 0], 56501, Some((0, 4212, Some(-1)))),
        (81, 1, [5, 0], 61112, None),
        (81, 1, [1, 2], 61112, None),
        (82, 0, [1, 0], 61712, Some((0, 4360, Some(-1)))),
        (82, 1, [2, 0], 61712, None),
        (82, 2, [1, 0], 61710, Some((1, 4363, None))),
        (82, 2, [2, 0], 61710, Some((1, 4363, None))),
    ] {
        for mode in [0, 1] {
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
            let script = entry.script();
            let maze = &script.mazes[maze_index as usize];
            assert_eq!(maze.quest_connection, quest);
            let (seal_door_position, seal) =
                script.seal(maze_index.into()).context("缺少封印房")?;
            let info = DungeonInfo {
                dungeon_index,
                dungeon_difficulty: 1,
                maze_index,
                boss_position,
                seal_door_position,
            };
            entry.notify(&pvf, &maps, &Notification::DungeonInfo(info).frame()?)?;
            let layout = entry.layout().unwrap();
            if mode == 1 {
                let mut combat = Combat::default();
                combat.plan_hell(&pvf, &entry, &maps, maze_index.into(), true, 100)?;
                let data = combat.prepare_room(
                    &pvf,
                    &entry,
                    &maps,
                    seal,
                    2,
                    seal_door_position,
                    &db,
                    0,
                )?;
                assert_eq!(data.hell_enabled, 1);
                assert!(data.monsters.iter().any(|v| v.is_box_monster == 1));
                seen.insert(seal);
                continue;
            }
            // 同一迷宫分别在活动关闭和开启时开始挑战。第二类活动不得借用第一类开关。
            let mut inactive = Combat::default();
            inactive.plan_event_monsters(&pvf, &entry, &db, |_| panic!("未开启活动"))?;
            assert!(inactive.event_monster_plan.is_empty());
            db.execute("INSERT INTO dnf_event_log VALUES(36,0,0)", [])?;
            let mut active = Combat::default();
            active.plan_event_monsters(&pvf, &entry, &db, |_| 0)?;
            db.execute("DELETE FROM dnf_event_log", [])?;
            assert!(!active.event_monster_plan.is_empty());
            assert!(
                active
                    .event_monster_plan
                    .values()
                    .all(|r| r.monster == 61728)
            );
            assert_eq!(
                entry.script().event_monster2.as_ref().unwrap().entries[0][0],
                61459
            );
            for cell in &layout.rooms {
                for &id in &cell.maps {
                    seen.insert(id);
                    for members in 1..=4 {
                        let mut state = Combat::default();
                        let rows = state.spawn(&entry, &maps, id, members, cell.position)?;
                        if id == 10053 && members == 2 {
                            let room = layout.room(
                                &pvf,
                                &maps,
                                entry.script(),
                                StartMap {
                                    position: cell.position,
                                    map_random_seed: 0,
                                    dungeon_flags: 0,
                                    info: MapInfo::Create(MapCreateInfo {
                                        map_index: id,
                                        monsters: rows.clone(),
                                        items: vec![],
                                        hell_enabled: 0,
                                    }),
                                },
                            )?;
                            let seats = [Some(11), Some(22), None, None];
                            let cmd = DieMonster {
                                uid: *state.alive.keys().next().unwrap(),
                                killer: 77,
                                values: [0; 4],
                                contributions: vec![],
                                position: [0; 2],
                                random: 0,
                            };
                            assert!(!state.can_report_death(&pvf, &room, &cmd, 11, 11, seats)?);
                            state.action_apcs.insert(0, (77, true));
                            assert!(state.can_report_death(&pvf, &room, &cmd, 11, 11, seats)?);
                            assert!(!state.can_report_death(&pvf, &room, &cmd, 22, 11, seats)?);
                            // 17 先于死亡动画结束，角色已不参与贡献表，受体控制权不变。
                            state.action_apcs.insert(0, (77, false));
                            assert!(state.can_report_death(&pvf, &room, &cmd, 11, 11, seats)?);
                            assert!(!state.can_report_death(&pvf, &room, &cmd, 22, 11, seats)?);
                            state.action_apcs.clear();
                            assert!(!state.can_report_death(&pvf, &room, &cmd, 11, 11, seats)?);
                        }
                        let mut identities = BTreeSet::new();
                        for row in &rows {
                            assert!(identities.insert(row.monster_unique_id));
                            if row.is_apc() {
                                actors.insert(row.monster_index);
                            } else {
                                monsters.insert(row.monster_index);
                            }
                        }
                        if cell.position == boss_position {
                            assert_eq!(
                                rows.iter()
                                    .filter(|r| r.monster_type == 3)
                                    .map(|r| r.monster_index)
                                    .collect::<Vec<_>>(),
                                [expected],
                                "{id} {members}"
                            );
                        }
                    }
                }
            }
        }
    }
    assert_eq!(seen.len(), 70, "{seen:?}");
    assert_eq!(monsters.len(), 18, "{monsters:?}");
    assert_eq!(actors.len(), 8, "{actors:?}");
    Ok(())
}

/// 牢笼的两个随机分支和通讯器的偏移按当前 MAP 行校验，重复包、错误位置和非房主不得登记。
#[test]
fn antberr_action_apcs() -> Result<()> {
    use dnf_protocol::peer::{
        APC_NETWORK, MAP_OBJECT_NETWORK, SummonActor, SummonActorPacket, SummonOptions,
    };
    let pvf = archive()?;
    let maps = MapCatalog::load(&pvf)?;
    for (map_id, obj, index, level, offset) in [
        (10053, 8824, 600, 35, 0),
        (10053, 8824, 5004, 35, 0),
        (10017, 8333, 10401, 60, 20),
    ] {
        let map = &maps.maps[&map_id].map;
        let (row, &[_, x, y, _]) = map
            .passive_objects
            .iter()
            .enumerate()
            .find(|(_, v)| v[0] == obj)
            .unwrap();
        let p = SummonActorPacket {
            source: [MAP_OBJECT_NETWORK, row as u16],
            identity: [APC_NETWORK, 77],
            index,
            team: 0,
            level,
            right: true,
            position: [(x + offset) as i16, (y + offset) as i16, offset as i16],
            stat: 0,
            options: SummonOptions::action(0, false),
            actor: SummonActor::Apc,
        };
        let mut state = Combat::default();
        state.room_members = Some([Some(11), Some(22), None, None]);
        assert!(!state.register_action_apc(&pvf, map, 0, 22, 11, &p)?);
        for bad in [
            SummonActorPacket {
                level: level + 1,
                ..p
            },
            SummonActorPacket { index: 1, ..p },
            SummonActorPacket {
                identity: [APC_NETWORK, 22],
                ..p
            },
            SummonActorPacket {
                position: [0; 3],
                ..p
            },
            SummonActorPacket {
                options: SummonOptions::equipment(0),
                ..p
            },
        ] {
            assert!(!state.register_action_apc(&pvf, map, 0, 11, 11, &bad)?);
        }
        assert!(state.register_action_apc(&pvf, map, 0, 11, 11, &p)?);
        state.release_master(11);
        assert_eq!(state.action_apcs[&(row as u16)], (77, true));
        state.action_apcs.get_mut(&(row as u16)).unwrap().1 = false;
        assert!(state.summoned_apcs.is_empty());
        assert!(!state.register_action_apc(
            &pvf,
            map,
            0,
            11,
            11,
            &SummonActorPacket {
                identity: [APC_NETWORK, 78],
                ..p
            }
        )?);
    }
    Ok(())
}
