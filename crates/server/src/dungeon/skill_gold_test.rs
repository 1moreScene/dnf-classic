/// 验证召唤桑德尔一级实际扣费、未学习、余额不足、恰好用尽和错误金额。
#[test]
fn summoner_sandor_gold() -> Result<()> {
    use dnf_protocol::inventory::{CNRDInventory, Item, Material};
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&a)?;
    let rules = dnf_game::character::equipment::EquipmentRules::load(&a)?;
    let b = rules.collect(&a, &catalog, 3, &[])?;
    let skill = [[0, 44, 1]];
    assert!(matches_cost(&a, 3, &skill, &b, 110)?);
    assert!(!matches_cost(&a, 3, &skill, &b, 109)?);
    assert!(!matches_cost(&a, 3, &[], &b, 110)?);
    // 同次请求的未知技能、未学技能或无金币消耗的技能都不能遮挡后续合法项。
    let mixed = [[0, u8::MAX, 1], [1, 4, 1], [2, 44, 1]];
    assert!(matches_cost(&a, 3, &mixed, &b, 110)?);
    assert!(!matches_cost(&a, 3, &[[0, 44, 0]], &b, 110)?);
    assert!(!matches_cost(&a, u8::MAX, &mixed, &b, 110)?);
    let rod = dnf_protocol::player::EquippedItem {
        slot: 9,
        id: 33655,
        additional: 0,
        attribute: 0,
        durability: 1,
        look: 0,
        enchant: 0,
        enhance_type: 0,
        enhance_value: 0,
        avatar_sockets: vec![],
    };
    let equipped = rules.collect(&a, &catalog, 3, &[rod])?;
    assert!(matches_cost(&a, 3, &skill, &equipped, 120)?);
    assert!(!matches_cost(&a, 3, &skill, &equipped, 110)?);
    assert!(matches_cost(&a, 3, &[[0, 44, 20]], &b, 300)?);
    let mut inv = CNRDInventory::default();
    inv.spaces.entry(0).or_default().insert(
        0,
        Item {
            slot: 0,
            id: 0,
            additional: 110,
            ..Default::default()
        },
    );
    let cost = Material {
        slot: 0,
        id: 0,
        amount: 110,
    };
    let list = Material::remaining(&[cost.clone()], &inv)?;
    inv.apply(&list.body(false)?, false)?;
    assert_eq!(inv.spaces[&0][&0].additional, 0);
    assert!(Material::remaining(&[cost], &inv).is_err());
    Ok(())
}

/// 由原 487D50 编解码到真实库存表，检查同批物品冲突回滚、精确扣款和旧快照重放。
#[test]
fn summoner_material_transaction() -> Result<()> {
    use dnf_protocol::inventory::{Item, Material};
    let fixture = crate::db::TestDatabase::new()?;
    let mut db = fixture.connect(&[1])?;
    db.execute_batch("INSERT INTO character_progress(character_id,gold) VALUES(1,110);")?;
    let mut data = PlayerData::default();
    let gold = Material {
        slot: 0,
        id: 0,
        amount: 110,
    };
    let cube = Material {
        slot: 169,
        id: 3037,
        amount: 1,
    };
    for item in [&gold, &cube] {
        data.inventory.spaces.entry(0).or_default().insert(
            item.slot,
            Item {
                slot: item.slot,
                id: item.id,
                additional: item.amount,
                ..Default::default()
            },
        );
    }
    for (rows, accepted, balance) in [
        (vec![gold.clone(), cube], false, 110u32),
        (vec![gold.clone()], true, 0),
        (vec![gold], false, 0),
    ] {
        let (parsed, _) = Material::parse(&Material::body(&rows, 0)?)?;
        let _ = Material::remaining(&parsed, &data.inventory)?;
        {
            let tx = db.transaction()?;
            let ok = consume(&tx, 1, &data, &parsed)?;
            assert_eq!(ok, accepted);
            if ok {
                tx.commit()?;
            }
        }
        let left = db.query_row(
            "SELECT gold FROM character_progress WHERE character_id=?1",
            [1i64],
            |row| row.get::<_, u32>(0),
        )?;
        assert_eq!(left, balance);
    }
    Ok(())
}
