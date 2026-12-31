/// 670C9E 累加后可越过有符号上界，避免把末段判断改写为总寿命减去累计值。
#[test]
fn gunner_mechanic_gseries_raptor_attack_time() {
    assert!(raptor_attack_time(15_000, 14_700));
    assert!(!raptor_attack_time(15_000, 14_701));
    assert!(!raptor_attack_time(15_000, i32::MAX));
    assert!(raptor_attack_time(15_000, i32::MAX.wrapping_add(1)));
}
