/// 42D2C2…42D32D 的可选坐标标志独立于坐标值。错误长度不能变成一次领主移动。
#[test]
fn hameln_monster_died_position() -> Result<()> {
    for (tail, expected) in [(&[0][..], None), (&[2][..], None), (&[1, 0, 0][..], Some([0, 0]))] {
        let mut body = vec![1, 0, 0, 0, 255];
        body.extend_from_slice(tail);
        assert_eq!(MonsterDied::parse(&body)?.boss, expected);
    }
    assert!(MonsterDied::parse(&[1, 0, 0, 0, 255, 1, 0]).is_err());
    assert!(MonsterDied::parse(&[1, 0, 0, 0, 255, 2, 0, 1]).is_err());
    Ok(())
}

/// 与普通移图同列宽，但第一次请求只发一字节。
#[test]
fn tower_stage_fields() -> Result<()> {
    for msg in [DeathTowerStage::Start, DeathTowerStage::Clear([10,20,30,40])] {
        let body=msg.body();
        assert_eq!(DeathTowerStage::parse(&body)?,msg);
        assert!(DeathTowerStage::parse(&body[..body.len()-1]).is_err());
    }
    Ok(())
}
