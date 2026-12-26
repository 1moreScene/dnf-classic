//! 触点所有权、短按与改键使用和客户端相同的状态快照。
use super::*;
use winit::event::TouchPhase::{Cancelled, Ended, Moved, Started};

/// 构建同一个画面上的摇杆和三枚动作键，坐标允许落在宽屏负半轴。
fn layout(mode: Mode) -> Layout {
    Layout {
        mode,
        center: [-7, 318],
        buttons: [[659, 351], [687, 260], [567, 323]],
    }
}

/// 额外手指不可接管或释放已有按钮，其他界面的触点仍交给窗口。
#[test]
fn independent_fingers() {
    let mut p = Pad::default();
    let l = layout(Mode::Battle(1));
    p.layout(Some(l));
    assert!(p.event(1, Started, Some(l.center)));
    for (i, b) in l.buttons.into_iter().enumerate() {
        assert!(p.event(i as u64 + 2, Started, Some(b)));
    }
    assert!(!p.event(7, Started, Some([320, 250])));
    assert!(p.event(5, Started, Some(l.center)));
    assert!(!p.event(5, Ended, Some(l.center)));
    assert!(p.event(1, Moved, Some([-7, 4])));
    let v = p.sample();
    assert_eq!(v.stick, Some(StickDirection::new(24, true)));
    assert_eq!(v.buttons, [true; 3]);
    assert!(p.event(2, Ended, None));
    assert!(p.event(1, Cancelled, None));
    let v = p.sample();
    assert!(v.stick.is_none());
    assert_eq!(v.buttons, [false, true, true]);
    p.layout(None);
    p.layout(Some(l));
    assert!(!p.event(3, Moved, Some(l.buttons[1])));
    assert_eq!(p.sample().buttons, [false; 3]);
}

/// 圆内外边界、正右跨零和各角度在实际逻辑像素上都要可达。
#[test]
fn rings_and_sectors() {
    let center = [0, 0];
    assert!(motion([11, 0], center).is_none());
    for (r, run) in [
        (12, false),
        (50, false),
        (51, true),
        (88, true),
        (200, true),
    ] {
        let (_, actual, d) = motion([r, 0], center).unwrap();
        assert_eq!(actual, run);
        assert!(d <= TRAVEL);
    }
    for i in 0..32 {
        let (s, c) = (i as f32 * TAU / 32.).sin_cos();
        for r in [36., 78.] {
            let (slot, run, _) =
                motion([(c * r).round() as i32, (s * r).round() as i32], center).unwrap();
            assert_eq!((slot, run), (i, r > 50.));
        }
    }
}

/// 同帧轻触只能提交一次，取消不提交，改键和键盘同时按住时均能正常释放。
#[test]
fn rebound_tap() {
    let mut context = BindingInputContext::default();
    let mut keys = CharacterInputBindings::fixed();
    let attack = LogicalKey::Attack as i32;
    let jump = LogicalKey::Jump as i32;
    let mut p = Pad::default();
    let l = layout(Mode::Battle(0));
    p.layout(Some(l));
    keys.keys.get_mut(&attack).unwrap().key = dnf_game::input::keyboard_index("KeyB").unwrap();
    context.primary.set_key(keys.keys[&jump].key, true);
    for (i, phase) in [(0, Ended), (2, Cancelled)] {
        let point = Some(l.buttons[i]);
        assert!(p.event(10, Started, point));
        assert!(p.event(10, phase, point));
    }
    p.sample().bind(&mut context, &keys);
    assert_eq!(keys.pressed_keys(&context), [attack, jump].into());
    p.sample().bind(&mut context, &keys);
    assert_eq!(keys.pressed_keys(&context), [jump].into());
    assert!(context.secondary.is_none());
}
