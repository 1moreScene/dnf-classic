#[test]
/// 504F9C 至 5051E9 对称翻转外框，中心落在内框边界时仍允许攻击。
fn breakable_attack_area() {
    let ranges = [[200, 0], [30, 0], [40, 0], [40, 0]];
    let allows = |dx, dy, right| attack_area(ranges, [dx, dy], [20, 12], right, 0);
    assert!(allows(205, 43, true) && allows(-205, -43, false));
    assert!(!allows(206, 43, true) && !allows(-206, -43, false));
    assert!(allows(-35, 0, true) && !allows(-36, 0, true));
    assert!(!allows(0, 44, true) && !allows(0, -44, false));
    assert!(!attack_area([[0; 2]; 4], [0; 2], [20, 12], true, 0));
    assert!(!attack_area(
        [[50, 10], [50, 10], [30, 0], [30, 0]],
        [9, 0],
        [0; 2],
        true,
        0
    ));
    assert!(attack_area(
        [[50, 10], [50, 10], [30, 0], [30, 0]],
        [10, 0],
        [0; 2],
        true,
        0
    ));
}

/// 两槽同时通过时能选中后者，范围外只走第二列，直接命中不多用一次随机值。
#[test]
fn breakable_attack_choice() {
    let mut random = [0, 0, 1].into_iter();
    assert_eq!(
        choose_attack(vec![(1, Some(50.), 0.), (3, Some(50.), 0.)], &mut || random
            .next()
            .unwrap()),
        Some(3)
    );
    let mut random = [50, 1, 0].into_iter();
    assert_eq!(
        choose_attack(vec![(1, Some(50.), 2.)], &mut || random.next().unwrap()),
        Some(1)
    );
    assert_eq!(choose_attack(vec![(2, None, 0.)], &mut || 0), None);
}
