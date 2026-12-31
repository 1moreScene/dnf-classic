//! 触点所有权、短按与改键使用和客户端相同的状态快照。
use super::*;
use crate::canvas::Canvas;
use crate::window::TouchPhase::{Cancelled, Ended, Moved, Started};
#[path = "tests/air_test.rs"]
mod air;
#[path = "tests/at_launcher_laser_test.rs"]
mod at_launcher_laser;
#[path = "tests/at_launcher_test.rs"]
mod at_launcher;
#[path = "tests/at_launcher_roster_test.rs"]
mod at_launcher_roster;
#[path = "tests/at_mechanic_test.rs"]
mod at_mechanic;
#[path = "tests/mechanic_test.rs"]
mod mechanic;
#[path = "tests/monk_awakening_test.rs"]
mod monk_awakening;
#[path = "tests/at_spitfire_test.rs"]
mod at_spitfire;
#[path = "tests/at_spitfire_support_test.rs"]
pub(crate) mod at_spitfire_support;
#[path = "tests/priest_crusader_test.rs"]
mod priest_crusader;
#[path = "tests/combo_test.rs"]
mod combo;
#[path = "tests/ranger_test.rs"]
mod ranger;
#[path = "tests/ranger_hawk_test.rs"]
mod ranger_hawk;
#[path = "tests/ranger_rapid_test.rs"]
mod ranger_rapid;
#[path = "tests/spitfire_test.rs"]
pub(crate) mod spitfire;
#[path = "tests/context_test.rs"]
mod context;
#[path = "tests/ranger_awake_test.rs"]
mod ranger_awake;

/// 两张图共用右半屏所有非背景像素的外接范围，按原行复制，不做重采样。
fn save_touch_pair(dir: &std::path::Path, state: &str, old: &Canvas, new: &Canvas) -> Result<()> {
    let (w, h) = (old.width, old.height);
    assert_eq!((w, h), (new.width, new.height));
    let (mut left, mut top, mut right, mut bottom) = (w, h, 0, 0);
    for frame in [old, new] {
        let background = frame.pixels[0];
        for (y, row) in frame.pixels.chunks_exact(w).enumerate() {
            let half = &row[w / 2..];
            if let Some(start) = half.iter().position(|&p| p != background) {
                left = left.min(w / 2 + start);
                top = top.min(y);
                right = right.max(w / 2 + half.iter().rposition(|&p| p != background).unwrap() + 1);
                bottom = bottom.max(y + 1);
            }
        }
    }
    assert!(left < right && top < bottom);
    for (mode, frame) in [("logical", old), ("native", new)] {
        frame.save(&dir.join(format!("{state}-{mode}.png")))?;
        let mut crop = Canvas::new(right - left, bottom - top)?;
        for (y, dst) in crop.pixels.chunks_exact_mut(right - left).enumerate() {
            let start = (top + y) * w + left;
            dst.copy_from_slice(&frame.pixels[start..start + right - left]);
        }
        crop.save(&dir.join(format!("{state}-{mode}-crop.png")))?;
    }
    Ok(())
}

/// 在同一个真实快捷栏和手势下比较逻辑层缩放与物理层合成，尺寸来自 mobile-viewport.md。
#[test]
#[ignore = "需要硬件 GPU，设置 DNF_TOUCH_PROOF 保存原生分辨率 PNG"]
fn native_touch_pixels() -> Result<()> {
    use crate::{assets::Assets, canvas::gpu::ProfileDevice, town::mobile};
    use dnf_game::jobs::player::PlayerCharacter;
    const WIDTH: u32 = 2868;
    const HEIGHT: u32 = 1320;
    let output = std::env::var_os("DNF_TOUCH_PROOF").map(std::path::PathBuf::from);
    if let Some(dir) = &output {
        std::fs::create_dir_all(dir)?;
    }
    assert_eq!(mobile::configure(WIDTH, HEIGHT), 1043);
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.touch_controls = true;
    for name in [
        "game-ui",
        "job",
        "initial-skill",
        "common-skill",
        "skill-quickslot",
    ] {
        assets.mount(&format!("{name}-resources.json"))?;
    }
    assets.mount_swordman()?;
    let mut font = Font::new(assets.font()?)?;
    // 沿用 asura_runtime_render_test 的阿修罗及技能等级，并补入建角时的两个基础技能。
    let mut actor = PlayerCharacter::load_job(&assets.pvf, 0, [0.; 3], 0, 0, 60, 4)?;
    actor.install_skills(
        &assets.pvf,
        &[
            [50, 1],
            [51, 1],
            [47, 1],
            [52, 3],
            [53, 5],
            [2, 1],
            [5, 1],
            [46, 1],
        ],
    )?;
    actor.runtime.controlling = true;
    let slots = &mut actor.runtime.skill_input.entries;
    for (n, id) in [50, 47, 52, 2, 5, 46].into_iter().enumerate() {
        let index = slots.iter().position(|s| *s == Some(id)).unwrap();
        slots.swap(n, index);
    }
    let mut scene = Scene::from_document(
        "touch-proof",
        dnf_pvf::ui::Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        &mut assets,
    )?;
    scene.mobile_wide = true;
    let mut pad = Pad::default();
    pad.prepare(&scene, Some(Mode::Battle(0)), false, 0);
    let (order, geometry) = pad.ring_layout();
    pad.rings.sync(&mut actor, true, order, geometry);
    assert!(pad.rings.groups()[0].slots.iter().all(Option::is_some));
    assert_eq!(pad.rings.groups()[1].slots[0].as_ref().unwrap().id, 5);
    let [cx, cy, d] = geometry[0];
    let mut device = ProfileDevice::new(&Canvas::mobile()?)?;
    for state in ["idle", "pressed", "detached", "cooldown", "recovery", "pulse"] {
        if state == "pressed" {
            assert!(pad.event(1, Started, Some([cx, cy])));
            assert!(pad.event(1, Moved, Some([cx + d / 2, cy])));
            assert_eq!(pad.rings.groups()[0].selected, Some(1));
            assert!(pad.event(2, Started, Some(pad.geo.at(1))));
        } else if state == "detached" {
            assert!(pad.event(1, Cancelled, None));
            assert!(pad.event(2, Cancelled, None));
            // 第六快捷槽从第二环拆出，复用跨画幅避让逻辑为独立技能选择空位。
            let [x, y] = pad.geo.at(5);
            pad.settings.detached[5] = Some([x - pad.geo.right, y, 100, 100]);
            pad.prepare(&scene, Some(Mode::Battle(0)), false, 0);
            let (order, geometry) = pad.ring_layout();
            pad.rings.sync(&mut actor, true, order, geometry);
            assert!(pad.rings.groups()[1].slots[1].is_none());
            let single = &pad.rings.groups()[ring::WHEELS + 5];
            assert_eq!(single.slots[0].as_ref().unwrap().id, 46);
        } else if state == "cooldown" {
            // 按当前技能脚本的原始冷却时长启动计时，验证小环图标变暗和数字叠加。
            let now = actor.runtime.resources.now_ms;
            let skill = actor.runtime.skills.skills.get_mut(&5).unwrap();
            let duration = skill.cool_time(-1, None)?;
            skill.set_cool_time(duration, now);
            let (order, geometry) = pad.ring_layout();
            pad.rings.sync(&mut actor, true, order, geometry);
            let slot = pad.rings.groups()[1].slots[0].as_ref().unwrap();
            assert_eq!(slot.reason, Some("cooldown"));
            assert!(slot.remaining_ms > 0);
        } else if state == "recovery" {
            use dnf_game::character::{StateRequest, state::CharacterState};
            actor.install_skills(&assets.pvf, &[[190, 1]])?;
            actor.receive_state(&StateRequest {
                state: CharacterState::Damage,
                arguments: vec![1, 2, 0, 0, 0],
                priority: 3,
                sent: true,
            })?;
            scene.touch_head = Some([420, 290]);
            pad.sync_context(&scene, &mut actor, true);
            assert_eq!(pad.context.recovery.as_ref().unwrap().id, 190);
        } else if state == "pulse" {
            let before = pad.context.recovery.as_ref().unwrap().clone();
            scene.elapsed_ms += 360;
            pad.sync_context(&scene, &mut actor, true);
            let after = pad.context.recovery.as_ref().unwrap();
            assert_eq!((before.circle, before.since), (after.circle, after.since));
        }
        scene.touch_pad = pad.overlay()?;
        // 每种模式重新创建画布，避免物理层跨帧缓存或上一帧的变化区域污染对照。
        let mut render = |native: bool| -> Result<Canvas> {
            let mut c = Canvas::mobile()?;
            c.begin_frame();
            c.gpu_recording = true;
            c.begin_text(WIDTH as usize, HEIGHT as usize);
            c.set_native_controls_for_test(native);
            assets.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut c)?;
            c.finish_text();
            device.draw(&mut c)?;
            assets.finish_frame();
            device.read_mobile(&c, WIDTH, HEIGHT)
        };
        let old = render(false)?;
        let new = render(true)?;
        if let Some(dir) = &output {
            save_touch_pair(dir, state, &old, &new)?;
        }
        // 对照按键和每枚图标各自的中心区域，防止只有轮盘外圈或文字发生变化。
        let changed = |[x, y, diameter]: [i32; 3]| {
            let x = ((x + mobile::inset()) * WIDTH as i32 / mobile::width()) as usize;
            let y = (y * HEIGHT as i32 / mobile::HEIGHT) as usize;
            let radius = (diameter * HEIGHT as i32 / mobile::HEIGHT / 3) as usize;
            let diff = (y - radius..y + radius)
                .map(|row| {
                    let start = row * new.width + x - radius;
                    (start..start + 2 * radius)
                        .filter(|&i| old.pixels[i] != new.pixels[i])
                        .count()
                })
                .sum::<usize>();
            eprintln!("{state} center=({x},{y}) changed={diff}");
            assert!(diff > 0, "物理层未改变 ({x}, {y}) 的像素");
        };
        for i in 1..=5 {
            changed(pad.geo.circles[i]);
        }
        if state == "idle" {
            for i in 0..6 {
                changed(pad.geo.icon_circle(i));
            }
        }
        if let Some(p) = &pad.context.recovery {
            changed(p.circle);
        }
        if matches!(state, "detached" | "cooldown") {
            changed(pad.geo.circles[editor::BASE + 5]);
        }
    }
    Ok(())
}

/// 构建同一个画面上的摇杆和四枚动作键，坐标允许落在宽屏负半轴。
fn layout(mode: Mode) -> Layout {
    Layout {
        mode,
        center: [-7, 318],
        buttons: [[659, 351], [687, 260], [567, 323], [687, 170]],
        buff_visible: true,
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
    assert!(p.event(6, Started, Some(l.center)));
    assert!(!p.event(6, Ended, Some(l.center)));
    assert!(p.event(1, Moved, Some([-7, 4])));
    let v = p.sample();
    assert_eq!(v.stick, Some(StickDirection::new(24, true)));
    assert_eq!(v.buttons, [true; ACTIONS.len()]);
    assert!(p.event(2, Ended, None));
    assert!(p.event(1, Cancelled, None));
    let v = p.sample();
    assert!(v.stick.is_none());
    assert_eq!(v.buttons, [false, true, true, true]);
    p.layout(None);
    p.layout(Some(l));
    assert!(!p.event(3, Moved, Some(l.buttons[1])));
    assert_eq!(p.sample().buttons, [false; ACTIONS.len()]);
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
    assert_eq!(input.buttons, [true; ACTIONS.len()]);
    p.restrict(false, |at| at == l.buttons[0]);
    assert_eq!(p.sample().buttons, [false, true, true, true]);
    assert!(!p.event(2, Moved, Some(l.buttons[0])));
    // 同帧刚结束的轻触在弹窗出现后也不能提交到角色。
    assert!(p.event(8, Started, Some(l.buttons[0])));
    assert!(p.event(8, Ended, None));
    p.restrict(true, |_| false);
    let overlay = p.overlay()?.unwrap();
    assert!(overlay.motion.is_none());
    assert_eq!(overlay.pressed, [false; ACTIONS.len()]);
    assert!(!p.event(6, Started, stick));
    p.restrict(false, |_| false);
    assert!(!p.event(1, Moved, stick));
    assert!(!p.event(3, Ended, None));
    let input = p.sample();
    assert!(input.stick.is_none());
    assert_eq!(input.buttons, [false; ACTIONS.len()]);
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
    scene.enable_wide_preview();
    let mut canvas = Canvas::mobile()?;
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
    assert_eq!(p.sample().buttons, [false; ACTIONS.len()]);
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
    assert_eq!(p.sample().buttons, [false; ACTIONS.len()]);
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
    let buff = LogicalKey::Buff as i32;
    keys.keys.get_mut(&buff).unwrap().key = dnf_game::input::keyboard_index("KeyT").unwrap();
    for (i, phase) in [(0, Ended), (2, Cancelled), (3, Ended)] {
        let point = Some(l.buttons[i]);
        assert!(p.event(10, Started, point));
        assert!(p.event(10, phase, point));
    }
    p.sample().bind(&mut context, &keys);
    assert_eq!(keys.pressed_keys(&context), [attack, jump, buff].into());
    p.sample().bind(&mut context, &keys);
    assert_eq!(keys.pressed_keys(&context), [jump].into());
    assert!(context.secondary.is_none());
}

/// 擂台待战的普攻只在圆内抬起后产生一次报名，换人和滑出不向战斗交付输入。
#[test]
fn relay_touch_release() {
    let mut pad = Pad::default();
    let reserve = layout(Mode::Reserve(0));
    let attack = Some(reserve.buttons[0]);
    pad.layout(Some(reserve));
    assert!(pad.event(1, Started, attack));
    assert!(!pad.take_request_fight());
    assert_eq!(pad.sample().buttons, [false; ACTIONS.len()]);
    assert!(pad.event(1, Moved, Some(reserve.center)));
    assert!(!pad.event(1, Ended, attack));
    assert!(!pad.take_request_fight());
    assert!(pad.event(2, Started, attack));
    assert!(pad.event(2, Ended, attack));
    assert!(pad.take_request_fight());
    assert!(!pad.take_request_fight());
    assert!(pad.event(3, Started, attack));
    pad.layout(Some(layout(Mode::Battle(0))));
    assert!(!pad.event(3, Ended, attack));
    assert!(!pad.take_request_fight());
    assert_eq!(pad.sample().buttons, [false; ACTIONS.len()]);
}

#[path = "tests/repeat_skill_test.rs"]
mod repeat_skill_test;
