/// 反复跨越原始有效期并尝试解冻、唤醒，只有练习选中的首条保留，普通来源依然到期。
#[test]
fn training_status_periods() -> Result<()> {
    use crate::character::active_status::{ActiveStatus, ActiveStatuses};
    let pvf = crate::test_archive()?;
    let base = ActiveStatuses::load(&pvf)?;
    for kind in ActiveStatus::ALL {
        if matches!(
            kind,
            ActiveStatus::Haste | ActiveStatus::Bless | ActiveStatus::Element
        ) {
            continue;
        }
        for level in [1, 60] {
            let mut states = base.empty_like();
            let mut ordinary = base.empty_like();
            let slot = kind.parameters(&base.table, level, MONSTER);
            states.install_persistent_status(kind, &slot, Default::default(), 0)?;
            ordinary.set_monster(kind, &slot, Default::default(), 0)?;
            if kind == ActiveStatus::Poison {
                states.set_monster(kind, &slot, Default::default(), 0)?;
            }
            for s in [&mut states, &mut ordinary] {
                s.wait_for_action(kind, true, 0);
            }
            ordinary.advance_slots(slot.duration + 1, false, true, 0, 0, 0);
            assert!(!ordinary.has(kind), "{kind:?}");
            for cycle in 1..=4 {
                let now = cycle * (slot.duration + 1);
                let tick = states.advance_slots(now, false, true, 0, 0, 0);
                assert!(!tick.removed.contains(&kind));
                assert!(!states.set_monster(kind, &Default::default(), Default::default(), now)?);
                assert!(states.has(kind));
                assert_eq!(states.get(kind).instances.len(), 1);
                assert!(states.get(kind).instances[0].remaining() > 0);
            }
        }
    }
    Ok(())
}
