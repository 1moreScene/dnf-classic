//! 参考服 DropAndLootRules.Buildings 分别递增物品行号和特殊物件序号。
use super::*;
use dnf_game::dungeon::buildings::Contents;
use dnf_pvf::town::dungeon_map::SpecialObjectContent;
use rand::{SeedableRng, rngs::StdRng};

/// 三个植物实例共用频道 42 入口。Python 联测时读取真实客户端发出的报文，写出频道的原始 38。
#[test]
fn jungle_plant_device_gate() -> Result<()> {
    use super::bloodhell_events::{blast_session, report_death_command};
    let pvf = archive()?;
    let world = WorldMap::load(&pvf, 4)?;
    for (index, device, victim) in [(3216, 1006, 5002), (3216, 1007, 5002), (3204, 1023, 500)] {
        let fixture = crate::db::TestDatabase::new()?;
        let mut store = Store::open(
            &fixture.path,
            &crate::Resources::Files(
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client/Script.pvf"),
            ),
        )?;
        let mut session = blast_session(&mut store)?;
        let maps = store.maps.clone().unwrap();
        let mut entry = DungeonEntry::select(
            &pvf,
            &world,
            39,
            SelectDungeon {
                dungeon_index: 22,
                dungeon_difficulty: 0,
                mode: 0,
            },
        )?;
        entry.notify(
            &pvf,
            &maps,
            &Notification::DungeonInfo(DungeonInfo {
                dungeon_index: 22,
                dungeon_difficulty: 0,
                maze_index: 0,
                boss_position: [3, 0],
                seal_door_position: [0; 2],
            })
            .frame()?,
        )?;
        let layout = entry.layout().unwrap();
        let pos = layout
            .rooms
            .iter()
            .find(|r| r.maps.contains(&index))
            .unwrap()
            .position;
        let mut combat = Combat::default();
        let data = combat.prepare_room(&pvf, &entry, &maps, index, 1, pos, &store.database, 2)?;
        let uid = data
            .monsters
            .iter()
            .find(|m| m.monster_index == victim)
            .unwrap()
            .monster_unique_id;
        let next = layout.room(
            &pvf,
            &maps,
            entry.script(),
            StartMap {
                position: pos,
                map_random_seed: 2,
                dungeon_flags: combat.grade(),
                info: MapInfo::Create(data),
            },
        )?;
        let gate = next
            .gates
            .iter()
            .find(|g| g.destination.is_some_and(|p| p != [3, 0]))
            .unwrap();
        let dest = gate.destination.unwrap().map(|i| i as u8);
        let [x, y, w, h] = gate.area();
        let request = Frame {
            kind: 1,
            opcode: MOVE_MAP,
            body: MoveMap {
                position: dest,
                actor_position: [(x + w / 2) as u32, (y + h / 2) as u32],
                value_490033: 0,
                values_54: [0; 4],
                values_6c: [0; 4],
                random: 0,
            }
            .body(),
        };
        // 按 28 的原入口创建首房，再将已加载的指定图作为测试起点，保留全部 MAP 怪物和奖励规则。
        let (start, candidates) = &layout.starts[0];
        entry.notify(
            &pvf,
            &maps,
            &Notification::StartMap(StartMap {
                position: *start,
                map_random_seed: 0,
                dungeon_flags: 0,
                info: MapInfo::Create(MapCreateInfo {
                    map_index: candidates[0],
                    monsters: vec![],
                    items: vec![],
                    hell_enabled: 0,
                }),
            })
            .frame()?,
        )?;
        *entry.loading_room()? = next;
        entry.release_loading()?;
        let expected = LoadingValues::from_player(session.loading_data.as_ref().unwrap())?;
        let targets = combat
            .alive
            .keys()
            .copied()
            .filter(|&id| id != uid)
            .collect::<Vec<_>>();
        session.dungeon = Some(crate::dungeon::Instance {
            entry,
            combat,
            expected,
        });
        let dir = std::env::var_os("DNF_JUNGLE_TEST_DIR").map(std::path::PathBuf::from);
        let &[_, x, y, _] = maps.maps[&index]
            .map
            .passive_objects
            .iter()
            .find(|r| r[0] == device)
            .unwrap();
        let cmd = if let Some(dir) = &dir {
            DieMonster::parse(&std::fs::read(dir.join(format!("{device}.42")))?)?
        } else {
            DieMonster {
                uid,
                killer: u16::MAX,
                values: [0; 4],
                contributions: vec![],
                position: [x as u16, y as u16],
                random: 0,
            }
        };
        assert_eq!((cmd.uid, cmd.killer), (uid, u16::MAX));
        assert!(cmd.contributions.is_empty() && cmd.position != [0; 2]);
        for id in targets {
            let player = DieMonster {
                uid: id,
                killer: session.actor_id,
                ..cmd.clone()
            };
            assert_eq!(
                report_death_command(&mut session, &mut store, &player)?,
                [id]
            );
        }
        // 有效死亡坐标也不能覆盖错误来源、伪造贡献、无权限、未登记或重复上报。
        for invalid in [
            DieMonster {
                uid: u16::MAX,
                ..cmd.clone()
            },
            DieMonster {
                killer: 2,
                ..cmd.clone()
            },
            DieMonster {
                position: [u16::MAX; 2],
                ..cmd.clone()
            },
            DieMonster {
                position: [0; 2],
                ..cmd.clone()
            },
            DieMonster {
                contributions: vec![(dnf_protocol::peer::MAP_OBJECT_NETWORK, 1, 1, 1)],
                ..cmd.clone()
            },
            DieMonster {
                contributions: vec![(0x211, uid, 1, 1)],
                ..cmd.clone()
            },
        ] {
            assert!(report_death_command(&mut session, &mut store, &invalid)?.is_empty());
        }
        session
            .dungeon
            .as_mut()
            .unwrap()
            .combat
            .masters
            .insert(uid, 2);
        assert!(report_death_command(&mut session, &mut store, &cmd)?.is_empty());
        session
            .dungeon
            .as_mut()
            .unwrap()
            .combat
            .masters
            .remove(&uid);
        assert_eq!(
            session.play(&mut store, &request, &mut vec![])?,
            Some(vec![0, 0x14])
        );
        let mut out = vec![];
        let report = Frame {
            kind: 1,
            opcode: DIE_MONSTER,
            body: cmd.body()?,
        };
        assert!(session.play(&mut store, &report, &mut out)?.is_none());
        let replies = out
            .iter()
            .filter(|f| f.opcode == MONSTER_DIED)
            .collect::<Vec<_>>();
        assert_eq!(replies.len(), 1);
        assert_eq!(MonsterDied::parse(&replies[0].body)?.uid, uid);
        if let Some(dir) = dir {
            std::fs::write(dir.join(format!("{device}.38")), &replies[0].body)?;
        }
        let state = &session.dungeon.as_ref().unwrap().combat;
        assert!(!state.has_required_monsters());
        assert_eq!(
            state
                .retired
                .iter()
                .filter(|m| m.monster_unique_id == uid)
                .count(),
            1
        );
        assert!(report_death_command(&mut session, &mut store, &cmd)?.is_empty());
        let mut next_room = vec![];
        assert!(
            session
                .play(&mut store, &request, &mut next_room)?
                .is_none()
        );
        let frame = next_room
            .iter()
            .find(|f| f.opcode == START_MAP)
            .context("missing next 29")?;
        assert_eq!(StartMap::parse(&frame.body)?.position, dest);
        session.dungeon.as_mut().unwrap().entry.release_loading()?;
        assert!(report_death_command(&mut session, &mut store, &cmd)?.is_empty());
    }
    Ok(())
}

/// 使用真实奖励规则建房，经过通知 29 编解码后再核对每个特殊物件，覆盖固定池、等级池和箱中怪。
#[test]
fn jungle_bound_objects() -> Result<()> {
    let pvf = archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let world = WorldMap::load(&pvf, 4)?;
    let entry = DungeonEntry::select(
        &pvf,
        &world,
        31,
        SelectDungeon {
            dungeon_index: 22,
            dungeon_difficulty: 0,
            mode: 0,
        },
    )?;
    let pools = &entry.script().special_passive_object_item;
    assert_eq!(
        pools.iter().map(|p| p.value).collect::<Vec<_>>(),
        [-1, -1, 32, 31, -1]
    );
    assert_eq!(pools[4].items, [[6013, 5000]]);
    let mut rules = RewardRules::load(&pvf)?;
    let mut rng = StdRng::seed_from_u64(22);
    let mut drops = BTreeSet::new();
    let mut mobs = BTreeSet::new();
    let mut traps = BTreeSet::new();
    for map_index in (3201..=3252).chain([3255, 60009]) {
        let rows = &maps.maps[&map_index].map.dungeon;
        for seed in 0..128 {
            let mut data = MapCreateInfo {
                map_index,
                monsters: vec![],
                items: vec![],
                hell_enabled: 0,
            };
            let (mut uid, mut next) = (10000, 0);
            rules.buildings(&pvf, &entry, rows, &mut data, &mut uid, &mut next, &mut rng)?;
            let start = StartMap {
                position: [0, 0],
                map_random_seed: seed,
                dungeon_flags: 0,
                info: MapInfo::Create(data),
            };
            let decoded = StartMap::parse(&Notification::StartMap(start).frame()?.body)?;
            let contents = Contents::bind(&rows.special_passive_objects, &decoded, seed)?;
            assert_eq!(contents.len(), rows.special_passive_objects.len());
            let mut item_row = 0;
            for (row, (def, c)) in rows
                .special_passive_objects
                .iter()
                .zip(contents)
                .enumerate()
            {
                if let Some(t) = c.trap {
                    traps.insert(t);
                }
                for m in c.monsters {
                    assert_eq!(usize::from(m.box_index), row);
                    mobs.insert((m.monster_index, m.monster_level));
                }
                let pool = def.contents.iter().find_map(|action| match action {
                    SpecialObjectContent::Entry { kind, parameters } if kind == "[item]" => {
                        Some(parameters[0])
                    }
                    _ => None,
                });
                for item in c.items {
                    assert_eq!(item.script_line_num, item_row);
                    let group = pool.context("missing item declaration")?;
                    if group == 4 {
                        assert_eq!(item.item_index, 6013);
                    }
                    if item.item_index == 6013 {
                        assert_eq!(group, 4);
                    }
                    drops.insert(item.item_index);
                }
                if pool.is_some() {
                    item_row += 1;
                }
            }
        }
    }
    assert!(BTreeSet::from([1068, 1069, 1070, 1071, 1072, 6013]).is_subset(&drops));
    assert_eq!(mobs, BTreeSet::from([(500, 31), (50000, 30), (50000, 31)]));
    assert!(BTreeSet::from([(48020, 20), (48021, 1), (48021, 20)]).is_subset(&traps));
    Ok(())
}
