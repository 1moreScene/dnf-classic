//! 以固定的单调时钟间隔复查副本支出、休息恢复、饥饿和返城。
use super::*;

#[test]
/// 切场前的时间按旧场景结算，切换装备不能把上一只的支出扣给下一只。
fn creature_clock_boundary() {
    let mut clock = Clock::default();
    let mut now = Instant::now();
    let second = Duration::from_secs(1);
    assert_eq!(clock.sample(now, Some(1), true), (Duration::ZERO, false));
    now += second;
    assert_eq!(clock.sample(now, Some(1), false), (second, true));
    now += second;
    assert_eq!(clock.sample(now, Some(1), true), (second, false));
    now += second;
    assert_eq!(clock.sample(now, Some(2), true), (second, false));
}

#[test]
/// 三只同种实例同时在线，只有穿戴者消耗，背包中一只休息、另一只免消耗。
fn creature_clock_storage() -> Result<()> {
    let fixture = crate::db::TestDatabase::new()?;
    let pvf = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client/Script.pvf");
    let mut store = Store::open(&fixture.path, &crate::Resources::Files(pvf))?;
    fixture.connect(&[1])?;
    let mut row = store.list(1)?.pop().unwrap();
    let tx = store.database.unchecked_transaction()?;
    for (space, slot) in [(3, 19), (7, 0), (7, 1)] {
        tx.execute(
            "INSERT INTO character_items(character_id,space,slot,item_id) VALUES(?1,?2,?3,63003)",
            params![row.id, space, slot],
        )?;
        let uid = store.ensure_creature(&tx, row.id, space, slot, 63003)?;
        tx.execute(
            "UPDATE character_creatures SET stomach=?1,no_charge=?2 WHERE creature_uid=?3",
            params![if space == 3 { 2 } else { 50 }, slot == 1, uid],
        )?;
    }
    tx.commit()?;
    let (frames, ..) = store.player_frames(&mut row, 17, crate::stamina::Phase::Login)?;
    let mut data = PlayerData {
        actor_id: Some(17),
        ..Default::default()
    };
    for f in frames {
        data.receive(f.opcode, &f.body)?;
    }
    let uid = data.active_creature_uid().unwrap();
    let rested = data.inventory.item(7, 0).unwrap().additional;
    let free = data.inventory.item(7, 1).unwrap().additional;
    let step = |data: &mut PlayerData, seconds, spend, dungeon| -> Result<Vec<u16>> {
        let frames = store.advance_creatures(
            &row,
            17,
            data,
            Duration::from_secs(seconds),
            spend,
            dungeon,
        )?;
        for f in &frames {
            data.receive(f.opcode, &f.body)?;
        }
        Ok(frames.iter().map(|f| f.opcode).collect())
    };
    let ops = step(&mut data, 30, true, true)?;
    assert!(!ops.contains(&CREATURE_DIE));
    assert_eq!(data.creatures[&uid].stomach, 1);
    assert_eq!(data.creatures[&free].stomach, 100);
    let saved = || {
        store.database.query_row(
            "SELECT stomach FROM character_creatures WHERE creature_uid=?1",
            [uid],
            |r| r.get::<_, f64>(0),
        )
    };
    assert_eq!(saved()?, 1.5);
    let ops = step(&mut data, 330, true, true)?;
    assert!(ops.contains(&CREATURE_DIE));
    assert_eq!(saved()?, 0.);
    assert_eq!(data.creatures[&rested].stomach, 51);
    assert!(!data.creatures[&uid].alive());
    assert!(!step(&mut data, 60, true, true)?.contains(&CREATURE_DIE));
    assert!(step(&mut data, 0, true, false)?.contains(&CREATURE_REVIVAL));
    assert_eq!(saved()?, 1.);
    assert!(data.creatures[&uid].alive());
    step(&mut data, 360, false, false)?;
    assert_eq!(saved()?, 2.);
    step(&mut data, 36000, false, false)?;
    assert_eq!(saved()?, 100.);
    Ok(())
}
