//! 直接以本地普通 MAP 校验房间、领主条件、掉落表与结算输入，键盘回放另见 Python。
use super::*;
use dnf_pvf::{
    Archive, KeyMaterial, appearance::numbered_paths, town::dungeon::BossRoomEntranceCondition,
};
use std::{collections::BTreeSet, path::Path};

#[path = "tests/bloodhell_events_test.rs"]
mod bloodhell_events;
#[path = "tests/daily_items_test.rs"]
mod daily_items;
#[path = "tests/tower_consumables_test.rs"]
mod tower_consumables;
#[path = "tests/fortress_test.rs"]
mod fortress;
#[path = "tests/vehemos_objects_test.rs"]
mod vehemos_objects;
#[path = "tests/jungle_objects_test.rs"]
mod jungle_objects;
#[path = "tests/purgatory_test.rs"]
mod purgatory;
#[path = "tests/gbl_test.rs"]
mod gbl;
#[path = "tests/hameln_test.rs"]
mod hameln;
#[path = "tests/spine_test.rs"]
mod spine;
#[path = "tests/antberr_test.rs"]
mod antberr;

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

/// 以原教学和普通 DGN 核对未团灭、离场团灭、复活重开及恰好到期时的付款资格。
#[test]
fn revival_deadline_and_party_seats() -> Result<()> {
    use std::time::Duration;
    let pvf = archive()?;
    let world = WorldMap::load(&pvf, 1)?;
    let standard = DungeonEntry::select(&pvf, &world, 60, SelectDungeon {
        dungeon_index: 1, dungeon_difficulty: 0, mode: 0,
    })?;
    for entry in [standard, DungeonEntry::tutorial(&pvf, 1)?] {
        let now = Instant::now();
        let seats = [Some(11), None, Some(13), None];
        let remaining = [None, None, Some(13), None];
        let mut state = Combat::default();
        state.dead.insert(13);
        assert_eq!(state.death_settlement(&entry, seats, now), None);
        assert!(state.revivable(13, now + Duration::from_secs(60)));
        let deadline = now + Duration::from_secs(10);
        assert_eq!(state.death_settlement(&entry, remaining, now), Some(deadline));
        assert_eq!(state.death_settlement(&entry, remaining, deadline), Some(deadline));
        assert!(state.revivable(13, deadline - Duration::from_millis(1)));
        assert!(!state.revivable(13, deadline));
        state.revive(13, 13);
        assert!(state.revival_deadline.is_none());
        assert!(!state.revivable(13, now));
        state.dead.insert(13);
        let next = state.death_settlement(&entry, remaining, deadline);
        assert_eq!(next, Some(deadline + Duration::from_secs(10)));
        assert!(state.allowed(&entry, 13));
        state.clear = Some((0, 1));
        assert!(!state.revivable(13, deadline));
        assert_eq!(state.death_settlement(&entry, remaining, deadline), None);
    }
    Ok(())
}

/// 两名队员的神圣祝福独立计时。首个复活不动币数，同一时刻过期的另一项恢复普通死亡。
#[test]
fn holy_blessing_team() -> Result<()> {
    let pvf = archive()?;
    let world = WorldMap::load(&pvf, 5)?;
    let entry = DungeonEntry::select(&pvf, &world, 60, SelectDungeon {
        dungeon_index: 1502, dungeon_difficulty: 0, mode: 0,
    })?;
    let seats = [Some(11), Some(12), None, None];
    let mut combat = Combat::default();
    let now = Instant::now();
    let end = now + std::time::Duration::from_millis(1);
    combat.holy_blessings = [(11, end), (12, end)].into();
    let mut frames = vec![];
    for (actor, at) in [(11, now), (12, end), (11, end)] {
        assert!(combat.dead.insert(actor));
        combat.resolve_death(&entry, seats, actor, at, &mut frames);
        assert_eq!(combat.dead.contains(&actor), at == end);
        assert_eq!(combat.revival_deadline.is_some(), combat.dead.len() == 2);
    }
    assert!(combat.holy_blessings.is_empty() && combat.coins_by_actor.is_empty());
    assert_eq!(combat.revivals, 0);
    assert!(frames.iter().all(|f| f.kind == 0 && f.opcode == CHANGE_CHARAC_LIVE));
    assert_eq!(frames.iter().map(|f| &f.body[..]).collect::<Vec<_>>(),
        [[11, 0, 0], [11, 0, 2], [12, 0, 0], [11, 0, 0]]);
    let outbox = crate::town_presence::Outbox::default();
    let until = Instant::now();
    outbox.schedule_revival_timeout(until);
    assert_eq!(outbox.due_revival_timeout(), Some(until));
    assert_eq!(outbox.due_revival_timeout(), None);
    combat.holy_blessings.insert(12, until);
    assert!(combat.expire_holy_blessing(11, until).is_none());
    assert!(combat.expire_holy_blessing(12, now).is_none());
    let timeout = combat.expire_holy_blessing(12, until).unwrap();
    assert_eq!((timeout.kind, timeout.opcode, timeout.body.len()), (0, 241, 0));
    assert!(combat.expire_holy_blessing(12, until).is_none());
    Ok(())
}

/// 使用诺伊佩拉原 DGN 验证公共事件分配、活动开关、追加身份和客户端普通行加载。
#[test]
fn noirpera_event_monsters() -> Result<()> {
    use dnf_game::dungeon::event_monsters::EventMonsterRules;
    use dnf_pvf::town::dungeon::EventMonster;
    let mut disconnected = dnf_pvf::town::dungeon::MazeInfo {
        size: [3, 2], greed: vec![2, 0, 1, 0, 4, 0], ..Default::default()
    };
    assert_eq!(dnf_game::dungeon::event_monsters::rooms(&disconnected)?, [[0, 0], [2, 0], [1, 1]]);
    disconnected.greed.pop();
    assert!(dnf_game::dungeon::event_monsters::rooms(&disconnected)?.is_empty());
    let pvf = archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let world = WorldMap::load(&pvf, 5)?;
    let mut entry = DungeonEntry::select(&pvf, &world, 60, SelectDungeon {
        dungeon_index: 1502, dungeon_difficulty: 0, mode: 0,
    })?;
    let info = DungeonInfo { dungeon_index: 1502, dungeon_difficulty: 0, maze_index: 0,
        boss_position: [4, 0], seal_door_position: [0, 0] };
    entry.notify(&pvf, &maps, &Notification::DungeonInfo(info).frame()?)?;
    let rules = EventMonsterRules::read(entry.script().event_monster.as_ref().unwrap())?;
    assert_eq!((rules.attempts, rules.chance, rules.total_weight), (1, 6000, 300));
    assert_eq!((rules.rows[0].monster, rules.rows[0].random_drops, rules.rows[0].specific_drops), (61728, 80, 1));
    assert!(rules.plan(&[[0, 0]], |_| 6000).is_empty());
    let duplicate = EventMonsterRules::read(&EventMonster { header: [3, 10000], entries: vec![[61728, 1, 300, 80, 1]] })?;
    assert_eq!(duplicate.plan(&[[0, 0]], |_| 0).len(), 1);
    for header in [[0, 10000], [1, 0]] {
        let disabled = EventMonsterRules::read(&EventMonster {
            header, entries: vec![[61728, 1, 300, 80, 1]],
        })?;
        assert!(disabled.plan(&[[0, 0]], |_| panic!("无效计划不得抽取")).is_empty());
    }
    let fixture = crate::db::TestDatabase::new()?;
    let db = fixture.connect(&[])?;
    assert!(!event_monsters::enabled(&db)?);
    db.execute("INSERT INTO dnf_event_log(event_type,start_time,end_time) VALUES(36,UNIX_TIMESTAMP()+100,0)", [])?;
    assert!(!event_monsters::enabled(&db)?);
    db.execute("UPDATE dnf_event_log SET start_time=0,end_time=1", [])?;
    assert!(!event_monsters::enabled(&db)?);
    let mut inactive = Combat::default();
    inactive.plan_event_monsters(&pvf, &entry, &db, |_| panic!("未开活动不得抽取"))?;
    assert!(inactive.event_monster_plan_known && inactive.event_monster_plan.is_empty());
    db.execute("UPDATE dnf_event_log SET end_time=0", [])?;
    assert!(event_monsters::enabled(&db)?);
    let mut initial = Combat::default();
    assert_eq!(initial.prepare_room(&pvf, &entry, &maps, 7101, 1, [0, 0], &db, 0)?.monsters.len(), 8);
    assert!(initial.event_monster_plan_known && initial.event_monster_plan.is_empty());
    let mut combat = Combat::default();
    combat.plan_event_monsters(&pvf, &entry, &db, |_| 0)?;
    // 本次挑战已经锁定，后续过门不再依赖活动表，空计划同样有效。
    // 用同名且不含活动字段的临时表遮蔽原表，重读活动会得到 SQL 错误。
    db.execute_batch("CREATE TEMPORARY TABLE dnf_event_log(unused INT)")?;
    inactive.plan_event_monsters(&pvf, &entry, &db, |_| panic!("空计划不得重抽"))?;
    assert!(inactive.event_monster_plan.is_empty());
    combat.plan_event_monsters(&pvf, &entry, &db, |_| panic!("已锁定计划不得重抽"))?;
    let mut empty = MapCreateInfo { map_index: 7101, monsters: vec![], items: vec![], hell_enabled: 0 };
    combat.append_event_monsters(&entry, [0, 0], &mut empty, |_| panic!("空房不得抽取"))?;
    assert!(empty.monsters.is_empty() && combat.next_uid.is_none());
    assert_eq!(combat.event_monster_plan.keys().copied().collect::<Vec<_>>(), [[0, 0]]);
    let data = combat.prepare_room(&pvf, &entry, &maps, 7101, 1, [0, 0], &db, 0)?;
    assert_eq!(data.monsters.len(), 9);
    let event = data.monsters.last().unwrap();
    assert_eq!((event.monster_index, event.monster_level, event.monster_type), (61728, 58, 0));
    assert_eq!(combat.event_monster_drops[&event.monster_unique_id], [80, 1]);
    assert_ne!(event.monster_unique_id, data.monsters[0].monster_unique_id);
    entry.notify(&pvf, &maps, &Notification::StartMap(StartMap { position: [0, 0], map_random_seed: 0,
        dungeon_flags: 0, info: MapInfo::Create(data) }).frame()?)?;
    let battle = dnf_game::dungeon::battle::Battle::load(&pvf, &maps, entry.room().unwrap(), false, 0)?;
    assert_eq!(battle.monsters.len(), 9);
    combat.alive.retain(|uid, _| combat.event_monster_drops.contains_key(uid));
    assert!(combat.has_required_monsters());
    combat.alive.clear();
    assert!(!combat.has_required_monsters());
    Ok(())
}

/// 悬空城付票由 28 安装封印，随机深渊要等 29。活动 36 只投第一类，另验第二类原位置收包。
#[test]
fn floating_castle_event_and_seal() -> Result<()> {
    let pvf = archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let world = [3, 4].into_iter().map(|id| WorldMap::load(&pvf, id))
        .collect::<Result<Vec<_>>>()?.into_iter()
        .find(|w| w.dungeons.iter().any(|r| r[0] == 17)).context("missing gate")?;
    let fixture = crate::db::TestDatabase::new()?;
    let db = fixture.connect(&[])?;
    for (mode, random) in [(0, false), (0, true), (1, false)] {
        let mut entry = DungeonEntry::select(&pvf, &world, 60, SelectDungeon {
            dungeon_index: 17, dungeon_difficulty: 0, mode,
        })?;
        let script = entry.script();
        assert_eq!(script.hit_count, [50; 4]);
        assert_eq!(script.seal_door_appear_rate, 10);
        assert_eq!(script.seal(0), Some(([0, 5], 60007)));
        let second = script.event_monster2.as_ref().unwrap();
        assert_eq!(second.header, [1, 7000]);
        assert_eq!(second.entries, [[61459, 1, 300, 1, 1]]);
        let info = DungeonInfo { dungeon_index: 17, dungeon_difficulty: 0, maze_index: 0,
            boss_position: [0, 0], seal_door_position: [0, 5] };
        entry.notify(&pvf, &maps, &Notification::DungeonInfo(info).frame()?)?;
        let cell = |entry: &DungeonEntry| entry.layout().unwrap().rooms.iter()
            .find(|r|r.position == [0, 5]).unwrap().maps.clone();
        assert_eq!(cell(&entry), [if mode == 1 {60007} else {4604}]);
        let mut combat = Combat::default();
        if mode == 0 && !random {
            combat.plan_event_monsters(&pvf, &entry, &db, |_| panic!("未开启活动"))?;
            assert!(combat.event_monster_plan.is_empty());
            db.execute("INSERT INTO dnf_event_log(event_type,start_time,end_time) VALUES(36,0,0)", [])?;
            let mut active = Combat::default();
            active.plan_event_monsters(&pvf, &entry, &db, |_| 0)?;
            assert_eq!(active.event_monster_plan.len(), 1);
            assert_eq!(active.event_monster_plan.values().next().unwrap().monster, 61727);
        }
        if mode == 1 || random {combat.plan_hell(&pvf, &entry, &maps, 0, mode == 1, 100)?;}
        let mut data = combat.prepare_room(&pvf, &entry, &maps, 4601, 2, [0, 8], &db, 0)?;
        let count = data.monsters.len();
        if mode == 0 && !random {
            // 仅模拟收到通知，活动表不产生此行。
            let mut row = data.monsters[0].clone();
            row.list_index = 100;
            row.monster_unique_id = 20000;
            row.monster_index = 61459;
            row.monster_level = 27;
            row.monster_type = 0;
            data.monsters.push(row);
        }
        let start = StartMap {position:[0, 8],map_random_seed:0,dungeon_flags:combat.grade(),info:MapInfo::Create(data)};
        entry.notify(&pvf, &maps, &Notification::StartMap(start).frame()?)?;
        assert_eq!(cell(&entry), [if mode == 1 || random {60007} else {4604}]);
        if mode == 0 && !random {
            let b = dnf_game::dungeon::battle::Battle::load(&pvf, &maps, entry.room().unwrap(), false, 0)?;
            assert_eq!(b.monsters.len(), count + 1);
            assert_eq!(b.monsters[count].info.monster_index, 61459);
            assert_eq!(b.monsters[count].position(), [945, 285, 0]);
        }
    }
    Ok(())
}

/// 城主宫殿两套迷宫、领主等级、活动计划和 28/29 的封印图替换。
#[test]
fn palace_layout_and_seal() -> Result<()> {
    let pvf = archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let world = WorldMap::load(&pvf, 3)?;
    let fixture = crate::db::TestDatabase::new()?;
    let db = fixture.connect(&[])?;
    for (maze_index, mode, random) in [(0,0,false), (0,1,false), (0,0,true), (1,0,false)] {
        let mut entry = DungeonEntry::select(&pvf, &world, 60, SelectDungeon {
            dungeon_index: 15, dungeon_difficulty: 2, mode,
        })?;
        let script = entry.script();
        assert_eq!(script.mazes.len(), 2);
        assert_eq!(script.mazes[1].quest_connection, Some((0,4312,Some(2))));
        assert_eq!(script.mazes[1].escape_hell, Some(1));
        assert_eq!(script.hit_count,[50;4]);
        assert_eq!(script.seal_door_appear_rate,10);
        assert_eq!(script.seal(maze_index as usize),Some(([1,2],60005)));
        assert_eq!(script.event_monster2.as_ref().unwrap().header,[2,7000]);
        let info = DungeonInfo { dungeon_index:15, dungeon_difficulty:2, maze_index,
            boss_position:[1,0],seal_door_position:[1,2] };
        entry.notify(&pvf,&maps,&Notification::DungeonInfo(info).frame()?)?;
        let cell = |entry:&DungeonEntry,position| entry.layout().unwrap().rooms.iter()
            .find(|r|r.position==position).unwrap().maps.clone();
        assert_eq!(cell(&entry,[1,2]),[if mode==1 {60005} else {2410}]);
        assert_eq!(cell(&entry,[1,0]),[2408]);
        let mut combat=Combat::default();
        if mode==1 || random {combat.plan_hell(&pvf,&entry,&maps,0,mode==1,100)?;}
        if maze_index==0 && mode==0 && !random {
            combat.plan_event_monsters(&pvf,&entry,&db,|_|panic!("活动尚未开启"))?;
            assert!(combat.event_monster_plan.is_empty());
            db.execute("INSERT INTO dnf_event_log(event_type,start_time,end_time) VALUES(36,0,0)",[])?;
            let mut active=Combat::default();
            active.plan_event_monsters(&pvf,&entry,&db,|_|0)?;
            assert!(!active.event_monster_plan.is_empty());
            assert!(active.event_monster_plan.values().all(|r|r.monster==61727));
        }
        let (position,ids)=entry.layout().unwrap().starts.first().unwrap();
        let position=*position;
        assert_eq!(position[1],5);
        assert_eq!(position[0]==1,maze_index==1);
        let data=combat.prepare_room(&pvf,&entry,&maps,ids[0],2,position,&db,0)?;
        let start=StartMap{position,map_random_seed:0,dungeon_flags:combat.grade(),info:MapInfo::Create(data)};
        entry.notify(&pvf,&maps,&Notification::StartMap(start).frame()?)?;
        assert_eq!(cell(&entry,[1,2]),[if mode==1 || random {60005} else {2410}]);
        let data=combat.prepare_room(&pvf,&entry,&maps,2408,2,[1,0],&db,0)?;
        let boss=data.monsters.iter().find(|m|m.monster_index==3000).unwrap();
        assert_eq!((boss.list_index,boss.monster_level,boss.monster_type),(4,30,3));
    }
    Ok(())
}

/// 4312 的 [clear map] 要求 202 随行至 2408。逐门交接同一 APC，核对服务端身份与通关条件。
#[test]
fn palace_escort() -> Result<()> {
    use dnf_game::dungeon::battle::Battle;
    use dnf_pvf::quest::{Objective, Quest};
    let pvf = archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let world = WorldMap::load(&pvf, 3)?;
    let quests = Quest::catalog(&pvf)?;
    assert!(matches!(quests[&4312].objective, Objective::ClearMap { map: 2408, escort: Some(202) }));
    let mut entry = DungeonEntry::select(&pvf, &world, 60, SelectDungeon {
        dungeon_index: 15, dungeon_difficulty: 2, mode: 0,
    })?;
    let info = DungeonInfo {
        dungeon_index: 15, dungeon_difficulty: 2, maze_index: 1,
        boss_position: [1, 0], seal_door_position: [0, 0],
    };
    entry.notify(&pvf, &maps, &Notification::DungeonInfo(info).frame()?)?;
    let layout = entry.layout().unwrap();
    let (start, ids) = &layout.starts[0];
    assert_eq!((*start, ids.as_slice()), ([1, 5], &[2421][..]));
    let mut paths = BTreeMap::from([(*start, vec![(*start, ids[0])])]);
    let mut queue = std::collections::VecDeque::from([*start]);
    while let Some(pos) = queue.pop_front() {
        let cell = layout.rooms.iter().find(|r| r.position == pos).unwrap();
        for &next in &cell.exits {
            if paths.contains_key(&next) {
                continue;
            }
            let mut path = paths[&pos].clone();
            let room = layout.rooms.iter().find(|r| r.position == next).unwrap();
            path.push((next, room.maps[0]));
            paths.insert(next, path);
            queue.push_back(next);
        }
    }
    let mut combat = Combat::default();
    let mut previous: Option<([u8; 2], Battle)> = None;
    let mut escort = None;
    for (step, &(position, map_index)) in paths[&[1, 0]].iter().enumerate() {
        let monsters = combat.spawn(&entry, &maps, map_index, 1, position)?;
        let start = StartMap {
            position, map_random_seed: 0, dungeon_flags: combat.grade(),
            info: MapInfo::Create(MapCreateInfo { map_index, monsters, items: vec![], hell_enabled: 0 }),
        };
        entry.notify(&pvf, &maps, &Notification::StartMap(start).frame()?)?;
        entry.release_loading()?;
        let room = entry.room().unwrap();
        let now = step as i32 * 1000;
        let mut battle = Battle::load(&pvf, &maps, room, false, now)?;
        if let Some((origin, mut old)) = previous.take() {
            let gate = room.gates.iter().find(|g| g.destination == Some(origin.map(i32::from))).unwrap();
            battle.enter_from(&old, now);
            assert!(battle.apcs.is_empty());
            battle.transfer_apcs(&mut old, &mut Default::default(), room, gate, &[[0x111, 11]], now)?;
        } else {
            battle.install_control(11, None, now);
            let apc = &mut battle.apcs[0];
            assert_eq!(apc.player.runtime.position(), [954, 300, 0]);
            assert_eq!((apc.info.monster_index, apc.info.monster_level), (202, 84));
            apc.player.runtime.hp.value -= 1;
            escort = Some((apc.identity(), apc.player.runtime.hp.value));
        }
        assert_eq!(battle.apcs.len(), 1);
        let apc = &battle.apcs[0];
        assert_eq!(apc.team, 0);
        assert_eq!(Some((apc.identity(), apc.player.runtime.hp.value)), escort);
        assert!(combat.companions.contains(&apc.identity()[1]));
        assert!(!combat.alive.contains_key(&apc.identity()[1]));
        for m in &mut battle.monsters {
            m.confirm_death()?;
        }
        assert!(battle.open());
        combat.alive.clear();
        previous = Some((position, battle));
    }
    let mut frames = vec![];
    combat.finish(&entry, &mut frames, 1);
    assert!(frames.is_empty());
    assert_eq!(combat.bosses.len(), 1);
    *combat.bosses.values_mut().next().unwrap() = true;
    combat.finish(&entry, &mut frames, 1);
    combat.finish(&entry, &mut frames, 1);
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0].opcode, DUNGEON_CLEAR);
    Ok(())
}

/// 神殿外围三种领主位置各从两个起点走实际通道。两种检查顺序都只允许一次通知 31。
#[test]
fn temple_bosses_and_events() -> Result<()> {
    let pvf = archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let world = WorldMap::load(&pvf, 4)?;
    let fixture = crate::db::TestDatabase::new()?;
    let db = fixture.connect(&[])?;
    let rooms = [([2, 0], 3023), ([5, 2], 3022), ([5, 0], 3024)];
    for (boss_position, boss, mode) in rooms.into_iter()
        .flat_map(|(pos, map)| [0, 1].map(|mode| (pos, map, mode)))
    {
        let mut entry = DungeonEntry::select(&pvf, &world, 60, SelectDungeon {
            dungeon_index:21, dungeon_difficulty:2, mode,
        })?;
        let script=entry.script();
        assert_eq!(script.hit_count,[50;4]);
        assert_eq!(script.seal_door_appear_rate,5);
        assert_eq!(script.seal(0),Some(([4,2],60008)));
        assert_eq!(script.event_monster.as_ref().unwrap().header,[2,8000]);
        assert_eq!(script.event_monster2.as_ref().unwrap().header,[2,6000]);
        let info=DungeonInfo{dungeon_index:21,dungeon_difficulty:2,maze_index:0,
            boss_position,seal_door_position:[4,2]};
        entry.notify(&pvf,&maps,&Notification::DungeonInfo(info).frame()?)?;
        let mut combat=Combat::default();
        if mode==1 {combat.plan_hell(&pvf,&entry,&maps,0,true,100)?;}
        combat.plan_event_monsters(&pvf,&entry,&db,|_|panic!("未开启活动"))?;
        assert!(combat.event_monster_plan.is_empty());
        db.execute("INSERT INTO dnf_event_log(event_type,start_time,end_time) VALUES(36,0,0)",[])?;
        let mut events=Combat::default();
        events.plan_event_monsters(&pvf,&entry,&db,|_|0)?;
        assert!(!events.event_monster_plan.is_empty());
        assert!(events.event_monster_plan.values().all(|r|r.monster==61727));
        db.execute("DELETE FROM dnf_event_log",[])?;
        let layout=entry.layout().unwrap();
        assert_eq!(layout.quest_rooms.iter().find(|r|r.quest==23).unwrap().map,3025);
        assert_eq!(layout.starts.len(), 2);
        let (start, start_maps) = &layout.starts[usize::from(mode)];
        let (start, start_map) = (*start, start_maps[0]);
        let mut paths=BTreeMap::from([(start,vec![start])]);
        let mut queue=std::collections::VecDeque::from([start]);
        while let Some(pos)=queue.pop_front() {
            let cell=layout.rooms.iter().find(|r|r.position==pos).unwrap();
            for next in &cell.exits {
                if paths.contains_key(next) {continue}
                let mut path=paths[&pos].clone();
                path.push(*next);
                paths.insert(*next,path);
                queue.push_back(*next);
            }
        }
        for &pos in &paths[&boss_position] {
            let layout=entry.layout().unwrap();
            let map=if pos==start {start_map}
                else {layout.rooms.iter().find(|r|r.position==pos).unwrap().maps[0]};
            let data=combat.prepare_room(&pvf,&entry,&maps,map,2,pos,&db,0)?;
            let start=StartMap{position:pos,map_random_seed:0,dungeon_flags:combat.grade(),info:MapInfo::Create(data)};
            entry.notify(&pvf,&maps,&Notification::StartMap(start).frame()?)?;
            entry.release_loading()?;
            if pos!=boss_position {combat.alive.clear();}
        }
        assert_eq!(entry.room().unwrap().map_index,boss);
        let ids=combat.bosses.keys().copied().collect::<Vec<_>>();
        let mut monsters=ids.iter().map(|id|{
            let m=&combat.alive[id];
            (m.monster_index,m.monster_level,m.monster_type)
        }).collect::<Vec<_>>();
        monsters.sort();
        assert_eq!(monsters,[(265,32,3),(266,32,3)]);
        let mut frames=vec![];
        let first=usize::from(mode);
        combat.bosses.insert(ids[first],true);
        if mode==0 {combat.alive.clear();}
        combat.finish(&entry,&mut frames,2);
        assert!(frames.is_empty());
        combat.bosses.insert(ids[1-first],true);
        combat.finish(&entry,&mut frames,2);
        assert_eq!(frames.len(),usize::from(mode==0));
        combat.alive.clear();
        combat.finish(&entry,&mut frames,2);
        assert_eq!(frames.len(),1);
        assert_eq!(frames[0].opcode,DUNGEON_CLEAR);
        assert!(frames[0].body.is_empty());
    }
    Ok(())
}

/// 全量检查封印门难度、怪物组权重两端和通知 29 的延迟成员。
#[test]
fn breakable_sealed_maps() -> Result<()> {
    use dnf_pvf::town::{dungeon_map::SpecialObjectContent, hellparty::HellParty};
    let pvf = archive()?;
    let fixture = crate::db::TestDatabase::new()?;
    let db = fixture.connect(&[])?;
    let maps = MapCatalog::load(&pvf)?;
    let rules = HellParty::load(&pvf)?;
    assert_eq!(rules.groups.len(), 87);
    let base = rules.initial();
    assert!(rules.selected(base, &[47, 55], 50, 1));
    assert!(!rules.selected(base, &[46, 55], 50, 1));
    assert!(!rules.selected(base, &[55, 56], 50, 1));
    assert!(!rules.selected(base, &[55], 50, 0));
    assert!(!rules.selected(base, &[54, 55], 50, 2));
    assert_eq!(rules.grown(base, 2, 0, 10, false), 6.);
    assert_eq!(rules.grown(base, 2, 0, 11, false), 3.5);
    assert_eq!(rules.grown(base, 2, 0, 20, false), 2.);
    assert_eq!(rules.grown(base, 4, 3, 0, true), 11.);
    assert_eq!(rules.percent(rules.grown(69., 4, 3, 0, true)), 100);
    assert_eq!((rules.reduced(70.), rules.reduced(2.)), (21., 1.));
    assert_eq!(
        (
            rules.choose(true, 40)?,
            rules.choose(true, 41)?,
            rules.choose(false, 31)?
        ),
        (1, 2, 3)
    );
    let mobs = numbered_paths(&pvf.read("monster/monster.lst")?)?;
    let apcs = numbered_paths(&pvf.read("aicharacter/aicharacter.lst")?)?;
    let mut total = 0;
    let mut missing = vec![];
    for (&id, map) in &maps.maps {
        for row in &map.map.dungeon.special_passive_objects {
            for c in &row.contents {
                let SpecialObjectContent::HellParty(v) = c else {
                    continue;
                };
                total += 1;
                for &[group, weight, _] in v {
                    if weight <= 0 {
                        continue;
                    }
                    for &(member, apc) in &rules.groups[&(group as u16)].members {
                        let templates = if apc { &apcs } else { &mobs };
                        assert!(
                            templates.contains_key(&u32::from(member)),
                            "missing member {member} MAP {id} group {group}"
                        );
                    }
                }
                for grade in 1..=3 {
                    if !v
                        .iter()
                        .any(|r| rules.groups[&(r[0] as u16)].grade == grade)
                    {
                        missing.push((id, grade));
                        continue;
                    }
                    let a = rules.waves(grade, v, |_| 1)?;
                    let b = rules.waves(grade, v, |n| n)?;
                    assert_eq!(a.len(), b.len());
                    assert!(
                        a.iter().chain(&b).all(|(wave, g)| *wave > 0
                            && g.grade == grade
                            && !g.members.is_empty())
                    );
                }
            }
        }
    }
    eprintln!("sealed maps {total}, missing {missing:?}");
    assert_eq!((total, missing.as_slice()), (43, &[(60004, 1)][..]));
    let equipment = dnf_pvf::equipment::Catalog::load_runtime(&pvf)?;
    let mut checked = BTreeSet::new();
    let mut seals = BTreeSet::new();
    for key in numbered_paths(&pvf.read("worldmap/worldmap.lst")?)?.into_keys() {
        let world = WorldMap::load(&pvf, key.try_into()?)?;
        if world.hell_dungeon != Some(1) {
            continue;
        }
        for [id, _] in &world.dungeons {
            let request = SelectDungeon {
                dungeon_index: (*id).try_into()?,
                dungeon_difficulty: 0,
                mode: 1,
            };
            let Ok(catalog) = DungeonEntry::select(&pvf, &world, 60, request.clone()) else {
                continue;
            };
            for (index, maze) in catalog.script().mazes.iter().enumerate() {
                if maze.quest_connection.is_some_and(|v| v.0 != -1) || !checked.insert((*id, index))
                {
                    continue;
                }
                let (position, map) = catalog
                    .script()
                    .seal(index)
                    .with_context(|| format!("missing seal {id}/{index}"))?;
                seals.insert(map);
                let mut entry = DungeonEntry::select(&pvf, &world, 60, request.clone())?;
                let info = DungeonInfo {
                    dungeon_index: request.dungeon_index,
                    dungeon_difficulty: 0,
                    maze_index: index.try_into()?,
                    boss_position: maze.boss_map[0].map(|x| x as u8),
                    seal_door_position: position,
                };
                entry
                    .notify(&pvf, &maps, &Notification::DungeonInfo(info).frame()?)
                    .with_context(|| format!("seal layout {id}/{index}"))?;
                for (roll, paid) in [(100, true), (1, true), (100, false)] {
                    let mut run = Combat::default();
                    let plan = run.plan_hell(&pvf, &entry, &maps, index, paid, roll);
                    if missing.contains(&(map, rules.choose(paid, roll)?)) {
                        assert!(plan.is_err() && run.hell.is_none());
                        continue;
                    }
                    plan.with_context(|| format!("waves {map}"))?;
                    let data = run.prepare_room(&pvf, &entry, &maps, map, 2, position, &db, 0)?;
                    let waves = data
                        .monsters
                        .iter()
                        .filter(|m| m.prefix > 0)
                        .collect::<Vec<_>>();
                    assert!(!waves.is_empty() && data.hell_enabled == 1);
                    assert!(
                        waves
                            .iter()
                            .all(|m| m.is_box_monster == 1 && m.box_index == 0)
                    );
                    let start = StartMap {
                        position,
                        map_random_seed: 0,
                        dungeon_flags: run.grade(),
                        info: MapInfo::Create(data),
                    };
                    let room = entry
                        .layout()
                        .unwrap()
                        .room(&pvf, &maps, entry.script(), start)?;
                    let battle = dnf_game::dungeon::battle::Battle::load_with_equipment(
                        &pvf,
                        &maps,
                        &room,
                        false,
                        0,
                        Some(&equipment),
                    )
                    .with_context(|| format!("battle {map} grade {}", run.grade()))?;
                    assert!(
                        battle.monsters.iter().all(|m| m.info.prefix == 0)
                            && battle.apcs.iter().all(|a| a.info.prefix == 0)
                    );
                    assert_eq!(battle.open(), !run.has_required_monsters());
                    run.alive.retain(|_, m| m.prefix > 0);
                    assert!(!run.has_required_monsters());
                    let ids = run.alive.keys().copied().collect::<Vec<_>>();
                    let other = maze.start_map[0].map(|n| n as u8);
                    run.switch_cleared_room(position, other);
                    assert!(run.alive.is_empty());
                    run.switch_cleared_room(other, position);
                    assert_eq!(run.alive.keys().copied().collect::<Vec<_>>(), ids);
                    run.hell.as_mut().unwrap().started = true;
                    assert!(run.has_required_monsters());
                }
            }
        }
    }
    eprintln!("paid seals {seals:?}, layouts {checked:?}");
    assert_eq!(seals.len(), 43);
    Ok(())
}

/// 在普通布局中检查每个候选的服务端分配及公共 42 入口，区分地图怪物和 APC 领主。
#[test]
fn ordinary_rooms() -> Result<()> {
    let pvf = archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let mut rewards = RewardRules::load(&pvf)?;
    let mut checked = BTreeSet::new();
    let mut apc_boss = BTreeSet::new();
    let mut layouts = 0;
    let mut death_rows = [0usize; 2];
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
                            assert_eq!(monsters.len(), data.monsters.len() + required + data.ai_characters.len());
                            if room.position == layout.info.boss_position && run.alive.values().any(|m|m.monster_type==8) {
                                assert!(
                                    data.ai_characters
                                        .iter()
                                        .any(|row| row.monster_type.kind == "[boss]")
                                );
                                apc_boss.insert(map);
                            }
                            for m in &monsters {
                                let index=if m.is_apc(){data.ai_characters[usize::from(m.list_index)].index}
                                  else{data.placement(m.list_index).unwrap().index};
                                assert_eq!(index,i32::from(m.monster_index));
                                if m.role()==3 && run.alive.contains_key(&m.monster_unique_id){assert!(run.bosses.contains_key(&m.monster_unique_id));}
                                assert_eq!(
                                    run.alive.contains_key(&m.monster_unique_id),
                                    data.hostile_row(m.list_index,m.is_apc())
                                );
                            }
                            if !checked.insert(map) {
                                continue;
                            }
                            // 独立于具体机关测频道准入。用本房 29 及脚本中的摆放点，
                            // 跳过尚未进场的边界外出生点，不把它们当作房间内的死亡位置。
                            let loaded = layout.room(&pvf, &maps, entry.script(), StartMap {
                                position: room.position,
                                map_random_seed: 0,
                                dungeon_flags: run.grade(),
                                info: MapInfo::Create(MapCreateInfo {
                                    map_index: map, monsters, items: vec![], hell_enabled: 0,
                                }),
                            })?;
                            let mut kills = [0; 4];
                            for m in run.alive.values() {
                                let [x, y, _] = if m.is_apc() {
                                    data.ai_characters[usize::from(m.list_index)].position
                                } else {
                                    data.placement(m.list_index).unwrap().position
                                };
                                if [x, y] != [0; 2] && loaded.collision.contains_position([x, y]) {
                                    let cmd = DieMonster {
                                        uid: m.monster_unique_id, killer: u16::MAX, values: [0; 4],
                                        contributions: vec![], position: [x as u16, y as u16], random: 0,
                                    };
                                    let seats = [Some(1), Some(2), None, None];
                                    assert!(run.can_report_death(&pvf, &loaded, &cmd, 1, 1, seats)?);
                                    assert!(!run.can_report_death(&pvf, &loaded, &cmd, 2, 1, seats)?);
                                    death_rows[usize::from(m.is_apc())] += 1;
                                }
                                let row = data.drop_counts(m.list_index,m.is_apc()).unwrap();
                                kills[usize::from(m.role())] += 1;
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
                                    &entry,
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
    // 与 tests/test_dungeon_maps.py 独立从当前 PVF 展开的无任务迷宫和房间数量一致。
    assert_eq!((layouts, checked.len()), (71, 842));
    assert!(death_rows.iter().all(|&count| count > 0));
    eprintln!("普通布局 {} 张 MAP，房间内可报告 42 的 MOB 和 APC 行数 {death_rows:?}", checked.len());
    assert_eq!(apc_boss, BTreeSet::from([7027, 7028, 7029, 7030, 16009]));
    Ok(())
}

/// 枚举含隐藏图的全部脚本目标；实际开图、入场和难度另由 test_career_dungeons 走频道验证。
#[test]
fn career_targets() -> Result<()> {
    use dnf_pvf::quest::{ClearCondition, ClearResult, Objective, Quest, QuestEvent};
    let pvf = archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let mut enemies = BTreeSet::new();
    let mut rooms = BTreeSet::new();
    let mut dungeons = BTreeSet::new();
    for id in numbered_paths(&pvf.read("worldmap/worldmap.lst")?)?.into_keys() {
        let world = WorldMap::load(&pvf, id.try_into()?)?;
        for d in world
            .visible_dungeons(&pvf, |_| true)?
            .into_iter()
            .filter(|d| d.normal_entry)
        {
            let index = u16::try_from(d.id)?;
            let level = u8::try_from(d.minimum_required_level)?;
            if !dungeons.insert(index) {
                continue;
            }
            let request = SelectDungeon {
                dungeon_index: index,
                dungeon_difficulty: 3,
                mode: 0,
            };
            let select = || DungeonEntry::select(&pvf, &world, level, request.clone());
            let template = select()?;
            for (i, maze) in template.script().mazes.iter().enumerate() {
                if maze.quest_connection.is_some() {
                    continue;
                }
                for &[x, y] in &maze.boss_map {
                    let mut entry = select()?;
                    let info = DungeonInfo {
                        dungeon_index: index,
                        dungeon_difficulty: 3,
                        maze_index: i.try_into()?,
                        boss_position: [x.try_into()?, y.try_into()?],
                        seal_door_position: [0; 2],
                    };
                    entry.notify(&pvf, &maps, &Notification::DungeonInfo(info).frame()?)?;
                    let layout = entry.layout().unwrap();
                    let mut run = Combat::default();
                    run.plan_hunts(&entry, &maps, layout.starts[0].0)?;
                    for rule in &layout.quest_rooms {
                        assert_ne!(rule.position, layout.info.boss_position);
                        assert!(layout.rooms.iter().all(|r| !r.maps.contains(&rule.map)));
                        run.spawn(&entry, &maps, rule.map, 1, rule.position)?;
                        rooms.insert((rule.quest, u32::from(rule.map)));
                    }
                    for room in &layout.rooms {
                        for &map in &room.maps {
                            run.spawn(&entry, &maps, map, 1, room.position)?;
                            for m in run.alive.values() {
                                enemies.insert((
                                    index,
                                    u32::from(m.monster_index),
                                    if m.is_apc() { 2 } else { 1 },
                                ));
                            }
                        }
                    }
                }
            }
        }
    }
    let mut counts = [0; 4];
    let mut absent = BTreeSet::new();
    for (key, q) in Quest::catalog(&pvf)? {
        if !matches!(q.definition.job_change, Some(1 | 2)) {
            continue;
        }
        let kills = || {
            enemies
                .iter()
                .map(|&(dungeon, enemy, enemy_type)| QuestEvent::Killed {
                    dungeon,
                    difficulty: 3,
                    enemy,
                    enemy_type,
                })
        };
        match &q.objective {
            Objective::Hunt(rows) => {
                counts[0] += 1;
                let mut remaining = q.objective.initial_progress();
                for event in kills() {
                    loop {
                        let next = event.advance(&q.objective, remaining);
                        if next == remaining {
                            break;
                        }
                        remaining = next;
                    }
                }
                for (i, row) in rows.iter().enumerate() {
                    if remaining >> (i * 9) & 511 != 0 {
                        absent.insert((key, "hunt", row.enemy));
                    }
                }
            }
            Objective::ConditionUnderClear {
                dungeon, condition, ..
            } => {
                counts[1] += 1;
                let dungeon = u16::try_from(*dungeon)?;
                let mut result = ClearResult {
                    dungeon,
                    difficulty: 3,
                    elapsed_ms: 0,
                    revivals: Some(0),
                    members: 1,
                    hits: Some(0),
                    technique: None,
                    style: None,
                    rank: None,
                };
                match *condition {
                    ClearCondition::Party(n) => {
                        result.members = 0;
                        assert!(!q.objective.cleared(result));
                        result.members = 2;
                        assert_eq!(q.objective.cleared(result), n != 1);
                        result.members = 1;
                    }
                    ClearCondition::Rank(n) => result.rank = Some(n),
                    ClearCondition::Technique(n) => result.technique = Some(n),
                    ClearCondition::Style(n) => result.style = Some(n),
                    _ => {}
                }
                if !dungeons.contains(&dungeon) || !q.objective.cleared(result) {
                    absent.insert((key, "clear", dungeon.into()));
                }
            }
            Objective::ClearMap { map, .. } => {
                counts[2] += 1;
                if !rooms.contains(&(key, *map)) {
                    absent.insert((key, "map", *map));
                }
            }
            _ => {}
        }
        if !q.definition.monster_items.is_empty() {
            counts[3] += 1;
            let supported: BTreeSet<_> = kills()
                .flat_map(|event| event.drops(&q.definition))
                .filter(|row| row[1] > 0 && row[2] > 0 && row[3] != 0)
                .map(|row| row[0])
                .collect();
            for row in &q.definition.monster_items {
                if !supported.contains(&row[3]) {
                    absent.insert((key, "drop", row[3].try_into()?));
                }
            }
        }
    }
    assert_eq!(counts, [40, 35, 1, 39]);
    assert!(absent.is_empty(), "未匹配到怪物或地图 {absent:?}");
    Ok(())
}

/// 四条不复活任务只接受实际采集且为零的共享次数，不能用未知值通过。
#[test]
fn clear_without_revival() -> Result<()> {
    use dnf_pvf::quest::{ClearCondition, ClearResult, Objective, Quest};
    let quests = Quest::catalog(&archive()?)?;
    let mut checked = Vec::new();
    for (key, q) in quests {
        let Objective::ConditionUnderClear {
            dungeon,
            difficulty,
            condition: ClearCondition::NoRevival,
        } = q.objective else {
            continue;
        };
        let mut result = ClearResult {
            dungeon: dungeon.try_into()?,
            difficulty: difficulty.max(0).try_into()?,
            elapsed_ms: 0,
            revivals: None,
            members: 1,
            hits: None,
            technique: None,
            style: None,
            rank: None,
        };
        assert!(!q.objective.cleared(result));
        let mut combat = Combat::default();
        result.revivals = Some(combat.revivals);
        assert!(q.objective.cleared(result));
        combat.dead.insert(2);
        combat.revive(1, 2);
        assert_eq!(combat.coins_by_actor.get(&1), Some(&1));
        assert!(!combat.dead.contains(&2));
        result.revivals = Some(combat.revivals);
        assert!(!q.objective.cleared(result));
        checked.push(key);
    }
    assert_eq!(checked, [414, 920, 1001, 4423]);
    Ok(())
}

/// 逐个展开护送迷宫，验证起始地图中的角色阵营与终点地图均可达，且生成编号保留模板。
#[test]
fn escort_mazes() -> Result<()> {
    use dnf_pvf::quest::{Objective, Quest};
    let pvf = archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let quests = Quest::catalog(&pvf)?;
    let mut checked = BTreeSet::new();
    for id in numbered_paths(&pvf.read("worldmap/worldmap.lst")?)?.into_keys() {
        let world = WorldMap::load(&pvf, id.try_into()?)?;
        for d in world.visible_dungeons(&pvf, |_| true)? {
            let script = dnf_pvf::town::dungeon::DungeonScript::load(&pvf, d.id.try_into()?)?;
            for (i, maze) in script.mazes.iter().enumerate() {
                let Some((0, key, Some(min))) = maze.quest_connection else {
                    continue;
                };
                let Some(q) = quests.get(&u16::try_from(key)?) else {
                    continue;
                };
                let Objective::ClearMap {
                    map,
                    escort: Some(template),
                } = q.objective
                else {
                    continue;
                };
                let request = SelectDungeon {
                    dungeon_index: d.id.try_into()?,
                    dungeon_difficulty: min.max(0).try_into()?,
                    mode: 0,
                };
                for &[x, y] in &maze.boss_map {
                    let mut entry = DungeonEntry::select(&pvf, &world, 60, request.clone())
                        .with_context(|| format!("quest {key} dungeon {}", d.id))?;
                    let info = DungeonInfo {
                        dungeon_index: request.dungeon_index,
                        dungeon_difficulty: request.dungeon_difficulty,
                        maze_index: i.try_into()?,
                        boss_position: [x.try_into()?, y.try_into()?],
                        seal_door_position: [0; 2],
                    };
                    entry.notify(&pvf, &maps, &Notification::DungeonInfo(info).frame()?)?;
                    let layout = entry.layout().unwrap();
                    let mut run = Combat::default();
                    let mut target = false;
                    for room in &layout.rooms {
                        for &index in &room.maps {
                            target |= u32::from(index) == map;
                            run.spawn(&entry, &maps, index, 1, room.position)?;
                        }
                    }
                    assert!(target, "missing target {key}");
                    assert!(
                        run.companions
                            .iter()
                            .any(|uid| u32::from(run.map_apcs[uid]) == template),
                        "missing escort {key}"
                    );
                    checked.insert(key);
                }
            }
        }
    }
    assert_eq!(checked.len(), 10, "{checked:?}");
    Ok(())
}

/// 使用真实 STK 分类和槽上限验证同一物品累计、满栏拒收和地面记录保留。
#[test]
fn pickup_stack() -> Result<()> {
    let pvf = archive()?;
    let fixture = crate::db::TestDatabase::new()?;
    let db = fixture.connect(&[1])?;
    let mut rules = RewardRules::load(&pvf)?;
    // 洛兰哥布林 [item] 中的材料。
    let index = 3015;
    assert!(rules.register(&pvf, index)?);
    let dest = &rules.slots[&index].0;
    let (first, last, limit) = (dest.slots.start, dest.slots.end - 1, dest.stack_limit);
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
        db.execute("REPLACE INTO character_items(character_id,space,slot,item_id,additional) VALUES(1,0,?1,?2,?3)",crate::db::params![slot,index,limit])?;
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
    let fixture = crate::db::TestDatabase::new()?;
    let db = fixture.connect(&[1, 3, 4])?;
    db.execute_batch(
        "INSERT INTO character_progress(character_id,gold) VALUES(1,100),(3,200),(4,2147483647);",
    )?;
    // 最后一席为前两席的在线师父。其背包溢出时整队奖励和两名徒弟的贡献都应回滚。
    db.execute("UPDATE characters SET level=55 WHERE character_id=4", [])?;
    db.execute("INSERT INTO mentor_relations(student_id,mentor_id) VALUES(1,4),(3,4)", [])?;
    let store = crate::Store::open(
        &fixture.path,
        &crate::Resources::Files(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client/Script.pvf")),
    )?;
    let mut master = crate::Session::new(44, Default::default());
    master.account = Some(1);
    master.selected = store.list(1)?.into_iter().find(|row| row.id == 4);
    master.town_announced = true;
    master.outbox = Some(Default::default());
    store.world.register(&master)?;
    let contribution = |student: i64| {
        db.query_row(
            "SELECT COALESCE(MAX(gold),0) FROM mentor_contributions WHERE student_id=?1 AND mentor_id=4",
            [student], |r| r.get::<_, u32>(0),
        )
    };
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
        run.distribute(7, [0, 0], 33, &db, &store.world, seats, &mut updates, None, false)?
            .unwrap_err(),
        0x15
    );
    assert!(updates.is_empty() && run.ground.contains_key(&7));
    assert_eq!([contribution(1)?, contribution(3)?], [0, 0]);
    assert_eq!(
        [balance(1)?, balance(3)?, balance(4)?],
        [100, 200, i32::MAX as u32]
    );
    db.execute(
        "UPDATE character_progress SET gold=300 WHERE character_id=4",
        [],
    )?;
    let picked = run
        .distribute(7, [0, 0], 33, &db, &store.world, seats, &mut updates, None, false)?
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
        run.distribute(7, [0, 0], 33, &db, &store.world, seats, &mut updates, None, false)?
            .is_err()
    );
    assert_eq!(updates.len(), 3);
    assert_eq!([contribution(1)?, contribution(3)?], [3, 5]);
    // 黄金牌按奖励原值累加，不抵扣费用。余额不足时不能增加贡献，师父下线后也不再增加。
    let card = crate::dungeon::rewards::ClearCards {
        cost: 100,
        rows: [vec![], vec![(0, 50)]],
        ..Default::default()
    };
    let rules = run.rules.as_ref().unwrap();
    assert!(card.claim(&db, &store.world, 1, rules, 1)?.is_some());
    assert!(card.claim(&db, &store.world, 1, rules, 1)?.is_none());
    assert_eq!((balance(1)?, contribution(1)?), (53, 53));
    assert!(store.world.unregister(4));
    assert!(card.claim(&db, &store.world, 3, rules, 1)?.is_some());
    assert_eq!((balance(3)?, contribution(3)?), (155, 5));
    Ok(())
}

/// 73 保留四秒选择窗口。最后一席选完立即允许队长发 75，离队后只核对仍在队的席位。
#[test]
fn clear_cards_early_return() {
    let seats = [Some(11), None, Some(22), None];
    let mut state = Combat {
        clear: Some((0, 2)),
        selection: CardSelection::Deal([(11, 1), (22, 1)].into()),
        ..Default::default()
    };
    let start = Instant::now();
    assert_eq!(state.release_selection(seats).unwrap().opcode, CARD_SELECT_RIGHT_STATE);
    let deadline = state.selection_deadline().unwrap();
    assert!(deadline >= start + std::time::Duration::from_secs(4));
    assert!(deadline <= Instant::now() + std::time::Duration::from_secs(4));
    state.return_at.insert(11, deadline);
    assert!(!state.finished_cards(seats));
    assert!(state.finished_cards([Some(11), None, None, None]));
    state.return_at.insert(22, deadline);
    assert!(state.finished_cards(seats));
    assert_eq!(state.selection_deadline(), Some(deadline));
}

/// 仅穿戴且未到期的装扮惠及全队，空席不计人数，宠物与限时经验药仅计本人。
#[test]
fn review_clear_bonuses() -> Result<()> {
    let pvf = archive()?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&pvf)?;
    let services = &catalog.1.premium;
    for kind in [5, 12] {
        assert_eq!(services.experience_percent(kind), Some(5));
    }
    for kind in [43, 44] {
        assert_eq!(services.experience_percent(kind), None);
    }
    let fixture = crate::db::TestDatabase::new()?;
    let db = fixture.connect(&[1, 2])?;
    db.execute_batch(
        "INSERT INTO character_items(character_id,space,slot,item_id,expires_at,creature_uid)
         VALUES (1,1,0,39000,0,0),(1,3,19,63003,0,0),(2,3,0,39000,100,0),(2,3,19,63003,100,9);
         INSERT INTO character_timed_items VALUES (2,7559,1,7559,100);
         INSERT INTO account_premiums VALUES (1,256,200),(1,44,200);",
    )?;
    let team = [Some((11, 1)), None, None, Some((22, 2))];
    let solo = [None, None, None, Some((22, 2))];
    let rules = RewardRules::load(&pvf)?;
    let bonuses = |seats, now| {
        ClearBonuses::for_members(&db, &catalog, seats, &rules, ClearEvents::default(), now)
    };
    let party = bonuses(team, 99)?;
    let alone = bonuses(solo, 99)?;
    let expired = bonuses(team, 100)?;
    let prize = |base| super::super::rewards::Settlement {
        unlocked: 0,
        result: vec![],
        gold: 0,
        paid_max: 0,
        reward: ClearReward {
            base,
            party: base / 2,
            ..Default::default()
        },
    };
    for (bonus, base, avatar, channel, pet, item, total) in [
        (party[0], 120, 6, 12, 0, 0, 138),
        (party[3], 120, 6, 12, 6, 120, 264),
        (alone[3], 120, 2, 12, 6, 120, 260),
        (alone[3], 3, 1, 1, 1, 3, 9),
        (expired[0], 120, 0, 12, 0, 0, 132),
        (expired[3], 120, 0, 12, 0, 0, 132),
    ] {
        let mut settlement = prize(base);
        settlement.apply_bonuses(10, bonus)?;
        let reward = ClearReward::parse(&settlement.reward.body()?)?;
        assert_eq!(
            (reward.avatar, reward.channel, reward.pet, reward.item, reward.total()?),
            (avatar, channel, pet, item, total)
        );
        assert_eq!(settlement.experience_award(59)?, (total, base));
        assert_eq!(settlement.experience_award(60)?, (0, 0));
    }

    // 组队清场时锁定男女搭配与女枪手两份活动。单人不触发组队项，经验药和燃烧各自按条件结算。
    db.execute_batch(
        "INSERT INTO dnf_event_log(event_type,parameter1,start_time)
         VALUES (3,-1,98),(15,-1,98),(54,10,98),(75,-1,98),(102,-1,99);
         UPDATE characters SET cumulative_fatigue=24 WHERE character_id=2;",
    )?;
    let locked = ClearEvents::read(&db, [Some(0), None, None, Some(5)], 98)?;
    let current = ClearEvents::read(&db, [None, None, None, Some(5)], 99)?;
    db.execute("UPDATE dnf_event_log SET end_time=99", [])?;
    let ended = ClearEvents::read(&db, [Some(0), None, None, Some(5)], 99)?;
    for (events, seats, event, item) in [
        (locked, team, 156, 180),
        (current, solo, 120, 60),
        (ended, team, 0, 120),
    ] {
        let bonus = ClearBonuses::for_members(&db, &catalog, seats, &rules, events, 99)?;
        let mut settlement = prize(120);
        settlement.apply_bonuses(0, bonus[3])?;
        let reward = ClearReward::parse(&settlement.reward.body()?)?;
        assert_eq!((reward.event, reward.item), (event, item));
        assert_eq!(reward.event_type, u8::from(event != 0));
        assert_eq!(reward.total()?, 120 + reward.avatar + reward.pet + item + event);
    }

    // 迷乱之村哈穆林按 60 级参与等级差计算。只穿装扮，无经验药、宠物或频道。
    db.execute("UPDATE character_items SET space=3 WHERE character_id=1 AND slot=0", [])?;
    let single = bonuses([team[0], None, None, None], 100)?;
    let world = WorldMap::load(&pvf, 7)?;
    let entry = DungeonEntry::select(&pvf, &world, 60, SelectDungeon {
        dungeon_index: 51, dungeon_difficulty: 3, mode: 0,
    })?;
    let mut settlement = rules.settle(&entry, 60, 1, 72, 0, [10, 0, 0, 1])?;
    settlement.apply_bonuses(0, single[0])?;
    let reward = ClearReward::parse(&settlement.reward.body()?)?;
    // DGN 51 基准 53 级的参考值 1177，王者倍率 2.2、DGN 权重 1.1，等级差 -7 后保留 5%。
    assert_eq!((reward.base, reward.avatar, reward.total()?), (783, 15, 798));
    // 53 级金币基数 849、波动 15%，王者难度的 1.6 倍率参与两次取整。
    assert_eq!((settlement.paid_max, reward.cost), (1523, 9300));
    assert!((1126..=1523).contains(&settlement.gold));
    assert_eq!((reward.channel, reward.pet, reward.rank), (0, 0, 0));
    assert_eq!(settlement.experience_award(60)?, (0, 0));
    Ok(())
}

/// 南部溪谷从首房走到领主房，按 DGN 禁用黄金牌。免费牌和通关经验仍由公共公式计算。
#[test]
fn power_dungeon_cards() -> Result<()> {
    use rand::{SeedableRng, rngs::StdRng};
    let pvf = archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let world = WorldMap::load(&pvf, 14)?;
    let mut entry = DungeonEntry::select(&pvf, &world, 58, SelectDungeon {
        dungeon_index: 100, dungeon_difficulty: 0, mode: 0,
    })?;
    entry.notify(&pvf, &maps, &Notification::DungeonInfo(DungeonInfo {
        dungeon_index: 100, dungeon_difficulty: 0, maze_index: 0, boss_position: [0, 2],
        seal_door_position: [0; 2],
    }).frame()?)?;
    for (position, map_index) in [
        ([4, 1], 12000), ([3, 1], 12001), ([2, 1], 12002),
        ([1, 1], 12005), ([1, 2], 12004), ([0, 2], 12006),
    ] {
        let (monsters, _) = maps.monster_rows(&entry, map_index, 1, 10000, &[])?;
        entry.notify(&pvf, &maps, &Notification::StartMap(StartMap {
            position, map_random_seed: 0, dungeon_flags: 0,
            info: MapInfo::Create(MapCreateInfo { map_index, monsters, items: vec![], hell_enabled: 0 }),
        }).frame()?)?;
        entry.release_loading()?;
    }
    let mut rules = RewardRules::load(&pvf)?;
    let prize = rules.settle(&entry, 58, 1, 72, 0, [15, 0, 0, 1])?;
    assert_eq!(prize.reward.cost, 0);
    assert!(prize.reward.base > 0);
    let mut cards = rules.clear_cards(&pvf, &entry, &prize, &mut StdRng::seed_from_u64(100))?;
    assert_eq!(cards.rows[0][0], (0, prize.gold));
    assert!(cards.rows[1].is_empty() && !cards.finished());
    cards.selected[0] = Some((0, 0));
    assert!(cards.finished());
    Ok(())
}

/// 洛兰 108 的首行没有奖励，第二行绑道具，第三行绑怪，末行两个陷阱只留首个命中项。
#[test]
fn breakable_buildings() -> Result<()> {
    use dnf_game::dungeon::buildings::Contents;
    use rand::{SeedableRng, rngs::StdRng};
    let pvf = archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let world = WorldMap::load(&pvf, 1)?;
    let entry = DungeonEntry::select(
        &pvf,
        &world,
        1,
        SelectDungeon {
            dungeon_index: 1,
            dungeon_difficulty: 0,
            mode: 0,
        },
    )?;
    let (&index, m) = maps
        .maps
        .iter()
        .find(|(_, m)| m.path.to_ascii_lowercase().ends_with("lorien/108.map"))
        .unwrap();
    let mut rules = RewardRules::load(&pvf)?;
    let mut rng = StdRng::seed_from_u64(108);
    let (mut uid, mut next) = (10000, 0);
    let mut found = false;
    for seed in 0..256 {
        let mut data = MapCreateInfo {
            map_index: index,
            monsters: vec![],
            items: vec![],
            hell_enabled: 0,
        };
        rules.buildings(
            &pvf,
            &entry,
            &m.map.dungeon,
            &mut data,
            &mut uid,
            &mut next,
            &mut rng,
        )?;
        let start = StartMap {
            position: [0, 0],
            map_random_seed: seed,
            dungeon_flags: 0,
            info: MapInfo::Create(data),
        };
        let decoded = StartMap::parse(&Notification::StartMap(start).frame()?.body)?;
        let bound = Contents::bind(&m.map.dungeon.special_passive_objects, &decoded, seed)?;
        assert!(bound[0].items.is_empty());
        if bound[1].items.is_empty() || bound[2].monsters.is_empty() || bound[5].trap.is_none() {
            continue;
        }
        assert!(
            bound[1]
                .items
                .iter()
                .all(|i| i.script_line_num == 0 && i.item_unique_id > 0)
        );
        assert_eq!(bound[2].monsters[0].monster_index, 10);
        assert_eq!(bound[2].monsters[0].box_index, 2);
        assert!(matches!(bound[5].trap, Some((2600 | 2010, 1))));
        let item = bound[1].items[0].ground();
        let fixture = crate::db::TestDatabase::new()?;
        let db = fixture.connect(&[1])?;
        let mut run = Combat {
            rules: Some(rules),
            ..Default::default()
        };
        let hidden = bound[2].monsters[0].clone();
        let monster_uid = hidden.monster_unique_id;
        run.alive.insert(monster_uid, hidden);
        run.switch_cleared_room([0, 0], [1, 0]);
        assert!(run.alive.is_empty());
        run.switch_cleared_room([1, 0], [0, 0]);
        assert!(run.alive.remove(&monster_uid).is_some());
        run.switch_cleared_room([0, 0], [1, 0]);
        run.switch_cleared_room([1, 0], [0, 0]);
        assert!(run.alive.is_empty());
        let uid = item.uid;
        run.ground.insert(uid, ([0, 0], item));
        let seats = [Some((1, 1)), None, None, None];
        let mut updates = Vec::new();
        assert!(
            run.pickup(uid, [0, 0], 1, &db, seats, &mut updates)?
                .is_ok()
        );
        assert_eq!(updates.len(), 1);
        assert!(
            run.pickup(uid, [0, 0], 1, &db, seats, &mut updates)?
                .is_err()
        );
        found = true;
        break;
    }
    assert!(found);
    Ok(())
}

/// 按本机 PVF 注册表逐项验证明示上限，含一件即满的物品及不可合堆的存量。
#[test]
fn stackable_carry_limits() -> Result<()> {
    use dnf_game::inventory::{destination, try_plan, try_plan_with_merge};
    use dnf_protocol::inventory::Item;
    let pvf = archive()?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&pvf)?;
    let mut kinds = BTreeSet::new();
    let mut checked = 0;
    for (&id, stk) in &catalog.1.stackables {
        let Some(limit) = stk.stack_limit else { continue };
        let limit = u32::try_from(limit)?;
        let dest = destination(&catalog, &pvf, id)?;
        let template = Item { id, ..Default::default() };
        let mut bag = BTreeMap::new();
        assert!(try_plan(&dest, &template, limit + 1, &bag)?.is_none(), "{id}");
        let plan = try_plan(&dest, &template, limit, &bag)?.unwrap();
        assert_eq!(plan.len(), 1);
        assert_eq!(plan[0].additional, limit);
        bag.insert(plan[0].slot, plan[0].clone());
        assert!(try_plan_with_merge(&dest, &template, 1, &bag, |_| Ok(false))?.is_none(), "{id}");
        kinds.insert(&stk.kind);
        checked += 1;
    }
    assert_eq!((checked, kinds.len()), (923, 17));
    Ok(())
}

/// 所有材料与任务物品的掉落登记、有效期、携带上限、默认分堆及容量失败回滚。
#[test]
fn material_items() -> Result<()> {
    use dnf_protocol::inventory::ItemList;
    let pvf = archive()?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&pvf)?;
    let mut rules = RewardRules::load(&pvf)?;
    let fixture = crate::db::TestDatabase::new()?;
    let db = fixture.connect(&[1])?;
    let mut totals = [0; 5];
    for (&id, stk) in &catalog.1.stackables {
        let Some(material) = &stk.material else { continue };
        totals[0] += 1;
        if let Some((cost, n)) = material.need_material {
            assert!(catalog.1.stackables.contains_key(&cost) && n > 0);
            totals[1] += 1;
        }
        if material.summon_apc.is_some() { totals[2] += 1; }
        if catalog.1.enchanter.cards.contains_key(&id) { totals[3] += 1; }
        let allowed = rules.register(&pvf, id)?;
        assert_eq!(allowed, stk.expiration_date.is_none(), "{id}");
        let tx = db.unchecked_transaction()?;
        if !allowed {
            totals[4] += 1;
            assert!(grant_item(&tx, 1, &rules, id, 1)?.is_none());
            continue;
        }
        let dest = &rules.slots[&id].0;
        let limit = dest.stack_limit;
        assert_eq!(limit, stk.stack_limit.unwrap_or(1_000_000) as u32);
        let first = dest.slots.start;
        let add = |slot: u16, n: u32| tx.execute(
            "INSERT INTO character_items(character_id,space,slot,item_id,additional) VALUES(1,0,?1,?2,?3)",
            crate::db::params![slot,id,n],
        );
        add(3, 1)?;
        if stk.stack_limit.is_some() {
            // 材料拾取不往快捷格补堆，但快捷格的一个仍须从可携带数中扣掉。
            assert!(grant_item(&tx, 1, &rules, id, limit)?.is_none());
            let (slot, frame) = grant_item(&tx, 1, &rules, id, limit - 1)?.unwrap();
            assert_eq!(slot, first);
            let items = ItemList::parse(&frame.body, false)?.items;
            assert_eq!(items.len(), 1);
            assert_eq!(items[0].additional, limit - 1);
            assert!(grant_item(&tx, 1, &rules, id, 1)?.is_none());
            let total: u32 = tx.query_row("SELECT SUM(additional) FROM character_items", [], |r| r.get(0))?;
            assert_eq!(total, limit);
            tx.rollback()?;
            continue;
        }
        add(first, limit - 1)?;
        let (slot, frame) = grant_item(&tx, 1, &rules, id, limit + 2)?.unwrap();
        assert_eq!(slot, first);
        let updates = ItemList::parse(&frame.body, false)?;
        let rows = updates.items.iter().map(|i| (i.slot, i.id, i.additional)).collect::<Vec<_>>();
        assert_eq!(rows, [(first,id,limit),(first+1,id,limit),(first+2,id,1)]);
        for slot in first + 3..dest.slots.end { add(slot, limit)?; }
        assert!(grant_item(&tx, 1, &rules, id, limit)?.is_none());
        let total: u32 = tx.query_row("SELECT SUM(additional) FROM character_items", [], |r| r.get(0))?;
        assert_eq!(total, 31 * limit + 2);
        tx.rollback()?;
    }
    assert_eq!(totals, [913, 28, 1, 97, 30]);
    Ok(())
}

/// 用石巨人塔的不同地下城难度和派对档位分别验证经验列、掉落试验和可领取的装备实例。
#[test]
fn hell_party_rewards() -> Result<()> {
    let pvf = archive()?;
    let world = WorldMap::load(&pvf, 3)?;
    let mut rewards = RewardRules::load(&pvf)?;
    let hell = dnf_pvf::town::hellparty::HellParty::load(&pvf)?;
    let mut next = 0;
    let mut expected = Vec::new();
    for (difficulty, multiplier) in [1_f32, 1.4, 1.8, 2.2].into_iter().enumerate() {
        let entry = DungeonEntry::select(
            &pvf,
            &world,
            23,
            SelectDungeon {
                dungeon_index: 13,
                dungeon_difficulty: difficulty as u8,
                mode: 1,
            },
        )?;
        for (&grade, d) in &hell.difficulty {
            let m = MapMonster {
                prefix: 1,
                list_index: 0,
                monster_unique_id: 10000,
                monster_index: 20608,
                monster_level: 23,
                monster_type: 5,
                is_box_monster: 1,
                box_index: 0,
            };
            // CharacterStore.Experience 的第 23 级为 310，DGN 13 的倍率为 1.1。
            let scaled =
                310.0 * f64::from(d.experience) / 2.0 * f64::from(multiplier) * f64::from(1.1_f32);
            assert_eq!(
                rewards.experience(&entry, 23, 1, 23, Some(&m), d.experience.into())?,
                scaled as u32
            );
            assert_eq!(
                rewards.experience(&entry, 60, 1, 23, Some(&m), d.experience.into())?,
                0
            );
            let rows =
                rewards.room_drops(&pvf, &m, &entry, [1, d.drops.into()], 1, &mut next, grade)?;
            expected.extend(rows.into_iter().map(|r| r.uid));
        }
    }
    assert_eq!(expected, (1..=next).collect::<Vec<_>>());
    Ok(())
}

/// 42 无角色归属时，仅认可本房已结算的队长或确实指向受体的 ACT。
#[test]
fn screaming_cave_deaths() -> Result<()> {
    let pvf = archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let mut combat = Combat::default();
    for (index, source, target) in [(6801, 6, 0), (6803, 0, 2)] {
        combat.switch_cleared_room([0, 0], [1, 0]);
        for row in [source, target] {
            let placement = maps.maps[&index].map.dungeon.placement(row).unwrap();
            combat.alive.insert(u16::from(row), MapMonster {
                prefix: 0, list_index: row, monster_unique_id: row.into(),
                monster_index: placement.index.try_into()?, monster_level: 56,
                monster_type: 0, is_box_monster: 0, box_index: 0,
            });
        }
        let target = u16::from(target);
        assert_eq!(combat.scripted_death(&pvf, target)?, index == 6803);
        combat.retired.push(combat.alive.remove(&source.into()).unwrap());
        assert!(combat.scripted_death(&pvf, target)?);
        combat.retired.clear();
        assert!(!combat.scripted_death(&pvf, target)?);
        combat.alive.clear();
    }
    Ok(())
}

/// 神殿外围 260 的 835146 自身死亡可没有击杀者。须是本房间的活动地图行，已结算的信徒不能让其他行过门。
#[test]
fn temple_starfish_sacrifice_death() -> Result<()> {
    let pvf = archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let mut state = Combat::default();
    let uid = 10000;
    let mut row = MapMonster {
        prefix: 0, list_index: 0, monster_unique_id: uid,
        monster_index: maps.maps[&3001].map.dungeon.placement(0).unwrap().index.try_into()?,
        monster_level: 30, monster_type: 0, is_box_monster: 0, box_index: 0,
    };
    assert_eq!(row.monster_index, 260);
    state.alive.insert(uid, row.clone());
    assert!(state.scripted_death(&pvf, uid)?);
    assert!(!state.scripted_death(&pvf, uid+1)?);
    state.retired.push(state.alive.remove(&uid).unwrap());
    assert!(!state.scripted_death(&pvf, uid)?);
    for id in [250,252,263,265,266] {
        row.monster_index = id;
        state.alive.insert(uid, row.clone());
        assert!(!state.scripted_death(&pvf, uid)?, "{id}");
    }
    Ok(())
}

/// 5202 唯一的地图敌人无归属自爆后必须能走 42 → 38。普通怪物和旧 UID 不能借用此入口。
#[test]
fn vilmark_ivan_death() -> Result<()> {
    let pvf = archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let mut state = Combat::default();
    let uid = 10000;
    let placement = maps.maps[&5202].map.dungeon.placement(0).unwrap();
    let mut m = MapMonster {
        prefix: 0, list_index: 0, monster_unique_id: uid,
        monster_index: placement.index.try_into()?, monster_level: 52,
        monster_type: 0, is_box_monster: 0, box_index: 0,
    };
    assert_eq!(m.monster_index, 50070);
    state.alive.insert(uid, m.clone());
    assert!(state.has_required_monsters());
    assert!(state.scripted_death(&pvf, uid)?, "上校自爆的无击杀者上报被拒绝");
    assert!(!state.scripted_death(&pvf, uid + 1)?);
    state.retired.push(state.alive.remove(&uid).unwrap());
    assert!(!state.has_required_monsters());
    assert!(!state.scripted_death(&pvf, uid)?);
    m.monster_index = 5005;
    state.alive.insert(uid, m);
    assert!(!state.scripted_death(&pvf, uid)?);
    Ok(())
}

/// 两座塔的单人和队伍共用逐层验证。以实际击杀表核对阶段、奖励路径和跨层 UID。
#[test]
fn tower_apc_rooms() -> Result<()> {
    let pvf = archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let mut rewards = RewardRules::load(&pvf)?;
    let mut towers = BTreeSet::new();
    for key in numbered_paths(&pvf.read("worldmap/worldmap.lst")?)?.into_keys() {
        let world = WorldMap::load(&pvf, key.try_into()?)?;
        for &[id, _] in &world.dungeons {
            if !matches!(id, 11000 | 11001) || !towers.insert(id) {
                continue;
            }
            for members in [1, 4] {
                let mut entry = DungeonEntry::select(
                    &pvf,
                    &world,
                    60,
                    SelectDungeon {
                        dungeon_index: id.try_into()?,
                        dungeon_difficulty: 0,
                        mode: 0,
                    },
                )?;
                let header = entry.tower_info().unwrap().frame()?;
                entry.notify(&pvf, &maps, &header)?;
                let mut state = Combat::default();
                let mut seen = BTreeSet::new();
                while entry.next_tower_map().is_some() {
                    let frame = state.tower_map(&mut entry, &pvf, &maps, members)?;
                    assert_eq!(frame.opcode, START_DEATHTOWER_MAP);
                    assert_eq!(state.tower_stage, 0);
                    entry.finish_loading(&FinishLoading { values: [0; 2] }.body())?;
                    entry.notify(&pvf, &maps, &Notification::FinishLoading.frame()?)?;
                    assert!(state.advance_tower_stage(1));
                    assert!(!state.advance_tower_stage(0));
                    if !state.alive.is_empty() {
                        assert!(!state.advance_tower_stage(2));
                    }
                    for (uid, m) in std::mem::take(&mut state.alive) {
                        assert!(seen.insert(uid));
                        let (items, points) = rewards.tower_drops(
                            &pvf,
                            &m,
                            &entry,
                            members,
                            &mut state.next_drop,
                            &mut rand::rng(),
                        )?;
                        if !m.is_apc() {
                            assert_eq!(points, 0);
                        }
                        if id == 11001 {
                            assert!(items.is_empty());
                        }
                        assert_eq!(items.len() % members, 0);
                    }
                    assert!(state.advance_tower_stage(2));
                    assert!(state.advance_tower_stage(1));
                    assert_eq!(state.tower_stage, 2);
                    let floor=entry.tower_floor().unwrap().0;
                    for flags in 0..=3 {
                        let (experience,cards)=rewards.tower_prize(&pvf,entry.script(),60,floor,flags,0,&mut rand::rng())?;
                        assert!(experience<=1_100_000 && cards.len()<=10);
                    }
                }
            }
        }
    }
    assert_eq!(towers, BTreeSet::from([11000, 11001]));
    Ok(())
}
