/// 同一地面装备经入包及库存通知后保留未净化标记或已赋予属性。
#[test]
fn ground_amplification() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut rules = RewardRules::load(&pvf)?;
    let fixture = crate::db::TestDatabase::new()?;
    let db = fixture.connect(&[1])?;
    assert!(rules.available(&pvf, 27106)?);
    use rand::{SeedableRng, rngs::StdRng};
    let mut rng = StdRng::seed_from_u64(217);
    let mut next = 0;
    let batch = rules.instantiate(&pvf, 55, vec![(27106, 1); 128], &mut next, &mut rng)?;
    assert!(batch.iter().all(|i| i.durability == 35 && i.value == 0 && matches!(i.enhance, 0 | 128)));
    assert!(batch.iter().any(|i| i.enhance == 128));
    assert!(batch.iter().any(|i| i.enhance == 0));
    let low = rules.instantiate(&pvf, 55, vec![(27000, 1); 128], &mut next, &mut rng)?;
    assert!(low.iter().all(|i| i.enhance == 0));
    for (kind, value) in [(128u8, 0u16), (1, 300)] {
        let (slot, frame) =
            super::grant_instance(&db, 1, &rules, 27106, 721, kind, value)?.unwrap();
        let saved=db.query_row("SELECT enhance_type,enhance_value FROM character_items WHERE character_id=1 AND space=0 AND slot=?1",[slot],|r|Ok((r.get(0)?,r.get(1)?)))?;
        assert_eq!(saved, (kind, value));
        let list = dnf_protocol::inventory::ItemList::parse(&frame.body, false)?;
        let item = &list.items[0];
        assert_eq!(
            (item.slot, item.enhance_type, item.enhance_value),
            (slot, kind, value)
        );
    }
    Ok(())
}

/// 同版五列普通表、世界表和指定 EQU 在同一套物品登记与 UID 分配上汇合。
#[test]
fn dungeon_loot_tables() -> Result<()> {
    use rand::{SeedableRng, rngs::StdRng};
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut rules = RewardRules::load(&pvf)?;
    let mut rng = StdRng::seed_from_u64(38);
    let mut found = [false; 4];
    let mut next = 0;
    for level in 1..=60 {
        let m = MapMonster {
            prefix: 0,
            list_index: 0,
            monster_unique_id: 1,
            monster_index: 1,
            monster_level: level,
            monster_type: 3,
            is_box_monster: 0,
            box_index: 0,
        };
        let mut items = vec![];
        for _ in 0..120 {
            rules.random_drops(&pvf, &m, level.into(), 0, 4, &mut rng, &mut items)?;
            if let Some(id) = rules.world_drop(&pvf, level, &mut rng)? {
                items.push((id, 1));
                found[3] = true;
            }
        }
        let rows = rules.instantiate(&pvf, level, items, &mut next, &mut rng)?;
        for item in rows {
            if item.is_gold() {
                found[0] = true;
                assert!(item.additional > 0);
            } else if let Some(&(durability, _)) = rules.buildings.selected.get(&item.index) {
                found[1] = true;
                assert_eq!(durability, item.durability);
            } else {
                assert!(rules.slots.contains_key(&item.index));
                found[2] = true;
            }
        }
    }
    assert_eq!(found, [true; 4]);
    Ok(())
}

/// 深渊专属表按地城等级和难度抽取，不能把派对 A/B/C 当作普通至王者的列号。
#[test]
fn hell_party_equipment() -> Result<()> {
    use rand::{SeedableRng, rngs::StdRng};
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut rules = RewardRules::load(&pvf)?;
    let mut rng = StdRng::seed_from_u64(38);
    let mut items = Vec::new();
    rules.hell_drops(&pvf, 18, 3, 1, 80, &mut rng, &mut items)?;
    assert!(items.is_empty());
    for grade in 1..=3 {
        let before = items.len();
        rules.hell_drops(&pvf, 23, 3, grade, 80, &mut rng, &mut items)?;
        assert!(items.len() > before);
    }
    let mut next = 0;
    let rows = rules.instantiate(&pvf, 23, items, &mut next, &mut rng)?;
    assert!(!rows.is_empty());
    for row in rows {
        let name = &rules.buildings.equipment[&row.index];
        let path = relative("equipment/equipment.lst", name)?;
        let fields = ItemFields::parse(&pvf.read(&path)?)?;
        assert!((17..26).contains(&fields.number("[grade]").unwrap()));
        assert!(fields.number("[creation rate]").is_some_and(|n| n > 0));
        assert_eq!(rules.buildings.selected[&row.index].0, row.durability);
    }
    Ok(())
}
