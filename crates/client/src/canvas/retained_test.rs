use super::*;

/// 一像素霸体描边跨重绘块和画布边缘。
#[test]
fn armor_outline_pixels_partial_repaint() {
    check_outline_partial_repaint(1);
}

/// 两像素无敌描边跨重绘块和画布边缘。
#[test]
fn invincible_outline_pixels_partial_repaint() {
    check_outline_partial_repaint(2);
}

/// 单个源像素固定在块边缘，只有无敌的两像素偏移会跨块。切换距离与撤销时不能残留旧轮廓。
#[test]
fn invincible_outline_pixels_distance_change() {
    let sprite = Sprite {
        width: 1,
        height: 1,
        trim: [0; 2],
        canvas: [1; 2],
        pixels: Arc::new(vec![[255; 4]]),
        additive: Default::default(),
        raster: Default::default(),
    };
    let style = SpriteStyle {
        effect: 2,
        effect_rgb: Some([127; 3]),
        ..Default::default()
    };
    let mut canvas = Canvas::new(TILE * 3, TILE * 3).unwrap();
    let center = TILE as i32 - 2;
    for d in [1, 2, 2, 1, 2, 0] {
        canvas.begin_frame();
        canvas.clear(0);
        if d != 0 {
            canvas.clip(Some([center, center, 1, 1]));
            canvas.sprite_outline_at_distance(&sprite, [center; 2], [0; 2], style, d);
            canvas.clip(None);
        }
        canvas.finish_frame();
        let d = i32::from(d);
        let mut expected = vec![0; canvas.pixels.len()];
        for x in [center - d, center, center + d] {
            for y in [center - d, center, center + d] {
                if x != center || y != center {
                    expected[y as usize * canvas.width + x as usize] = 0x7f7f7f;
                }
            }
        }
        assert!(canvas.pixels == expected, "distance={d}");
    }
}

/// 大幅单色描边与八次独立平移比较，覆盖行尾、镜像、源裁剪、跨块重绘和反复提交。
fn check_outline_partial_repaint(distance: u8) {
    let sprite = Sprite {
        width: 113,
        height: 71,
        trim: [-2, 3],
        canvas: [120, 80],
        pixels: Arc::new(
            (0..113 * 71)
                .map(|n| [37, 13, 67, (n * 73) as u8])
                .collect(),
        ),
        additive: Default::default(),
        raster: Default::default(),
    };
    let mut cached = Canvas::new(129, 97).unwrap();
    let mut direct = Canvas::new(129, 97).unwrap();
    for (facing, rotation) in [(1., 0.), (-1., 0.), (1., 0.23), (-1., -0.17)] {
        for clip in [None, Some([6, 9, 101, 60]), Some([31, 32, 1, 47])] {
            for step in 0..8 {
                let style = SpriteStyle {
                    rgba: [255, 255, 255, 150],
                    scale: [facing, 1.],
                    rotation,
                    effect: 2,
                    effect_rgb: Some([255, 17, 93]),
                    alpha_ref: if step < 4 { 0 } else { 27 },
                    ..Default::default()
                };
                let [x, y] = [42 + 16 * (step / 2), 22 + 11 * (step / 2)];
                cached.begin_frame();
                for canvas in [&mut cached, &mut direct] {
                    canvas.clip(None);
                    canvas.clear(0x1f2963);
                    canvas.rect(35, 36, 13, 17, [51, step as u8 * 25, 17, 255]);
                }
                cached.clip(clip);
                cached.sprite_outline_at_distance(&sprite, [x, y], [-54, -33], style, distance);
                let body = SpriteStyle {
                    scale: style.scale,
                    rotation,
                    ..Default::default()
                };
                cached.sprite_anchored(&sprite, [x, y], [-54, -33], body);
                cached.finish_frame();
                if rotation != 0. && step == 0 && clip.is_none()
                    && let Some(frame) = &cached.retained
                {
                    assert_eq!(frame.samples.len(), 1);
                }
                let d = i32::from(distance);
                for dx in [-d, 0, d] {
                    for dy in [-d, 0, d] {
                        if (dx, dy) != (0, 0) {
                            direct.clip(clip.map(|[l, t, w, h]| [l + dx, t + dy, w, h]));
                            direct.sprite_anchored(
                                &sprite,
                                [x + dx, y + dy],
                                [-54, -33],
                                style,
                            );
                        }
                    }
                }
                direct.clip(clip);
                direct.sprite_anchored(&sprite, [x, y], [-54, -33], body);
                assert_eq!(cached.pixels, direct.pixels, "{step} {clip:?} {facing} {rotation}");
            }
        }
    }
}

/// 分散的变化块合计覆盖大部分投影。中间无变化帧仍保留同一份样本，换色则失效。
#[test]
fn fragmented_projection_keeps_samples_across_idle_frames() {
    let sprite = Sprite {
        width: 119,
        height: 96,
        trim: [0, 0],
        canvas: [119, 96],
        pixels: Arc::new((0..119 * 96).map(|i| [15, 90, 212, i as u8]).collect()),
        additive: Default::default(),
        raster: Default::default(),
    };
    let mut cached = Canvas::new(171, 96).unwrap();
    let mut direct = Canvas::new(171, 96).unwrap();
    let mut sample = None;
    for step in [0, 1, 1, 2, 3] {
        cached.begin_frame();
        for canvas in [&mut cached, &mut direct] {
            canvas.clear(0x334455);
            canvas.rect(0, 0, 96, 96, [step, 21, 35, 255]);
            canvas.rect(96, 32, 32, 32, [14, step, 35, 255]);
            canvas.sprite_anchored(
                &sprite,
                [64, 48],
                [-59, -48],
                SpriteStyle {
                    rotation: 0.4,
                    scale: [1., 0.3],
                    rgba: [0, 0, 0, if step == 3 { 50 } else { 100 }],
                    ..Default::default()
                },
            );
        }
        cached.finish_frame();
        assert_eq!(cached.pixels, direct.pixels);
        if step > 0
            && let Some(frame) = &cached.retained
        {
            if step == 3 {
                assert!(frame.samples.is_empty());
            } else {
                let image = frame.samples.values().next().unwrap();
                assert!(Arc::ptr_eq(
                    sample.get_or_insert_with(|| image.clone()),
                    image
                ));
            }
        }
    }
}

/// 两个朝向各重复两次，面积不到半屏。移动和裁剪不改变取样，换色后不得复用旧像素。
#[test]
fn rotated_projections_share_samples() {
    for angle in [0., 0.4] {
        check_shared_samples(angle);
    }
}

/// 缩放同帧怪物和旋转投影共用局部取样，逐像素对照直接绘制。
fn check_shared_samples(angle: f32) {
    let sprite = Sprite {
        width: 19,
        height: 13,
        canvas: [23, 18],
        trim: [1, -2],
        pixels: Arc::new(
            (0..19 * 13)
                .map(|i| [31, 87, 141, (i * 37) as u8])
                .collect(),
        ),
        additive: Default::default(),
        raster: Default::default(),
    };
    let mut cached = Canvas::new(171, 96).unwrap();
    let mut full = Canvas::new(171, 96).unwrap();
    let mut previous = None;
    for step in 0..3 {
        cached.begin_frame();
        for canvas in [&mut cached, &mut full] {
            canvas.clip(None);
            canvas.clear(0xb8a675 + step);
            for facing in [-1., 1.] {
                let style = SpriteStyle {
                    rgba: [0, 0, 0, if step == 2 { 50 } else { 100 }],
                    scale: [facing, 0.3],
                    rotation: facing * angle,
                    ..Default::default()
                };
                canvas.clip(None);
                canvas.sprite_anchored(&sprite, [58 + step as i32, 36], [-9, -7], style);
                canvas.clip(Some([2, 0, 70, 64]));
                canvas.sprite_anchored(&sprite, [4, 37], [-9, -7], style);
            }
        }
        cached.finish_frame();
        assert_eq!(cached.pixels, full.pixels);
        if let Some(frame) = &cached.retained {
            assert_eq!(frame.samples.len(), 2);
            let image = frame
                .samples
                .iter()
                .find(|(k, _)| f32::from_bits(k.scale[0]) < 0.)
                .unwrap()
                .1
                .clone();
            if let Some(old) = previous {
                assert_eq!(Arc::ptr_eq(&old, &image), step == 1);
            }
            previous = Some(image);
        }
    }
}

/// 同图粒子逐个进入前一个粒子的角度。颜色改变后不得命中旧样本，裁剪与顺序仍逐张生效。
#[test]
fn rotating_particles_reuse_across_slots() {
    let sprite = Sprite {
        width: 23,
        height: 41,
        canvas: [24, 42],
        trim: [1, 0],
        pixels: Arc::new((0..23 * 41).map(|i| [15, 90, 212, i as u8]).collect()),
        additive: Default::default(),
        raster: Default::default(),
    };
    let mut cached = Canvas::new(171, 96).unwrap();
    let mut full = Canvas::new(171, 96).unwrap();
    let mut old = None;
    for step in 0..3 {
        cached.begin_frame();
        for canvas in [&mut cached, &mut full] {
            canvas.clip(None);
            canvas.clear(0xb8a675 + step);
            for i in 0..3 {
                canvas.clip((i == 2).then_some([0, 0, 70, 96]));
                canvas.sprite_anchored(&sprite, [59 + 4 * i, 49], [-12, -21], SpriteStyle {
                    rotation: (3 + i as u32 - step) as f32 / 5.,
                    rgba: [255, 255, 255, if step == 2 { 101 } else { 100 }],
                    ..Default::default()
                });
            }
        }
        cached.finish_frame();
        assert_eq!(cached.pixels, full.pixels);
        if let Some(frame) = &cached.retained {
            let image = &frame.samples.iter().find(|(k, _)| k.rotation == 0.6f32.to_bits()).unwrap().1;
            if let Some(last) = old {
                assert_eq!(Arc::ptr_eq(image, &last), step == 1);
            }
            old = Some(Arc::clone(image));
        }
    }
}

/// 不等间隔的两组粒子隔帧再次经过相同角度。整组离场后旧源图的样本必须一并失效。
#[test]
fn rotating_particles_reuse_after_gap() {
    let sprite = Sprite {
        width: 40,
        height: 40,
        canvas: [40, 40],
        trim: [0, 0],
        pixels: Arc::new((0..1600).map(|i| [17, 94, 211, (i * 49) as u8]).collect()),
        additive: Default::default(),
        raster: Default::default(),
    };
    let mut cached = Canvas::new(171, 96).unwrap();
    let mut direct = Canvas::new(171, 96).unwrap();
    let mut first = None;
    for step in 0..4 {
        cached.begin_frame();
        for canvas in [&mut cached, &mut direct] {
            canvas.clip(None);
            canvas.clear(0x182340 + step);
            if step == 3 {
                continue;
            }
            for i in 0..12 {
                let style = SpriteStyle {
                    rotation: [0.6, 0.7, 0.8, 0.9][i % 2 + (step as usize % 2) * 2],
                    rgba: [255, 168, 181, 137],
                    ..Default::default()
                };
                canvas.clip((i % 3 == 0).then_some([42, 29, 26, 33]));
                canvas.sprite_anchored(&sprite, [51 + i as i32, 43], [-20, -20], style);
            }
        }
        cached.finish_frame();
        assert_eq!(cached.pixels, direct.pixels);
        let Some(frame) = &cached.retained else { continue };
        if step == 3 {
            assert!(frame.samples.is_empty());
            assert!(frame.older_samples.is_empty());
            continue;
        }
        let samples = if step == 1 { &frame.older_samples } else { &frame.samples };
        let image = samples.iter()
            .find(|(key, _)| key.rotation == 0.6f32.to_bits()).unwrap().1;
        let [_, _, w, h] = image.bounds([0, 0], false);
        assert!(image.sample_cost() < (w * h) as usize);
        assert!(Arc::ptr_eq(first.get_or_insert_with(|| image.clone()), image));
    }
}

/// 单个旋转投影跟随镜头平移，落点变化时仍应在下一帧建立并复用局部取样。
#[test]
fn moving_projection_reuses_local_pixels() {
    let sprite = Sprite {
        width: 23,
        height: 41,
        canvas: [24, 42],
        trim: [1, 0],
        pixels: Arc::new((0..23 * 41).map(|i| [15, 90, 212, i as u8]).collect()),
        additive: Default::default(),
        raster: Default::default(),
    };
    let mut cached = Canvas::new(127, 95).unwrap();
    let mut direct = Canvas::new(127, 95).unwrap();
    let mut old = None;
    for step in 0..4 {
        cached.begin_frame();
        for canvas in [&mut cached, &mut direct] {
            canvas.clear(0x334455 + step);
            canvas.rect(0, 0, 64, 95, [14, 21, 35, 255]);
            canvas.sprite_anchored(
                &sprite,
                [98 - step as i32 * 3, 30],
                [-10, -20],
                SpriteStyle {
                    rotation: 0.4,
                    scale: [1., 0.3],
                    ..Default::default()
                },
            );
        }
        cached.finish_frame();
        assert_eq!(cached.pixels, direct.pixels);
        if step > 0
            && let Some(frame) = &cached.retained
        {
            let image = frame
                .samples
                .values()
                .next()
                .expect("镜头移动时没有缓存投影");
            if let Some(last) = &old {
                assert!(Arc::ptr_eq(last, image));
            }
            old = Some(image.clone());
        }
    }
}

/// 先整屏变色，再局部重画。遮挡期间替换底层指令，移走遮挡后不得恢复旧底图。
#[test]
fn backdrop_matches_full_repaint() {
    let mut cached = Canvas::new(99, 75).unwrap();
    let mut full = Canvas::new(99, 75).unwrap();
    for step in 0..8 {
        cached.begin_frame();
        for canvas in [&mut cached, &mut full] {
            canvas.clear(0x122333);
            canvas.rect(0, 0, 99, 75, [21, 48, 17, 172]);
            canvas.rect(36, 4, 8, 10, [97, if step < 5 { 0 } else { 255 }, 3, 168]);
            canvas.rect(0, 0, 99, 75, [71, 23, step.min(2), 93]);
            if step == 3 {
                canvas.rect(69, 49, 3, 5, [98, 32, 45, 128]);
            }
            if (4..6).contains(&step) {
                canvas.rect(32, 0, 32, 32, [54, 9, 16, 255]);
            }
        }
        cached.finish_frame();
        assert_eq!(cached.pixels, full.pixels, "step {step}");
        if let Some(frame) = &cached.retained {
            if step == 2 || step == 3 {
                assert_eq!(frame.backdrop.end, 3);
            } else if step == 5 {
                assert!(frame.regions.is_empty());
                assert_eq!(frame.backdrop.end, 0);
            }
        }
    }
}

/// 黑底、透明像素和淡出末端不应刷新空区。两侧亮边移动、翻转或越界仍逐像素等于全绘。
#[test]
fn additive_empty_tiles_match_repaint() {
    let sprite = Sprite {
        width: 92,
        height: 55,
        canvas: [100, 62],
        trim: [4, 2],
        pixels: Arc::new(
            (0..92 * 55)
                .map(|i| match i % 92 {
                    0..=4 | 87.. => [128, 3, 255, 255],
                    5..=20 => [127, 37, 5, 255],
                    21..=54 => [255, 255, 255, 0],
                    _ => [0, 0, 0, 255],
                })
                .collect(),
        ),
        additive: Default::default(),
        raster: Default::default(),
    };
    let mut full = Canvas::new(224, 128).unwrap();
    let mut partial = Canvas::new(224, 128).unwrap();
    for (x, scale, alpha) in [
        (102, 2., 255),
        (102, 2., 120),
        (117, -2., 1),
        (60, 1.33, 2),
        (191, -1.25, 255),
        (101, 2.3, 0),
    ] {
        partial.begin_frame();
        for canvas in [&mut full, &mut partial] {
            canvas.clip(None);
            canvas.clear(0x102030);
            canvas.clip(Some([0, 4, 221, 121]));
            canvas.sprite_anchored(
                &sprite,
                [x, 60],
                [-49, -29],
                SpriteStyle {
                    effect: 2,
                    scale: [scale, 2.1],
                    rgba: crate::global::draw::ALPHA(i32::from(alpha)).to_le_bytes(),
                    ..Default::default()
                },
            );
        }
        partial.finish_frame();
        assert!(
            full.pixels == partial.pixels,
            "x={x} scale={scale} alpha={alpha}"
        );
        if alpha == 120 && partial.retained.is_some() {
            // 透明白和不透明黑在第 122 列附近插值，交界所在的块也必须重画。
            // 两侧完全落在透明区或纯黑区的块仍应剔除。
            for &tile in partial.damage_regions().unwrap() {
                for left in [64, 128] {
                    assert_eq!(
                        intersection(tile, [left, 0, 32, partial.height as i32])[2],
                        0
                    );
                }
            }
            assert_ne!(partial.pixels[60 * partial.width + 122], 0x102030);
            assert!(partial.frame_damage[1] > 0);
        }
    }
}

/// 镜像、裁剪、局部重绘、插入普通层和更换附层时逐帧比对整张画布。
#[test]
fn additive_layers_match_repaint() {
    let sprite = Sprite {
        width: 80,
        height: 60,
        canvas: [80, 60],
        trim: [3, 4],
        pixels: Arc::new(
            (0..4800)
                .map(|i| [i as u8, 190, 35, (i * 13) as u8])
                .collect(),
        ),
        additive: Default::default(),
        raster: Default::default(),
    };
    let mut direct = Canvas::new(171, 96).unwrap();
    let mut cached = Canvas::new(171, 96).unwrap();
    for n in 0..12 {
        cached.begin_frame();
        for canvas in [&mut direct, &mut cached] {
            canvas.clip(None);
            canvas.clear(0x425016 + (n / 3) as u32);
            canvas.rect(10 + n * 3, 12, 54, 42, [25, 52, 180, 239]);
            canvas.clip(Some([6, 7, 110, 83]));
            for j in 0..3 {
                canvas.sprite_anchored(
                    &sprite,
                    [61, 37],
                    [-45 + j, -33],
                    SpriteStyle {
                        scale: [if n < 6 { 1.25 } else { -1.25 }, 1.2],
                        effect: if n == 9 && j == 1 { 0 } else { 2 },
                        rgba: [240, 100, 230, if n == 10 { 150 } else { 202 }],
                        ..Default::default()
                    },
                );
            }
        }
        cached.finish_frame();
        assert!(direct.pixels == cached.pixels, "frame {n}");
        if n == 2 || n == 7 {
            assert!(
                cached
                    .retained
                    .as_ref()
                    .is_none_or(|f| f.additive.contains_key(&2))
            );
        }
    }
}

/// 同组粒子跨过画面两边和局部裁剪线，中途插入另一种混合及对称附层，逐帧核对遮挡顺序。
#[test]
fn particle_batches_match_direct_blending() {
    let sprite = Sprite {
        width: 19,
        height: 13,
        canvas: [25, 21],
        trim: [-2, 3],
        pixels: Arc::new(
            (0..19 * 13)
                .map(|i| {
                    [
                        (i * 71) as u8,
                        (i * 41) as u8,
                        (i * 199) as u8,
                        [0, 255, 128, 17][i % 4],
                    ]
                })
                .collect(),
        ),
        additive: Default::default(),
        raster: Default::default(),
    };
    let mut actual = Canvas::new(131, 99).unwrap();
    let mut expected = Canvas::new(131, 99).unwrap();
    for frame in 0..6 {
        actual.begin_frame();
        for canvas in [&mut actual, &mut expected] {
            canvas.clip(None);
            canvas.clear(0x153921);
            for i in 0..24 {
                canvas.clip(Some([i % 3, 2, 125, 91]));
                canvas.sprite_anchored(
                    &sprite,
                    [i * 6 - 3 + frame, 21 + i % 6 * 10],
                    [-9, -11],
                    SpriteStyle {
                        rgba: [137, 155, 71, 168],
                        scale: [2.75, 3.25],
                        rotation: if i % 2 == 0 { 0.235 } else { 0. },
                        effect: if i % 2 == 0 { 0 } else { 2 },
                        flip: if i == 11 { frame as i16 % 3 + 1 } else { 0 },
                        ..Default::default()
                    },
                );
            }
        }
        actual.finish_frame();
        assert!(actual.pixels == expected.pixels, "frame {frame}");
    }
}

/// 透明边缘及内部半透明孔仍显示底层，完整不透明块才可忽略底层变化，镜像偏移同样成立。
#[test]
fn opaque_sprite_regions_hide_only_covered_background() {
    let sprite = Sprite {
        width: 128,
        height: 96,
        canvas: [130, 99],
        trim: [-2, 3],
        pixels: Arc::new(
            (0..128 * 96)
                .map(|i| {
                    let (x, y) = (i % 128, i / 128);
                    [
                        37,
                        99,
                        171,
                        if x == 0 || x == 127 || y == 0 || y == 95 {
                            0
                        } else if x == 35 && y == 37 {
                            128
                        } else {
                            255
                        },
                    ]
                })
                .collect(),
        ),
        additive: Default::default(),
        raster: Default::default(),
    };
    for mirror in [false, true] {
        for effect in [0, 5] {
            let mut actual = Canvas::new(171, 96).unwrap();
            let mut expected = Canvas::new(171, 96).unwrap();
            for frame in 0..4 {
                actual.begin_frame();
                for canvas in [&mut actual, &mut expected] {
                    canvas.clear(0x152579 + frame * 29);
                    canvas.sprite_anchored(
                        &sprite,
                        [if mirror { 133 } else { -5 }, 1],
                        [7, -4],
                        SpriteStyle {
                            scale: [if mirror { -1. } else { 1. }, 1.],
                            rgba: [137, 155, 71, 255],
                            effect,
                            effect_rgb: Some([192, 70, 83]),
                            ..Default::default()
                        },
                    );
                }
                actual.finish_frame();
                assert_eq!(actual.pixels, expected.pixels, "{mirror} {effect} {frame}");
                if frame > 0 {
                    assert!(actual.frame_damage[1] < actual.width * actual.height);
                    assert!(actual.frame_damage[1] > 0);
                }
            }
        }
    }
}

/// 多帧插入、移除、移动、遮挡、透明度和变换必须与从头绘制逐像素一致。
#[test]
fn changed_regions_match_full_repaint() {
    let mut actual = Canvas::new(131, 99).unwrap();
    let mut expected = Canvas::new(131, 99).unwrap();
    let sprite = Sprite {
        width: 19,
        height: 13,
        canvas: [25, 21],
        trim: [-2, 3],
        pixels: Arc::new(
            (0..19 * 13)
                .map(|i| {
                    [
                        (i * 71) as u8,
                        (i * 41) as u8,
                        (i * 199) as u8,
                        [0, 255, 128, 17][i % 4],
                    ]
                })
                .collect(),
        ),
        additive: Default::default(),
        raster: Default::default(),
    };
    let solid = Sprite {
        width: 5,
        height: 7,
        canvas: [5, 7],
        trim: [0, 0],
        pixels: Arc::new(vec![[72, 23, 171, 255]; 35]),
        additive: Default::default(),
        raster: Default::default(),
    };
    for frame in 0..100 {
        actual.begin_frame();
        for canvas in [&mut actual, &mut expected] {
            canvas.clip(None);
            canvas.clear(0x17391b);
            canvas.tile(&solid, [0, 0, 131, 99]);
            let step = frame / 3;
            canvas.clip(Some([1, 2, 129, 93]));
            canvas.sprite_anchored(
                &sprite,
                [step - 7, step * 2 - 9],
                [3, -4],
                SpriteStyle {
                    rgba: [255, 183, 197, (step * 37) as u8],
                    scale: [if step % 2 == 0 { -1. } else { 1. }, 1.],
                    effect: if step % 4 == 0 { 2 } else { 0 },
                    ..Default::default()
                },
            );
            if step % 5 != 0 {
                canvas.sprite_outline(
                    &sprite,
                    [71 - step, 39],
                    [-4, 3],
                    SpriteStyle {
                        effect: 2,
                        scale: [0.7, 1.4],
                        rotation: step as f32 * 0.03,
                        flip: (step % 4) as i16,
                        ..Default::default()
                    },
                );
            }
            canvas.clip(None);
            canvas.rect(32, 32, 64, 32, [190, 93, 27, 255]);
            canvas.rect(78 - step, -4, 23, 81, [97, 173, 216, 128]);
            canvas.blend(130 - step, 98, [173, 23, 14, 201]);
        }
        actual.finish_frame();
        if let Some(i) = actual
            .pixels
            .iter()
            .zip(&expected.pixels)
            .position(|(a, b)| a != b)
        {
            panic!(
                "frame {frame}, pixel ({},{}): {:06x} != {:06x}",
                i % actual.width,
                i / actual.width,
                actual.pixels[i],
                expected.pixels[i]
            );
        }
    }
}
