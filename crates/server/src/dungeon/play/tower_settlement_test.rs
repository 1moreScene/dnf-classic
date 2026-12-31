/// 用隔离 MySQL 验证跨塔隔离、重复交付、成绩排序和旧记录保留。
#[test]
fn tower_records_mysql() -> Result<()> {
    let fixture = crate::db::TestDatabase::new()?;
    let db = fixture.connect(&[1, 3])?;
    let tx = db.unchecked_transaction()?;
    for (id, floor, ms) in [(1, 20, 12000), (3, 21, 23000), (1, 20, 8000), (1, 19, 100)] {
        tx.execute(
            "INSERT INTO tower_reward_runs(character_id,dungeon) VALUES(?1,11000)",
            [id],
        )?;
        let run = tx.last_insert_rowid();
        claim(&tx, run, id, 11000, floor, ms)?;
        assert!(claim(&tx, run, id, 11000, floor, ms).is_err());
    }
    let rank = board(&tx, 11000, 1, 20, 8000)?;
    assert_eq!(rank.top[0].floor, 21);
    assert_eq!(rank.rank, 2);
    assert_eq!(rank.best.as_ref().unwrap().milliseconds, 8000);
    assert_eq!(TowerRanking::parse(&rank.body()?)?, rank);
    assert!(board(&tx, 11001, 1, 20, 8000)?.best.is_none());
    assert_eq!(
        TowerSettlement {
            floor_start: 419,
            ..Default::default()
        }
        .record(3, 900, true),
        (2, 419)
    );
    Ok(())
}
