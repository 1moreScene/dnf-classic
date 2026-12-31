#[test]
/// 固定时钟重放飞盘首投、同物复投、额外使用和原冷却恢复，独立检查未学和技能期限。
fn fighter_brawler_channel_throw() -> Result<()> {
    use dnf_game::character::{equipment::EquipmentRules, item_cool_time::StackableCoolTimes};
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&a)?;
    let equipment = EquipmentRules::load(&a)?.collect(&a, &catalog, 1, &[])?;
    let time = Instant::now();
    let cast =
        |level, growth, speed| DoubleThrow::from_skill(&a, level, growth, speed, &equipment, time);
    assert!(cast(0, 3, 1000)?.is_none());
    assert!(cast(11, 3, 1000)?.is_none());
    assert!(cast(1, 2, 1000)?.is_none());
    let buff = cast(1, 3, 1000)?.unwrap();
    let disk = &catalog.1.stackables[&6001];
    let item = disk.projectile.as_deref();
    let rule = disk.cool_time;
    assert_eq!(rule.duration_ms, 3000);
    let at = |ms| time + Duration::from_millis(ms);
    assert!(!buff.permits(item, at(599)));
    assert!(buff.permits(item, at(600)));
    assert!(buff.permits(item, at(10599)));
    assert!(!buff.permits(item, at(10600)));
    assert!(!buff.permits(None, at(600)));
    assert!(!buff.can_record(at(29999)));
    assert!(buff.can_record(at(30000)));
    let max = cast(10, 0x13, 1200)?.unwrap();
    assert_eq!(max.start, at(500));
    assert_eq!(max.end, at(55500));
    assert!(!max.can_record(at(74999)));
    assert!(max.can_record(at(75000)));
    // 24141 学习等级外加三级，22103 只对原 L0 增加百分之三十，562220 单精度常量使结果截断。
    let worn = [(18, 24141), (17, 22103)].map(|(slot, id)| dnf_protocol::player::EquippedItem {
        slot,
        id,
        durability: 1,
        additional: 0,
        attribute: 0,
        look: 0,
        enchant: 0,
        enhance_type: 0,
        enhance_value: 0,
        avatar_sockets: vec![],
    });
    let dressed = EquipmentRules::load(&a)?.collect(&a, &catalog, 1, &worn)?;
    let added = DoubleThrow::from_skill(&a, 1, 3, 1000, &dressed, time)?.unwrap();
    assert_eq!(added.end, at(600 + 32499));
    assert_eq!(added.ready, at(45000));
    assert!(DoubleThrow::from_skill(&a, 0, 3, 1000, &dressed, time)?.is_none());
    let mut group = rule;
    group.group = Some(1);
    let mut shared = StackableCoolTimes::default();
    shared.confirm_use(6001, group, 1000, true);
    assert!(!shared.accepts_use(6002, group, 1200, true));
    assert!(shared.accepts_use(6001, group, 1200, true));
    shared.reset(4);
    assert!(!shared.cooling(6001, group, 1200));
    // 重置后由首次确认再计时，不得借用旧的第二次许可。
    shared.confirm_use(6001, group, 1200, false);
    assert!(!shared.accepts_use(6001, group, 1250, true));
    for active in [false, true] {
        let mut times = StackableCoolTimes::default();
        let repeat = active && buff.permits(item, time + Duration::from_millis(1000));
        times.confirm_use(6001, rule, 1000, repeat);
        assert!(times.cooling(6001, rule, 1200));
        assert_eq!(times.accepts_use(6001, rule, 1200, true), active);
        assert!(!times.accepts_use(6001, rule, 1200, false));
        if active {
            let mut interrupted = times.clone();
            interrupted.cancel_repeat();
            assert!(!interrupted.accepts_use(6001, rule, 1200, true));
            times.confirm_use(6001, rule, 1200, repeat);
            assert!(!times.accepts_use(6001, rule, 1300, true));
            assert!(!times.accepts_use(6001, rule, 4199, true));
            assert!(times.accepts_use(6001, rule, 4200, true));
        }
    }
    Ok(())
}
