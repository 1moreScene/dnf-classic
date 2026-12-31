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
