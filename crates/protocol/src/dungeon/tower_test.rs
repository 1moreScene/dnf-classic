/// 校验有无个人纪录、空席、跨席翻牌、截断和超限。
#[test]
fn tower_settlement_fields() -> Result<()> {
    let mut v = TowerRanking {
        floor: 45,
        rank: 7,
        ..Default::default()
    };
    assert_eq!(v.body()?.len(), 14 + 5 * 34);
    let mut record = TowerRecord {
        floor: 45,
        milliseconds: 11234,
        rank: 7,
        ..Default::default()
    };
    record.members[0] = ("冒险家".to_owned(), 2, 3);
    v.best = Some(record);
    v.top[1] = v.best.clone().unwrap();
    let mut b = v.body()?;
    assert_eq!(TowerRanking::parse(&b)?, v);
    b.pop();
    assert!(TowerRanking::parse(&b).is_err());
    let mut cards = TowerRewards::default();
    cards.seats[2] = vec![(0, 123), (u32::MAX, 0), (39399, 5)];
    let mut b = cards.body()?;
    assert_eq!(TowerRewards::parse(&b)?, cards);
    b[6] = 11;
    assert!(TowerRewards::parse(&b).is_err());
    Ok(())
}
