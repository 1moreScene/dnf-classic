//! 使用真实频道角色、DGN 入场扣票和加载校验，推进游戏日而不更改系统时钟。
use super::*;

/// 数据库存量、本人和队伍校验快照应始终一致。
fn check_tickets(store: &Store, session: &Session, count: u32, day: i64) -> Result<()> {
    let (owned, recorded) = store.database.query_row(
        "SELECT additional,refresh_day FROM character_items JOIN character_daily_items USING(character_id,item_id)
         WHERE character_id=1 AND item_id=4183 AND space=0 AND slot=105",
        [], |r| Ok((r.get::<_, u32>(0)?, r.get::<_, i64>(1)?)),
    )?;
    assert_eq!((owned, recorded), (count, day));
    for data in [
        session.loading_data.as_ref().unwrap(),
        store.parties.participant(1)?.1,
    ] {
        let item = data.inventory.item(0, 105).context("缺少邀请函")?;
        assert_eq!((item.id, item.additional), (4183, count));
    }
    Ok(())
}

/// 六点前入塔仅扣一张，换日遇到加载时不改变校验，房间就绪后自动补回一次。
#[test]
fn daily_item_online_tower_loading() -> Result<()> {
    let fixture = crate::db::TestDatabase::new()?;
    let mut store = Store::open(
        &fixture.path,
        &crate::Resources::Files(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client/Script.pvf"),
        ),
    )?;
    let mut session = bloodhell_events::blast_session(&mut store)?;
    let six = crate::stamina::next_day(crate::avatar::now()?);
    let day = crate::stamina::day(six);
    assert_eq!(session.refresh_daily_items(&mut store, six - 2)?.len(), 1);
    check_tickets(&store, &session, 5, day - 1)?;
    session.selecting_dungeon = Some(100);
    let reply = session.select_dungeon(
        &mut store,
        SelectDungeon {
            dungeon_index: 11000,
            dungeon_difficulty: 0,
            mode: 0,
        },
        &mut Vec::new(),
    )?;
    assert_eq!(reply, SelectDungeonReply::Accepted);
    let loading = LoadingValues::from_player(session.loading_data.as_ref().unwrap())?.command(0);
    for at in [six - 1, six] {
        assert!(session.refresh_daily_items(&mut store, at)?.is_empty());
        check_tickets(&store, &session, 4, day - 1)?;
    }
    session.finish_loading(&loading.body())?;
    let changes = session.refresh_daily_items(&mut store, six)?;
    assert_eq!(changes.len(), 1);
    assert_eq!(
        (changes[0].kind, changes[0].opcode),
        (0, dnf_protocol::inventory::UPDATE_ITEM_LIST)
    );
    check_tickets(&store, &session, 5, day)?;
    assert!(session.refresh_daily_items(&mut store, six + 1)?.is_empty());
    // 次日满五张也登记，不能在领满后消耗又借重新选角补票。
    assert!(
        session
            .refresh_daily_items(&mut store, six + 86400)?
            .is_empty()
    );
    check_tickets(&store, &session, 5, day + 1)?;
    Ok(())
}
