//! 真实隔离数据库按角色发放物品，并从角色重登通知验证装备实例。
use super::*;
use wire::player::PlayerData;

/// 发放结果走与在线玩家相同的 UPDATE_ITEM_LIST。
fn grant(store: &Store, tx: &Connection, row: &Stored, id: u32, qty: u32) -> Result<Vec<Item>> {
    let update = store
        .store_item(tx, row, id, qty, 0, 0)?
        .context("grant failed")?;
    assert_eq!(update.opcode, UPDATE_ITEM_LIST);
    let list = ItemList::parse(&update.body, false)?;
    assert_eq!(list.space, 7);
    Ok(list.items)
}

/// 每次换位从数据库取新快照，拒绝过期的来源和目标。
fn change(
    store: &Store,
    tx: &Connection,
    row: &Stored,
    bag: (u16, u32),
    equipped: (u16, u32),
) -> Result<bool> {
    store.exchange(
        tx,
        row,
        7,
        Cell {
            slot: bag.0,
            id: bag.1,
        },
        Cell {
            slot: equipped.0,
            id: equipped.1,
        },
        &store.inventory(tx, row, true)?,
    )
}

/// 同种宠物要保留不同 UID。蛋和胶囊不能直接穿入 19，等级不够或颜色不符不能解封。
#[test]
fn creature_inventory_store_equipment_and_expiry() -> Result<()> {
    let fixture = crate::db::TestDatabase::new()?;
    let pvf = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client/Script.pvf");
    let mut store = Store::open(&fixture.path, &crate::Resources::Files(pvf))?;
    fixture.connect(&[1])?;
    let mut row = store.list(1)?.pop().unwrap();
    let tx = store.database.unchecked_transaction()?;
    let same = grant(&store, &tx, &row, 63000, 2)?;
    assert_eq!(same.len(), 2);
    assert_ne!(same[0].additional, same[1].additional);
    let give = |id| -> Result<_> { Ok(grant(&store, &tx, &row, id, 1)?.remove(0)) };
    let egg = give(63006)?;
    let capsule = give(63005)?;
    let pentabas = give(63001)?;
    let red = give(63501)?;
    let green = give(64501)?;
    assert_eq!(
        (egg.slot, capsule.slot, pentabas.slot, red.slot, green.slot),
        (2, 3, 4, 140, 141)
    );
    assert_eq!(
        (egg.additional, capsule.additional, green.sealed),
        (1, 1, 1)
    );
    for (amount, expected) in [(2, 2), (3, 5)] {
        let feed = &grant(&store, &tx, &row, 24, amount)?[0];
        assert_eq!((feed.slot, feed.additional), (189, expected));
    }
    let swap = |bag, equipped| change(&store, &tx, &row, bag, equipped);
    assert!(!swap((2, 63006), (19, 0))?);
    assert!(!swap((3, 63005), (19, 0))?);
    assert!(!swap((140, 63501), (20, 0))?);
    assert!(swap((0, 63000), (19, 0))?);
    assert!(!swap((140, 63501), (20, 0))?);
    assert!(!swap((141, 64501), (22, 0))?);
    assert!(swap((1, 63000), (19, 63000))?);
    assert_eq!(
        store.creature(&tx, row.id)?.unwrap().uid,
        i64::from(same[1].additional)
    );
    assert!(swap((4, 63001), (19, 63000))?);
    assert!(!swap((141, 64501), (20, 0))?);
    assert!(swap((141, 64501), (22, 0))?);
    assert!(swap((140, 63501), (20, 0))?);
    let inventory = store.inventory(&tx, &row, true)?;
    assert!(
        inventory
            .iter()
            .any(|(s, i, _)| (*s, i.slot, i.id, i.sealed) == (3, 22, 64501, 0))
    );
    assert_eq!(
        tx.query_row(
            "SELECT COUNT(*) FROM character_creatures WHERE character_id=1",
            [],
            |r| r.get::<_, u32>(0)
        )?,
        3
    );
    tx.commit()?;

    let (frames, ..) = store.player_frames(&mut row, 17, crate::stamina::Phase::Login)?;
    assert_eq!(frames[0].opcode, wire::creature::CREATURE_ITEM_LIST);
    let mut data = PlayerData {
        actor_id: Some(17),
        ..Default::default()
    };
    for frame in &frames {
        data.receive(frame.opcode, &frame.body)?;
    }
    assert_eq!(data.creatures.len(), 3);
    assert_eq!(data.active_creature_uid(), Some(pentabas.additional));
    assert!(data.active_creature().unwrap().alive());
    assert_eq!(
        data.inventory.item(7, 4).unwrap().additional,
        same[1].additional
    );
    assert_eq!(
        data.inventory.item(7, 1).unwrap().additional,
        same[0].additional
    );
    assert_eq!(data.inventory.item(7, 189).unwrap().additional, 5);
    let tx = store.database.unchecked_transaction()?;
    // 切换实例保留各自饲料截止时间。恢复 188 时不得重复发送 185 或丢失其他物品效果。
    let end = now()? + 300;
    tx.execute(
        "INSERT INTO creature_feed_effects(creature_uid,item_id,expires_at_ms,cooldown_until_ms,charge_rate)
         VALUES(?1,24,?2,0,-20)",
        params![pentabas.additional, end * 1000],
    )?;
    tx.execute(
        "INSERT INTO character_timed_items(character_id,item_id,kind,group_id,expires_at)
         VALUES(?1,24,0,24,?2),(?1,?3,1,?3,?2)",
        params![row.id, end, dnf_game::inventory::UPGRADE_POTION],
    )?;
    let mut updates = Vec::new();
    let swap = |bag, equipped| change(&store, &tx, &row, bag, equipped);
    assert!(swap((1, 63000), (19, 63001))?);
    crate::timed_items::restore_effects(&tx, row.id, &mut updates, true)?;
    assert!(updates.is_empty());
    assert!(swap((0, 0), (19, 63000))?);
    assert!(swap((141, 0), (22, 64501))?);
    assert!(!swap((141, 64501), (22, 0))?);
    assert!(swap((1, 63001), (19, 0))?);
    crate::timed_items::restore_effects(&tx, row.id, &mut updates, true)?;
    assert_eq!(updates.len(), 1);
    assert_eq!(updates[0].opcode, wire::inventory::EFFECT_ITEM_INFO);
    let effects = wire::inventory::cooltime_item_info(&updates[0].body)?;
    assert_eq!(effects.len(), 2);
    assert_eq!(effects[0].0, dnf_game::inventory::UPGRADE_POTION);
    assert_eq!(effects[1].0, 24);
    assert!(effects.iter().all(|(_, seconds)| (1..=300).contains(seconds)));
    tx.execute(
        "UPDATE character_items SET expires_at=1 WHERE character_id=1 AND creature_uid=?1",
        [pentabas.additional],
    )?;
    let (_, _, worn, lost_creature) = store.expire(&tx, row.id)?;
    assert!(worn && lost_creature);
    assert!(store.creature(&tx, row.id)?.is_none());
    assert_eq!(
        tx.query_row(
            "SELECT COUNT(*) FROM character_creatures WHERE character_id=1",
            [],
            |r| r.get::<_, u32>(0)
        )?,
        2
    );
    tx.commit()?;
    Ok(())
}
