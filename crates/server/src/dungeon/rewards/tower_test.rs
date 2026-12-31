/// 独立抽取允许同一次击杀出现多个道具，零号只消耗一次抽取。
#[test]
fn tower_apc_drops() {
    let table = DropChoices(vec![(1, 20), (0, 30), (2, 50)]);
    assert_eq!(tower_items(&table, true, || 19), [1, 2]);
    assert_eq!(tower_items(&table, true, || 20), [2]);
    assert_eq!(tower_items(&table, false, || 19), [1]);
    assert!(tower_items(&table, false, || 20).is_empty());
    assert_eq!(tower_items(&table, false, || 50), [2]);
    assert!(tower_items(&table, false, || 100).is_empty());
}
