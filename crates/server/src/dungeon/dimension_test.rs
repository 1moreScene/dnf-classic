/// 用实际 DGN、WDM、MySQL 约束核对四席、移交队长、跨日重置及日期回拨。
#[test]
fn dimension_dungeon_daily_and_seats() -> Result<()> {
    let archive = dnf_pvf::Archive::open(
        Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../dnf-client/Script.pvf"
        )),
        &Default::default(),
    )?;
    let fixture = crate::db::TestDatabase::new()?;
    let db = fixture.connect(&[1, 2, 3, 4])?;
    let world = WorldMap::load(&archive, 13)?;
    let script = DungeonScript::load(&archive, 64)?;
    let required: Vec<_> = world
        .dungeons
        .iter()
        .filter(|row| row[0] == 64)
        .map(|row| row[1])
        .collect();
    assert_eq!(required, [5155]);
    let entry = DimensionEntry::new(&script, true, required).context("missing DGN rule")?;
    assert_eq!((entry.group, entry.limit, entry.necessary), (3, 3, 4));
    db.execute("INSERT INTO character_quests SELECT character_id,5155,0 FROM characters", [])?;
    let seats = [Some((11, 1)), Some((12, 2)), Some((13, 3)), Some((14, 4))];
    let before = crate::stamina::day(86400 - 7201);
    let after = crate::stamina::day(86400 - 7200);
    assert_eq!(after, before + 1);
    for _ in 0..entry.limit {
        let tx = db.unchecked_transaction()?;
        assert_eq!(entry.charge(&tx, &seats, 13, before)?, None);
        tx.commit()?;
    }
    let refused = |slot| {
        Some(SelectDungeonReply::Rejected {
            code: 0xac,
            detail: Some(slot),
        })
    };
    {
        let tx = db.unchecked_transaction()?;
        assert_eq!(entry.charge(&tx, &seats, 13, before)?, refused(2));
    }
    db.execute(
        "UPDATE character_entry_usage SET used_count=1 WHERE character_id<>4",
        [],
    )?;
    {
        let tx = db.unchecked_transaction()?;
        assert_eq!(
            entry.charge(&tx, &[seats[0], None, seats[2], seats[3]], 13, before)?,
            refused(3)
        );
    }
    let used = || {
        db.query_row(
            "SELECT sum(used_count) FROM character_entry_usage",
            [],
            |r| r.get::<_, i64>(0),
        )
    };
    assert_eq!(used()?, 6);
    let tx = db.unchecked_transaction()?;
    assert_eq!(entry.charge(&tx, &seats, 13, after)?, None);
    tx.commit()?;
    assert_eq!(used()?, 4);
    {
        let tx = db.unchecked_transaction()?;
        assert_eq!(entry.charge(&tx, &seats, 11, before)?, refused(0));
    }
    assert_eq!(used()?, 4);
    Ok(())
}
