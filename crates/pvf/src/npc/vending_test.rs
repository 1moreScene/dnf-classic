/// 遍历每条权重区间的两个边界，不依赖随机样本覆盖低概率奖品。
#[test]
fn vending_ranges() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let g = VendingGroup::load(&a, 1, 1)?;
    assert_eq!((g.material, g.cost), (7454, 1));
    let mut i = 0;
    for row in &g.choices {
        if row[1] == 0 {
            continue;
        }
        assert_eq!(g.select(i), Some(*row));
        i += u64::from(row[1]);
        assert_eq!(g.select(i - 1), Some(*row));
    }
    assert_eq!(i, g.total);
    assert!(g.select(i).is_none());
    Ok(())
}
