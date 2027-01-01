//! 天帷禁地活动计划、通知 29 的坐标与封印房回访。
use super::*;
use dnf_game::dungeon::battle::Battle;

/// 普通、付票和随机深渊都从原 DGN 建房。在首房确定活动计划，再安装通知 29。
fn enter(
    pvf: &Archive,
    maps: &MapCatalog,
    mode: u8,
    random: bool,
    db: &crate::db::Connection,
    seed: u32,
) -> Result<(DungeonEntry, Combat)> {
    let world = WorldMap::load(pvf, 4)?;
    let mut entry = DungeonEntry::select(
        pvf,
        &world,
        39,
        SelectDungeon {
            dungeon_index: 27,
            dungeon_difficulty: 0,
            mode,
        },
    )?;
    let seal = mode == 1 || random;
    let info = DungeonInfo {
        dungeon_index: 27,
        dungeon_difficulty: 0,
        maze_index: 0,
        boss_position: [4, 2],
        seal_door_position: if seal { [2, 1] } else { [0, 0] },
    };
    entry.notify(pvf, maps, &Notification::DungeonInfo(info).frame()?)?;
    let mut combat = Combat::default();
    if seal {
        combat.plan_hell(pvf, &entry, maps, 0, mode == 1, 100)?;
    }
    let cell = |entry: &DungeonEntry| {
        entry
            .layout()
            .unwrap()
            .rooms
            .iter()
            .find(|r| r.position == [2, 1])
            .unwrap()
            .maps
            .clone()
    };
    assert_eq!(cell(&entry), [if mode == 1 { 60025 } else { 6008 }]);
    let position = [0, 1];
    let map = entry
        .layout()
        .unwrap()
        .starts
        .iter()
        .find(|r| r.0 == position)
        .unwrap()
        .1[0];
    let data = combat.prepare_room(pvf, &entry, maps, map, 2, position, db, seed)?;
    assert!(combat.event_monster_plan_known);
    assert_eq!(
        data.monsters.len(),
        8 + usize::from(combat.event_monster_plan.contains_key(&position))
    );
    let start = StartMap {
        position,
        map_random_seed: seed,
        dungeon_flags: combat.grade(),
        info: MapInfo::Create(data),
    };
    entry.notify(pvf, maps, &Notification::StartMap(start).frame()?)?;
    entry.release_loading()?;
    assert_eq!(cell(&entry), [if seal { 60025 } else { 6008 }]);
    Ok((entry, combat))
}

/// 固定 .NET 10 原序列。首房种子 11 的两次通过分别抽中格号 5、14，后续两间按各自的种子选点。
#[test]
fn bloodhell_event_seal() -> Result<()> {
    let pvf = archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let fixture = crate::db::TestDatabase::new()?;
    let db = fixture.connect(&[])?;
    for (mode, random) in [(0, false), (1, false), (0, true)] {
        let (entry, mut off) = enter(&pvf, &maps, mode, random, &db, 11)?;
        db.execute("INSERT INTO dnf_event_log(event_type,start_time,end_time) VALUES(36,0,0)", [])?;
        let (active, mut combat) = enter(&pvf, &maps, mode, random, &db, 11)?;
        let script = entry.script();
        let first = script.event_monster.as_ref().unwrap();
        assert_eq!(first.header, [2, 8000]);
        assert_eq!(first.entries, [[61727, 1, 300, 80, 1]]);
        let second = script.event_monster2.as_ref().unwrap();
        assert_eq!(second.header, [2, 6000]);
        assert_eq!(second.entries, [[61459, 1, 300, 1, 1]]);
        let pos = [2, 1];
        let map = if mode == 1 || random { 60025 } else { 6008 };
        let inactive = off.prepare_room(&pvf, &entry, &maps, map, 2, pos, &db, 1)?;
        assert!(
            inactive
                .monsters
                .iter()
                .all(|m| !matches!(m.monster_index, 61727 | 61459))
        );
        let data = combat.prepare_room(&pvf, &active, &maps, map, 2, pos, &db, 1)?;
        assert_eq!(
            combat
                .event_monster_plan
                .keys()
                .copied()
                .collect::<Vec<_>>(),
            [[2, 1], [2, 3]]
        );
        let event = &data.monsters[8];
        assert_eq!(
            (
                event.monster_index,
                event.monster_type,
                event.monster_level,
                event.list_index
            ),
            (61727, 0, 39, 3)
        );
        assert_eq!(
            combat.event_monster_drops[&event.monster_unique_id],
            [80, 1]
        );
        assert!(data.monsters.iter().all(|m| m.monster_index != 61459));
        if map == 60025 {
            assert!(data.monsters.len() > 9);
            for (n, m) in data.monsters.iter().enumerate().skip(9) {
                assert_eq!(
                    (
                        m.list_index as usize,
                        m.prefix,
                        m.is_box_monster,
                        m.box_index,
                        m.monster_type,
                        m.monster_level
                    ),
                    (n, 1, 1, 0, 5, 39)
                );
            }
        }
        let mut start = StartMap {
            position: pos,
            map_random_seed: 1,
            dungeon_flags: combat.grade(),
            info: MapInfo::Create(data),
        };
        let layout = active.layout().unwrap();
        for extra in [false, true] {
            if extra {
                // 第二类只模拟接收，不给活动 36 增加开关。
                let MapInfo::Create(data) = &mut start.info else {
                    unreachable!()
                };
                let mut row = data.monsters[8].clone();
                row.list_index = 102;
                row.monster_index = 61459;
                row.monster_unique_id = 20000;
                data.monsters.push(row);
            }
            let decoded = StartMap::parse(&Notification::StartMap(start.clone()).frame()?.body)?;
            let room = layout.room(&pvf, &maps, script, decoded)?;
            let battle = Battle::load(&pvf, &maps, &room, false, 0)?;
            assert_eq!(battle.monsters.len(), 9 + usize::from(extra));
            assert_eq!(battle.monsters[8].position(), [1216, 252, 0]);
            assert!(battle.apcs.is_empty());
            if extra {
                assert_eq!(battle.monsters[9].position(), [660, 245, 0]);
            }
        }
        db.execute("DELETE FROM dnf_event_log", [])?;
        // 后续房间仍保留首次锁定的计划，位置按新房种子重新初始化。
        let next = combat.prepare_room(&pvf, &active, &maps, 6010, 2, [2, 3], &db, 0)?;
        assert_eq!(
            (next.monsters[8].monster_index, next.monsters[8].list_index),
            (61727, 6)
        );
    }
    Ok(())
}

/// 经真实过门验证到封印房再折返，保留初始种子和未激活波次的 UID，不给复用包追加行。
#[test]
fn bloodhell_event_return() -> Result<()> {
    let pvf = archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let fixture = crate::db::TestDatabase::new()?;
    let db = fixture.connect(&[])?;
    db.execute_batch("INSERT INTO dnf_event_log(event_type,start_time,end_time) VALUES(36,0,0);")?;
    // 种子 2 连续两次抽中起点，去重后只生成一份。位置继续取同一序列的第 0 行。
    let (mut entry, mut combat) = enter(&pvf, &maps, 1, false, &db, 2)?;
    assert_eq!(combat.event_monster_plan.len(), 1);
    let MapInfo::Create(first) = &entry.room().unwrap().start.info else {
        unreachable!()
    };
    assert_eq!(
        (
            first.monsters[8].monster_index,
            first.monsters[8].list_index
        ),
        (61727, 0)
    );
    let mut seeds = BTreeMap::from([([0u8, 1u8], entry.room().unwrap().start.map_random_seed)]);
    let mut reserved = Vec::new();
    // G 只向左和上连通，须从北侧的 J、N 进入 K。
    for pos in [
        [1, 1],
        [1, 0],
        [2, 0],
        [2, 1],
        [2, 0],
        [2, 1],
        [2, 0],
        [1, 0],
        [1, 1],
        [0, 1],
    ] {
        combat.alive.retain(|_, m| m.prefix != 0);
        let gate = entry
            .room()
            .unwrap()
            .gates
            .iter()
            .find(|g| g.destination == Some(pos.map(i32::from)))
            .unwrap();
        let [left, top, w, h] = gate.area();
        let cmd = MoveMap {
            position: pos,
            actor_position: [(left + w / 2) as u32, (top + h / 2) as u32],
            value_490033: 0,
            values_54: [0; 4],
            values_6c: [0; 4],
            random: 0,
        };
        let mut frames = vec![];
        assert!(
            combat
                .travel(
                    &mut entry,
                    &pvf,
                    &maps,
                    cmd,
                    [Some(11), Some(22), None, None],
                    &db,
                    || Ok(()),
                    &mut frames
                )?
                .is_none()
        );
        assert_eq!(frames.len(), 1);
        let start = StartMap::parse(&frames[0].body)?;
        assert_eq!(start.position, pos);
        assert_eq!(start.map_random_seed & 0x8004_0000, 0);
        if let Some(old) = seeds.insert(pos, start.map_random_seed) {
            assert_eq!(start.info, MapInfo::Reuse);
            assert_eq!(old, start.map_random_seed);
        } else {
            assert!(matches!(start.info, MapInfo::Create(_)));
        }
        let waves: Vec<_> = combat
            .alive
            .values()
            .filter(|m| m.prefix != 0)
            .map(|m| m.monster_unique_id)
            .collect();
        if pos == [2, 1] {
            assert!(!waves.is_empty());
            if reserved.is_empty() {
                reserved = waves;
            } else {
                assert_eq!(reserved, waves);
            }
        } else {
            assert!(waves.is_empty());
        }
        entry.release_loading()?;
    }
    Ok(())
}

/// ApplyDungeonChampions 先向下取整，再除以包含空格的 5×4。后两档必选一个合格普通实例。
#[test]
fn bloodhell_champions() -> Result<()> {
    let pvf = archive()?;
    let world = WorldMap::load(&pvf, 4)?;
    let maps = MapCatalog::load(&pvf)?;
    for (dungeon_difficulty, threshold) in [(0, 30), (1, 65), (2, 150), (3, 375)] {
        let mut entry = DungeonEntry::select(
            &pvf,
            &world,
            39,
            SelectDungeon {
                dungeon_index: 27,
                dungeon_difficulty,
                mode: 0,
            },
        )?;
        let info = DungeonInfo {
            dungeon_index: 27,
            dungeon_difficulty,
            maze_index: 0,
            boss_position: [4, 2],
            seal_door_position: [0; 2],
        };
        entry.notify(&pvf, &maps, &Notification::DungeonInfo(info).frame()?)?;
        assert_eq!(Combat::champion_threshold(&entry), threshold);
        let mut combat = Combat::default();
        let rows = combat.spawn(&entry, &maps, 6018, 4, [4, 2])?;
        assert_eq!(
            rows.iter()
                .filter(|m| m.monster_type == 3 && m.monster_index == 1043)
                .count(),
            1
        );
        let count = rows.iter().filter(|m| m.monster_type == 1).count();
        assert!(count <= 1);
        if threshold >= 100 {
            assert_eq!(count, 1);
        }
    }
    Ok(())
}

/// 在隔离 MySQL 库生成真实选角资料和频道成员，避免直接改写存活表或模拟死亡确认。
pub(super) fn blast_session(store: &mut Store) -> Result<Session> {
    store.database.execute("INSERT INTO accounts(account_id,account_name,password) VALUES(1,'bloodhell','')", [])?;
    store.database.execute("INSERT INTO characters(character_id,account_id,slot_index,name,job,grow_type,pvp_grade,level)
         VALUES(1,1,0,'禁地频道测试',0,0,0,39)", [])?;
    store.leases.insert(1);
    let mut row = store.list(1)?.pop().context("缺少角色")?;
    let (frames, _, _, _) = store.player_frames(&mut row, 1, crate::stamina::Phase::Login)?;
    let data = crate::dungeon::snapshot(1, &frames, store.equipment_types.clone())?;
    let area = dnf_protocol::town::AreaState {
        actor_id: 1,
        town: crate::INITIAL_TOWN,
        area: 0,
        position: [0; 2],
        direction: 0,
    };
    let session = Session {
        actor_id: 1,
        account: Some(1),
        selected: Some(row),
        channel: crate::channel::OPEN[0],
        town_identity: Some(
            crate::town_presence::identity(&frames)
                .context("缺少身份帧")?
                .clone(),
        ),
        loading_data: Some(data),
        outbox: Some(Default::default()),
        area: Some(area.clone()),
        loaded_mail: Default::default(),
        town_announced: false,
        guild_registration: Default::default(),
        mentor_clock: Default::default(),
        ticket: Default::default(),
        roster: vec![],
        sequence: 0,
        handshake: true,
        pending_entry: None,
        agit_origin: None,
        area_dirty: false,
        premium_version: 0,
        pending_returns: false,
        retry_returns: false,
        next_premium_sync: 0,
        premium_deadlines: Default::default(),
        next_expiry: 0,
        daily_items: Default::default(),
        creature_clock: Default::default(),
        next_lock_sync: 0,
        next_status: 0,
        stamina_transfer: None,
        next_mood: 0,
        selecting_dungeon: None,
        dungeon: None,
        loading_mask: None,
        pending_derived_status: None,
        address: None,
        peer_lease: None,
    };
    store.parties.enter(&session, &area, false, None)?;
    Ok(session)
}

/// 提交网络命令 42，返回频道实际确认的 38。无归属的自爆不构造角色贡献。
fn report_blast_death(
    session: &mut Session,
    store: &mut Store,
    uid: u16,
    killer: u16,
) -> Result<Vec<u16>> {
    report_death_command(
        session,
        store,
        &DieMonster {
            uid,
            killer,
            values: Default::default(),
            contributions: Vec::new(),
            position: Default::default(),
            random: 0,
        },
    )
}

/// 从真实 42 编解码和 Session::play 收集确认，包含机关空贡献和重复、越权报文。
pub(super) fn report_death_command(
    session: &mut Session,
    store: &mut Store,
    cmd: &DieMonster,
) -> Result<Vec<u16>> {
    let body = cmd.body()?;
    let mut out = vec![];
    let reply = session.play(
        store,
        &Frame {
            kind: 1,
            opcode: DIE_MONSTER,
            body,
        },
        &mut out,
    )?;
    assert!(reply.is_none());
    out.iter()
        .filter(|f| f.opcode == MONSTER_DIED)
        .map(|f| Ok(MonsterDied::parse(&f.body)?.uid))
        .collect()
}

/// 王者从 6001 进入 6003，再由上门进入 6005。末只确认前后使用同一扇门，下一房拒收旧 UID。
#[test]
fn bloodhell_event_blast_gate() -> Result<()> {
    run_gate(false)
}

/// 消化液击杀没有玩家攻击记录的末只 1040。上一房的坐标与 UID 在下一房不能复用。
#[test]
fn bloodhell_event_vehemos_device_gate() -> Result<()> {
    run_gate(true)
}

/// 两种末只死亡共用真实王者级加载、奖励、清场和跨房校验。
fn run_gate(device_last: bool) -> Result<()> {
    let fixture = crate::db::TestDatabase::new()?;
    let mut store = Store::open(
        &fixture.path,
        &crate::Resources::Files(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client/Script.pvf"),
        ),
    )?;
    let mut session = blast_session(&mut store)?;
    // 客户端的帧边界还需同目录 NPK，频道服的内存映像不携带该目录。
    let pvf = archive()?;
    let maps = store.maps.clone().unwrap();
    let world = WorldMap::load(&pvf, 4)?;
    let mut entry = DungeonEntry::select(
        &pvf,
        &world,
        39,
        SelectDungeon {
            dungeon_index: 27,
            dungeon_difficulty: 3,
            mode: 0,
        },
    )?;
    entry.notify(
        &pvf,
        &maps,
        &Notification::DungeonInfo(DungeonInfo {
            dungeon_index: 27,
            dungeon_difficulty: 3,
            maze_index: 0,
            boss_position: [4, 2],
            seal_door_position: [0; 2],
        })
        .frame()?,
    )?;
    let mut state = Combat::default();
    let data = state.prepare_room(&pvf, &entry, &maps, 6001, 1, [0, 1], &store.database, 2)?;
    let start = StartMap {
        position: [0, 1],
        map_random_seed: 2,
        dungeon_flags: state.grade(),
        info: MapInfo::Create(data),
    };
    entry.notify(&pvf, &maps, &Notification::StartMap(start).frame()?)?;
    entry.release_loading()?;
    let expected = LoadingValues::from_player(session.loading_data.as_ref().unwrap())?;
    session.dungeon = Some(crate::dungeon::Instance {
        entry,
        combat: state,
        expected,
    });
    for (current, next_map, pos) in [(6001, 6003, [1u8, 1]), (6003, 6005, [1, 0])] {
        let dungeon = session.dungeon.as_ref().unwrap();
        let room = dungeon.entry.room().unwrap();
        assert_eq!(room.map_index, current);
        let mut battle = Battle::load(&pvf, &maps, room, false, 0)?;
        battle.install_control(1, None, 0);
        let gate = room
            .gates
            .iter()
            .find(|g| g.destination == Some(pos.map(i32::from)))
            .unwrap();
        let [x, y, w, h] = gate.area();
        let request = Frame {
            kind: 1,
            opcode: MOVE_MAP,
            body: MoveMap {
                position: pos,
                actor_position: [(x + w / 2) as u32, (y + h / 2) as u32],
                value_490033: 0,
                values_54: [0; 4],
                values_6c: [0; 4],
                random: 0,
            }
            .body(),
        };
        let mut targets = dungeon.combat.alive.values().cloned().collect::<Vec<_>>();
        assert_eq!(targets.len(), 8);
        if current == 6003 {
            assert_eq!(room.start.position, [1, 1]);
            let counts = [1038, 1039, 1040]
                .map(|id| targets.iter().filter(|m| m.monster_index == id).count());
            assert_eq!(counts, [4, 2, 2]);
        }
        let mut detonated = BTreeMap::new();
        for m in &targets {
            if matches!(m.monster_index, 1038 | 1039) {
                detonated.insert(m.monster_index, m.monster_unique_id);
            } else {
                assert!(
                    report_blast_death(&mut session, &mut store, m.monster_unique_id, u16::MAX)?
                        .is_empty()
                );
            }
        }
        assert_eq!(detonated.len(), 2);
        // 首房由角色正常击杀，6003 保留一只兄弟、一只姐妹最后自爆，检查上门。
        let explodes = |m: &MapMonster| {
            current == 6003 && detonated.get(&m.monster_index) == Some(&m.monster_unique_id)
        };
        targets.sort_by_key(explodes);
        let device = if device_last && current == 6003 {
            targets.sort_by_key(|m| m.monster_index == 1040);
            let &[_, x, y, _] = maps.maps[&current]
                .map
                .passive_objects
                .iter()
                .find(|row| row[0] == 1058)
                .unwrap();
            let cmd = DieMonster {
                uid: targets.last().unwrap().monster_unique_id,
                killer: u16::MAX,
                values: Default::default(),
                contributions: vec![],
                position: [x as u16, y as u16],
                random: 0,
            };
            let mut invalid = cmd.clone();
            invalid.position = [u16::MAX; 2];
            assert!(report_death_command(&mut session, &mut store, &invalid)?.is_empty());
            let mut invalid = cmd.clone();
            invalid
                .contributions
                .push((dnf_protocol::peer::MAP_OBJECT_NETWORK, 0, 1, 1));
            assert!(report_death_command(&mut session, &mut store, &invalid)?.is_empty());
            session
                .dungeon
                .as_mut()
                .unwrap()
                .combat
                .masters
                .insert(cmd.uid, 2);
            assert!(report_death_command(&mut session, &mut store, &cmd)?.is_empty());
            session
                .dungeon
                .as_mut()
                .unwrap()
                .combat
                .masters
                .remove(&cmd.uid);
            Some(cmd)
        } else {
            None
        };
        let mut rejected = Vec::new();
        for (i, m) in targets.iter().enumerate() {
            let uid = m.monster_unique_id;
            let killer = if explodes(m) {
                u16::MAX
            } else {
                session.actor_id
            };
            // 模拟客户端死亡动画已结束，保留未确认标记。频道仍以本房存活表判门。
            let index = battle
                .monsters
                .iter()
                .position(|o| o.info.monster_unique_id == uid)
                .unwrap();
            battle.monsters[index].hp = 0;
            let state = &session.dungeon.as_ref().unwrap().combat;
            assert!(state.has_required_monsters() && !battle.open());
            if i + 1 == targets.len() {
                assert!(battle.monsters.iter().all(|m| m.hp == 0));
                assert_eq!(
                    session.play(&mut store, &request, &mut vec![])?,
                    Some(vec![0, 0x14])
                );
            }
            if let Some(cmd) = device.as_ref().filter(|cmd| cmd.uid == uid) {
                assert_eq!(i + 1, targets.len());
                assert_eq!(report_death_command(&mut session, &mut store, cmd)?, [uid]);
                battle.monsters[index].confirm_death()?;
                assert!(report_death_command(&mut session, &mut store, cmd)?.is_empty());
                continue;
            }
            let confirmations = report_blast_death(&mut session, &mut store, uid, killer)?;
            if confirmations.is_empty() {
                rejected.push((uid, m.monster_index, killer));
                continue;
            }
            assert_eq!(confirmations, [uid]);
            battle.monsters[index].confirm_death()?;
            assert!(report_blast_death(&mut session, &mut store, uid, killer)?.is_empty());
        }
        let blocked = session
            .dungeon
            .as_ref()
            .unwrap()
            .combat
            .has_required_monsters();
        let mut out = vec![];
        let reply = session.play(&mut store, &request, &mut out)?;
        assert!(
            rejected.is_empty(),
            "{current} 的 42 未确认 {rejected:?}，开门 {}，过图应答 {reply:?}",
            battle.open()
        );
        assert!(!blocked && battle.open() && reply.is_none());
        let next = StartMap::parse(
            &out.iter()
                .find(|f| f.opcode == START_MAP)
                .context("缺少下一房 29")?
                .body,
        )?;
        assert_eq!(next.position, pos);
        let dungeon = session.dungeon.as_mut().unwrap();
        dungeon.entry.release_loading()?;
        assert_eq!(dungeon.entry.room().unwrap().map_index, next_map);
        let count = dungeon.combat.alive.len();
        let other = dungeon
            .combat
            .alive
            .values()
            .find(|m| m.monster_index == 1040)
            .unwrap()
            .monster_unique_id;
        if let Some(cmd) = &device {
            assert!(report_death_command(&mut session, &mut store, cmd)?.is_empty());
        }
        for uid in [detonated[&1038], detonated[&1039], other] {
            assert!(report_blast_death(&mut session, &mut store, uid, u16::MAX)?.is_empty());
        }
        let dungeon = session.dungeon.as_ref().unwrap();
        assert_eq!(dungeon.combat.alive.len(), count);
        assert!(dungeon.combat.has_required_monsters());
    }
    let dungeon = session.dungeon.as_ref().unwrap();
    // 6018 同时包含四种非自爆模板，逐行核对无击杀者检查。
    let mut boss = Combat::default();
    boss.spawn(&dungeon.entry, &maps, 6018, 1, [4, 2])?;
    let mut denied = BTreeSet::new();
    for (&uid, m) in &boss.alive {
        if matches!(m.monster_index, 1040..=1043) {
            assert!(!boss.scripted_death(&pvf, uid)?);
            denied.insert(m.monster_index);
        }
    }
    assert_eq!(denied, BTreeSet::from([1040, 1041, 1042, 1043]));
    Ok(())
}
