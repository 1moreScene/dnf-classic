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
