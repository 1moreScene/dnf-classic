/// 4DBA54..4DBB6C 的边界帧以及无期限分支。
#[test]
fn fighter_striker_gauge_quarters() {
    assert_eq!(frames(0, 0), [16; 4]);
    assert_eq!(frames(0, 10000), [15; 4]);
    assert_eq!(frames(2499, 10000), [1, 15, 15, 15]);
    assert_eq!(frames(2500, 10000), [0, 15, 15, 15]);
    assert_eq!(frames(5000, 10000), [0, 0, 15, 15]);
    assert_eq!(frames(9999, 10000), [0, 0, 0, 1]);
}

/// 与原指令测试提交相同的三组八参数，检查跨行坐标、图集、亮框及最后一槽撤销。
#[test]
fn fighter_striker_gauge_slots() -> Result<()> {
    use crate::{canvas::Canvas, font::Font};
    use dnf_pvf::ui::{Document, Parameters};
    use std::path::Path;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut assets = Assets::open(&root.join("dnf-client"))?;
    assets.mount("counted-gauge-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let mut retained = Canvas::desktop()?;
    let gray = CountedGauge {
        slot: 1,
        icon: 4,
        elapsed: 0,
        duration: 0,
        stock: 23,
        highlight_ms: -1,
        fade: true,
        red: false,
    };
    let red = CountedGauge {
        slot: 5,
        icon: 16,
        elapsed: 125,
        duration: 500,
        stock: -1,
        highlight_ms: 250,
        fade: true,
        red: true,
    };
    let blink = CountedGauge {
        slot: 6,
        icon: 0,
        stock: 7,
        highlight_ms: 125,
        fade: false,
        ..gray
    };
    let slots = [gray, red, blink];
    for count in [3, 1, 0] {
        let mut scene = Scene::from_document(
            "counted-gauge",
            Document {
                encoding: "utf-8-bom",
                controls: vec![],
            },
            &mut assets,
        )?;
        draw(&mut scene, &mut assets, slots[..count].iter().copied())?;
        assert_eq!(
            scene.specs.len(),
            match count {
                3 => 29,
                1 => 10,
                _ => 0,
            }
        );
        if count == 3 {
            for (i, sheet, frame, pos, alpha) in [
                (2, "gauge", 16, [147, 383], 255),
                (6, "icon", 5, [133, 380], 255),
                (7, "number_gray", 10, [157, 396], 255),
                (8, "number_gray", 2, [165, 396], 255),
                (9, "number_gray", 3, [173, 396], 255),
                (11, "redgauge", 0, [89, 350], 255),
                (15, "icon", 16, [75, 347], 255),
                (16, "frame", 1, [75, 347], 127),
                (26, "number_color", 7, [173, 363], 255),
                (27, "frame", 1, [133, 347], 127),
                (28, "frame", 4, [133, 347], 127),
            ] {
                let Parameters::Image(image) = &scene.specs[i] else {
                    panic!("槽位缺少图像")
                };
                assert_eq!(
                    image.sprite.path,
                    format!("character/common/customui/{sheet}.img")
                );
                assert_eq!(image.sprite.frame, frame);
                assert_eq!(
                    (scene.states[i].position, scene.states[i].alpha),
                    (pos, alpha)
                );
            }
        }
        let mut full = Canvas::desktop()?;
        scene.render(&mut assets, &mut font, &mut full)?;
        retained.begin_frame();
        scene.render_frame(&mut assets, &mut font, &mut retained)?;
        retained.finish_frame();
        assert!(
            retained.pixels == full.pixels,
            "余量界面局部重绘不一致，槽数 {count}"
        );
        if count == 3 {
            let dir = root.join("artifacts/striker");
            std::fs::create_dir_all(&dir)?;
            let file = dir.join("gauges.png");
            if file.exists() {
                std::fs::remove_file(&file)?;
            }
            full.save(&file)?;
        }
    }
    assert_eq!(highlight(500, true)?, 0);
    assert_eq!(highlight(250, false)?, 255);
    assert_eq!(highlight(375, false)?, 127);
    assert_eq!(highlight(500, false)?, 0);
    // 同样三槽在两种触屏宽度和两种底栏高度下延迟排版。附加触点占用第一槽时整组顺延。
    for (width, top) in [(854, 409), (crate::town::mobile::WIDTH, 370)] {
        crate::town::mobile::configure(width as u32, 480);
        let mut canvas = Canvas::mobile()?;
        let mut pad = crate::touch_pad::Pad::default();
        for occupied in [false, true] {
            let mut scene = Scene::from_document(
                "counted-gauge",
                Document {
                    encoding: "utf-8-bom",
                    controls: vec![],
                },
                &mut assets,
            )?;
            scene.enable_wide_preview();
            scene.touch_controls = true;
            draw(&mut scene, &mut assets, slots)?;
            assert!(scene.states.is_empty());
            pad.reserve_status_space(&mut scene);
            if occupied {
                scene.touch_status_controls.push([204, top - 18, 54]);
            }
            scene.draw_touch_counted_gauges(&mut assets, [180, top, 280, 461 - top])?;
            assert!(scene.touch_counted_gauges.is_empty());
            assert_eq!(scene.specs.len(), 29);
            let first = scene.find("counted-frame-1-0")?;
            assert_eq!(
                scene.states[first.index()].position,
                [177 + 58 * (1 + i32::from(occupied)), top - 33]
            );
            for g in slots {
                let frame = scene.find(&format!("counted-frame-{}-0", g.slot))?;
                let [x, y] = scene.states[frame.index()].position;
                assert!(y >= 240 && y + 30 < top);
                assert!(scene.touch_clear_of_controls([x, y, 55, 30]));
                let icon = scene.find(&format!("counted-icon-{}", g.slot))?;
                assert_eq!(scene.states[icon.index()].position, [x, y]);
                if g.stock >= 0 {
                    let digit = scene.find(&format!("counted-digit-{}-2", g.slot))?;
                    assert_eq!(scene.states[digit.index()].position, [x + 40, y + 16]);
                }
            }
            scene.render(&mut assets, &mut font, &mut canvas)?;
            assert!(scene.hits.is_empty());
        }
    }
    Ok(())
}
