use super::*;

/// 用两行不同颜色校验四向旋转和缩放，不依赖 PNG 中恰好对称的区域。
fn image(pixels: Vec<[u8; 4]>) -> Sprite {
    Sprite {
        width: 2,
        height: 2,
        canvas: [2; 2],
        trim: [0; 2],
        pixels: std::sync::Arc::new(pixels),
        additive: Default::default(),
        raster: Default::default(),
    }
}

/// 验证一像素边界的覆盖率。透明像素自带的 RGB 不能污染金色描边。
#[test]
fn alpha_and_quarter_turns() {
    let icon = image(vec![
        [255, 0, 0, 255],
        [0, 255, 0, 255],
        [0, 0, 255, 255],
        [255; 4],
    ]);
    for (turns, expected) in [[0, 1, 2, 3], [2, 0, 3, 1], [3, 2, 1, 0], [1, 3, 0, 2]]
        .into_iter()
        .enumerate()
    {
        let sized = resize(&icon, [5, 3], turns);
        assert_eq!(
            [0, 4, 10, 14].map(|i| sized.pixels[i]),
            expected.map(|i| icon.pixels[i])
        );
        assert_eq!(sized.pixels[7], [128, 128, 128, 255]);
    }
    let gold = [238, 183, 98, 255];
    let transparent = [0, 255, 0, 0];
    let rim = image(vec![gold, transparent, transparent, gold]);
    assert_eq!(resize(&rim, [1, 1], 0).pixels[0], [238, 183, 98, 128]);
    assert_eq!(resize(&rim, [5, 5], 0).pixels[2], [238, 183, 98, 128]);
    let enlarged = enlarge_button(&rim, [9, 9]);
    assert_eq!(enlarged.pixels[40], [238, 183, 98, 128]);
    for pixel in enlarged.pixels.iter().filter(|p| p[3] > 0) {
        assert_eq!(pixel[..3], gold[..3]);
    }
}

/// 同一张图在移动、裁剪、变暗和半透明模态层下保留顺序，移除时不能留下旧块。
#[test]
fn touch_coverage_and_cache() -> anyhow::Result<()> {
    let sprite = image(vec![
        [255, 0, 0, 255],
        [0, 255, 0, 255],
        [0, 0, 255, 255],
        [255; 4],
    ]);
    let mut canvas = Canvas::new(640, 32)?;
    canvas.mobile_surface = true;
    for step in 0..5 {
        let previous = canvas.text_revision();
        canvas.begin_frame();
        canvas.begin_text(1920, 96);
        canvas.clear(0);
        if step < 4 {
            let x = if step < 2 { 30 } else { 40 };
            if step == 2 {
                canvas.clip(Some([40, 0, 8, 32]));
            }
            canvas.touch_sprite(&sprite, [x, 8], [-1, -1], 2., TouchImage::Icon, [255; 4]);
            canvas.clip(None);
            if step == 3 {
                canvas.rect(36, 4, 8, 8, [0, 0, 0, 128]);
            }
        }
        canvas.finish_text();
        canvas.finish_frame();
        let physical = canvas.physical_frame()?;
        let pixel = |x: usize| physical.pixels[21 * physical.width + x];
        if step < 2 {
            assert_eq!(pixel(89), 0xff0000);
            assert_eq!(pixel(90), 0x00ff00);
        } else {
            assert_eq!(pixel(89), 0);
            assert_eq!(pixel(117), if step == 3 { 0x7f0000 } else { 0 });
            assert_eq!(pixel(123), [0x00ff00, 0x007f00, 0][step - 2]);
        }
        assert_eq!(canvas.text_revision() == previous, step == 1);
    }
    Ok(())
}
