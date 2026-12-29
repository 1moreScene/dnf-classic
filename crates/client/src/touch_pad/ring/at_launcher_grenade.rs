//! 触控层用真实的按下、滑动、结束和系统取消驱动第二输入设备与角色状态。
use super::*;
use crate::{
    touch_pad::Input,
    window::TouchPhase::{Cancelled, Ended, Moved, Started},
};
use anyhow::{Context, Result};
use dnf_game::input::BindingInputContext;

/// 独立键按下立即生效，技能环须达到持续按键阈值，松手后只留下物件自身的时钟。
#[test]
fn stinger_mobile_release() -> Result<()> {
    let a = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for direct in [true, false] {
        for (release, phase) in [(40, Ended), (270, Cancelled), (700, Ended)] {
            let mut p = PlayerCharacter::load_job(&a, 5, [300., 300., 0.], 0, 0, 60, 2)?;
            p.install_skills(&a, &[[75, 1]])?;
            p.runtime.skill_input.entries[0] = Some(75);
            p.skill_environment
                .inventory
                .observe(&dnf_protocol::inventory::Item {
                    slot: 169,
                    id: 3037,
                    additional: 10,
                    ..Default::default()
                });
            p.update(0, &Default::default(), None)?;
            let mut geometry = [[0; 3]; GROUPS];
            let group = if direct { WHEELS } else { 0 };
            geometry[group] = [690, 360, 100];
            let mut wheel = Rings::default();
            let mut devices = BindingInputContext::default();
            let mut launch = None;
            let mut split = None;
            let mut released = false;
            for now in (10..=2100).step_by(10) {
                wheel.sync(&mut p, false, std::array::from_fn(|i| i as u8), geometry);
                if now == 10 {
                    let slot = wheel.groups[group].slots[0]
                        .as_ref()
                        .context("lost FM-92 key")?;
                    assert_eq!((slot.id, slot.charge, slot.reason), (75, true, None));
                    assert!(wheel.event(42, Started, Some([690, 360])));
                    if !direct {
                        assert!(wheel.event(42, Moved, Some([690, 310])));
                    }
                }
                if let Some(at) = launch
                    && now >= at + release
                    && !released
                {
                    // 达到上限后技能环会主动归还这一触点。
                    let handled = wheel.event(42, phase, Some([690, 310]));
                    assert!(handled || release > 600);
                    released = true;
                }
                let (shortcuts, pressed_shortcuts) = wheel.sample();
                let mut input = Input {
                    shortcuts,
                    pressed_shortcuts,
                    ..Default::default()
                };
                input.bind(&mut devices, &p.skill_environment.bindings);
                if released {
                    assert!(devices.secondary.is_none());
                }
                let held = p
                    .skill_environment
                    .bindings
                    .sample(&mut devices, &mut p.runtime, true);
                p.update(now, &held, None)?;
                p.apply_local_notifications()?;
                if let Some(o) = p
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.definition.index == 22260)
                {
                    launch.get_or_insert(now);
                    if o.received_state == Some(3) {
                        split.get_or_insert(now);
                    }
                }
            }
            assert!(released);
            assert_eq!(
                split.context("no FM-92 split")? - launch.context("no FM-92 main")?,
                release.clamp(100, 600)
            );
        }
    }
    Ok(())
}

/// 量子爆弹只需按下沿，轮盘短按与独立键各发出一次预警。
#[test]
fn uranium_mobile_tap() -> Result<()> {
    let a = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for direct in [true, false] {
        let mut p = PlayerCharacter::load_job(&a, 5, [300., 300., 0.], 0, 0, 60, 2)?;
        p.install_skills(&a, &[[45, 1]])?;
        p.runtime.skill_input.entries[0] = Some(45);
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 169,
                id: 3037,
                additional: 10,
                ..Default::default()
            });
        p.update(0, &Default::default(), None)?;
        let mut geometry = [[0; 3]; GROUPS];
        geometry[if direct { WHEELS } else { 0 }] = [690, 360, 100];
        let mut wheel = Rings::default();
        let mut devices = BindingInputContext::default();
        let mut seen = std::collections::BTreeSet::new();
        for now in (10..=3600).step_by(10) {
            wheel.sync(&mut p, false, std::array::from_fn(|i| i as u8), geometry);
            if now == 10 {
                assert!(wheel.event(32, Started, Some([690, 360])));
                if !direct {
                    assert!(wheel.event(32, Moved, Some([690, 310])));
                }
            }
            if now == 40 {
                assert!(wheel.event(32, Ended, Some([690, 310])));
            }
            let (shortcuts, pressed_shortcuts) = wheel.sample();
            let mut input = Input {
                shortcuts,
                pressed_shortcuts,
                ..Default::default()
            };
            input.bind(&mut devices, &p.skill_environment.bindings);
            let held = p
                .skill_environment
                .bindings
                .sample(&mut devices, &mut p.runtime, true);
            p.update(now, &held, None)?;
            p.apply_local_notifications()?;
            seen.extend(
                p.objects
                    .instances
                    .iter()
                    .map(|o| (o.definition.index, o.id)),
            );
        }
        assert_eq!(
            seen.into_iter().map(|(index, _)| index).collect::<Vec<_>>(),
            [22206, 48012]
        );
    }
    Ok(())
}
