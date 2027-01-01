/// 以实际 PVF 装备和背包表检查原余额门槛、满栏转寄、扣款及种子落库。
#[test]
fn paid_card_atomic() -> Result<()> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client/Script.pvf");
    let pvf = Archive::open(&path, &dnf_pvf::KeyMaterial::default())?;
    let mut rules = RewardRules::load(&pvf)?;
    let mut rng = rand::rng();
    let (index, seed) = (0..100)
        .find_map(|_| {
            rules
                .clear_equipment(&pvf, 20, 0, "event", 1., &mut rng)
                .transpose()
        })
        .context("empty reward table")??;
    let fixture = crate::db::TestDatabase::new()?;
    let db = fixture.connect(&[1])?;
    db.execute_batch("INSERT INTO character_progress(character_id,gold) VALUES(1,99)")?;
    let world = crate::world::World::default();
    let p = ClearCards {
        cost: 100,
        rows: [vec![], vec![(0, 50), (index, seed)]],
        ..Default::default()
    };
    let mut free_only = p.clone();
    free_only.cost = 0;
    assert!(!free_only.finished());
    assert!(free_only.claim(&db, &world, 1, &rules, 1)?.is_none());
    free_only.selected[0] = Some((0, 0));
    assert!(free_only.finished());
    free_only.cost = p.cost;
    assert!(!free_only.finished());
    free_only.selected[1] = Some((0, 2));
    assert!(free_only.finished());
    assert!(p.claim(&db, &world, 1, &rules, 1)?.is_none());
    db.execute_batch("UPDATE character_progress SET gold=100;")?;
    for slot in 9..=40 {
        db.execute("INSERT INTO character_items(character_id,space,slot,item_id,additional) VALUES(1,0,?1,?2,0)",params![slot,index])?;
    }
    assert_eq!(p.claim(&db, &world, 1, &rules, 1)?.unwrap().len(), 1);
    assert_eq!(
        db.query_row(
            "SELECT item_id, additional FROM character_mail",
            [],
            |r| Ok((r.get::<_, u32>(0)?, r.get::<_, u32>(1)?))
        )?,
        (index, seed)
    );
    let gold = || {
        db.query_row("SELECT gold FROM character_progress", [], |r| {
            r.get::<_, u32>(0)
        })
    };
    assert_eq!(gold()?, 50);
    db.execute_batch("UPDATE character_progress SET gold=100;")?;
    db.execute_batch("DELETE FROM character_items WHERE slot=40")?;
    assert_eq!(p.claim(&db, &world, 1, &rules, 1)?.unwrap().len(), 2);
    assert_eq!(gold()?, 50);
    assert_eq!(
        db.query_row(
            "SELECT additional FROM character_items WHERE slot=40",
            [],
            |r| r.get::<_, u32>(0)
        )?,
        seed
    );
    // 第二次领取预先抽定的未净化装备，付费失败后不应重抽标记或品质。
    rules.register_equipment(&pvf, 27106, rules.buildings.equipment[&27106].clone())?;
    let marked = ClearCards {
        cost: 100,
        rows: [vec![], vec![(27106, seed)]],
        amplify: [0, dnf_game::inventory::UNPURIFIED],
        ..Default::default()
    };
    assert!(marked.claim(&db, &world, 1, &rules, 1)?.is_none());
    db.execute_batch("UPDATE character_progress SET gold=100;")?;
    assert!(marked.claim(&db, &world, 1, &rules, 1)?.unwrap().is_empty());
    assert_eq!(
        db.query_row(
            "SELECT enhance_type FROM character_mail WHERE item_id=27106 ORDER BY id DESC LIMIT 1",
            [],
            |r| r.get::<_, u8>(0)
        )?,
        128
    );
    db.execute("DELETE FROM character_items WHERE slot=40", [])?;
    db.execute("UPDATE character_progress SET gold=100", [])?;
    let frames = marked
        .claim(&db, &world, 1, &rules, 1)?
        .context("missing marked equipment")?;
    assert!(frames.iter().any(|f| {
        dnf_protocol::inventory::ItemList::parse(&f.body, false).is_ok_and(|list| {
            list.items.iter().any(|i| {
                i.id == 27106
                    && i.enhance_type == 128
                    && i.enhance_value == 0
                    && i.additional == seed
            })
        })
    }));
    assert_eq!(
        db.query_row(
            "SELECT enhance_type,enhance_value FROM character_items WHERE slot=40",
            [],
            |r| Ok((r.get::<_, u8>(0)?, r.get::<_, u16>(1)?))
        )?,
        (128, 0)
    );
    Ok(())
}
