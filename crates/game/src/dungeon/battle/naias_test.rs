use super::*;

/// 真实 16h 召唤的回放在 peer 测试。本处另外检查未装入治疗动作的普通版保持原波动行为。
#[test]
fn naias_recovery_table() -> Result<()> {
    let pvf = crate::test_archive()?;
    let paths = Doc::paths(&pvf)?;
    for id in [600, 60006] {
        let (_, doc) = Doc::load(&pvf, &paths, id)?;
        let data = Parameters::load(&pvf, id.try_into()?, &doc)?.unwrap();
        assert_eq!(
            data.recovery.as_ref().map(|r| (r.interval, r.percent)),
            (id == 60006).then_some((60000, 2))
        );
    }
    Ok(())
}
