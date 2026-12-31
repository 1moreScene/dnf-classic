/// 抽签边界在十万分比下严格比较，保护券只改变粉碎分支，等级券绕开抽签。
#[test]
fn upgrade_outcomes() {
    let mut q = Quote {
        operation: Operation::Upgrade(false),
        material: 0,
        count: 1,
        gold: 0,
        failure: 50000,
        penalty: 3,
        downgrade: 0,
        ticket: None,
        grade: 57,
        rarity: 2,
        options: vec![(1, 500, 300), (3, 500, 5)],
    };
    assert_eq!(q.outcome(16, 49999, false), (3, 0));
    assert_eq!(q.outcome(16, 49999, true), (2, 0));
    assert_eq!(q.outcome(16, 50000, true), (0, 17));
    q.penalty = 2;
    q.downgrade = 3;
    assert_eq!(q.outcome(8, 0, true), (2, 5));
    q.penalty = 1;
    assert_eq!(q.outcome(5, 0, false), (1, 5));
    q.ticket = Some(7);
    assert_eq!(q.outcome(1, 0, false), (0, 7));
    assert_eq!(q.option(499), Some((1, 300)));
    assert_eq!(q.option(500), Some((3, 5)));
    assert_eq!(q.option(1000), None);
}
