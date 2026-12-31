//! 真实副本负责投影和提交，用空底分离两次失明、闪光及纯色层的像素贡献。
use super::*;
use crate::{canvas::Canvas, font::Font, town::mobile};
use dnf_game::character::{
    action_effects::FlashScreen,
    active_status::{ActiveStatus, ActiveStatusSource},
};
use dnf_pvf::ui::Document;

/// 从场景最终提交的动画抽出当前帧，避开角色、其他发光层和屏幕边缘对四象限的遮挡。
pub(crate) fn check_flip_frames(
    scene: &Scene,
    assets: &mut Assets,
    suffix: &str,
    expanded: std::ops::Range<usize>,
    seen: &mut std::collections::BTreeSet<usize>,
) -> Result<()> {
    for (i, control) in scene.document().controls.iter().enumerate() {
        if !control
            .strings
            .first()
            .is_some_and(|path| path.ends_with(suffix))
        {
            continue;
        }
        let player = scene.players[i].as_ref().unwrap();
        let n = player.state.frame;
        let (frame, image) = player.drawing_frame(scene.mirrored_animations.contains(&i));
        let both = expanded.contains(&n);
        assert_eq!(frame.flip, if both { 3 } else { 0 }, "{suffix} 帧 {n}");
        if !seen.insert(n) || !both || frame.rgba[3] == 0 {
            continue;
        }
        let (path, index) = image.context("缺少双轴展开帧")?;
        let sprite = assets.sprite(path, *index)?;
        let mut isolated = Canvas::mobile()?;
        let center = [isolated.width / 2, isolated.height / 2];
        let point = center.map(|v| v as i32);
        isolated.pixels.fill(0x808080);
        isolated.sprite_anchored(&sprite, point, frame.position, frame.sprite_style(255, 0));
        let mut quadrants = [0; 4];
        for (j, &pixel) in isolated.pixels.iter().enumerate() {
            if pixel != 0x808080 {
                let right = j % isolated.width >= center[0];
                let below = j / isolated.width >= center[1];
                quadrants[usize::from(right) + 2 * usize::from(below)] += 1;
            }
        }
        assert!(
            quadrants[0] > 0 && quadrants == [quadrants[0]; 4],
            "{suffix} 帧 {n} {quadrants:?}"
        );
    }
    Ok(())
}

/// 复用同一宽度的绘制缓存；按地图验收开关选择软件回放或 GPU 离屏读回。
pub(super) fn renderer(
    canvas: &Canvas,
) -> Result<impl FnMut(&mut Scene, &mut Assets, &mut Font, &mut Canvas) -> Result<()> + use<>> {
    let mut gpu = std::env::var_os("DNF_WIDE_GPU")
        .map(|_| canvas.map_readback())
        .transpose()?;
    Ok(
        move |scene: &mut Scene, assets: &mut Assets, font: &mut Font, canvas: &mut Canvas| {
            canvas.begin_frame();
            canvas.gpu_recording = gpu.is_some();
            scene.render_frame(assets, font, canvas)?;
            if let Some(read) = &mut gpu {
                read(canvas)?;
            } else {
                canvas.finish_frame();
            }
            Ok(())
        },
    )
}

/// 用单独的宽屏画布回放裁剪区。区内逐像素比对完整帧，区外不得残留上次绘制的内容。
pub(crate) fn check_region(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    full: &Canvas,
    rect: [i32; 4],
) -> Result<()> {
    let mut clipped = Canvas::mobile()?;
    scene.render(assets, font, &mut clipped)?;
    assert_eq!((clipped.width, clipped.height), (full.width, full.height));
    let [x, y, w, h] = rect;
    let left = (x + full.ime_origin_x()) as usize;
    let right = left + w as usize;
    assert!(w > 0 && h > 0 && right <= full.width && y >= 0 && y + h <= full.height as i32);
    clipped.replay_region(rect);
    for (row, (actual, expected)) in clipped.pixels.chunks_exact(clipped.width)
        .zip(full.pixels.chunks_exact(full.width)).enumerate()
    {
        if (y..y + h).contains(&(row as i32)) {
            assert!(actual[left..right] == expected[left..right], "{rect:?} row={row}");
            assert!(actual[..left].iter().chain(&actual[right..]).all(|&p| p == 0));
        } else {
            assert!(actual.iter().all(|&p| p == 0));
        }
    }
    Ok(())
}

/// 空底仍使用正式读帧、层次、混色和画布录制入口。
fn empty(assets: &mut Assets) -> Result<Scene> {
    let mut scene = Scene::from_document(
        "screen-effects",
        Document {
            encoding: "utf-8-bom",
            controls: Vec::new(),
        },
        assets,
    )?;
    scene.enable_wide_preview();
    Ok(scene)
}

/// 原画面和扩展部分必须使用相同混色，检查所有行列及撤销后是否残留。
#[test]
fn flash_pixels() -> Result<()> {
    let mut assets =
        Assets::open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.mount("town-area-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    let mut scene = empty(&mut assets)?;
    let order = Layer::Cover.draw_order();
    for width in [844, 854, 1067] {
        mobile::configure(width, 480);
        let mut canvas = Canvas::mobile()?;
        let mut draw = renderer(&canvas)?;
        let mut original = Canvas::mobile()?;
        for (effect, rgba) in [(0, [255; 4]), (2, [160, 120, 80, 128]), (0, [0, 0, 0, 195])] {
            scene.flashes = vec![(order, effect, rgba)];
            scene.render(&mut assets, &mut font, &mut original)?;
            draw(&mut scene, &mut assets, &mut font, &mut canvas)?;
            let expected = original.pixels[0];
            assert_ne!(expected, 0x27232b);
            assert!(
                canvas.pixels.iter().all(|&p| p == expected),
                "闪屏宽度 {width} 模式 {effect}"
            );
        }
        scene.flashes.clear();
        draw(&mut scene, &mut assets, &mut font, &mut canvas)?;
        assert!(canvas.pixels.iter().all(|&p| p == 0x27232b));
        scene.screen_fade = 255;
        draw(&mut scene, &mut assets, &mut font, &mut canvas)?;
        assert!(canvas.pixels.iter().all(|&p| p == 0));
        scene.screen_fade = 0;
        // 黑场切回闪屏时，两侧首尾列都应刷新，不应留下遮罩或灰边。
        scene.flashes = vec![(order, 0, [255; 4])];
        draw(&mut scene, &mut assets, &mut font, &mut canvas)?;
        assert!(canvas.pixels.iter().all(|&p| p == 0xffffff));
        scene.flashes.clear();
        draw(&mut scene, &mut assets, &mut font, &mut canvas)?;
        assert!(canvas.pixels.iter().all(|&p| p == 0x27232b));
    }
    Ok(())
}

/// 由角色原点反投影至视口内外，验证新增两侧、末列和末行是否被正确判定。
#[test]
fn flash_origin() -> Result<()> {
    let mut assets =
        Assets::open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    let mut font = Font::new(assets.font()?)?;
    let (room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
    assert!(room.world.mobile_wide);
    for width in [844, 854, 1067] {
        mobile::configure(width, 480);
        let left = -mobile::inset();
        let right = left + width as i32;
        for (x, y, visible) in [
            (left - 1, 0, false),
            (left, 0, true),
            (right - 1, 479, true),
            (right, 0, false),
            (320, -1, false),
            (320, 480, false),
        ] {
            let [wx, wy] = room.world.ground_position([x, y]);
            active.player.effects.flashes = vec![FlashScreen {
                origin: [wx, wy, 0],
                start: active.player.runtime.resources.now_ms,
                spans: [0, 80, 0],
                rgba: [255; 4],
                effect: 0,
                layer: Layer::Cover,
            }];
            let scene = room.scene(&mut assets, &mut font, &active)?;
            assert_eq!(!scene.flashes.is_empty(), visible, "{width} ({x},{y})");
        }
    }
    Ok(())
}

/// 同时核对新增两侧的挣脱提示和暴风式贴地剑身，各自保留原锚点和地面线。
#[test]
fn side_effects() -> Result<()> {
    use dnf_game::{animation::CNRDAnimation, jobs::player::StationaryEffect};
    let mut assets =
        Assets::open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.mount_swordman()?;
    let mut font = Font::new(assets.font()?)?;
    let (mut room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
    assert!(room.world.mobile_wide);
    let actor = &mut active.player.runtime;
    let source = ActiveStatusSource::character(actor)?;
    assert!(actor.set_active_status(ActiveStatus::Stun, 1, 5000, &[], source)?);
    let path = "character/swordman/effect/animation/hundredsword/swordland1.ani";
    for width in [854, 1067] {
        mobile::configure(width, 480);
        let left = -mobile::inset();
        let end = left + width as i32;
        for (x, anchor) in [(left + 30, left), (end - 30, end - 144)] {
            room.status_hud = Default::default();
            let [wx, wy] = room.world.ground_position([x, 350]);
            active.player.runtime.physics.axes[0].position = wx as f32;
            active.player.runtime.physics.axes[1].position = wy as f32;
            active.player.effects.stationary = vec![StationaryEffect {
                behind_body: false,
                slot: None,
                clip_ground: true,
                variation: [0; 2],
                path: path.into(),
                animation: CNRDAnimation::new(assets.game_animation(path)?, 0)?,
                mirrored: x < 0,
                position: [wx, wy, 0],
            }];
            let scene = room.scene(&mut assets, &mut font, &active)?;
            for i in 0..2 {
                let id = scene.find(&format!("hud:shake:{i}"))?;
                assert_eq!(scene.states[id.index()].position, [anchor, 328]);
            }
            let id = scene.find(&format!("stationary-{}-0", room.view.character.slot))?;
            assert_eq!(
                scene.visual_clips[&id.index()],
                [left - x, -350, width as i32, 350]
            );
        }
    }
    Ok(())
}

/// 失明始终为两次等半径的圆形投影，首层取地面，第二层跟随角色高度。
#[test]
fn blind_projection() -> Result<()> {
    let mut assets =
        Assets::open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    let mut font = Font::new(assets.font()?)?;
    let (mut room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
    assert!(room.world.mobile_wide);
    let actor = &mut active.player.runtime;
    let source = ActiveStatusSource::character(actor)?;
    assert!(actor.set_active_status(ActiveStatus::Blind, 1, 5000, &[50, 0], source)?);
    for width in [844, 854, 1067] {
        mobile::configure(width, 480);
        let mut canvas = Canvas::mobile()?;
        let mut draw = renderer(&canvas)?;
        let mut reference = Canvas::new(width as usize, 480)?;
        let mut plain = empty(&mut assets)?;
        for (x, z, offset) in [
            (360, 0, [0, 0]),
            (70, 65, [3, -4]),
            (width as i32 - 70, 35, [-5, 2]),
        ] {
            room.shake.offset = offset;
            let [wx, wy] = room.world.ground_position([x - mobile::inset(), 350]);
            for (axis, value) in active
                .player
                .runtime
                .physics
                .axes
                .iter_mut()
                .zip([wx, wy, z])
            {
                axis.position = value as f32;
            }
            let mut scene = room.scene(&mut assets, &mut font, &active)?;
            let masks = scene.blind.context("本机失明未提交")?;
            reference.clear(0x27232b);
            for (mask, height) in masks.into_iter().zip([0, z]) {
                assert_eq!(mask.factor, 1.375);
                let left = (x as f64 - 245. * 1.375) as i32 + offset[0];
                let top = ((350 - height) as f64 - 345. * 1.375) as i32 + offset[1];
                assert_eq!(
                    mask.origin,
                    [left - mobile::inset(), top],
                    "{width} {x} {z}"
                );
                let r = (250. * 1.375) as i32;
                reference.vignette([left + r, top + r], [(95. * 1.375) as i32, r]);
            }
            plain.blind = Some(masks);
            draw(&mut plain, &mut assets, &mut font, &mut canvas)?;
            assert!(canvas.pixels == reference.pixels, "{width} {x} {z}");
            draw(&mut scene, &mut assets, &mut font, &mut canvas)?;
            let far = if x < width as i32 / 2 {
                canvas.width - 1
            } else {
                0
            };
            assert_eq!(canvas.pixels[210 * canvas.width + far], 0);
        }
        plain.blind = None;
        draw(&mut plain, &mut assets, &mut font, &mut canvas)?;
        assert!(canvas.pixels.iter().all(|&p| p == 0x27232b));
    }
    Ok(())
}

/// 分离真实觉醒帧，在未平移的整幅画布上按屏幕点表与原帧倍率独立构造对照。
pub(super) fn wave_eye(
    source: &Scene,
    assets: &mut Assets,
    font: &mut Font,
    now: i32,
) -> Result<()> {
    use dnf_game::character::action_effects::ScreenPlacement;
    let mut layers = empty(assets)?;
    for (i, control) in source.document().controls.iter().enumerate() {
        if control.name.starts_with("map-skill-layer-") || control.name.starts_with("wave-eye-") {
            let id = layers.add_control(control.clone(), assets)?.index();
            layers.players[id] = source.players[i].clone();
            layers.states[id] = source.states[i].clone();
        }
    }
    let fills = layers
        .states
        .iter()
        .zip(&layers.document().controls)
        .filter(|(s, c)| {
            s.screen_placement == Some(ScreenPlacement::Fill)
                && (now == 3200 || c.name.starts_with("wave-eye-"))
        })
        .count();
    if now == 3200 {
        assert_eq!(fills, 2);
    } else if now == 11200 {
        assert!(layers.states.len() >= 48);
    } else {
        assert!(fills >= 2, "玻璃层未按整幅画面定位");
    }
    let previous = mobile::width();
    for width in [854, 1067] {
        mobile::configure(width, 480);
        let mut actual = Canvas::mobile()?;
        let mut expected = Canvas::new(width as usize, 480)?;
        expected.clear(0x27232b);
        for (i, (state, player)) in layers.states.iter().zip(&layers.players).enumerate() {
            let (mut frame, image) = player.as_ref().unwrap().drawing_frame(false);
            let Some((path, index)) = image else { continue };
            if let Some(alpha) = state.animation_alpha {
                frame.rgba[3] = alpha;
            }
            let [x, y] = state.position;
            let at = if path.to_ascii_lowercase().ends_with("glass_break.img")
                || layers.document().controls[i]
                    .name
                    .starts_with("map-skill-layer-")
            {
                frame.scale[0] *= width as f32 / crate::town::VIEW_WIDTH as f32;
                [0, 0]
            } else {
                [(x as f64 * f64::from(width) / f64::from(crate::town::VIEW_WIDTH)).round() as i32, y]
            };
            expected.sprite_anchored(
                &assets.sprite(path, *index)?,
                at,
                frame.position,
                frame.sprite_style(state.alpha, state.alpha_ref),
            );
        }
        layers.render(assets, font, &mut actual)?;
        assert!(actual.pixels == expected.pixels, "波动眼 {width} {now}");
    }
    mobile::configure(previous as u32, mobile::HEIGHT as u32);
    Ok(())
}
