//! 直接以本地普通 MAP 校验房间、领主条件、掉落表与结算输入，键盘回放另见 Python。
use super::*;
use dnf_pvf::{
    Archive, KeyMaterial, appearance::numbered_paths, town::dungeon::BossRoomEntranceCondition,
};
use std::{collections::BTreeSet, path::Path};

/// 使用与正式服务相同的脚本，不依赖运行中的服务或玩家数据库。
fn archive() -> Result<Archive> {
    Archive::open(
        Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../dnf-client/Script.pvf"
        )),
        &KeyMaterial::default(),
    )
}

/// 在普通布局中检查每个候选的服务端分配，不把 AI 角色充作已经可击杀的 MOB 领主。
#[test]
fn ordinary_rooms() -> Result<()> {
    let pvf = archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let mut rewards = RewardRules::load(&pvf)?;
    let mut checked = BTreeSet::new();
    let mut apc_boss = BTreeSet::new();
    let mut layouts = 0;
    for id in numbered_paths(&pvf.read("worldmap/worldmap.lst")?)?.into_keys() {
        let world = WorldMap::load(&pvf, id.try_into()?)?;
        for d in world
            .visible_dungeons(&pvf, |_| false)?
            .into_iter()
            .filter(|d| d.normal_entry)
        {
            let request = SelectDungeon {
                dungeon_index: d.id.try_into()?,
                dungeon_difficulty: 0,
                mode: 0,
            };
            let level = d.minimum_required_level.try_into()?;
            let choose = || DungeonEntry::select(&pvf, &world, level, request.clone());
            let template = choose()?;
            for (i, maze) in template
                .script()
                .mazes
                .iter()
                .enumerate()
                .filter(|(_, m)| m.quest_connection.is_none())
            {
                for &[x, y] in &maze.boss_map {
                    layouts += 1;
                    let mut entry = choose()?;
                    let info = DungeonInfo {
                        dungeon_index: request.dungeon_index,
                        dungeon_difficulty: 0,
                        maze_index: i.try_into()?,
                        boss_position: [x.try_into()?, y.try_into()?],
                        seal_door_position: [0; 2],
                    };
                    entry.notify(&pvf, &maps, &Notification::DungeonInfo(info).frame()?)?;
                    let layout = entry.layout().unwrap();
                    let mut run = Combat::default();
                    let start = layout.starts[0].0;
                    run.plan_hunts(&entry, &maps, start)?;
                    if let Some(BossRoomEntranceCondition::HuntMonster(rules)) =
                        &entry.script().boss_room_entrance_condition
                    {
                        for &[id, count, _] in rules {
                            assert_eq!(
                                run.hunts.values().flatten().filter(|&&v| v == id).count(),
                                count as usize
                            );
                        }
                        assert!(
                            !run.hunts.contains_key(&start)
                                && !run.hunts.contains_key(&layout.info.boss_position)
                        );
                    }
                    for room in &layout.rooms {
                        for &map in &room.maps {
                            let data = &maps.maps[&map].map.dungeon;
                            let monsters = run.spawn(&entry, &maps, map, 1, room.position)?;
                            let required = run.hunts.get(&room.position).map_or(0, Vec::len);
                            assert_eq!(monsters.len(), data.monsters.len() + required);
                            if room.position == layout.info.boss_position && run.bosses.is_empty() {
                                assert!(
                                    data.ai_characters
                                        .iter()
                                        .any(|row| row.monster_type.kind == "[boss]")
                                );
                                apc_boss.insert(map);
                            }
                            for m in &monsters {
                                let row = data.placement(m.list_index).unwrap();
                                assert_eq!(row.index, i32::from(m.monster_index));
                                assert_eq!(
                                    run.alive.contains_key(&m.monster_unique_id),
                                    data.hostile(m.list_index)
                                );
                            }
                            if !checked.insert(map) {
                                continue;
                            }
                            let mut kills = [0; 4];
                            for m in run.alive.values() {
                                let row = data.placement(m.list_index).unwrap();
                                kills[usize::from(m.monster_type)] += 1;
                                rewards.experience(
                                    &entry,
                                    level,
                                    1,
                                    m.monster_level,
                                    Some(m),
                                    1,
                                )?;
                                rewards.drops(
                                    &pvf,
                                    m,
                                    entry.script().basis_level.unwrap(),
                                    row,
                                    1,
                                    &mut run.next_drop,
                                )?;
                            }
                            if !run.bosses.is_empty() {
                                rewards.settle(&entry, level, 1, 0, 0, kills)?;
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!((layouts, checked.len()), (69, 823));
    assert_eq!(apc_boss, BTreeSet::from([7027, 7028, 7029, 7030, 16009]));
    Ok(())
}

/// 使用真实 STK 分类和槽上限验证同一物品累计、满栏拒收和地面记录保留。
#[test]
fn pickup_stack() -> Result<()> {
    let pvf = archive()?;
    let db = rusqlite::Connection::open_in_memory()?;
    db.execute_batch("CREATE TABLE characters(character_id INTEGER PRIMARY KEY); INSERT INTO characters VALUES(1);")?;
    crate::player_store::schema(&db)?;
    let mut rules = RewardRules::load(&pvf)?;
    // 洛兰哥布林 [item] 中的材料。
    let index = 3015;
    assert!(rules.register(&pvf, index)?);
    let (first, last, limit) = rules.slots[&index];
    let mut run = Combat {
        rules: Some(rules),
        ..Default::default()
    };
    let mut updates = vec![];
    let seats = [Some((1, 1)), None, None, None];
    for uid in 1..=3 {
        run.ground.insert(
            uid,
            (
                [1, 0],
                GroundItem {
                    uid,
                    index,
                    additional: 1,
                    durability: 0,
                    enhance: 0,
                    value: 0,
                    owner: u16::MAX,
                },
            ),
        );
        assert_eq!(
            run.pickup(uid, [0, 1], 1, &db, seats, &mut updates)?
                .unwrap_err(),
            0x15
        );
        if uid < 3 {
            assert!(
                run.pickup(uid, [1, 0], 1, &db, seats, &mut updates)?
                    .is_ok()
            );
            assert_eq!(
                run.pickup(uid, [1, 0], 1, &db, seats, &mut updates)?
                    .unwrap_err(),
                0x15
            );
        }
    }
    let row: (u16, u32) = db.query_row("SELECT slot,additional FROM character_items", [], |r| {
        Ok((r.get(0)?, r.get(1)?))
    })?;
    assert_eq!(row, (first, 2));
    for slot in first..=last {
        db.execute("INSERT OR REPLACE INTO character_items(character_id,space,slot,item_id,additional) VALUES(1,0,?1,?2,?3)",rusqlite::params![slot,index,limit])?;
    }
    assert_eq!(
        run.pickup(3, [1, 0], 1, &db, seats, &mut updates)?
            .unwrap_err(),
        4
    );
    assert!(run.ground.contains_key(&3));
    assert_eq!(updates.len(), 2);
    Ok(())
}

/// 第二席空缺，第三席拾取。最后一席余额达到上限时整笔回滚，重试仍能拾取同一地面 UID。
#[test]
fn review_party_gold() -> Result<()> {
    let db = rusqlite::Connection::open_in_memory()?;
    db.execute_batch(
        "CREATE TABLE characters(character_id INTEGER PRIMARY KEY);
        INSERT INTO characters VALUES(1),(3),(4);",
    )?;
    crate::player_store::schema(&db)?;
    db.execute_batch(
        "INSERT INTO character_progress(character_id,gold) VALUES(1,100),(3,200),(4,2147483647);",
    )?;
    let balance = |id: i64| {
        db.query_row(
            "SELECT gold FROM character_progress WHERE character_id=?1",
            [id],
            |row| row.get::<_, u32>(0),
        )
    };
    let mut run = Combat {
        rules: Some(RewardRules::load(&archive()?)?),
        ..Default::default()
    };
    let seats = [Some((11, 1)), None, Some((33, 3)), Some((44, 4))];
    let item = GroundItem {
        uid: 7,
        index: 0,
        additional: 11,
        durability: 0,
        enhance: 0,
        value: 0,
        owner: u16::MAX,
    };
    run.ground.insert(7, ([0, 0], item));
    let mut updates = vec![];
    assert_eq!(
        run.pickup(7, [0, 0], 33, &db, seats, &mut updates)?
            .unwrap_err(),
        0x15
    );
    assert!(updates.is_empty() && run.ground.contains_key(&7));
    assert_eq!(
        [balance(1)?, balance(3)?, balance(4)?],
        [100, 200, i32::MAX as u32]
    );
    db.execute(
        "UPDATE character_progress SET gold=300 WHERE character_id=4",
        [],
    )?;
    let picked = run
        .pickup(7, [0, 0], 33, &db, seats, &mut updates)?
        .unwrap();
    assert_eq!(picked.opcode, ITEM_PICKED);
    assert_eq!(
        picked.body,
        [
            7, 0, 33, 0, 1, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 5, 0, 0, 0, 0, 1, 3, 0, 0, 0, 0, 0, 0,
            0, 0
        ]
    );
    assert_eq!([balance(1)?, balance(3)?, balance(4)?], [103, 205, 303]);
    assert_eq!(updates.len(), 3);
    for ((actor, frame), (expected, gold)) in
        updates.iter().zip([(11, 103u32), (33, 205), (44, 303)])
    {
        assert_eq!(*actor, expected);
        assert_eq!(frame.opcode, dnf_protocol::inventory::UPDATE_ITEM_LIST);
        assert_eq!(frame.body[9..13], gold.to_le_bytes());
    }
    assert!(
        run.pickup(7, [0, 0], 33, &db, seats, &mut updates)?
            .is_err()
    );
    assert_eq!(updates.len(), 3);
    Ok(())
}

/// 参考服对非零比例设最低一经验，满级覆盖所有分项，组队拆分项不再累加。
#[test]
fn review_clear_bonuses() -> Result<()> {
    for (level, base, members, avatar, channel, total) in [
        (1, 3, 1, 1, 1, 5),
        (1, 120, 2, 6, 12, 138),
        (
            dnf_game::character::experience::CHARACTER_LEVEL_LIMIT,
            0,
            2,
            0,
            0,
            0,
        ),
    ] {
        let mut settlement = super::super::rewards::Settlement {
            result: vec![],
            gold: 0,
            reward: ClearReward {
                base,
                party: base / 2,
                ..Default::default()
            },
        };
        settlement.apply_bonuses(level, 10, true, members);
        let reward = ClearReward::parse(&settlement.reward.body()?)?;
        assert_eq!(
            (reward.avatar, reward.channel, reward.total()?),
            (avatar, channel, total)
        );
    }
    Ok(())
}
