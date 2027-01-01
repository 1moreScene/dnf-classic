use super::*;

/// 配置直接读取参考服三元组，拒绝缺项、错误等级及会把物品数量清零的规则。
#[test]
fn daily_item_configuration() -> Result<()> {
    assert_eq!(
        parse(include_bytes!("../../../config/daily_items.etc"))?,
        BTreeMap::from([(4183, (0, 5))])
    );
    assert_eq!(
        parse(b"[refill]\n4183 0 3\n4183 20 5\n[/refill]")?[&4183],
        (20, 5)
    );
    for bad in [
        "4183 0",
        "4183 256 1",
        "4183 -1 1",
        "4183 0 0",
        "0 5 1",
        "4183 0 5 [tag]",
    ] {
        assert!(parse(format!("[refill]\n{bad}\n[/refill]").as_bytes()).is_err());
    }
    assert!(parse(b"[refill]\n4183 0 5").is_err());
    Ok(())
}

/// 东八区 06:00 对应前一天 UTC 22:00，午夜不提前换日。
#[test]
fn daily_item_boundary() {
    let six = 22 * 3600;
    assert_eq!(stamina::day(16 * 3600), stamina::day(six - 1));
    assert_eq!(stamina::next_day(six - 1), six);
    assert_eq!(stamina::day(six), stamina::day(six - 1) + 1);
    assert_eq!(stamina::next_day(six), six + 86400);
}
