use super::*;

/// 所有目标通道值与多种黑边 Alpha、正文交错及重复描边，必须匹配独立的原序列混合。
#[test]
fn overlapping_shades_preserve_every_rounding() {
    for alpha in [1, 17, 128, 204, 254] {
        let source = Sprite {
            width: 7,
            height: 5,
            trim: [0, 0],
            canvas: [7, 5],
            pixels: Arc::new(
                (0..35)
                    .map(|i| match i % 7 {
                        0 => [0; 4],
                        1..=3 => [0, 0, 0, alpha],
                        _ => [255; 4],
                    })
                    .collect(),
            ),
            additive: Default::default(),
            raster: Default::default(),
        };
        let glyphs = vec![
            (source.clone(), [-1, 1]),
            (source.clone(), [0, 1]),
            (source.clone(), [2, 0]),
            (source.clone(), [1, 1]),
            (source.clone(), [1, 1]),
            (source.clone(), [1, 1]),
            (source, [1, 1]),
        ];
        let color = [211, 151, 77];
        let layers = compose(&glyphs, color, [19, 13]).unwrap();
        for value in 0..=255 {
            let background = ((value as u32) << 16)
                | ((((value * 73) & 255) as u32) << 8)
                | (((value * 199) & 255) as u32);
            for clip in [None, Some([3, 2, 9, 7])] {
                let mut expected = Canvas::new(19, 13).unwrap();
                let mut actual = Canvas::new(19, 13).unwrap();
                expected.clear(background);
                actual.clear(background);
                expected.clip(clip);
                actual.clip(clip);
                for (sprite, [x, y]) in &glyphs {
                    for (i, &p) in sprite.pixels.iter().enumerate() {
                        expected.blend(
                            4 + x + (i % sprite.width) as i32,
                            3 + y + (i / sprite.width) as i32,
                            [
                                ((u32::from(p[0]) * u32::from(color[0]) + 127) / 255) as u8,
                                ((u32::from(p[1]) * u32::from(color[1]) + 127) / 255) as u8,
                                ((u32::from(p[2]) * u32::from(color[2]) + 127) / 255) as u8,
                                p[3],
                            ],
                        );
                    }
                }
                for sprite in &layers {
                    actual.sprite(sprite, 4, 3);
                }
                assert_eq!(actual.pixels, expected.pixels, "{alpha} {value} {clip:?}");
            }
        }
    }
}
