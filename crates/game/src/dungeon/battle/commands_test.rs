use super::*;
/// 正时长跨越时钟回绕，非正时长保留至下一次改写。
#[test]
fn mob_command_time() {
    let now = i32::MAX - 2;
    let o = Order::new(3, 5, Some([0x111, 7]), now);
    assert!(!o.expired(now.wrapping_add(4)));
    assert!(o.expired(now.wrapping_add(5)));
    assert!(!Order::new(3, 0, None, 0).expired(5000));
}
