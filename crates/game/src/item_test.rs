use super::*;

/// 459D00 的五档边界、低数值和小于变化上限的回退。
#[test]
fn quality_ranges() {
    let grades: Vec<_> = (2728..=2744)
        .map(|n| equipment_quality(2736, n, 8))
        .collect();
    assert_eq!(grades, [0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4]);
    assert_eq!(equipment_quality(13, 5, 8), 2);
    assert_eq!(equipment_quality(7, 8, 8), 2);
}

/// 价值回退、两次整数截断以及不能显示金币的附着类型与积分价格。
#[test]
fn sale_conditions() -> Result<()> {
    let table = PriceTable {
        ratios: [200, 150, 225],
        rows: vec![],
    };
    for (extra, expected) in [
        ("", Some(20)),
        ("[value] -1", Some(20)),
        ("[value] 0", None),
        ("[value] 19 [durability] 5", Some(2)),
        ("[finish point price] 1", None),
        ("[attach type] `[trade delete]`", None),
    ] {
        let fields = ItemFields::parse(format!("[price] 100 {extra}").as_bytes())?;
        assert_eq!(sale_price(&table, &fields, 4), expected, "{extra}");
    }
    Ok(())
}
