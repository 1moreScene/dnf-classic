#[test]
/// 验证六类完整商品、负数占位、奖励范围、九部位推荐表和损坏输入。
fn cash_shop_catalog() -> Result<()> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client/Script.pvf");
    if !path.is_file() {
        return Ok(());
    }
    let a = Archive::open(path, &Default::default())?;
    let rules = CashShopRules::load(&a)?;
    assert_eq!(rules.goods.len(), 20725);
    assert_eq!(rules.goods[&120000].period, Some(1));
    assert_eq!(rules.goods[&100001].price, Some([0, 0, 1400]));
    assert_eq!(rules.countdown_coin(), Some((100004, 150)));
    assert_eq!(rules.goods[&80001031].extra, [-1, -1]);
    assert_eq!(rules.recommended.values().map(Vec::len).sum::<usize>(), 343);
    assert_eq!((rules.bonus.len(), rules.max_gift_count), (4, 10));
    assert!(rules.gift_only.contains(&100026));
    assert!(CashShopRules::parse(b"[avatar] 1 2 3 [/avatar]").is_err());
    assert!(CashShopRules::parse(b"[item] 1 2 3 4 5 6 `X` 7 8 [/coin]").is_err());
    Ok(())
}
