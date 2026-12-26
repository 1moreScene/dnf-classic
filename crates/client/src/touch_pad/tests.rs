//! 触点所有权、短按与改键使用和客户端相同的状态快照。
use super::*;
use crate::canvas::Canvas;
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

/// 非模态地图不打断摇杆和攻击，遮挡只撤销对应触点，菜单关闭后旧手指不能复活。
#[test]
fn window_capture() -> Result<()> {
    let mut p = Pad::default();
    let l = layout(Mode::Battle(1));
    p.layout(Some(l));
    let stick = Some([55, 318]);
    assert!(p.event(1, Started, stick));
    for (i, b) in l.buttons.into_iter().enumerate() {
        assert!(p.event(i as u64 + 2, Started, Some(b)));
    }
    p.restrict(false, |at| crate::input::contains([400, 30, 100, 100], at));
    let input = p.sample();
    assert_eq!(input.stick, Some(StickDirection::new(0, true)));
    assert_eq!(input.buttons, [true; 3]);
    p.restrict(false, |at| at == l.buttons[0]);
    assert_eq!(p.sample().buttons, [false, true, true]);
    assert!(!p.event(2, Moved, Some(l.buttons[0])));
    // 同帧刚结束的轻触在弹窗出现后也不能提交到角色。
    assert!(p.event(5, Started, Some(l.buttons[0])));
    assert!(p.event(5, Ended, None));
    p.restrict(true, |_| false);
    let overlay = p.overlay()?.unwrap();
    assert!(overlay.motion.is_none());
    assert_eq!(overlay.pressed, [false; 3]);
    assert!(!p.event(6, Started, stick));
    p.restrict(false, |_| false);
    assert!(!p.event(1, Moved, stick));
    assert!(!p.event(3, Ended, None));
    let input = p.sample();
    assert!(input.stick.is_none());
    assert_eq!(input.buttons, [false; 3]);
    assert!(p.event(7, Started, stick));
    Ok(())
}

/// 在真实绘制器中核对窗口、模态蒙层和触控的先后次序，关闭后局部重绘还原底图。
#[test]
fn window_render_and_input() -> Result<()> {
    use crate::{assets::Assets, layout, scene::ControlId};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("game-ui-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let mut scene = Scene::from_document(
        "town",
        dnf_pvf::ui::Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        &mut assets,
    )?;
    let mut canvas = Canvas::new(640, 480)?;
    canvas.mobile_surface = true;
    let mut p = Pad::default();
    let l = Layout::new(&scene, Mode::Battle(1));
    p.sync(&scene, Some(l), false);
    let [x, y] = l.buttons[0];
    let paint = |scene: &mut Scene,
                 assets: &mut Assets,
                 font: &mut Font,
                 canvas: &mut Canvas|
     -> Result<()> {
        canvas.begin_frame();
        scene.render(assets, font, canvas)?;
        canvas.finish_frame();
        Ok(())
    };
    scene.touch_pad = p.overlay()?;
    paint(&mut scene, &mut assets, &mut font, &mut canvas)?;
    let idle = canvas.pixels.clone();
    assert!(p.dispatch(&mut scene, &mut font, true, 1, Started, Some([x, y]))?);
    let first = ControlId(scene.states.len());
    let rect = [x - 52, y - 52, 104, 104];
    layout::panel(&mut scene, &mut assets, "frame", rect, layout::COMMON, 0)?;
    scene.register_window(first, 1, rect, [x - 52, y - 72, 104, 20], true)?;
    p.sync(&scene, Some(l), false);
    assert_eq!(p.sample().buttons, [false; 3]);
    assert!(!p.dispatch(&mut scene, &mut font, true, 2, Started, Some([x, y]))?);
    assert!(scene.covers_touch_pad([x, y - 60]));
    paint(&mut scene, &mut assets, &mut font, &mut canvas)?;
    assert!(canvas.pixels != idle);
    scene.modal_tint = Some((first, [0, 0, 0, 255]));
    paint(&mut scene, &mut assets, &mut font, &mut canvas)?;
    let tinted = canvas.pixels.clone();
    scene.touch_pad = None;
    paint(&mut scene, &mut assets, &mut font, &mut canvas)?;
    assert!(canvas.pixels == tinted);
    scene.modal_tint = None;
    for i in first.0..scene.states.len() {
        scene.set_visible(ControlId(i), false)?;
    }
    scene.touch_pad = p.overlay()?;
    paint(&mut scene, &mut assets, &mut font, &mut canvas)?;
    assert!(canvas.pixels == idle);
    assert!(p.dispatch(&mut scene, &mut font, true, 3, Started, Some([x, y]))?);
    scene.path = "next".into();
    p.sync(&scene, Some(l), false);
    assert_eq!(p.sample().buttons, [false; 3]);
    Ok(())
}

/// 圆内外边界、正右跨零和各角度在实际逻辑像素上都要可达。
#[test]
fn rings_and_sectors() {
    let center = [0, 0];
    assert!(motion([11, 0], center, SIZE).is_none());
    for (r, run) in [
        (12, false),
        (50, false),
        (51, true),
        (88, true),
        (200, true),
    ] {
        let (_, actual, d) = motion([r, 0], center, SIZE).unwrap();
        assert_eq!(actual, run);
        assert!(d <= TRAVEL);
    }
    for i in 0..32 {
        let (s, c) = (i as f32 * TAU / 32.).sin_cos();
        for r in [36., 78.] {
            let (slot, run, _) = motion(
                [(c * r).round() as i32, (s * r).round() as i32],
                center,
                SIZE,
            )
            .unwrap();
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
