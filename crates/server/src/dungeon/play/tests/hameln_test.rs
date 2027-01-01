//! 从迷乱之村入口按通道走完三次领主房。战斗、移动和结算均经过频道命令入口。
use super::*;
use rand::{SeedableRng, rngs::StdRng};

/// 不使用 GM 清场。即使假领主先死，剩余敌人也要逐个经过 42 和 38。
fn clear_room(session: &mut Session, store: &mut Store, stages: &mut Vec<u16>) -> Result<()> {
    let run = session.dungeon.as_ref().unwrap();
    let pos = run.entry.room().unwrap().start.position;
    let target = run.entry.layout().unwrap().info.boss_position;
    let mut rows = run
        .combat
        .alive
        .values()
        .filter(|m| m.is_box_monster == 0)
        .cloned()
        .collect::<Vec<_>>();
    rows.sort_by_key(|m| !run.combat.dummy_bosses.contains(&m.monster_unique_id));
    for row in rows {
        let uid = row.monster_unique_id;
        let dummy = row.monster_index == 1078;
        let boss = row.monster_index == 1077;
        if dummy || boss {
            stages.push(row.monster_index);
            assert_eq!(row.monster_type, if dummy { 1 } else { 3 });
            assert_eq!(pos == target, boss);
            let mut body = session.actor_id.to_le_bytes().to_vec();
            body.extend(uid.to_le_bytes());
            body.extend(
                LoadingValues::skill_value(session.loading_data.as_ref().unwrap(), 0)?
                    .to_le_bytes(),
            );
            let mut out = Vec::new();
            let request = Frame {
                kind: 1,
                opcode: BOSS_CHECK,
                body,
            };
            assert!(session.play(store, &request, &mut out)?.is_none());
            assert_eq!(out.len(), 1);
            assert_eq!(out[0].opcode, BOSS_CHECK);
            let [lo, hi] = uid.to_le_bytes();
            assert_eq!(
                out[0].body,
                if dummy {
                    vec![0, 21]
                } else {
                    vec![1, 1, lo, hi]
                }
            );
            let state = &session.dungeon.as_ref().unwrap().combat;
            assert_eq!(state.boss_clear.is_some(), boss);
            assert!(!state.cleared());
        }
        let cmd = DieMonster {
            uid,
            killer: session.actor_id,
            values: [0; 4],
            contributions: vec![],
            position: [0; 2],
            random: 0,
        };
        let frame = Frame {
            kind: 1,
            opcode: DIE_MONSTER,
            body: cmd.body()?,
        };
        let mut out = Vec::new();
        assert!(session.play(store, &frame, &mut out)?.is_none());
        let mut replies = out.iter().filter(|f| f.opcode == MONSTER_DIED);
        let died = MonsterDied::parse(&replies.next().context("缺少死亡确认")?.body)?;
        assert!(replies.next().is_none());
        assert_eq!((died.uid, died.boss), (uid, dummy.then_some(target)));
        let mark = out.iter().find(|f| f.opcode == CITRIS_NOTIFICATION_50);
        if row.role() == 1 {
            let mark = mark.context("缺少精英印记同步")?;
            assert_eq!((mark.kind, mark.body.as_slice()), (0, &[died.marks][..]));
        } else {
            assert!(mark.is_none());
        }
        let state = &session.dungeon.as_ref().unwrap().combat;
        let last = stages.len() == 3 && !state.has_required_monsters();
        assert_eq!(state.cleared(), last);
        assert_eq!(
            out.iter().filter(|f| f.opcode == DUNGEON_CLEAR).count(),
            usize::from(last)
        );
        if dummy {
            assert!(state.has_required_monsters() && state.bosses.is_empty());
            assert!(state.dummy_bosses.is_empty());
            assert_eq!(state.kills[3], 0);
        }
        if dummy || boss {
            let mut duplicate = Vec::new();
            assert!(session.play(store, &frame, &mut duplicate)?.is_none());
            assert!(duplicate.is_empty());
        }
    }
    Ok(())
}

/// 真实过门，区分普通回访和领主坐标重载，核对疲劳写入与上一房掉落的去留。
fn move_room(session: &mut Session, store: &mut Store, pos: [u8; 2]) -> Result<()> {
    let run = session.dungeon.as_ref().unwrap();
    let old = run.entry.loaded_room(pos).map(|r| r.start.map_random_seed);
    let boss = run.entry.layout().unwrap().info.boss_position == pos;
    let gate = run
        .entry
        .room()
        .unwrap()
        .gates
        .iter()
        .find(|g| g.destination == Some(pos.map(i32::from)))
        .context("缺少通道")?;
    let [x, y, w, h] = gate.area();
    let body = MoveMap {
        position: pos,
        actor_position: [(x + w / 2) as u32, (y + h / 2) as u32],
        value_490033: 0,
        values_54: [0; 4],
        values_6c: [0; 4],
        random: 0,
    }
    .body();
    let previous: Vec<_> = run
        .combat
        .ground
        .iter()
        .filter_map(|(id, (p, _))| (*p == pos).then_some(*id))
        .collect();
    let before = crate::stamina::fatigue(&store.database, 1)?.used;
    let mut out = Vec::new();
    let cmd = Frame {
        kind: 1,
        opcode: MOVE_MAP,
        body,
    };
    assert_eq!(session.play(store, &cmd, &mut out)?, None);
    let start = StartMap::parse(
        &out.iter()
            .find(|f| f.opcode == START_MAP)
            .context("缺少通知 29")?
            .body,
    )?;
    assert_eq!(start.position, pos);
    let run = session.dungeon.as_mut().unwrap();
    run.entry.release_loading()?;
    assert_eq!(
        crate::stamina::fatigue(&store.database, 1)?.used,
        before + u16::from(old.is_none())
    );
    if let Some(seed) = old {
        if boss {
            assert!(matches!(start.info, MapInfo::Recreate(_)));
            assert!(
                previous
                    .iter()
                    .all(|id| !run.combat.ground.contains_key(id))
            );
        } else {
            assert_eq!(start.info, MapInfo::Reuse);
            assert_eq!(start.map_random_seed, seed);
            assert!(previous.iter().all(|id| run.combat.ground.contains_key(id)));
        }
    } else {
        assert!(matches!(start.info, MapInfo::Create(_)));
    }
    if boss {
        let data = match &start.info {
            MapInfo::Create(data) | MapInfo::Recreate(data) => data,
            _ => unreachable!(),
        };
        let m = data
            .monsters
            .iter()
            .find(|m| m.monster_type == 3)
            .context("缺少领主摆放")?;
        assert_eq!(
            run.combat.dummy_bosses.contains(&m.monster_unique_id),
            m.monster_index == 1078
        );
        assert_eq!(
            run.combat.bosses.contains_key(&m.monster_unique_id),
            m.monster_index == 1077
        );
    }
    Ok(())
}

/// 两条实际路线分别覆盖连续两次重载和隔着普通旧房折返，三种形状都出现。
#[test]
fn hameln_dummy_route() -> Result<()> {
    let fixture = crate::db::TestDatabase::new()?;
    let mut store = Store::open(
        &fixture.path,
        &crate::Resources::Files(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client/Script.pvf"),
        ),
    )?;
    let mut session = bloodhell_events::blast_session(&mut store)?;
    session.loading_mask = Some(0);
    let pvf = archive()?;
    let maps = store.maps.clone().unwrap();
    let world = WorldMap::load(&pvf, 7)?;
    let mut random = StdRng::seed_from_u64(51);
    for (first, route, path) in [
        (
            [0, 0],
            [[1, 0], [0, 0]],
            vec![[1, 0], [0, 0], [1, 0], [0, 0]],
        ),
        (
            [1, 0],
            [[0, 1], [1, 0]],
            vec![[1, 0], [0, 0], [0, 1], [0, 0], [1, 0]],
        ),
    ] {
        let mut entry = DungeonEntry::select(
            &pvf,
            &world,
            60,
            SelectDungeon {
                dungeon_index: 51,
                dungeon_difficulty: 0,
                mode: 0,
            },
        )?;
        let info = DungeonInfo {
            dungeon_index: 51,
            dungeon_difficulty: 0,
            maze_index: 0,
            boss_position: first,
            seal_door_position: [0; 2],
        };
        entry.notify(&pvf, &maps, &Notification::DungeonInfo(info).frame()?)?;
        let mut combat = Combat::default();
        let mut routes = BTreeSet::new();
        for _ in 0..128 {
            combat.build_dummy_route(&entry, &mut random)?;
            let steps: Vec<_> = combat.dummy_route.iter().copied().collect();
            assert_eq!(steps.len(), 2);
            assert_ne!(first, steps[0]);
            assert_ne!(steps[0], steps[1]);
            routes.insert(steps);
        }
        assert_eq!(routes.len(), 4);
        assert!(routes.contains(&route[..]));
        combat.dummy_route = route.into();
        let (position, ids) = &entry.layout().unwrap().starts[0];
        let data = combat.prepare_room(
            &pvf,
            &entry,
            &maps,
            ids[0],
            1,
            *position,
            &store.database,
            1,
        )?;
        let invalid = StartMap {
            position: *position,
            map_random_seed: 1,
            dungeon_flags: 0,
            info: MapInfo::Recreate(data.clone()),
        };
        assert!(
            entry
                .notify(
                    &pvf,
                    &maps,
                    &Notification::StartMap(invalid.clone()).frame()?
                )
                .is_err()
        );
        let start = StartMap {
            info: MapInfo::Create(data),
            ..invalid
        };
        entry.notify(&pvf, &maps, &Notification::StartMap(start).frame()?)?;
        entry.release_loading()?;
        let expected = LoadingValues::from_player(session.loading_data.as_ref().unwrap())?;
        session.dungeon = Some(crate::dungeon::Instance {
            entry,
            combat,
            expected,
        });
        let mut stages = Vec::new();
        for pos in [[2, 3], [1, 3], [1, 2], [1, 1], [2, 1], [2, 0]]
            .into_iter()
            .chain(path)
        {
            clear_room(&mut session, &mut store, &mut stages)?;
            assert!(!session.dungeon.as_ref().unwrap().combat.cleared());
            move_room(&mut session, &mut store, pos)?;
        }
        clear_room(&mut session, &mut store, &mut stages)?;
        assert_eq!(stages, [1078, 1078, 1077]);
        let run = session.dungeon.as_ref().unwrap();
        assert!(run.combat.cleared() && run.combat.dummy_route.is_empty());
        assert_eq!(run.combat.kills[3], 1);
    }
    Ok(())
}
