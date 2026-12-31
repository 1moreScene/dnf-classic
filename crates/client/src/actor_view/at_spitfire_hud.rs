//! 67E940 的准星外盖、装填条、剩余子弹和抛壳。与 22245 的主体共用所在层和投影。
use dnf_game::global::motion::GetUniformVelocity;
use super::*;
use dnf_game::passive_object::{AttachedAnimation, SnipingHud};

const MASK: &str = "common/etc/monolayer.img";
const FRAME: &str = "character/gunner/effect/nielsniping/scope_frame.img";
const BAR: &str = "character/gunner/effect/nielsniping/gauge_bar.img";
const FILL: &str = "character/gunner/effect/nielsniping/gauge.img";
const BULLET: &str = "character/gunner/effect/nielsniping/bullet.img";

/// 67E9D2…67EBA1 围绕准星的四个可见区各提交一次原始缩放调用，横向向实际视口边缘展开。
fn masks(
    scene: &mut Scene,
    assets: &mut Assets,
    [x, y]: [i32; 2],
    hud: &SnipingHud<'_>,
) -> Result<()> {
    let view = scene.screen_view();
    let right = view.left + view.width;
    let mut submit = |name: &str, path: &str, position, scale| -> Result<()> {
        let id = layout::image(scene, assets, name, path, 0, position)?;
        scene.set_image_scale(id, [0; 2], scale)?;
        scene.set_alpha(id, hud.alpha)
    };
    if y > 202 {
        let n = (y - 202) / 40 + 1;
        submit(
            "sniping-top",
            MASK,
            [x - 202, y - 201 - 40 * n],
            [10.1, n as f32],
        )?;
    }
    if y + 202 < 480 {
        let n = (480 - y - 202) / 40 + 1;
        submit("sniping-bottom", MASK, [x - 202, y + 201], [10.1, n as f32])?;
    }
    if x - 202 > view.left {
        let n = (x - 202 - view.left) / 40 + 1;
        submit(
            "sniping-left",
            MASK,
            [x - 202 - 40 * n, -20],
            [n as f32, 13.],
        )?;
    }
    if x + 202 < right {
        if hud.appearing {
            submit("sniping-right", FRAME, [x + 201, -30], [2., 7.])?;
        } else {
            let n = (right - x - 196) / 40 + 1;
            submit("sniping-right", MASK, [x + 201, -20], [n as f32, 13.])?;
        }
    }
    Ok(())
}

/// 67E5E0 的 BCBD10 以 154 为水平镜像锚点。两边框之间的条块按 BC7400 裁到当帧终点。
fn gauge(
    scene: &mut Scene,
    assets: &mut Assets,
    [y, elapsed, duration]: [i32; 3],
    alpha: u8,
) -> Result<()> {
    let first = scene.states.len();
    let width = GetUniformVelocity(0., 299., elapsed, duration);
    for frame in 0..=1 {
        let id = layout::image(
            scene,
            assets,
            &format!("sniping-bar-{frame}"),
            BAR,
            frame,
            [166, y],
        )?;
        scene.set_image_scale(id, [154, 0], [1.; 2])?;
        scene.sprite_styles.insert(
            id.index(),
            SpriteStyle {
                flip: 1,
                rgba: crate::global::draw::ALPHA(i32::from(alpha)).to_le_bytes(),
                ..Default::default()
            },
        );
        if frame == 0 {
            for i in (0..width).step_by(4) {
                let id = layout::image(
                    scene,
                    assets,
                    &format!("sniping-fill-{i}"),
                    FILL,
                    0,
                    [171 + i, y + 5],
                )?;
                scene.set_alpha(id, alpha)?;
                if width - i < 4 {
                    scene.set_image_clip(id, Some([0, 0, width - i, 480]))?;
                }
            }
        }
    }
    if scene.touch_controls {
        let [w, h] = assets.sprite(BAR, 0)?.canvas;
        scene.register_touch_skill_group(first, [166, 415, 2 * w, h]);
    }
    Ok(())
}

/// 67E730 在已消耗的位置使用第 2 帧，然后以最后一枚为基准分别放置 ETC 2 与 ETC 1。
fn bullets(scene: &mut Scene, assets: &mut Assets, hud: &SnipingHud<'_>, alpha: u8) -> Result<()> {
    let first = scene.states.len();
    let [count, total] = hud.bullets;
    for i in 0..total {
        let id = layout::image(
            scene,
            assets,
            &format!("sniping-bullet-{i}"),
            BULLET,
            if i < count { 2 } else { 0 },
            [560, 200 + i * 20],
        )?;
        scene.set_alpha(id, alpha)?;
    }
    let mut layer = |name: &str, clip: &AttachedAnimation, x, dy| -> Result<()> {
        let id = scene.add_control(
            Control::new(
                name.to_owned(),
                [x, 200 + 20 * count - 12 + dy],
                Parameters::Animation {
                    path: clip.path.clone(),
                },
            )?,
            assets,
        )?;
        scene.sync_game_animation(id, &clip.clock, false, clip.scale)
    };
    if let Some(effect) = hud.flash {
        layer("sniping-flash", effect, 568, 0)?;
    }
    if let Some((shell, dy)) = hud.shell {
        layer("sniping-shell", shell, 584, dy)?;
    }
    if scene.touch_controls && total > 0 {
        let [w, h] = assets.sprite(BULLET, 0)?.canvas;
        scene.register_touch_skill_group(first, [560, 200, w, h + 20 * (total - 1)]);
    }
    Ok(())
}

/// 51BE50 和 51BE10 分别按当前地图投影判断遮挡。表盘与子弹各自降半透明。
pub(super) fn draw(
    scene: &mut Scene,
    assets: &mut Assets,
    position: [i32; 2],
    hud: SnipingHud<'_>,
) -> Result<()> {
    masks(scene, assets, position, &hud)?;
    let [x, y] = position;
    gauge(
        scene,
        assets,
        hud.gauge,
        if y > 320 { hud.alpha / 2 } else { hud.alpha },
    )?;
    bullets(
        scene,
        assets,
        &hud,
        if x > 460 { hud.alpha / 2 } else { hud.alpha },
    )
}

/// 真实 67E940 参数经共享画布落图，比较变帧局部重绘、子弹帧和表盘锚点。
#[test]
fn at_spitfire_scope_hud() -> Result<()> {
    use crate::font::Font;
    use std::path::Path;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for name in ["town-area", "gunner-spitfire"] {
        assets.mount(&format!("{name}-resources.json"))?;
    }
    let mut font = Font::new(assets.font()?)?;
    let report: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../../docs/pvf-script/evidence/at_spitfire_hud.json"
    ))?;
    let mut retained = Canvas::desktop()?;
    assert_eq!((retained.width, retained.height), (854, 480));
    let output = std::env::var_os("DNF_AT_SPITFIRE_TOUCH").map(std::path::PathBuf::from);
    if let Some(dir) = &output {
        std::fs::create_dir_all(dir)?;
    }
    for (n, case) in report["scope"].as_array().unwrap().iter().enumerate() {
        let mut scene = Scene::from_document(
            "at-spitfire-scope",
            dnf_pvf::ui::Document {
                encoding: "utf-8-bom",
                controls: vec![],
            },
            &mut assets,
        )?;
        scene.mobile_wide = true;
        if case["remote"] == 0 {
            let [x, y] = ["x", "y"].map(|key| case[key].as_i64().unwrap() as i32);
            let [bx, by, spent, total, bullet_alpha]: [i32; 5] =
                serde_json::from_value(case["bullet"].clone())?;
            let [gx, gy, elapsed, duration, bar_alpha]: [i32; 5] =
                serde_json::from_value(case["gauge"].clone())?;
            let alpha = case["mask"][0][5].as_u64().unwrap() as u8;
            let hud = SnipingHud {
                appearing: case["state"] == 2,
                alpha,
                gauge: [gy, elapsed, duration],
                bullets: [spent, total],
                shell: None,
                flash: None,
            };
            draw(&mut scene, &mut assets, [x, y], hud)?;
            for j in 0..=1 {
                let bar = scene.find(&format!("sniping-bar-{j}"))?.index();
                assert_eq!(scene.states[bar].position, [gx, gy]);
                assert_eq!(scene.states[bar].image_transform, Some(([154, 0], [1.; 2])));
                assert_eq!(scene.sprite_styles[&bar].flip, 1);
                assert_eq!(scene.sprite_styles[&bar].rgba[3] as i32, bar_alpha);
            }
            for j in 0..total {
                let index = scene.find(&format!("sniping-bullet-{j}"))?.index();
                let Parameters::Image(image) = &scene.specs[index] else {
                    panic!("子弹槽没有图像")
                };
                assert_eq!(image.sprite.frame, if j < spent { 2 } else { 0 });
                assert_eq!(scene.states[index].position, [bx, by + 20 * j]);
                assert_eq!(i32::from(scene.states[index].alpha), bullet_alpha);
            }
            if n == 5 {
                let last = scene.find("sniping-fill-148")?;
                assert_eq!(scene.visual_clips[&last.index()][2], 1);
            }
        }
        retained.begin_frame();
        scene.render_frame(&mut assets, &mut font, &mut retained)?;
        retained.finish_frame();
        let mut full = Canvas::desktop()?;
        scene.render(&mut assets, &mut font, &mut full)?;
        assert!(retained.pixels == full.pixels, "局部重绘不一致，第 {n} 组");
        if let Some(dir) = &output {
            full.save(&dir.join(format!("scope-{n}.png")))?;
        }
    }
    Ok(())
}

/// 把原版 67E940 和 7051A6 的实参送入触屏 HUD，验证底栏、次数槽以及拖到弹药提示处的按键。
#[test]
fn at_spitfire_scope_mobile_safe_area() -> Result<()> {
    use crate::{
        font::Font,
        game_ui::CNRDBaseInterface,
        touch_pad::{Mode, Pad},
        town::mobile,
    };
    use dnf_game::jobs::common::CountedGauge;
    use std::path::Path;

    let mut assets = Assets::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.touch_controls = true;
    assets.equipment()?;
    for name in [
        "town-area",
        "gunner-spitfire",
        "game-ui",
        "job",
        "counted-gauge",
    ] {
        assets.mount(&format!("{name}-resources.json"))?;
    }
    let mut font = Font::new(assets.font()?)?;
    let report: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../../docs/pvf-script/evidence/at_spitfire_hud.json"
    ))?;
    let [
        slot,
        icon,
        elapsed,
        duration,
        stock,
        highlight_ms,
        fade,
        red,
    ]: [i32; 8] = serde_json::from_value(report["c4"][0].clone())?;
    let c4 = CountedGauge {
        slot,
        icon,
        elapsed,
        duration,
        stock,
        highlight_ms,
        fade: fade != 0,
        red: red != 0,
    };
    let case = &report["scope"][4];
    let [_, y, t, interval, alpha]: [i32; 5] = serde_json::from_value(case["gauge"].clone())?;
    let [bx, by, spent, total, _]: [i32; 5] = serde_json::from_value(case["bullet"].clone())?;
    let dir = std::env::var_os("DNF_AT_SPITFIRE_TOUCH").map(std::path::PathBuf::from);
    if let Some(folder) = &dir {
        std::fs::create_dir_all(folder)?;
    }
    for (w, h, reserve, occupied) in [
        (2868, 1320, 0, false),
        (2400, 1080, 68, true),
        (2340, 1080, 36, true),
    ] {
        mobile::configure(w, h);
        let mut scene = Scene::from_document(
            "at-spitfire-scope-mobile",
            dnf_pvf::ui::Document {
                encoding: "utf-8-bom",
                controls: vec![],
            },
            &mut assets,
        )?;
        scene.mobile_wide = true;
        scene.hud_right_reserve = reserve;
        let mut pad = Pad::default();
        pad.enabled = true;
        pad.prepare(&scene, Some(Mode::Battle(5)), false, 5);
        let hud = SnipingHud {
            appearing: false,
            alpha: alpha as u8,
            gauge: [y, t, interval],
            bullets: [spent, total],
            shell: None,
            flash: None,
        };
        draw(&mut scene, &mut assets, [320, 150], hud)?;
        assert_eq!(scene.touch_skill_groups.len(), 2);
        pad.reserve_status_space(&mut scene);
        if occupied {
            scene.touch_counted_gauges.push(c4);
            scene.touch_status_controls.push([bx + 24, by + 36, 64]);
        }
        CNRDBaseInterface::default().build(
            &mut scene,
            &mut assets,
            &mut font,
            &Default::default(),
            None,
            false,
        )?;
        assert!(scene.touch_skill_groups.is_empty());
        let top = if occupied {
            scene.find("counted-frame-0-0")?
        } else {
            scene.find("hud:background")?
        };
        let bar = scene.find("sniping-bar-0")?;
        let [x, y] = scene.states[bar.index()].position;
        assert!(y + 14 <= scene.states[top.index()].position[1]);
        assert!(scene.touch_clear_of_controls([x, y, 308, 14]));
        let fill = scene.find("sniping-fill-0")?;
        assert_eq!(scene.states[fill.index()].position, [x + 5, y + 5]);
        let [x, y] = scene.states[scene.find("sniping-bullet-0")?.index()].position;
        assert!(x + 48 <= mobile::width() - mobile::inset() - reserve);
        assert!(scene.touch_clear_of_controls([x, y, 48, 16 + 20 * (total - 1)]));
        for j in 0..total {
            let id = scene.find(&format!("sniping-bullet-{j}"))?;
            assert_eq!(scene.states[id.index()].position, [x, y + 20 * j]);
        }
        scene.touch_pad = pad.overlay()?;
        let mut canvas = Canvas::mobile()?;
        scene.render(&mut assets, &mut font, &mut canvas)?;
        if let Some(dir) = &dir {
            canvas.save(&dir.join(format!("{}-scope-safe.png", canvas.width)))?;
        }
    }
    Ok(())
}
