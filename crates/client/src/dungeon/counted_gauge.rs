//! 4DB8E0 的 CustomUI 计时与余次。框和数字走 BCBAF0，四段表盘走 BCBC60。
use super::{Assets, Result, Scene};
use crate::{canvas::SpriteStyle, layout::image};
use dnf_game::{jobs::common::CountedGauge, random::interpolate_range};

// 4DB8E0 使用的每行槽数、列距和行距。触屏也保留槽号和每槽图层的原始偏移。
const COLUMNS: i32 = 5;
const STEP: [i32; 2] = [58, 33];

/// 4DBA39 使用 BC7400 将已过时间映射到六十格，四段依次扣除各十五格。
fn frames(elapsed: i32, duration: i32) -> [i32; 4] {
    if duration == 0 {
        return [16; 4];
    }
    let mut n = interpolate_range(0., 60., elapsed, duration) as i32;
    std::array::from_fn(|_| {
        let spent = n.min(15);
        n -= spent;
        15 - spent
    })
}

/// 4DBC28…4DBC74 以独立时钟计算亮框的淡出或往返闪烁，灰色状态不叠亮框。
fn highlight(ms: i32, fade: bool) -> Result<u8> {
    if ms < 0 || fade && ms >= 500 {
        return Ok(0);
    }
    if fade {
        return Ok(interpolate_range(255., 0., ms, 500) as u8);
    }
    let t = dnf_game::animation::triangle_phase(ms as u64, 250)? as i32;
    Ok(interpolate_range(0., 255., t, 250) as u8)
}

/// 4E3935 加载六张共用图集，+6AC 对每个有效槽位各调用一次，不持有跨帧计数。
pub(super) fn draw(
    scene: &mut Scene,
    assets: &mut Assets,
    gauges: impl IntoIterator<Item = CountedGauge>,
) -> Result<()> {
    if scene.touch_controls {
        scene.touch_counted_gauges.extend(gauges);
    } else {
        for g in gauges {
            let x = 75 + (g.slot % COLUMNS) * STEP[0];
            let y = 380 - (g.slot / COLUMNS) * STEP[1];
            draw_slot(scene, assets, g, [x, y])?;
        }
    }
    Ok(())
}

impl Scene {
    /// 从当帧物品栏上缘开始向上排，保留没有提交的槽位。自定义按键占用的区域不参加排版。
    pub(crate) fn draw_touch_counted_gauges(
        &mut self,
        assets: &mut Assets,
        [left, top, width, _]: [i32; 4],
    ) -> Result<()> {
        if self.touch_counted_gauges.is_empty() {
            return Ok(());
        }
        let [w, h] = assets
            .sprite("character/common/customui/frame.img", 0)?
            .canvas;
        let start = left + (width - (COLUMNS - 1) * STEP[0] - w) / 2;
        let rows = (top - crate::town::mobile::HEIGHT / 2) / STEP[1];
        let slots = (1..=rows)
            .flat_map(|row| {
                (0..COLUMNS).map(move |col| [start + col * STEP[0], top - row * STEP[1]])
            })
            .filter(|&[x, y]| self.touch_clear_of_controls([x, y, w, h]))
            .collect::<Vec<_>>();
        for gauge in std::mem::take(&mut self.touch_counted_gauges) {
            if let Some(&origin) = slots.get(gauge.slot as usize) {
                draw_slot(self, assets, gauge, origin)?;
            }
        }
        Ok(())
    }
}

/// 4DB8E0 先绘制底框和四段表盘，再叠图标、可选数字及高亮。
fn draw_slot(
    scene: &mut Scene,
    assets: &mut Assets,
    g: CountedGauge,
    [x, y]: [i32; 2],
) -> Result<()> {
    let numbered = g.stock != -1;
    let dim = g.highlight_ms < 0;
    for frame in [0, 3].into_iter().take(1 + usize::from(numbered)) {
        image(
            scene,
            assets,
            &format!("counted-frame-{}-{frame}", g.slot),
            "character/common/customui/frame.img",
            frame,
            [x, y],
        )?;
    }
    let indices = frames(g.elapsed, g.duration);
    for (i, [dx, dy]) in [[14, 3], [15, 3], [15, 4], [14, 4]].into_iter().enumerate() {
        let id = image(
            scene,
            assets,
            &format!("counted-gauge-{}-{i}", g.slot),
            if g.red {
                "character/common/customui/redgauge.img"
            } else {
                "character/common/customui/gauge.img"
            },
            indices[i],
            [x + dx, y + dy],
        )?;
        scene.set_image_scale(id, [0, 11], [1.; 2])?;
        scene.sprite_styles.insert(
            id.index(),
            SpriteStyle {
                rotation: -(i as f32) * std::f32::consts::FRAC_PI_2,
                ..Default::default()
            },
        );
    }
    image(
        scene,
        assets,
        &format!("counted-icon-{}", g.slot),
        "character/common/customui/icon.img",
        g.icon + i32::from(dim),
        [x, y],
    )?;
    if numbered {
        for (i, frame) in [10, g.stock / 10, g.stock % 10].into_iter().enumerate() {
            image(
                scene,
                assets,
                &format!("counted-digit-{}-{i}", g.slot),
                if dim {
                    "character/common/customui/number_gray.img"
                } else {
                    "character/common/customui/number_color.img"
                },
                frame,
                [x + 24 + i as i32 * 8, y + 16],
            )?;
        }
    }
    let alpha = highlight(g.highlight_ms, g.fade)?;
    if alpha != 0 {
        for frame in [1, 4].into_iter().take(1 + usize::from(numbered)) {
            let id = image(
                scene,
                assets,
                &format!("counted-highlight-{}-{frame}", g.slot),
                "character/common/customui/frame.img",
                frame,
                [x, y],
            )?;
            scene.set_alpha(id, alpha)?;
        }
    }
    Ok(())
}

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
