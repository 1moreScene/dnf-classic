use super::*;
use crate::window::TouchPhase::{Cancelled, Ended, Moved, Started};

/// 仅用触点坐标和槽状态校验手势，不依赖窗口缩放或默认按键。
fn setup() -> Rings {
    let mut rings = Rings {
        count: 3,
        ..Default::default()
    };
    for (i, g) in rings.groups.iter_mut().enumerate() {
        g.geometry = [100 + i as i32 * 200, 100, 100];
        g.slots = std::array::from_fn(|d| {
            (d != 3).then_some(Slot {
                index: (4 * i + d) as u8,
                id: (4 * i + d) as i32,
                name: None,
                icons: Default::default(),
                mp: 0,
                duration_ms: 0,
                remaining_ms: 0,
                reason: (d == 2).then_some("cooldown"),
                charge: d == 0,
                active: false,
                progress: 0.,
            })
        });
    }
    rings
}

/// 从偏心处开始，验证选中和撤销距离、对角容差、重复触感及跨槽撤销。
#[test]
fn directions() {
    let mut rings = setup();
    assert!(rings.event(1, Started, Some([115, 100])));
    for (p, d, feedback) in [
        ([115, 85], None, None),
        ([115, 84], Some(0), Some(false)),
        ([115, 88], Some(0), None),
        ([115, 89], None, None),
        ([115, 65], Some(0), Some(false)),
        ([138, 80], Some(0), None),
        ([142, 80], Some(1), Some(false)),
        ([135, 76], Some(1), None),
        ([115, 130], Some(2), None),
        ([88, 100], Some(3), None),
    ] {
        assert!(rings.event(1, Moved, Some(p)));
        assert_eq!(rings.groups[0].selected, d);
        assert_eq!(rings.feedback(), feedback);
    }
    assert!(rings.event(1, Ended, Some([88, 100])));
    assert_eq!(rings.sample(), (0, 0));
}

/// 约定等待时间前后立即松手都保留按下沿，空槽、冷却和系统取消均无按下沿。
#[test]
fn release_or_cancel() {
    for (point, phase, age, expected) in [
        ([100, 100], Ended, 200, 0),
        ([100, 60], Ended, 144, 1),
        ([100, 60], Ended, 145, 1),
        ([100, 60], Cancelled, 155, 0),
        ([150, 100], Ended, 800, 2),
        ([100, 140], Ended, 800, 0),
        ([60, 100], Ended, 800, 0),
    ] {
        let mut r = setup();
        assert!(r.event(10, Started, Some([100, 100])));
        assert!(r.event(10, Moved, Some(point)));
        r.advance(age);
        assert!(r.event(10, phase, Some(point)));
        assert_eq!(r.sample(), (expected, expected));
        assert_eq!(r.sample(), (0, 0));
    }
}

/// 三环各自捕获；模态遮挡、蓄力中断和已提交技能进入冷却不会触发第二次按下。
#[test]
fn independent_holds() {
    let mut r = setup();
    for (id, x) in [(1, 100), (2, 300), (3, 500)] {
        assert!(r.event(id, Started, Some([x, 100])));
        assert!(r.event(id, Moved, Some([x, 60])));
        assert_eq!(r.feedback(), Some(false));
    }
    r.advance(144);
    assert_eq!(r.sample(), (0, 0));
    r.advance(145);
    assert_eq!(r.sample(), (0x111, 0x111));
    r.restrict(false, &|p| p[0] == 100);
    assert!(r.event(2, Ended, Some([300, 100])));
    assert!(r.event(3, Moved, Some([50, 120])));
    assert_eq!(r.groups[2].selected, Some(0));
    let slot = r.groups[2].slots[0].as_mut().unwrap();
    slot.active = true;
    slot.reason = Some("cooldown");
    slot.progress = 1.;
    r.advance(175);
    assert_eq!(r.feedback(), Some(true));
    assert_eq!(r.sample(), (0x100, 0));
    r.advance(190);
    assert_eq!(r.feedback(), None);
    assert_eq!(r.sample(), (0x100, 0));
    r.groups[2].slots[0].as_mut().unwrap().active = false;
    r.advance(205);
    assert_eq!(r.sample(), (0, 0));
    assert!(!r.event(3, Moved, Some([500, 65])));
    assert!(r.event(4, Started, Some([100, 100])));
    assert!(r.event(4, Ended, Some([132, 100])));
    r.restrict(true, &|_| false);
    assert_eq!(r.sample(), (0, 0));
}

/// 保留第三环的原键组，中间空环让出命中区。
#[test]
fn sparse_groups() {
    let mut r = setup();
    r.groups[1].slots = Default::default();
    assert!(!r.event(1, Started, Some([300, 100])));
    assert!(r.event(2, Started, Some([500, 100])));
    assert!(r.event(2, Ended, Some([500, 60])));
    assert_eq!(r.sample(), (1 << 8, 1 << 8));
}

/// 相邻两帧都有按下时，沿用真实双设备和角色快捷栏仲裁，分别验证松手重按与持续按住。
#[test]
fn consecutive_shortcut_presses() -> anyhow::Result<()> {
    use crate::touch_pad::{Input, Pad};
    use dnf_game::input::BindingInputContext;

    let archive = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let mut actor = PlayerCharacter::load_job(&archive, 0, [0.; 3], 0, 0, 60, 0)?;
    let mut keys = CharacterInputBindings::fixed();
    keys.shortcuts.swap(1, 9);
    let mut devices = BindingInputContext::default();
    let mut check = |input: &mut Input, keyboard: bool, expected: &[usize]| {
        devices.primary.set_key(keys.shortcuts[1], keyboard);
        input.bind(&mut devices, &keys);
        keys.sample(&mut devices, &mut actor.runtime, true);
        let slots = &actor.runtime.skill_input;
        let actual: Vec<_> = slots
            .shortcuts_pressed
            .iter()
            .chain(&slots.extended_shortcuts_pressed)
            .enumerate()
            .filter_map(|(i, &pressed)| pressed.then_some(i))
            .collect();
        assert_eq!(actual, expected);
    };
    let mut pad = Pad {
        rings: setup(),
        ..Default::default()
    };
    pad.rings.count = WHEELS + 1;
    pad.rings.groups[WHEELS].geometry = [100, 300, 76];
    pad.rings.groups[WHEELS].slots[0] = pad.rings.groups[0].slots[1].take();
    let point = Some([100, 300]);
    assert!(pad.rings.event(1, Started, point));
    let mut first = pad.sample();
    check(&mut first, false, &[1]);
    check(&mut first, false, &[]);
    check(&mut pad.sample(), false, &[]);
    // 抬手与下一次落指之间没有空帧，触点编号也可能立即复用。
    assert!(pad.rings.event(1, Ended, point));
    assert!(pad.rings.event(1, Started, point));
    check(&mut pad.sample(), false, &[1]);
    assert!(pad.rings.event(1, Ended, point));
    assert!(pad.rings.event(1, Started, point));
    assert!(pad.rings.event(1, Cancelled, point));
    check(&mut pad.sample(), false, &[]);
    // 连续两次轻点、连续两次滑动及同帧多键分别验证两排优先级。
    for _ in 0..2 {
        assert!(pad.rings.event(1, Started, point));
        assert!(pad.rings.event(1, Ended, point));
        check(&mut pad.sample(), false, &[1]);
    }
    for n in 0..3 {
        assert!(pad.rings.event(2, Started, Some([500, 100])));
        assert!(pad.rings.event(2, Ended, Some([540, 100])));
        if n == 2 {
            assert!(pad.rings.event(1, Started, point));
            check(&mut pad.sample(), false, &[1]);
        } else {
            check(&mut pad.sample(), false, &[9]);
        }
    }
    // 真实键盘接手同一键后，触屏再次按下也不能重复产生按下沿。
    check(&mut pad.sample(), true, &[]);
    assert!(pad.rings.event(1, Ended, point));
    assert!(pad.rings.event(1, Started, point));
    check(&mut pad.sample(), true, &[]);
    check(&mut pad.sample(), false, &[]);
    Ok(())
}

/// 独立按键与环可以同时捕获，采样前的轻点、取消、冷却和中途遮挡不得重复出招。
#[test]
fn direct_and_wheel() {
    let mut r = setup();
    r.count = WHEELS + 1;
    r.groups[WHEELS].geometry = [100, 300, 76];
    r.groups[WHEELS].slots[0] = r.groups[0].slots[1].take();
    let point = Some([100, 300]);
    assert!(r.event(1, Started, point));
    assert!(r.event(1, Ended, point));
    assert_eq!(r.sample(), (2, 2));
    assert_eq!(r.sample(), (0, 0));
    assert!(r.event(1, Started, point));
    assert!(r.event(1, Cancelled, point));
    assert_eq!(r.sample(), (0, 0));
    assert!(r.event(1, Started, point));
    assert!(r.event(2, Started, Some([100, 100])));
    assert!(r.event(2, Moved, Some([100, 60])));
    r.advance(145);
    assert_eq!(r.sample(), (3, 3));
    r.restrict(false, &|p| p[1] == 300);
    assert_eq!(r.sample(), (1, 0));
    r.restrict(true, &|_| false);
    assert_eq!(r.sample(), (0, 0));
    r.groups[WHEELS].slots[0].as_mut().unwrap().reason = Some("cooldown");
    assert!(r.event(1, Started, point));
    r.groups[WHEELS].slots[0].as_mut().unwrap().reason = None;
    r.advance(400);
    assert_eq!(r.sample(), (0, 0));
    assert!(r.event(1, Ended, point));
    assert_eq!(r.sample(), (0, 0));
}
