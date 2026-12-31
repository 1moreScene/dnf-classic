use super::*;
/// 545470 与 5464C0 计数按控制角色隔离，跨时钟回绕仍在 1500 毫秒到期。
#[test]
fn ai_combo_window() {
    let mut c = Combo::default();
    let start = i32::MAX - 1;
    c.hit(start);
    c.hit(start.wrapping_add(1499));
    assert_eq!(c.count(start.wrapping_add(2998)), 2);
    assert_eq!(c.count(start.wrapping_add(2999)), 0);
}

/// 原时钟边界、重复检查、关闭及换动作重启。
#[test]
fn ai_damage_window() {
    let mut e = Events::new(3000, 10).window;
    e.add_damage(9, 3009);
    e.add_damage(1, 3010);
    e.tick(3010);
    assert!(!e.check(10, 3010));
    assert!(e.check(9, 3010));
    assert!(!e.check(9, 3010));
    e.add_damage(8, 4010);
    e.tick(6011);
    assert!(!e.check(1, 6011));
    e.start(0, 6012);
    e.add_damage(10, 6012);
    assert!(!e.check(1, 6012));
}
