//! 真实 PVF 模板、临时数据库和正式频道的物品分配事务。
use super::*;
use rand::{SeedableRng, rngs::StdRng};

/// 四席有空位、满栏及死亡的组合，验证顺位只在合资格成员中轮转。
#[test]
fn dungeon_loot_dice() {
    let mut rng = StdRng::seed_from_u64(39);
    for _ in 0..1000 {
        let (winner, dice, next) = roll_winner(
            [true, false, false, true],
            [false, false, false, true],
            true,
            0,
            &mut rng,
        )
        .unwrap();
        assert_eq!(next, 1);
        assert_eq!(dice[1..3], [0, 0]);
        assert!((71..=99).contains(&dice[3]));
        assert_ne!(dice[0], dice[3]);
        assert_eq!(dice[winner], *dice.iter().max().unwrap());
    }
    assert!(roll_winner([false; 4], [false; 4], true, 0, &mut rng).is_none());
}

/// 先取消或拒绝，再用相同 UID 领取。记录 39 公布点数，14 只给胜者。
#[test]
fn dungeon_loot_party() -> Result<()> {
    let pvf = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&pvf)?;
    let mut rules = RewardRules::load(&pvf)?;
    let mut rng = StdRng::seed_from_u64(46);
    let drops = rules.instantiate(
        &pvf,
        30,
        vec![(10114, 1), (27675, 1), (3015, 1), (1199, 1)],
        &mut 0,
        &mut rng,
    )?;
    assert_eq!(drops.len(), 4);
    assert!(drops[3].is_gold() && drops[3].additional >= 50);
    let db = crate::db::Connection::open_in_memory()?;
    db.execute_batch("CREATE TABLE characters(character_id INTEGER PRIMARY KEY); INSERT INTO characters VALUES(1),(2),(3);")?;
    crate::player_store::schema(&db)?;
    let mut run = Combat {
        rules: Some(rules),
        ..Default::default()
    };
    for item in &drops {
        run.ground.insert(item.uid, ([0, 0], *item));
    }
    let seats = [Some((11, 1)), Some((22, 2)), None, Some((33, 3))];
    let party = Some((&catalog, [0; 4]));
    let mut updates = vec![];
    run.dead.insert(22);
    for slot in dnf_protocol::inventory::EQUIPMENT_SLOTS {
        db.execute("INSERT INTO character_items(character_id,space,slot,item_id,additional) VALUES(1,0,?1,27675,0)",[slot])?;
    }
    // 选择直接拾取时不把满栏者的物品让给其他人。
    assert_eq!(
        run.distribute(1, [0, 0], 11, &db, seats, &mut updates, party, false)?
            .unwrap_err(),
        4
    );
    assert!(run.ground.contains_key(&1) && updates.is_empty());
    for (uid, roll) in [(1, true), (2, false)] {
        let frame = run
            .distribute(uid, [0, 0], 11, &db, seats, &mut updates, party, roll)?
            .unwrap();
        assert_eq!(frame.opcode, ITEM_PICKED);
        assert_eq!(&frame.body[4..7], &[0, 0, 0]);
        assert_ne!(frame.body[7], 0);
        assert_eq!(&frame.body[8..10], &33u16.to_le_bytes());
        assert_eq!(updates.last().unwrap().0, 33);
        assert_eq!(
            run.distribute(uid, [0, 0], 33, &db, seats, &mut updates, party, true)?
                .unwrap_err(),
            0x15
        );
    }
    let frame = run
        .distribute(3, [0, 0], 11, &db, seats, &mut updates, party, true)?
        .unwrap();
    assert_eq!(&frame.body[4..8], &[0; 4]);
    assert_eq!(updates.last().unwrap().0, 11);
    assert_eq!(updates.len(), 3);
    let rows:Vec<_>=db.prepare("SELECT character_id,item_id,additional,durability FROM character_items WHERE character_id<>1 ORDER BY slot")?
        .query_map([],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,u32>(1)?,r.get::<_,u32>(2)?,r.get::<_,u16>(3)?)))?.collect::<crate::db::Result<_>>()?;
    assert_eq!(
        rows,
        drops[..2]
            .iter()
            .map(|i| (3, i.index, i.additional, i.durability))
            .collect::<Vec<_>>()
    );
    Ok(())
}
