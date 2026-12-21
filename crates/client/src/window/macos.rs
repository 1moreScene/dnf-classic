//! macOS 的菜单和编辑组合键先于游戏扫描码处理，普通按键仍由公共输入路径派发。
use winit::{
    event::{MouseScrollDelta, TouchPhase},
    keyboard::{Key, ModifiersState, NamedKey},
};

/// wgpu 跳过所有被遮挡的 NSWindow。隐藏测试用独立图层按实际客户区尺寸提交，不激活窗口。
pub(super) fn smoke_surface(instance: &wgpu::Instance) -> anyhow::Result<wgpu::Surface<'static>> {
    let layer = objc2_quartz_core::CAMetalLayer::new();
    let ptr = std::ptr::from_ref(&*layer).cast_mut().cast();
    // SAFETY: 主线程创建的 CAMetalLayer 在调用期间有效，wgpu 的 Metal 后端自行持有强引用。
    let surface = unsafe {
        instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::CoreAnimationLayer(ptr))?
    };
    eprintln!("macOS smoke surface=CAMetalLayer");
    Ok(surface)
}

#[derive(Debug, PartialEq)]
pub(super) enum Shortcut {
    Pass,
    Consume,
    Close,
    Minimize,
    Fullscreen,
    Clipboard,
    Edit(&'static str),
}

/// 只拦截按下沿。先移动再按 Command 时，原来的方向键松开仍要送回游戏。
pub(super) fn shortcut(
    key: &Key,
    modifiers: ModifiersState,
    editing: bool,
    composing: bool,
    repeat: bool,
) -> Shortcut {
    use Shortcut::*;
    if !modifiers.super_key() {
        return match key {
            Key::Named(NamedKey::ArrowLeft) if editing && !composing && modifiers.alt_key() => {
                Edit("ArrowLeft")
            }
            Key::Named(NamedKey::ArrowRight) if editing && !composing && modifiers.alt_key() => {
                Edit("ArrowRight")
            }
            _ => Pass,
        };
    }
    // Command 组合键不参与角色改键，也不能在没有编辑焦点时触发动作。
    if modifiers.alt_key() {
        return Consume;
    }
    match key {
        Key::Character(s) if !repeat && !modifiers.shift_key() => {
            match (modifiers.control_key(), s.to_ascii_lowercase().as_str()) {
                (true, "f") => Fullscreen,
                (false, "m") => Minimize,
                (false, "w") => Close,
                (false, "a" | "c" | "x" | "v") if editing && !composing => Clipboard,
                _ => Consume,
            }
        }
        Key::Named(direction) if editing && !composing && !modifiers.control_key() => {
            match direction {
                NamedKey::ArrowLeft | NamedKey::ArrowUp => Edit("Home"),
                NamedKey::ArrowRight | NamedKey::ArrowDown => Edit("End"),
                _ => Consume,
            }
        }
        _ => Consume,
    }
}

/// 触控板增量是物理像素，先还原为点再按原有每行 16 点累加，手势之间不串余量。
pub(super) fn scroll(
    remainder: &mut f64,
    delta: MouseScrollDelta,
    phase: TouchPhase,
    scale: f64,
) -> i32 {
    if matches!(phase, TouchPhase::Started | TouchPhase::Cancelled) {
        *remainder = 0.0;
    }
    if phase == TouchPhase::Cancelled {
        return 0;
    }
    let lines = match delta {
        MouseScrollDelta::LineDelta(_, y) => f64::from(y),
        MouseScrollDelta::PixelDelta(p) => p.y / scale / 16.0,
    };
    let total = *remainder + lines;
    *remainder = if phase == TouchPhase::Ended {
        0.0
    } else {
        total.fract()
    };
    total as i32
}

#[cfg(test)]
mod tests {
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
}
