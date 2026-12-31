//! 角色投影原函数参数和真实地图离屏验证。
use super::*;
use crate::{
    animation::{Clip, Player},
    appearance::AppearanceMotion,
    assets::Sprite,
    font::Font,
    town::MapScene,
};
use dnf_game::animation::{AnimationClip, CNRDAnimation};
use dnf_protocol::Character;
use dnf_pvf::{
    ani::Animation,
    town::{Layer, Map},
};
use std::sync::Arc;

/// 将 Rust 锚点还原成 54A6C0 的参数，与 Python 中的原指令输出逐项比较。
#[test]
fn arguments() -> Result<()> {
    let mut frame =
        Clip::parse(b"[FRAME000] [IMAGE POS] -16 -33 [IMAGE RATE] 1.5 2 [IMAGE ROTATE] 0.125")?
            .frames
            .remove(0);
    frame.flip = 3;
    let sprite = Sprite {
        width: 33,
        height: 43,
        trim: [6, 5],
        canvas: [50, 60],
        pixels: Default::default(),
        additive: Default::default(),
        raster: Default::default(),
    };
    let shadow = Shadow {
        layers: 0..1,
        body: 0,
        anchor: [320, 240],
        z: 87,
    };
    let mut checked = 0;
    for (id, mode) in [
        ShadowType::Normal,
        ShadowType::Mirror,
        ShadowType::MoreDarker,
    ]
    .into_iter()
    .enumerate()
    {
        for grade in [0, 1, 2] {
            let kind = mode.activate(grade);
            for left in [false, true] {
                for alpha in [0, 127, 128, 131, 225, 255] {
                    for centered in [false, true] {
                        frame.centered = centered;
                        let style = projection(kind, &frame, left, 1., alpha);
                        let (anchor, offset) = shadow.transform(kind, &frame, &sprite);
                        let args = style.map(|s| {
                            let [r, g, b, a] = s.rgba;
                            [
                                (anchor[0] + offset[0]) as u32,
                                (anchor[1] + offset[1]) as u32,
                                s.scale[0].to_bits(),
                                s.scale[1].to_bits(),
                                s.rotation.to_bits(),
                                u32::from_be_bytes([a, r, g, b]),
                                (-offset[0]) as u32,
                                (-offset[1]) as u32,
                                s.flip as u32,
                            ]
                        });
                        if alpha == 255 {
                            assert_eq!(
                                args.unwrap()[1],
                                if kind == ShadowType::Mirror { 215 } else { 199 }
                            );
                        }
                        println!(
                            "SHADOW {}",
                            serde_json::json!([id, grade, left, alpha, centered, args])
                        );
                        checked += 1;
                    }
                }
            }
        }
    }
    assert_eq!(checked, 216);
    frame.effect = 2;
    assert!(projection(ShadowType::Mirror, &frame, false, 1., 255).is_none());
    Ok(())
}

/// 进入有声明的帧后继续沿用，跳帧与重启不额外执行中间帧。
#[test]
fn animation_flags() -> Result<()> {
    let raw = b"[SHADOW] 0 [COORD] 1 [FRAME000] [DELAY] 1 [FRAME001] [SHADOW] 1 [DELAY] 1 [FRAME002] [DELAY] 1 [FRAME003] [SHADOW] 0 [DELAY] 1";
    let clip = Clip::parse(raw)?;
    assert!(clip.frames[0].centered);
    let mut player = Player::new(Arc::new(clip));
    let mut clock = CNRDAnimation::new(
        Arc::new(AnimationClip::from_animation(&Animation::parse(raw)?)?),
        0,
    )?;
    for (index, expected) in [(2, false), (1, true), (2, true), (0, true), (3, false)] {
        if index == 0 {
            clock.restart(0)?;
        }
        clock.setCurrentFrame(index)?;
        player.apply_game_frame(&clock)?;
        assert_eq!(player.shadow_override, Some(expected));
    }
    Ok(())
}

/// 使用六职业原待机 ANI、完整装备和酒馆地图连续切换设置，逐像素核对局部重绘。
#[test]
fn pub_floor() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for manifest in [
        "character",
        "appearance",
        "job",
        "town",
        "town-object",
        "town-area",
        "town-player",
        "dungeon",
        "dungeon-pvp",
        "dungeon-pvp-objects",
    ] {
        assets.mount(&format!("{manifest}-resources.json"))?;
    }
    let mut font = Font::new(assets.font()?)?;
    let path = "map/hendonmyre/hendon_pub_pvp v2.map";
    let map = Map::parse(&assets.pvf.read(path)?)?;
    let mut world = MapScene::load(&mut assets, path.into(), map, vec![], None)?;
    assert_eq!(world.shadow_type, ShadowType::Mirror);
    world.follow_world([650, 250]);
    let mut scene = world.scene_with_objects(&mut assets, &[200; 6], |scene, assets, i| {
        let actor = Character {
            slot: i as u16,
            name: String::new(),
            job: i as u8,
            growth: 0,
            level: 1,
            pvp_grade: 0,
            appearance: vec![],
        };
        let motion = AppearanceMotion::load(assets, &actor, "[waiting motion]")?;
        let [x, y] = world.ground_position([55 + 106 * i as i32, 310]);
        let xyz = [x, y, if i == 3 { 70 } else { 0 }];
        let point = world.screen_position(xyz, Layer::Normal);
        let start = scene.states.len();
        motion.add(scene, assets, &actor, point, true, i >= 3)?;
        scene
            .shadows
            .register(start..scene.states.len(), motion.body_layer, point, xyz);
        Ok(())
    })?;
    let mut retained = Canvas::mobile()?;
    let mut images = Vec::new();
    for (name, on, grade, space) in [
        ("off", 0, 2, 2),
        ("low", 1, 0, 2),
        ("mid", 1, 1, 2),
        ("high", 1, 2, 2),
        ("space-low", 1, 2, 0),
        ("space-mid", 1, 2, 1),
        ("restore", 0, 2, 2),
    ] {
        assets.options.game.0[0] = on;
        assets.options.game.0[3] = grade;
        assets.options.game.0[15] = space;
        retained.begin_frame();
        scene.render_frame(&mut assets, &mut font, &mut retained)?;
        retained.finish_frame();
        let mut direct = Canvas::mobile()?;
        scene.render_frame(&mut assets, &mut font, &mut direct)?;
        assert!(direct.pixels == retained.pixels, "{name}");
        if let Some(dir) = std::env::var_os("DNF_SHADOW_SCREENSHOTS") {
            direct.save(&std::path::Path::new(&dir).join(format!("{name}.png")))?;
        }
        images.push(direct.pixels);
    }
    assert!(images[0] == images[6]);
    assert!(images[1] == images[2]);
    assert!(images[3] == images[4] && images[4] == images[5]);
    // 44B480 在运行中调档，投影跟随本帧等级，无需销毁地图或改变 ANI 时间。
    assets.options.game.0[0] = 1;
    assets.options.game.0[3] = 3;
    assets.effect_monitor = dnf_game::particle_quality::EffectMonitor::new(0);
    for (start, end, step, expected) in [(0, 16000, 10, 3), (17000, 26000, 1000, 1)] {
        for now in (start..=end).step_by(step) {
            assets.effect_monitor.update(3, || now, || now);
        }
        retained.begin_frame();
        scene.render_frame(&mut assets, &mut font, &mut retained)?;
        retained.finish_frame();
        assert!(images[expected] == retained.pixels);
    }
    // AD7F30 的附加颜色不应改变投影。父动画关闭时整组装备也消失。
    assets.options.game.0[3] = 2;
    let (&before, group) = scene.shadows.batches.first_key_value().unwrap();
    let body = group[0].body;
    let floor = |scene: &Scene, assets: &mut Assets| -> Result<Vec<u32>> {
        let mut canvas = Canvas::mobile()?;
        canvas.begin_frame();
        canvas.clear(0);
        scene.shadows.draw(before, scene, assets, &mut canvas)?;
        canvas.finish_frame();
        Ok(canvas.pixels)
    };
    let original = floor(&scene, &mut assets)?;
    scene.states[body].animation_color = Some([255, 0, 0, 1]);
    assert!(original == floor(&scene, &mut assets)?);
    scene.players[body].as_mut().unwrap().shadow_override = Some(false);
    let hidden = floor(&scene, &mut assets)?;
    assert!(original != hidden);
    let inset = retained.ime_origin_x() as usize;
    assert!((310..425).all(|y| {
        let start = y * retained.width + inset;
        hidden[start..start + 95].iter().all(|&p| p == 0)
    }));
    for job in 0..6 {
        let center = inset + 55 + job * 106;
        for (kind, rows) in [(1, 265..325), (3, 338..430)] {
            assert!(
                rows.clone().any(|y| (center - 45..center + 45)
                    .any(|x| images[kind][retained.width * y + x] != images[0][retained.width * y + x])),
                "job {job} image {kind}"
            );
        }
    }
    Ok(())
}
