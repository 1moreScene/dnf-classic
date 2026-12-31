use super::*;
use winit::dpi::PhysicalPosition;

/// Command 与 Option 的输入范围不得覆盖游戏的普通动作、改键和输入法候选。
#[test]
fn command_routing() {
    use ModifiersState as M;
    use Shortcut::*;
    for letter in ["a", "C", "x", "v"] {
        let key = Key::Character(letter.into());
        assert_eq!(shortcut(&key, M::SUPER, true, false, false), Clipboard);
        assert_eq!(shortcut(&key, M::SUPER, false, false, false), Consume);
        assert_eq!(shortcut(&key, M::SUPER, true, true, false), Consume);
        assert_eq!(shortcut(&key, M::empty(), false, false, false), Pass);
    }
    let left = Key::Named(NamedKey::ArrowLeft);
    assert_eq!(shortcut(&left, M::ALT, false, false, false), Pass);
    assert_eq!(
        shortcut(&left, M::ALT, true, false, true),
        Edit("ArrowLeft")
    );
    assert_eq!(
        shortcut(&left, M::SUPER | M::SHIFT, true, false, false),
        Edit("Home")
    );
    assert_eq!(
        shortcut(&Key::Character("w".into()), M::SUPER, false, false, false),
        Close
    );
    assert_eq!(
        shortcut(&Key::Character("m".into()), M::SUPER, false, false, false),
        Minimize
    );
    let f = Key::Character("f".into());
    assert_eq!(
        shortcut(&f, M::SUPER | M::CONTROL, false, false, false),
        Fullscreen
    );
    assert_eq!(
        shortcut(&f, M::SUPER | M::CONTROL, false, false, true),
        Consume
    );
}

/// 不同屏幕上相同距离产生相同滚动结果，取消手势后没有残留。
#[test]
fn trackpad_points() {
    use TouchPhase::*;
    for scale in [1.0, 2.0] {
        let mut rest = 0.0;
        let mut step = |y, phase| {
            scroll(
                &mut rest,
                MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, y * scale)),
                phase,
                scale,
            )
        };
        assert_eq!(step(6.0, Started), 0);
        assert_eq!(step(6.0, Moved), 0);
        assert_eq!(step(6.0, Moved), 1);
        assert_eq!(step(-18.0, Ended), -1);
        assert_eq!(step(-15.0, Started), 0);
        assert_eq!(step(-3.0, Cancelled), 0);
        assert_eq!(step(-2.0, Moved), 0);
    }
}
