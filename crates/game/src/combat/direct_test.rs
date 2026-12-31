use super::*;

/// 相同坐标的两次触发不能互相冒领，清除受体和销毁来源都必须使旧引用失效。
#[test]
fn direct_dispatch_lifetime() {
    let source = Arc::new(DirectContacts::default());
    let bounds = crate::global::attack::GetBoundRect(1, 2, 3);
    let target = [0x211, 7];
    let a = source.add(target, bounds, [false, true]);
    let b = source.add(target, bounds, [false, true]);
    assert!(a.is_next() && b.valid() && !b.is_next());
    a.cancel();
    a.cancel();
    assert!(b.is_next() && !a.valid());
    source.clear(target);
    assert!(!b.valid());
    let c = source.add(target, bounds, [true, false]);
    drop(source);
    assert!(!c.valid() && !c.is_next());
}
