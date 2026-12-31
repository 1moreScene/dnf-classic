/// 与未预处理的普通贴图逐像素比较，含两端裁剪、镜像、缩放和连续缓存回放。
#[test]
fn elemental_hit_raster_matches_sprite() -> anyhow::Result<()> {
    let sprite = Sprite {
        width: 19,
        height: 13,
        canvas: [24, 30],
        trim: [-3, 5],
        pixels: Arc::new(
            (0..19 * 13)
                .map(|n| {
                    [
                        (n * 19) as u8,
                        (n * 53) as u8,
                        (n * 11) as u8,
                        if n / 19 == 1 || n % 19 < 2 {
                            0
                        } else {
                            [0, 1, 42, 173, 254, 255][n % 6]
                        },
                    ]
                })
                .collect(),
        ),
        additive: Default::default(),
        raster: Default::default(),
    };
    let mut direct = Canvas::new(47, 31)?;
    let mut actual = Canvas::new(47, 31)?;
    let anchor = [-7, -9];
    for effect in [0, 2] {
        for scale in [[1., 1.], [0.5, 0.5], [0.915, 0.75], [1.7, 1.7]] {
            for rgba in [
                [255; 4],
                [175, 0, 0, 255],
                [255, 255, 255, 137],
                [17, 98, 215, 3],
            ] {
                let style = SpriteStyle {
                    rgba,
                    scale,
                    effect,
                    ..Default::default()
                };
                let stamp = Arc::new(HitRaster::prepare(&sprite, anchor, style).unwrap());
                for clip in [None, Some([9, 4, 20, 15]), Some([-3, 12, 15, 9])] {
                    actual.begin_frame();
                    for canvas in [&mut actual, &mut direct] {
                        canvas.clip(None);
                        canvas.clear(0x5786bd);
                        canvas.clip(clip);
                    }
                    for mirror in [false, true] {
                        let mut raw = style;
                        if mirror {
                            raw.scale[0] *= -1.;
                        }
                        for pos in [[-3, 0], [18, 10], [26, 18], [45, 29], [64, 37]] {
                            actual.hit_raster(&stamp, pos, mirror);
                            direct.sprite_anchored(&sprite, pos, anchor, raw);
                        }
                    }
                    actual.finish_frame();
                    assert!(actual.pixels == direct.pixels, "{style:?} {clip:?}");
                }
            }
        }
    }
    // 同一张放大到 855 列的命中图，桌面走回退，更宽画幅命中缓存。两侧裁剪和镜像须逐像素一致。
    use crate::town::mobile;
    let style = SpriteStyle { effect: 2, scale: [45., 1.], ..Default::default() };
    mobile::configure(16, 9);
    assert!(HitRaster::prepare(&sprite, anchor, style).is_none());
    for width in [960, 1067] {
        mobile::configure(width, 480);
        let stamp = Arc::new(HitRaster::prepare(&sprite, anchor, style).unwrap());
        let mut actual = Canvas::mobile()?;
        let mut direct = Canvas::new(width as usize, 480)?;
        for mirror in [false, true] {
            let mut raw = style;
            if mirror { raw.scale[0] *= -1.; }
            actual.begin_frame();
            actual.clear(0x5786bd);
            direct.clear(0x5786bd);
            for x in [0, 640] {
                actual.hit_raster(&stamp, [x, 140], mirror);
                direct.sprite_anchored(&sprite, [x + mobile::inset(), 140], anchor, raw);
            }
            actual.finish_frame();
            assert!(actual.pixels == direct.pixels, "命中图 {width} {mirror}");
        }
    }
    Ok(())
}
