//! 用真实选图、MAP 摆放行与命令 42 验证破坏物件通关。
use super::*;

/// 检查首房数目上限、非目标、切图、第四次达标及剩余怪物不参与结算。
#[test]
fn fallen_clear_condition() -> Result<()> {
    let pvf = archive()?;
    let fixture = crate::db::TestDatabase::new()?;
    let mut store = Store::open(
        &fixture.path,
        &crate::Resources::Files(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client/Script.pvf"),
        ),
    )?;
    let mut session = bloodhell_events::blast_session(&mut store)?;
    let maps = store.maps.clone().unwrap();
    let gate = WorldMap::load(&pvf, 9)?;
    let dir = std::env::var_os("DNF_GBL_TEST_DIR").map(std::path::PathBuf::from);
    let report = |n: usize| -> Result<Frame> {
        let body = if let Some(root) = &dir {
            std::fs::read(root.join(format!("{n}.42")))?
        } else {
            DestroyPassiveObject {
                index: 8500,
                random: n as u16,
            }
            .body()
        };
        assert!(DieMonster::parse(&body).is_err());
        assert_eq!(DestroyPassiveObject::parse(&body)?.unwrap().index, 8500);
        Ok(Frame {
            kind: 1,
            opcode: DIE_MONSTER,
            body,
        })
    };
    // 35 写的是任务的目标位，42 写的是物件模板。只允许各自推进对应的计数。
    let building = |session: &mut Session, store: &mut Store, remaining: u32| -> Result<()> {
        let objective = &store.quests[&3802].objective;
        let bits = objective.building_triggers(remaining, 110, 0, 8500);
        assert_eq!(bits, [0x10]);
        let mut body = 3802u16.to_le_bytes().to_vec();
        body.extend(bits);
        let command = Frame {
            kind: 1,
            opcode: dnf_protocol::quest::SET_QUEST_TRIGGER,
            body,
        };
        let reply = session.quest(store, &command, &mut vec![])?;
        let mut expected = vec![1];
        expected.extend(3802u16.to_le_bytes());
        expected.extend((remaining - 1).to_le_bytes());
        assert_eq!(reply, expected);
        Ok(())
    };
    for maze_index in [0, 2, 1] {
        let seats = [Some(session.actor_id), None, None, None];
        // 在隔离 MySQL 库中分别接取两项任务，验证正式频道用于选择迷宫的顺序和难度下限。
        store
            .database
            .execute("DELETE FROM character_quests WHERE character_id = 1", [])?;
        if let Some(id) = [None, Some(3802u16), Some(3803)][maze_index as usize] {
            let initial = store.quests[&id].objective.initial_progress();
            if id == 3802 {
                assert_eq!(initial, 4);
            }
            store.database.execute(
                "INSERT INTO character_quests VALUES(1,?1,?2)",
                (id, initial),
            )?;
        }
        let mut entry = DungeonEntry::select(
            &pvf,
            &gate,
            60,
            SelectDungeon {
                dungeon_index: 110,
                dungeon_difficulty: 0,
                mode: 0,
            },
        )?;
        let selected = crate::dungeon::maze::candidates(&store, &entry, seats, false, false)?;
        assert_eq!(selected.indices, [maze_index as usize]);
        let hell = crate::dungeon::maze::candidates(&store, &entry, seats, true, false)?;
        assert_eq!(hell.indices, [0]);
        let maze = &entry.script().mazes[maze_index as usize];
        let info = DungeonInfo {
            dungeon_index: 110,
            dungeon_difficulty: 0,
            maze_index,
            boss_position: maze.boss_map[0].map(|v| v as u8),
            seal_door_position: [0; 2],
        };
        entry.notify(&pvf, &maps, &Notification::DungeonInfo(info).frame()?)?;
        let (pos, ids) = &entry.layout().unwrap().starts[0];
        let mut combat = Combat::default();
        let data = combat.prepare_room(&pvf, &entry, &maps, ids[0], 1, *pos, &store.database, 2)?;
        let start = StartMap {
            position: *pos,
            map_random_seed: 2,
            dungeon_flags: 0,
            info: MapInfo::Create(data),
        };
        entry.notify(&pvf, &maps, &Notification::StartMap(start).frame()?)?;
        entry.release_loading()?;
        let expected = LoadingValues::from_player(session.loading_data.as_ref().unwrap())?;
        session.dungeon = Some(crate::dungeon::Instance {
            entry,
            combat,
            expected,
        });
        let mut out = vec![];
        for n in 0..4 {
            if maze_index == 1 && n < 3 {
                building(&mut session, &mut store, 4 - n as u32)?;
            }
            assert!(session.play(&mut store, &report(n)?, &mut out)?.is_none());
            assert!(out.is_empty());
        }
        let run = session.dungeon.as_mut().unwrap();
        if maze_index != 1 {
            assert!(run.combat.destroyed_objects.is_empty());
            assert_eq!(run.entry.destruction_clear(), None);
            continue;
        }
        assert_eq!(run.combat.destroyed_objects[&([1, 0], 8500)], 3);
        assert_eq!(run.entry.destruction_clear(), Some(false));
        let data = run.combat.prepare_room(
            &pvf,
            &run.entry,
            &maps,
            13059,
            1,
            [0, 0],
            &store.database,
            3,
        )?;
        assert_eq!(data.monsters.len(), 5);
        assert!(data.monsters.iter().all(|m| m.monster_index == 61114));
        let start = StartMap {
            position: [0, 0],
            map_random_seed: 3,
            dungeon_flags: 0,
            info: MapInfo::Create(data),
        };
        run.entry
            .notify(&pvf, &maps, &Notification::StartMap(start).frame()?)?;
        run.entry.release_loading()?;
        // 13059 的五行队伍均为 0。房间可回访，但不能因没有敌人或首领而自动结束。
        assert!(run.combat.alive.is_empty());
        assert!(run.combat.bosses.is_empty());
        run.combat.finish(&run.entry, &mut out, 1);
        assert!(out.is_empty());
        for index in [8550, 8502] {
            let other = Frame {
                kind: 1,
                opcode: DIE_MONSTER,
                body: DestroyPassiveObject { index, random: 0 }.body(),
            };
            assert!(session.play(&mut store, &other, &mut out)?.is_none());
            assert!(out.is_empty());
        }
        building(&mut session, &mut store, 1)?;
        assert!(!session.dungeon.as_ref().unwrap().combat.cleared());
        for _ in 0..2 {
            assert!(session.play(&mut store, &report(3)?, &mut out)?.is_none());
        }
        assert_eq!(
            out.iter().map(|f| f.opcode).collect::<Vec<_>>(),
            [DUNGEON_CLEAR]
        );
        let run = session.dungeon.as_ref().unwrap();
        assert!(run.combat.alive.is_empty());
        assert_eq!(run.combat.destroyed_objects[&([0, 0], 8500)], 1);
        assert!(run.combat.cleared());
        assert_eq!(run.entry.destruction_clear(), Some(true));
    }
    Ok(())
}

/// 同时验证普通行、通道之后的特殊行、显式队伍和继承 OBJ 队伍的召唤。
#[test]
fn fallen_map_apcs() -> Result<()> {
    use dnf_protocol::peer::{
        APC_NETWORK, CREATE_APC, MAP_OBJECT_NETWORK, SummonActor, SummonActorPacket, SummonOptions,
    };
    let pvf = archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let world = WorldMap::load(&pvf, 9)?;
    for (dungeon, map_id, object, index, level, team) in [
        (111, 13020, 8612, 10609, 48, 100),
        (112, 13026, 8533, 409, 51, 0),
        (112, 13027, 8534, 5400, 51, 0),
        (112, 13038, 8551, 20606, 51, 100),
    ] {
        let mut entry = DungeonEntry::select(
            &pvf,
            &world,
            60,
            SelectDungeon {
                dungeon_index: dungeon,
                dungeon_difficulty: 0,
                mode: 0,
            },
        )?;
        let info = DungeonInfo {
            dungeon_index: dungeon,
            dungeon_difficulty: 0,
            maze_index: 0,
            boss_position: entry.script().mazes[0].boss_map[0].map(|v| v as u8),
            seal_door_position: [0; 2],
        };
        entry.notify(&pvf, &maps, &Notification::DungeonInfo(info).frame()?)?;
        let layout = entry.layout().unwrap();
        let cell = layout
            .rooms
            .iter()
            .find(|c| c.maps.contains(&map_id))
            .unwrap();
        let room = layout.room(
            &pvf,
            &maps,
            entry.script(),
            StartMap {
                position: cell.position,
                map_random_seed: 0,
                dungeon_flags: 0,
                info: MapInfo::Create(MapCreateInfo {
                    map_index: map_id,
                    monsters: vec![],
                    items: vec![],
                    hell_enabled: 0,
                }),
            },
        )?;
        let gates = room.gates.len();
        let map = &maps.maps[&map_id].map;
        let (row, position) = if let Some((row, &[_, x, y, z])) = map
            .passive_objects
            .iter()
            .enumerate()
            .find(|(_, r)| r[0] == object)
        {
            (row, [x, y, z])
        } else {
            let (row, special) = map
                .dungeon
                .special_passive_objects
                .iter()
                .enumerate()
                .find(|(_, v)| v.index == object)
                .unwrap();
            (map.passive_objects.len() + gates + row, special.position)
        };
        let p = if let Some(dir) = std::env::var_os("DNF_GBL_TEST_DIR").filter(|_| object != 8551) {
            SummonActorPacket::decode(
                CREATE_APC,
                &std::fs::read(std::path::PathBuf::from(dir).join(format!("{object}.2e")))?,
            )?
        } else {
            SummonActorPacket {
                source: [MAP_OBJECT_NETWORK, row as u16],
                identity: [APC_NETWORK, 77],
                index,
                level,
                team,
                right: true,
                position: position.map(|v| v as i16),
                stat: 0,
                options: SummonOptions::action(0, false),
                actor: SummonActor::Apc,
            }
        };
        assert_eq!(
            (p.index, p.level, p.team, p.position, p.source),
            (
                index,
                level,
                team,
                position.map(|v| v as i16),
                [MAP_OBJECT_NETWORK, row as u16]
            )
        );
        let mut state = Combat::default();
        for bad in [
            SummonActorPacket {
                team: p.team ^ 100,
                ..p
            },
            SummonActorPacket {
                source: [MAP_OBJECT_NETWORK, map.passive_objects.len() as u16],
                ..p
            },
            SummonActorPacket {
                level: level + 1,
                ..p
            },
        ] {
            assert!(!state.register_action_apc(&pvf, map, gates, 11, 11, &bad)?);
        }
        assert!(!state.register_action_apc(&pvf, map, gates, 22, 11, &p)?);
        assert!(
            state.register_action_apc(&pvf, map, gates, 11, 11, &p)?,
            "{object} {p:?}"
        );
        assert!(!state.register_action_apc(&pvf, map, gates, 11, 11, &p)?);
    }
    Ok(())
}
