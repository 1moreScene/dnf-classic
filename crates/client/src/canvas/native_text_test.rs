use super::*;

/// 用一行已知颜色作为笔画或遮挡图，避免本地字体差异影响透明度断言。
fn strip(pixels: Vec<[u8; 4]>) -> Sprite {
    Sprite {
        width: pixels.len(),
        height: 1,
        canvas: [pixels.len() as i32, 1],
        trim: [0; 2],
        pixels: std::sync::Arc::new(pixels),
        additive: Default::default(),
        raster: Default::default(),
    }
}

/// 对照全量合成，覆盖跨块半透明描边、前景移动、名字增删、叠放顺序及视口变化。
#[test]
fn incremental_text_matches_full_frame() -> anyhow::Result<()> {
    let glyph = strip(vec![[255, 128, 64, 160]; 48]);
    let render = |c: &mut Canvas, step: usize, reference: bool| {
        c.mobile_surface = true;
        c.begin_frame();
        let scale = if step < 6 { 2 } else { 3 };
        c.begin_text(640 * scale, 32 * scale);
        c.clear(0x223344);
        let mut text = |x, color| {
            let command = c.command_count();
            c.rect(x, 8, 24, 1, color);
            c.text_glyph(command, &glyph, [x, 8], [0, 1], color);
        };
        if step != 5 {
            if step == 3 {
                text(2, [128, 255, 32, 255]);
            }
            text(20, [255; 4]);
            if step < 4 {
                text(42, [255, 0, 0, 128]);
            }
            text(150, [64, 192, 255, 255]);
        }
        c.rect(if step == 1 { 46 } else { 50 }, 8, 4, 1, [0, 255, 0, 128]);
        if reference {
            c.compose_text::<true>();
        } else {
            c.finish_text();
        }
        c.finish_frame();
    };
    let mut cached = Canvas::new(640, 32)?;
    for step in 0..8 {
        let mut full = Canvas::new(640, 32)?;
        render(&mut full, step, true);
        let previous = cached.text_revision();
        render(&mut cached, step, false);
        assert_eq!(
            cached.physical_frame()?.pixels,
            full.physical_frame()?.pixels
        );
        if step == 1 {
            // 前景只影响第二个字形，重画它和第一个字共享的块，左端与远处不动。
            assert!(!cached.text_layer.tiles[1].dirty);
            assert!(cached.text_layer.tiles[2].dirty);
            assert!(!cached.text_layer.tiles[9].dirty);
        }
        if step == 7 {
            assert_eq!(cached.text_revision(), previous);
        }
    }
    Ok(())
}

/// 用实装字体及 MainHUD 模拟城镇聊天、移动的名字、前景遮挡和变化数字。
/// 只计 finish_text 的耗时，每帧在计时外逐块比较全量与局部合成的预乘像素。
#[test]
#[ignore = "需要实装客户端资源，使用 release 和 --ignored --nocapture 单独运行"]
fn town_text_benchmark() -> anyhow::Result<()> {
    use crate::{assets::Assets, font::Font};
    use dnf_pvf::ui::TextStyle;
    use std::{path::Path, time::Instant};

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("game-ui-resources.json")?;
    let hud = assets.sprite("interface/mainhud.img", 0)?;
    let mut font = Font::new(assets.font()?)?;
    crate::town::mobile::configure(1988, 1130);
    let mut cached = Canvas::mobile()?;
    let mut full = Canvas::mobile()?;
    let style = TextStyle {
        string_id: 0,
        width: 300,
        alignment: 0,
        bold: false,
        outline: true,
        line_limit: 1,
        rgba: [255; 4],
    };
    let mut render = |c: &mut Canvas, step: i32, reference: bool| -> anyhow::Result<u128> {
        c.begin_frame();
        c.begin_text(1988, 1130);
        c.clear(0x223344);
        let shift = (step % 64 - 32).abs();
        for (i, name) in ["诺顿", "风振", "凯丽", "达芙妮", "卡妮娜", "夏洛克"]
            .iter()
            .enumerate()
        {
            font.draw(
                c,
                name,
                i as i32 * 110 + shift,
                180 + i as i32 % 2 * 50,
                style,
            )?;
        }
        font.draw(c, "Lv.60 剑圣", 300, 250, style)?;
        font.draw(c, "修理商德利拉", 320, 419, style)?;
        c.rect(shift * 2, 172, 30, 38, [100, 125, 70, 128]);
        c.sprite(&hud, 0, 392);
        let chat = TextStyle {
            rgba: [255, 218, 142, 255],
            ..style
        };
        for (i, text) in [
            "收到新邮件",
            "赫顿玛尔市区  西海岸  诺斯玛尔  洛兰",
            "赫顿玛尔市区  天空之城  格兰之森",
            "Lv.60 剑圣  Lv.60 剑圣  Lv.60 剑圣",
        ]
        .iter()
        .enumerate()
        {
            font.draw(c, text, 20, 60 + 16 * i as i32, chat)?;
        }
        font.draw(c, "ch01.洛兰", 570, 8, chat)?;
        font.draw(c, &format!("fps : {}", 120 + step % 10), 650, 50, style)?;
        let start = Instant::now();
        if reference {
            c.compose_text::<true>();
        } else {
            c.finish_text();
        }
        let elapsed = start.elapsed().as_nanos();
        c.finish_frame();
        Ok(elapsed)
    };
    let mut cached_ns = 0;
    let mut full_ns = 0;
    for step in 0..128 {
        // 交换先后次序，预热不计入统计耗时。
        let (a, b) = if step % 2 == 0 {
            (
                render(&mut cached, step, false)?,
                render(&mut full, step, true)?,
            )
        } else {
            let b = render(&mut full, step, true)?;
            (render(&mut cached, step, false)?, b)
        };
        if step >= 8 {
            cached_ns += a;
            full_ns += b;
        }
        let left = cached.text_pixels();
        let right = full.text_pixels();
        assert!(!cached.text_layer.previous.is_empty());
        for slot in 0..cached.text_layer.tiles.len() {
            let a = left[slot] as usize * ROW;
            let b = right[slot] as usize * ROW;
            assert_eq!(a == 0, b == 0, "第 {step} 帧块 {slot} 使用状态不同");
            if a > 0 {
                assert_eq!(
                    &left[a..a + ROW],
                    &right[b..b + ROW],
                    "第 {step} 帧块 {slot} 内容不同"
                );
            }
        }
    }
    eprintln!(
        "城镇物理字形 120 帧，全量 {:.1} µs/帧，局部 {:.1} µs/帧，耗时比 {:.2}",
        full_ns as f64 / 120_000.,
        cached_ns as f64 / 120_000.,
        cached_ns as f64 / full_ns as f64
    );
    Ok(())
}

/// 前景跨过两个逻辑块，验证透明、半透明、实心、插值边缘、裁剪、移动和前帧索引变化。
#[test]
fn image_over_glyph() -> anyhow::Result<()> {
    let mut c = Canvas::new(640, 32)?;
    c.mobile_surface = true;
    let mut pixels = vec![[255; 4]; 12];
    pixels[0][3] = 0;
    let glyph = strip(pixels);
    let image = strip(vec![
        [0, 0, 255, 0],
        [0, 0, 255, 128],
        [0, 0, 255, 255],
        [0, 0, 255, 0],
    ]);
    let mut render = |x, clip, extra, top| -> anyhow::Result<_> {
        c.begin_frame();
        c.begin_text(1920, 96);
        c.clear(0x00ff00);
        if extra {
            c.rect(0, 0, 1, 1, [255; 4]);
        }
        let command = c.command_count();
        c.rect(30, 2, 4, 1, [255, 0, 0, 255]);
        c.text_glyph(command, &glyph, [30, 2], [0, 1], [255, 0, 0, 255]);
        c.clip(clip);
        c.sprite(&image, x, 2);
        c.clip(None);
        if top {
            let command = c.command_count();
            c.rect(30, 2, 4, 1, [255; 4]);
            c.text_glyph(command, &glyph, [30, 2], [0, 1], [255; 4]);
        }
        c.finish_text();
        c.finish_frame();
        let frame = c.physical_frame()?;
        let start = 7 * frame.width + 90;
        Ok((c.text_revision(), frame.pixels[start..start + 12].to_vec()))
    };
    let a = render(30, None, false, false)?;
    assert_eq!(
        &a.1[..5],
        &[0x00ff00, 0xff0000, 0xd4002b, 0xaa0055, 0x7f0080]
    );
    assert_eq!(a.1[7], 0x0000ff);
    assert_eq!(a.1[10], 0xff0000);
    assert_eq!(a, render(30, None, true, false)?);
    assert_eq!(a, render(30, None, true, false)?);
    let b = render(30, Some([32, 2, 1, 1]), true, false)?;
    assert_ne!(a.0, b.0);
    assert_eq!(b.1[4], 0xff0000);
    assert_eq!(b.1[7], 0x0000ff);
    let moved = render(31, None, true, false)?;
    assert_eq!(moved.1[7], 0x7f0080);
    assert_eq!(moved.1[10], 0x0000ff);
    assert_eq!(render(31, None, false, true)?.1[10], 0xffffff);
    Ok(())
}
