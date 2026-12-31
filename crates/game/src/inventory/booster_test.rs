/// 逐表核对默认分支、每个正权重区间、强化边界与真实奖励模板。
#[test]
#[ignore]
fn consumable_lottery_tables() -> Result<()> {
    use dnf_pvf::equipment::{LotteryParameters, LotteryRule};
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client/Script.pvf");
    let archive = Archive::from_bytes(std::fs::read(path)?, &Default::default())?;
    let catalog = Catalog::load_runtime(&archive)?;
    let params = LotteryParameters::load(&archive)?;
    for (n, band) in [(0,0..=0), (7399,0..=0), (7400,1..=6), (9899,1..=6), (9900,7..=10), (9999,7..=10)] {
        assert_eq!(params.band(n), Some(band));
    }
    let mut tables = [0; 3];
    let mut rejected = std::collections::BTreeSet::new();
    let mut invalid = std::collections::BTreeMap::<_,std::collections::BTreeSet<_>>::new();
    let mut tested = std::collections::BTreeMap::new();
    for (&id, stk) in &catalog.1.stackables {
        let group = match stk.kind.as_str() {
            "[legacy]" => 0,
            "[upgradable legacy]" => 1,
            "[stackable legacy]" => 2,
            _ => continue,
        };
        tables[group] += 1;
        if group == 2 {
            assert!(stk.lottery_window().is_none());
            continue;
        }
        let Ok(rule) = LotteryRule::read(&catalog, &archive, id) else {
            rejected.insert(id);
            continue;
        };
        assert_eq!(rule.select(100_000), rule.default);
        let mut start = 0;
        for (end, value) in rule.choices.iter().copied().chain([(100_001, rule.default)]) {
            if end == start { continue; }
            assert_eq!(rule.select(start), value);
            assert_eq!(rule.select(end - 1), value);
            start = end;
            let ok = *tested.entry((value.item, value.count)).or_insert_with(|| {
                destination(&catalog, &archive, value.item).is_ok_and(|d| d.stackable || value.count == 1)
                    && template(&catalog, &archive, value.item, 0, 0).is_ok()
            });
            if !ok { invalid.entry(id).or_default().insert(value.item); }
        }
    }
    assert_eq!(tables, [81, 136, 3]);
    assert_eq!(rejected, [7038, 7070].into());
    eprintln!("含不可发放分支的奖池 {invalid:?}");
    assert_eq!(invalid.keys().copied().collect::<Vec<_>>(), [7150, 7235, 7254]);
    Ok(())
}
