use super::{Canvas, Sprite, SpriteStyle};

/// BC6902 的 28×28 图标先旋转再压缩纵轴。切换投影、移动及移除时局部重绘须清掉旧边缘。
#[test]
fn screen_scale_projection_replay() -> anyhow::Result<()> {
    let sprite = Sprite {
        width: 28,
        height: 28,
        trim: [0; 2],
        canvas: [28; 2],
        pixels: std::sync::Arc::new(
            (0..28 * 28).map(|n| [(n % 28) as u8, (n / 28) as u8, 255, 255]).collect(),
        ),
        additive: Default::default(),
        raster: Default::default(),
    };
    let style = SpriteStyle {
        rotation: 0.05,
        scale: [1., 0.25],
        screen_scale: true,
        ..Default::default()
    };
    let offset = [-14; 2];
    let local = style.local_corners(&sprite, offset);
    let (x, y) = style.project_corners(local, [121, 114], style.rotation_basis())[0];
    assert!((x - 106.318).abs() < 0.001 && (y - 110.679).abs() < 0.001);
    let mut cached = Canvas::desktop()?;
    let mut direct = Canvas::desktop()?;
    direct.clip(Some([130, 109, 1, 1]));
    assert!(!direct.sprite_submission_visible(&sprite, [121, 114], offset, style));
    direct.clip(None);
    for frame in [Some((121, false)), Some((121, true)), Some((136, true)), None] {
        cached.begin_frame();
        let origin = cached.origin_x();
        cached.clear(0);
        direct.clear(0);
        if let Some((x, screen_scale)) = frame {
            let style = SpriteStyle { screen_scale, ..style };
            cached.sprite_anchored(&sprite, [x, 114], offset, style);
            direct.sprite_anchored(&sprite, [x + origin, 114], offset, style);
            let pixel = direct.pixels[111 * direct.width + (x + origin - 15) as usize];
            assert_eq!(pixel, if screen_scale { 0x0003ff } else { 0 });
        }
        cached.finish_frame();
        assert!(cached.pixels == direct.pixels, "{frame:?}");
    }
    Ok(())
}

/// 局部重绘、移动视野和解除时不得重复压暗上一帧，裁剪外与上方 UI 保持原色。
#[test]
fn vignette_replay() -> anyhow::Result<()> {
    let mut cached = Canvas::new(214, 120)?;
    let mut direct = Canvas::new(214, 120)?;
    for (step, center) in [Some([80, 60]), Some([80, 60]), Some([63, 75]), None]
        .into_iter()
        .enumerate()
    {
        cached.begin_frame();
        for canvas in [&mut cached, &mut direct] {
            canvas.clear(0xffffff);
            if let Some(point) = center {
                canvas.vignette(point, [16, 60]);
                canvas.rect(42 + step as i32, 40, 12, 42, [0, 128, 255, 255]);
                canvas.clip(Some([0, 0, 214, 90]));
                canvas.vignette(point, [16, 60]);
                canvas.clip(None);
            }
            canvas.rect(0, 100, 214, 20, [32, 64, 96, 255]);
        }
        cached.finish_frame();
        assert!(cached.pixels == direct.pixels);
        assert_eq!(
            cached.pixels[0],
            if center.is_some() { 0 } else { 0xffffff }
        );
        assert_eq!(cached.pixels[110 * cached.width], 0x204060);
        if let Some([x, y]) = center {
            assert_eq!(cached.pixels[(y * cached.width as i32 + x) as usize], 0xffffff);
        }
    }
    Ok(())
}

/// 二倍缩放时，像素中心距离相邻纹素为 1/4 或 3/4。独立计算四点颜色与 Alpha，再按原方式混合。
#[test]
fn scaled_rows_match_expanded_pixels() {
    let sprite = Sprite {
        width: 3,
        height: 2,
        trim: [0, 0],
        canvas: [3, 2],
        pixels: std::sync::Arc::new(vec![
            [21, 91, 173, 255],
            [193, 71, 24, 128],
            [0, 97, 46, 0],
            [93, 37, 121, 17],
            [239, 204, 151, 241],
            [79, 177, 33, 255],
        ]),
        additive: Default::default(),
        raster: Default::default(),
    };
    for mirror in [false, true] {
        for alpha in [0u8, 17, 128, 255] {
            for effect in [0, 2] {
                for clip in [None, Some([4, 3, 3, 2]), Some([5, 4, 1, 1])] {
                    let mut actual = Canvas::new(13, 11).unwrap();
                    let mut expected = Canvas::new(13, 11).unwrap();
                    actual.clear(0x5173a9);
                    expected.clear(0x5173a9);
                    actual.clip(clip);
                    expected.clip(clip);
                    for y in 0..4usize {
                        for x in 0..6usize {
                            let px = 3 + if mirror { 5 - x as i32 } else { x as i32 };
                            let py = 2 + y as i32;
                            if clip.is_some_and(|[l, t, w, h]| {
                                px < l || py < t || px >= l + w || py >= t + h
                            }) {
                                continue;
                            }
                            let i = (y / 2) * 3 + x / 2;
                            let u = [0, 1, 0, 2, 1, 2][x];
                            let v = [0, 1, 0, 1][y];
                            let mut color = std::array::from_fn(|k| {
                                let p = |j: usize| u32::from(sprite.pixels[j][k]);
                                ((9 * p(i)
                                    + 3 * p(y / 2 * 3 + u)
                                    + 3 * p(v * 3 + x / 2)
                                    + p(v * 3 + u)
                                    + 8)
                                    / 16) as u8
                            });
                            color[3] = ((u32::from(color[3]) * u32::from(alpha) + 127) / 255) as u8;
                            if effect == 0 {
                                expected.blend(px, py, color);
                            } else {
                                super::add_rgb(
                                    &mut expected.pixels[py as usize * 13 + px as usize],
                                    [0, 1, 2].map(|k| {
                                        ((u32::from(color[k]) * u32::from(color[3]) + 127) / 255)
                                            as u8
                                    }),
                                );
                            }
                        }
                    }
                    actual.sprite_styled(
                        &sprite,
                        [if mirror { 9 } else { 3 }, 2],
                        SpriteStyle {
                            scale: [if mirror { -2. } else { 2. }, 2.],
                            rgba: crate::global::draw::ALPHA(i32::from(alpha)).to_le_bytes(),
                            effect,
                            ..Default::default()
                        },
                    );
                    assert_eq!(
                        actual.pixels, expected.pixels,
                        "{mirror} {alpha} {effect} {clip:?}"
                    );
                }
            }
        }
    }
}

/// 纯色矩形和密集平铺必须与原逐点混合一致，包括完整 Alpha 范围、负坐标及外层裁剪。
#[test]
fn rectangles_and_tiles_match_scalar() {
    for alpha in 0..=255 {
        for clip in [None, Some([3, 2, 7, 6]), Some([-3, -2, 5, 6])] {
            for rect in [
                [0, 0, 17, 15],
                [-5, 3, 12, 7],
                [4, -3, 9, 8],
                [10, 8, 20, 20],
                [3, 3, -1, 4],
            ] {
                let mut expected = Canvas::new(17, 15).unwrap();
                let mut actual = Canvas::new(17, 15).unwrap();
                expected.clear(0x715bdf);
                actual.clear(0x715bdf);
                expected.clip(clip);
                actual.clip(clip);
                let color = [71, 230, 162, alpha];
                for yy in rect[1].max(0)..(rect[1] + rect[3]).min(15) {
                    for xx in rect[0].max(0)..(rect[0] + rect[2]).min(17) {
                        expected.blend(xx, yy, color);
                    }
                }
                actual.rect(rect[0], rect[1], rect[2], rect[3], color);
                assert_eq!(
                    actual.pixels, expected.pixels,
                    "rect {alpha} {clip:?} {rect:?}"
                );
                if rect[2] <= 0 || rect[3] <= 0 {
                    continue;
                }
                for (width, height, uniform) in [(1, 1, true), (12, 13, true), (3, 4, false)] {
                    let sprite = Sprite {
                        width,
                        height,
                        trim: [0, 0],
                        canvas: [width as i32, height as i32],
                        pixels: std::sync::Arc::new(
                            (0..width * height)
                                .map(|i| {
                                    if uniform {
                                        color
                                    } else {
                                        [(i * 19) as u8, (i * 71) as u8, (i * 137) as u8, alpha]
                                    }
                                })
                                .collect(),
                        ),
                        additive: Default::default(),
                        raster: Default::default(),
                    };
                    expected.clip(None);
                    expected.clear(0x715bdf);
                    expected.clip(clip);
                    actual.clip(None);
                    actual.clear(0x715bdf);
                    actual.clip(clip);
                    let old = expected.intersect_clip(rect);
                    let first_x = rect[0].max(0) - (rect[0].max(0) - rect[0]) % width as i32;
                    let first_y = rect[1].max(0) - (rect[1].max(0) - rect[1]) % height as i32;
                    for yy in (first_y..(rect[1] + rect[3]).min(15)).step_by(height) {
                        for xx in (first_x..(rect[0] + rect[2]).min(17)).step_by(width) {
                            for sy in 0..height {
                                for sx in 0..width {
                                    expected.blend(
                                        xx + sx as i32,
                                        yy + sy as i32,
                                        sprite.pixels[sy * width + sx],
                                    );
                                }
                            }
                        }
                    }
                    expected.clip(old);
                    actual.tile(&sprite, rect);
                    assert_eq!(
                        actual.pixels, expected.pixels,
                        "tile {alpha} {width} {height} {clip:?} {rect:?}"
                    );
                }
            }
        }
    }
}

/// 独立逐点公式核对按行复制与加法路径，覆盖全部 Alpha、镜像、透明留边及裁剪。
#[test]
fn sprite_rows_match_scalar() {
    let sprite = Sprite {
        width: 19,
        height: 9,
        trim: [-3, 2],
        canvas: [26, 15],
        pixels: std::sync::Arc::new(
            (0..171)
                .map(|i| {
                    [
                        (i * 83) as u8,
                        (i * 41) as u8,
                        (i * 173) as u8,
                        [0, 0, 255, 255, 1, 16, 128, 254][i % 8],
                    ]
                })
                .collect(),
        ),
        additive: Default::default(),
        raster: Default::default(),
    };
    for opacity in 0u8..=255 {
        for effect in [0, 2] {
            for mirror in [false, true] {
                for position in [
                    [0, 0],
                    [15, -4],
                    [-6, 18],
                    [31, 21],
                    [i32::MIN, 0],
                    [i32::MAX, 0],
                ] {
                    for clip in [
                        None,
                        Some([4, 3, 15, 11]),
                        Some([-4, -2, 8, 9]),
                        Some([3, 3, 0, 0]),
                    ] {
                        let mut expected = Canvas::new(31, 23).unwrap();
                        expected.clear(0xa364f1);
                        expected.clip(clip);
                        for sy in 0..sprite.height {
                            for sx in 0..sprite.width {
                                let x = i64::from(position[0])
                                    + if mirror {
                                        -i64::from(sprite.trim[0]) - 1 - sx as i64
                                    } else {
                                        i64::from(sprite.trim[0]) + sx as i64
                                    };
                                let y = i64::from(position[1])
                                    + i64::from(sprite.trim[1])
                                    + sy as i64;
                                if x < 0
                                    || y < 0
                                    || x >= 31
                                    || y >= 23
                                    || clip.is_some_and(|[l, t, w, h]| {
                                        x < i64::from(l)
                                            || y < i64::from(t)
                                            || x >= i64::from(l) + i64::from(w)
                                            || y >= i64::from(t) + i64::from(h)
                                    })
                                {
                                    continue;
                                }
                                let mut rgba = sprite.pixels[sy * sprite.width + sx];
                                rgba[3] = ((u32::from(rgba[3]) * u32::from(opacity) + 127)
                                    / 255) as u8;
                                if effect == 0 {
                                    expected.blend(x as i32, y as i32, rgba);
                                } else {
                                    let dst =
                                        &mut expected.pixels[y as usize * 31 + x as usize];
                                    let old = *dst;
                                    *dst = [16, 8, 0].into_iter().enumerate().fold(
                                        0,
                                        |rgb, (i, shift)| {
                                            let source =
                                                (u32::from(rgba[i]) * u32::from(rgba[3]) + 127)
                                                    / 255;
                                            rgb | ((((old >> shift) & 255) + source).min(255)
                                                << shift)
                                        },
                                    );
                                }
                            }
                        }
                        let mut actual = Canvas::new(31, 23).unwrap();
                        actual.clear(0xa364f1);
                        actual.clip(clip);
                        actual.sprite_styled(
                            &sprite,
                            position,
                            SpriteStyle {
                                rgba: crate::global::draw::ALPHA(i32::from(opacity)).to_le_bytes(),
                                effect,
                                scale: [if mirror { -1. } else { 1. }, 1.],
                                ..Default::default()
                            },
                        );
                        assert_eq!(
                            actual.pixels, expected.pixels,
                            "{opacity} {effect} {mirror} {position:?} {clip:?}"
                        );
                        if !mirror && effect == 0 && opacity == 255 {
                            actual.clip(None);
                            actual.clear(0xa364f1);
                            actual.clip(clip);
                            actual.sprite(&sprite, position[0], position[1]);
                            assert_eq!(actual.pixels, expected.pixels);
                        }
                    }
                }
            }
        }
    }
}

/// 原图只覆盖左上角，逐像素检查两轴分别展开、一起展开及角色朝左时的结果。
#[test]
fn flip_type_pixels() -> anyhow::Result<()> {
    let sprite = Sprite {
        width: 2,
        height: 2,
        trim: [1, 1],
        canvas: [3, 3],
        pixels: std::sync::Arc::new((1..=4).map(|n| [n, n, n, 255]).collect()),
        additive: Default::default(),
        raster: Default::default(),
    };
    for flip in 0..=3 {
        for sx in [1., -1.] {
            let mut canvas = Canvas::new(4, 4)?;
            let style = SpriteStyle {
                flip,
                scale: [sx, 1.],
                ..Default::default()
            };
            canvas.sprite_anchored(&sprite, [2, 2], [-3, -3], style);
            for (i, pixel) in canvas.pixels.iter().enumerate() {
                let x = if sx > 0. { i % 4 } else { 3 - i % 4 };
                let y = i / 4;
                let expected = if (x >= 2 && flip & 1 == 0) || (y >= 2 && flip & 2 == 0) {
                    0
                } else {
                    1 + x.min(3 - x) + 2 * y.min(3 - y)
                };
                assert_eq!(*pixel, expected as u32 * 0x010101, "{flip} {sx} {x} {y}");
            }
        }
    }
    Ok(())
}

/// 用 54A6C0 递归的角度顺序作参照，覆盖离屏原图、左右、裁剪、镜头和局部撤除。
#[test]
fn fighter_striker_combo_flip_copies() -> anyhow::Result<()> {
    let sprite = Sprite {
        width: 12,
        height: 8,
        trim: [3, 4],
        canvas: [15, 12],
        pixels: std::sync::Arc::new((0..96).map(|n| [100, n, 220, 170]).collect()),
        additive: Default::default(),
        raster: Default::default(),
    };
    let mut cached = Canvas::desktop()?;
    let mut direct = Canvas::desktop()?;
    let offscreen = [-direct.origin_x() - 2, 150];
    let visible = |flip| direct.sprite_submission_visible(&sprite, offscreen, [-21, -8],
        SpriteStyle { flip, ..Default::default() });
    assert!(!visible(0));
    assert!(visible(4) && visible(5));
    let camera = super::CameraZoom { center: [250, 140], scale: 1.25 };
    for (flip, turns) in [(4, &[2, 0][..]), (5, &[1, 2, 3, 0][..])] {
        for sx in [-1.5, 1.5] {
            for x in [Some(230), Some(244), Some(270), None] {
                cached.begin_frame();
                // 桌面宽屏的记录器会在投影后平移一次。直接光栅化需显式平移锚点和裁剪框。
                let origin = cached.origin_x();
                cached.clear(0x112233);
                direct.clear(0x112233);
                if let Some(x) = x {
                    let clip = Some([223, 126, 63, 46]);
                    let style = SpriteStyle {
                        flip, scale: [sx, 1.], rotation: 0.25, ..Default::default()
                    };
                    cached.clip(clip);
                    cached.camera_zoom = Some(camera);
                    cached.sprite_anchored(&sprite, [x, 150], [-15, -12], style);
                    cached.camera_zoom = None;
                    cached.clip(None);
                    direct.clip(clip.map(|[x, y, w, h]| [x + origin, y, w, h]));
                    let [px, py] = camera.point([x, 150]);
                    for &turn in turns {
                        direct.sprite_anchored(&sprite, [px + origin, py], [-15, -12], SpriteStyle {
                            flip: 0,
                            scale: [sx * camera.scale, camera.scale],
                            rotation: style.rotation + turn as f32 * std::f32::consts::FRAC_PI_2,
                            ..style
                        });
                    }
                    direct.clip(None);
                    assert!(direct.pixels.iter().any(|&v| v != 0x112233));
                }
                cached.finish_frame();
                assert!(cached.pixels == direct.pixels, "flip={flip} sx={sx} x={x:?}");
            }
        }
    }
    Ok(())
}

/// 镜像一侧超出原始 IMG，局部重绘在移动、裁剪和移除后仍须与整帧相同。
#[test]
fn flip_type_replay() -> anyhow::Result<()> {
    let sprite = Sprite {
        width: 12,
        height: 8,
        trim: [3, 4],
        canvas: [15, 12],
        pixels: std::sync::Arc::new(vec![[100, 60, 220, 170]; 96]),
        additive: Default::default(),
        raster: Default::default(),
    };
    let mut cached = Canvas::new(214, 120)?;
    let mut direct = Canvas::new(214, 120)?;
    for x in [Some(45), Some(56), Some(75), None] {
        cached.begin_frame();
        for canvas in [&mut cached, &mut direct] {
            canvas.clear(0x112233);
            if let Some(x) = x {
                canvas.clip(Some([20, 30, 90, 46]));
                canvas.sprite_anchored(&sprite, [x, 64], [-15, -12], SpriteStyle {
                    flip: 3,
                    scale: [-2., 1.5],
                    rotation: 0.25,
                    ..Default::default()
                });
                canvas.clip(None);
            }
        }
        cached.finish_frame();
        assert!(cached.pixels == direct.pixels);
    }
    Ok(())
}

/// 霸体按一像素平移，八方向分别叠加。
#[test]
fn armor_outline_pixels() {
    check_outline_pixels(1);
}

/// 无敌只向相距两像素的八个目标贡献颜色，不在中间补点。
#[test]
fn invincible_outline_pixels() {
    check_outline_pixels(2);
}

/// 逐次平移绘制与一次采样的合成必须完全一致，包含镜像、画布边缘、旋转和帧裁剪。
fn check_outline_pixels(distance: u8) {
    let sprite = Sprite {
        width: 4,
        height: 3,
        trim: [2, 3],
        canvas: [9, 8],
        pixels: std::sync::Arc::new(
            (0..12)
                .map(|n| [33, 170, 202, [0, 16, 128, 254, 255][n % 5]])
                .collect(),
        ),
        additive: Default::default(),
        raster: Default::default(),
    };
    for (scale, rotation, flip) in [
        ([1., 1.], 0., 0),
        ([-1., 1.], 0., 0),
        ([-1.5, 1.5], 0., 0),
        ([0.7, 0.7], 0., 0),
        ([1.2, 1.2], 0.35, 1),
    ] {
        for pos in [[0, 0], [6, 4], [10, 8]] {
            for clip in [None, Some([3, 1, 5, 4])] {
                let mut expected = Canvas::new(11, 9).unwrap();
                let mut actual = Canvas::new(11, 9).unwrap();
                let style = SpriteStyle {
                    scale,
                    rotation,
                    flip,
                    effect: 2,
                    effect_rgb: Some([255, 173, 0]),
                    rgba: [255, 255, 255, 150],
                    ..Default::default()
                };
                expected.clear(0x123456);
                actual.clear(0x123456);
                actual.clip(clip);
                actual.sprite_outline_at_distance(&sprite, pos, [-4, -4], style, distance);
                let d = i32::from(distance);
                for dx in [-d, 0, d] {
                    for dy in [-d, 0, d] {
                        if (dx, dy) == (0, 0) {
                            continue;
                        }
                        expected.clip(clip.map(|[x, y, w, h]| [x + dx, y + dy, w, h]));
                        expected.sprite_anchored(
                            &sprite,
                            [pos[0] + dx, pos[1] + dy],
                            [-4, -4],
                            style,
                        );
                    }
                }
                assert_eq!(expected.pixels, actual.pixels, "{pos:?} {style:?} {clip:?}");
                // 整幅裁剪使缩放路径回到逐点调色，用它核对缓存和饱和加法。
                let light = SpriteStyle {
                    effect_rgb: None,
                    rgba: [255; 4],
                    ..style
                };
                actual.clip(None);
                expected.clip(Some([0, 0, 11, 9]));
                actual.sprite_anchored(&sprite, pos, [-4, -4], light);
                expected.sprite_anchored(&sprite, pos, [-4, -4], light);
                assert_eq!(expected.pixels, actual.pixels);
            }
        }
    }
}

#[test]
/// 逐像素验证整数放大、奇数留边和强制缩小时，点击命中始终指向实际显示的源像素。
fn presentation_and_pointer_share_physical_pixels() {
    let mut canvas = Canvas::new(7, 5).unwrap();
    canvas.pixels = (1..=35).collect();
    for (width, height, expected) in [
        (7, 5, [0, 0, 7, 5]),
        (9, 6, [1, 0, 7, 5]),
        (14, 10, [0, 0, 14, 10]),
        (17, 11, [1, 0, 14, 10]),
        (21, 15, [0, 0, 21, 15]),
        (6, 4, [0, 0, 5, 4]),
    ] {
        assert_eq!(canvas.viewport(width, height), Some(expected));
        let [left, top, w, h] = expected;
        let mut pixels = vec![0; width * height];
        canvas.present(&mut pixels, width, height);
        for y in 0..height {
            for x in 0..width {
                let pointer = canvas.pointer(x as f64 + 0.75, y as f64 + 0.25, width, height);
                if x >= left && y >= top && x < left + w && y < top + h {
                    let sx = (x - left) * 7 / w;
                    let sy = (y - top) * 5 / h;
                    assert_eq!(pixels[y * width + x], canvas.pixels[sy * 7 + sx]);
                    assert_eq!(pointer, Some([sx as i32, sy as i32]));
                } else {
                    assert_eq!(pixels[y * width + x], 0x101010);
                    assert_eq!(pointer, None);
                }
            }
        }
        assert_eq!(canvas.pointer(width as f64, 0.0, width, height), None);
        assert_eq!(canvas.pointer(0.0, height as f64, width, height), None);
        assert_eq!(canvas.pointer(-0.01, 0.0, width, height), None);
    }
}

#[test]
/// 最小化、极窄表面和非数鼠标坐标不会产生越界或错误命中。
fn empty_surface_and_invalid_pointer_are_ignored() {
    let canvas = Canvas::desktop().unwrap();
    for (width, height) in [(0, 0), (0, 480), (canvas.width, 0), (1, 480)] {
        assert_eq!(canvas.viewport(width, height), None);
        assert_eq!(canvas.pointer(0.0, 0.0, width, height), None);
        let mut pixels = vec![0; width * height];
        canvas.present(&mut pixels, width, height);
        assert!(pixels.iter().all(|p| *p == 0x101010));
    }
    assert_eq!(canvas.pointer(f64::NAN, 0.0, canvas.width, canvas.height), None);
    assert_eq!(canvas.pointer(0.0, f64::INFINITY, canvas.width, canvas.height), None);
}

impl Canvas {
    /// 仅在显式硬件对照时启用测试设备的指令采集。
    pub(super) fn configure_gpu_recording(&mut self) {
        self.gpu_recording = std::env::var_os("DNF_TEST_GPU").is_some();
    }

    /// 逻辑控件用例只比较界面坐标，不再提交原生文字。
    pub(super) fn use_logical_controls(&self) -> bool {
        self.text_layer.logical_controls
    }
}
