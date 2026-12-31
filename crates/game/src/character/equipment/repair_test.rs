use super::*;

/// 各项边界与固定版 459C30 的离线执行样本一致，乘法越界拒绝交易。
#[test]
fn repair_arithmetic() {
    assert_eq!(price(12345, 25, 10, 40, 1.5), Some(4166));
    assert_eq!(price(50, 1, 34, 35, 1.), Some(0));
    assert_eq!(price(1000, 5, 0, 20, 1.), Some(100));
    assert_eq!(price(1000, 5, 20, 20, 1.), Some(0));
    assert_eq!(price(1000, 5, 21, 20, 1.), None);
    assert_eq!(price(i32::MAX, 5, 0, 1, 1.), None);
}
