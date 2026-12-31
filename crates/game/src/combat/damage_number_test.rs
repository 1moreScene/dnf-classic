use super::*;
/// 验证显示顺序、绝对值上界、非整接触坐标及 50 毫秒严格边界。
#[test]
fn damage_number_flags() {
    let p = HpDamagePacket {
        attacker: [1, 1],
        target: [1, 2],
        contact_x_bits: 3.75f32.to_bits(),
        contact_remaining: [1, 3, 3, 0, 5],
        damage: i32::MIN,
        applied: 0,
        hp: 0,
        critical: true,
        additional: 0,
        response: 0,
    };
    let mut rand = [19, 0].into_iter();
    let mut n = DamageNumber::hit(p, 100, true, true, || rand.next().unwrap());
    assert_eq!(n.position, [-5, 100, 64]);
    assert_eq!(n.digits(), "999999");
    assert_eq!(n.flags, 19);
    for (flags, frame) in [
        (3, 143),
        (2, 54),
        (0, 44),
        (8, 74),
        (4, 44),
        (32, 44),
        (17, 143),
    ] {
        n.flags = flags;
        assert_eq!(n.base(), frame);
    }
    let mut last = LastHit::default();
    assert!(!last.record(0, [1, 2], true));
    assert!(last.record(49, [1, 3], true));
    assert!(!last.record(50, [1, 3], true));
    assert!(!last.record(100, [1, 2], true));
}
