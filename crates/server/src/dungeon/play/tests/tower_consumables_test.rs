//! 固定本层地面道具，沿用正式的拾取、用药、离场和 MySQL 库存事务。
use super::*;
use dnf_protocol::inventory::{UPDATE_ITEM_LIST, UseStackable};

/// 固定抽取结果，走正式的地面 UID、命令 46 和通知 39、14，返回真正入包的槽号。
fn pickup(session: &mut Session, store: &mut Store, id: u32) -> Result<u16> {
    let run = session.dungeon.as_mut().context("缺少单人副本")?;
    let room = run.entry.room().context("未进入塔房")?;
    let state = &mut run.combat;
    let rules = state.rules.as_mut().context("缺少掉落规则")?;
    let drops = rules.instantiate(
        &store.archive,
        39,
        vec![(id, 2)],
        &mut state.next_drop,
        &mut rand::rng(),
    )?;
    assert_eq!(drops.len(), 1);
    let item = drops[0];
    state.ground.insert(item.uid, (room.start.position, item));
    let request = GetItem {
        uid: item.uid,
        kind: 0,
        actor_position: [250, 168],
        item_position: [250, 168],
        random: [0; 2],
    };
    let mut out = vec![];
    let reply = session.play(
        store,
        &Frame {
            kind: 1,
            opcode: GET_ITEM,
            body: request.body(),
        },
        &mut out,
    )?;
    assert_eq!(reply, Some(vec![1]));
    assert_eq!(
        out.iter().map(|f| f.opcode).collect::<Vec<_>>(),
        [ITEM_PICKED, UPDATE_ITEM_LIST]
    );
    let slot = u16::from_le_bytes(out[0].body[10..12].try_into()?);
    assert!(
        !session
            .dungeon
            .as_ref()
            .unwrap()
            .combat
            .ground
            .contains_key(&item.uid)
    );
    check_count(session, store, slot, id, 2)?;
    Ok(slot)
}

/// 独立核对数据库、当前连接和选图名册中的主背包，数量零时三处都不得残留。
fn check_count(session: &Session, store: &Store, slot: u16, id: u32, count: u32) -> Result<()> {
    let stored: u32 = store.database.query_row(
        "SELECT COALESCE(SUM(additional),0) FROM character_items WHERE character_id=1 AND space=0 AND slot=?1 AND item_id=?2",
        crate::db::params![slot, id],
        |r| r.get(0),
    )?;
    assert_eq!(stored, count, "{id}");
    for data in [
        session.loading_data.as_ref().unwrap(),
        store.parties.participant(1)?.1,
    ] {
        assert_eq!(
            data.inventory.item(0, slot).map(|i| (i.id, i.additional)),
            (count != 0).then_some((id, count))
        );
    }
    Ok(())
}

/// 每次从刚更新的库存生成命令 47，避免旧校验值被误当作冷却或塔内限制。
fn consume(session: &mut Session, store: &mut Store, slot: u16, accepted: bool) -> Result<()> {
    let data = session.loading_data.as_ref().unwrap();
    let item = data.inventory.item(0, slot).context("缺少药水")?;
    let (id, count) = (item.id, item.additional);
    let req = UseStackable {
        slot,
        check: data.inventory_value()? ^ session.loading_mask.unwrap(),
    };
    let mut out = vec![];
    let reply = session.use_stackable(store, &req.body(), &mut out)?;
    if accepted {
        assert_eq!(reply, req.success(), "{id}");
        assert_eq!(out.len(), 1);
        assert_eq!((out[0].kind, out[0].opcode), (0, UPDATE_ITEM_LIST));
    } else {
        assert_eq!(reply, [0, 19, 0], "{id}");
        assert!(out.is_empty());
    }
    check_count(session, store, slot, id, count - u32::from(accepted))
}

/// 死亡之塔仅允许塔药，迷妄之塔允许普通药。冷却按组共享，回城只移除塔内临时道具。
#[test]
fn tower_use_stackable() -> Result<()> {
    for dungeon_index in [11000, 11001] {
        let fixture = crate::db::TestDatabase::new()?;
        let mut store = Store::open(
            &fixture.path,
            &crate::Resources::Files(
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client/Script.pvf"),
            ),
        )?;
        let mut session = bloodhell_events::blast_session(&mut store)?;
        session.refresh_daily_items(&mut store, crate::avatar::now()?)?;
        session.selecting_dungeon = Some(100);
        let reply = session.select_dungeon(
            &mut store,
            SelectDungeon {
                dungeon_index,
                dungeon_difficulty: 0,
                mode: 0,
            },
            &mut vec![],
        )?;
        assert_eq!(reply, SelectDungeonReply::Accepted);
        let loading =
            LoadingValues::from_player(session.loading_data.as_ref().unwrap())?.command(0x5566);
        session.finish_loading(&loading.body())?;
        let start = Frame {
            kind: 1,
            opcode: DEATHTOWER_STAGE_COMMAND,
            body: vec![1],
        };
        assert_eq!(
            session.play(&mut store, &start, &mut vec![])?,
            Some(vec![1])
        );
        let normal = pickup(&mut session, &mut store, 1110)?;
        consume(&mut session, &mut store, normal, dungeon_index == 11001)?;
        consume(&mut session, &mut store, normal, false)?;
        if dungeon_index == 11000 {
            let health = pickup(&mut session, &mut store, 6516)?;
            let small = pickup(&mut session, &mut store, 6522)?;
            let mana = pickup(&mut session, &mut store, 6517)?;
            let haste = pickup(&mut session, &mut store, 6518)?;
            let sacred = pickup(&mut session, &mut store, 6519)?;
            let flask = pickup(&mut session, &mut store, 6507)?;
            let other_flask = pickup(&mut session, &mut store, 6508)?;
            consume(&mut session, &mut store, health, true)?;
            consume(&mut session, &mut store, health, false)?;
            consume(&mut session, &mut store, small, false)?;
            consume(&mut session, &mut store, mana, true)?;
            // 两种增益药的 STK 没有冷却组。先后成功后各自拒绝立即复用。
            for id in [6518, 6519] {
                let rule = store.equipment.1.stackables[&id].cool_time;
                assert_eq!((rule.group, rule.duration_ms), (None, 10000));
            }
            consume(&mut session, &mut store, haste, true)?;
            consume(&mut session, &mut store, sacred, true)?;
            consume(&mut session, &mut store, haste, false)?;
            consume(&mut session, &mut store, sacred, false)?;
            // 普通 [waste] 分支没有额外效果，扣一件后仍按组 10 拦截另一种道具。
            for id in [6507, 6508] {
                let rule = store.equipment.1.stackables[&id].cool_time;
                assert_eq!((rule.group, rule.duration_ms), (Some(10), 10000));
            }
            consume(&mut session, &mut store, flask, true)?;
            consume(&mut session, &mut store, other_flask, false)?;
            // 只推进该会话物品计时基准。组 1 的截止点取 6516 的 STK，组 2 不受其限制。
            let rule = store.equipment.1.stackables[&6516].cool_time;
            let other = store.equipment.1.stackables[&6522].cool_time;
            assert_eq!(
                (rule.group, other.group, rule.duration_ms),
                (Some(1), Some(1), 10000)
            );
            let (origin, times) = session
                .dungeon
                .as_mut()
                .unwrap()
                .combat
                .recovery
                .get_mut(&1)
                .unwrap();
            assert!(times.cooling(6522, other, rule.duration_ms - 1));
            assert!(!times.cooling(6522, other, rule.duration_ms));
            *origin -= std::time::Duration::from_millis(rule.duration_ms.try_into()?);
            consume(&mut session, &mut store, small, true)?;
            session.giveup_game(&mut store)?;
            for (slot, id) in [
                (health, 6516),
                (small, 6522),
                (mana, 6517),
                (haste, 6518),
                (sacred, 6519),
                (flask, 6507),
                (other_flask, 6508),
            ] {
                check_count(&session, &store, slot, id, 0)?;
            }
            check_count(&session, &store, normal, 1110, 2)?;
        } else {
            session.giveup_game(&mut store)?;
            check_count(&session, &store, normal, 1110, 1)?;
        }
    }
    Ok(())
}
