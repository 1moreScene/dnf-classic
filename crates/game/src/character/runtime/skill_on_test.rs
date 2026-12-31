use super::*;
/// 复核同一编号的职业隔离、多实例计数、别名以及释放后的查询。
#[test]
fn ai_skill_on() {
    let mut s = SkillEffects::default();
    let a = Arc::new(());
    let b = Arc::new(());
    for (job, id) in [
        (0, 18),
        (0, 47),
        (0, 52),
        (0, 76),
        (0, 84),
        (3, 37),
        (4, 22),
    ] {
        assert!(!s.check_attached_effect(job, id));
        s.attach(job, id, &a);
        assert!(s.check_attached_effect(job, id));
        assert!(!s.check_attached_effect(1, id));
    }
    for id in 5..=9 {
        s.attach(3, id, &a);
        s.attach(3, id, &b);
    }
    s.grenades[1].reload(1);
    s.grenades[1].setStartCool(0, 100);
    assert!(s.grenade_ready(56, 99) && !s.grenade_ready(57, 99) && s.grenade_ready(57, 100));
    s.shooting = Some(64);
    assert!(s.check_attached_effect(5, 64) && !s.check_attached_effect(5, 15));
    s.attach_buff(4, 19, &a);
    s.attach_buff(4, 24, &b);
    drop(a);
    assert!(s.check_attached_effect(3, 5) && !s.check_attached_effect(3, 37));
    assert!(s.party_buffs().has(4, 19) && !s.party_buffs().has(1, 19));
    drop(b);
    assert!(!s.check_attached_effect(3, 5) && !s.party_buffs().has(4, 24));
}
