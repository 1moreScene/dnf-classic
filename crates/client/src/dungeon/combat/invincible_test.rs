//! 从真实怪物的外观层取当帧图像，逐像素检查无敌轮廓。
use super::*;
use crate::{
    canvas::{Canvas, SpriteStyle},
    font::Font,
};
use dnf_game::{animation::CNRDAnimation, dungeon::battle::State};
use std::sync::Arc;

/// 单独量取非黑像素的宽高，不使用待机身高或 IMG 的未裁剪画布。
fn visible_size(canvas: &Canvas) -> [usize; 2] {
    let mut min = [canvas.width, canvas.height];
    let mut max = [0, 0];
    for (i, &pixel) in canvas.pixels.iter().enumerate() {
        if pixel & 0xffffff == 0 {
            continue;
        }
        for (axis, value) in [i % canvas.width, i / canvas.width].into_iter().enumerate() {
            min[axis] = min[axis].min(value);
            max[axis] = max[axis].max(value);
        }
    }
    assert!(min[0] <= max[0] && min[1] <= max[1], "怪物轮廓没有可见像素");
    std::array::from_fn(|i| max[i] - min[i] + 1)
}

/// 对照图只提交普通单色加法精灵，按八个屏幕偏移重画当前 ANI，不调用轮廓优化路径。
fn reference(
    scene: &Scene,
    assets: &mut Assets,
    layers: std::ops::Range<usize>,
    body: usize,
    gray: u8,
) -> Result<Canvas> {
    let mut canvas = Canvas::mobile()?;
    let mut stop_negative = false;
    for i in layers {
        let state = &scene.states[i];
        if !state.alive || !state.visible || state.alpha == 0 {
            continue;
        }
        let player = scene.players[i].as_ref().unwrap();
        if i != body && player.clip.frames[0].effect == 2 {
            stop_negative |= i < body;
            continue;
        }
        let (f, image) = player.drawing_frame(scene.mirrored_animations.contains(&i));
        if i < body && stop_negative || f.effect == 2 {
            continue;
        }
        let Some((path, index)) = image else { continue };
        let sprite = assets.sprite(path, *index)?;
        let style = SpriteStyle {
            scale: f.scale,
            rotation: f.rotation,
            flip: f.flip,
            rgba: [255, 255, 255, 150],
            effect: 2,
            effect_rgb: Some([gray; 3]),
            ..Default::default()
        };
        for dx in [-2, 0, 2] {
            for dy in [-2, 0, 2] {
                if dx == 0 && dy == 0 {
                    continue;
                }
                let [x, y] = state.position;
                let at = [x + canvas.ime_origin_x() + dx, y + dy];
                canvas.clip(f.clip.map(|[l, t, w, h]| {
                    [
                        at[0] + i32::from(l),
                        at[1] + i32::from(t),
                        w.into(),
                        h.into(),
                    ]
                }));
                canvas.sprite_anchored(&sprite, at, f.position, style);
            }
        }
    }
    Ok(canvas)
}

/// 牛头兵攻击末帧的牛角缺帧，牛头械王自带 1.55 倍体型。运行时 IMAGE RATE 应替换原比例。
#[test]
fn monster_invincible_pixels() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let (mut dungeon, active) = super::super::room_fixture_test::setup(&mut assets, 0)?;
    let mut maps = MapCatalog::load(&assets.pvf)?;
    for index in [11, 17] {
        let room = dungeon.entry.loading_room()?;
        let MapInfo::Create(data) = &mut room.start.info else {
            unreachable!()
        };
        maps.maps
            .get_mut(&room.map_index)
            .unwrap()
            .map
            .dungeon
            .monsters[0]
            .index = i32::from(index);
        data.monsters[0].monster_index = index;
        dungeon.combat.battle = Battle::load(&assets.pvf, &maps, room, false, 0)?;
        let m = &mut dungeon.combat.battle.monsters[0];
        if index == 11 {
            m.state = State::Attack(1);
            let clip = assets.game_animation(&m.layers()[m.body_layer()])?;
            assert_eq!(clip.frames.len(), 6);
            m.animation = CNRDAnimation::new(clip, 0)?;
        } else {
            assert!((m.motion_scale() - 1.55).abs() < 1e-6);
        }
        let [x, y, _] = m.position();
        dungeon.world.follow_world([x, y]);
        let [owner, uid] = m.identity();
        let count = m.layers().len();
        let body = m.body_layer();
        if index == 11 {
            // 待定位时不能把缺帧当作无受击框。找动画里确实可受击的帧作为正常对照。
            assert!(m.invincible_brightness().is_none());
            let normal = m
                .animation
                .clip
                .frames
                .iter()
                .position(|f| !f.damage_boxes.is_empty() && f.damage_type != Some(2))
                .context("攻击动作缺少普通受击帧")?;
            m.animation.seek_to_frame(normal as i32, 0)?;
            m.animation.advance(0)?;
            assert!(m.invincible_brightness().is_none());
        }
        let frames = &mut Arc::make_mut(&mut m.animation.clip).frames;
        // 只改实例受击属性。首帧使用类型 2，末帧单独检查无受击框的情况。
        frames[0].damage_type = Some(2);
        if index == 11 {
            frames[5].damage_type = None;
            frames[5].damage_boxes.clear();
        }
        for right in [true, false] {
            let mut original_size = None;
            for (frame, rate) in [(0, None), (0, Some([0.6, 1.1])), (5, Some([1.1, 0.6]))] {
                if frame == 5 && index != 11 {
                    continue;
                }
                let m = &mut dungeon.combat.battle.monsters[0];
                m.right = right;
                m.animation.seek_to_frame(frame, 0)?;
                m.animation.advance(0)?;
                assert_eq!(m.animation.frame, Some(frame as usize));
                m.animation.image_rate = rate;
                let scale = m.motion_scale();
                let gray = m.invincible_brightness().context("无敌帧缺少白边")?;
                let mut scene = dungeon.scene(&mut assets, &mut font, &active)?;
                let first = scene.find(&format!("mob-{owner}-{uid}-0"))?.index();
                let body_player = scene.players[first + body].as_ref().unwrap();
                assert_eq!(body_player.state.frame, frame as usize);
                assert_eq!(scene.mirrored_animations.contains(&(first + body)), !right);
                let raw = &body_player.clip.frames[frame as usize];
                assert_eq!(
                    body_player.scaled_visual().scale,
                    rate.unwrap_or_else(|| raw.scale.map(|v| v * scale))
                );
                if frame == 5 {
                    assert!(
                        scene.states[first..first + count]
                            .iter()
                            .any(|s| !s.visible)
                    );
                }
                let expected = reference(
                    &scene,
                    &mut assets,
                    first..first + count,
                    first + body,
                    gray,
                )?;
                let mut actual = Canvas::mobile()?;
                actual.begin_frame();
                actual.clear(0);
                scene.actor_effects[&first].draw(&scene, first, &mut assets, &mut actual)?;
                actual.finish_frame();
                let size = visible_size(&actual);
                assert_eq!(size, visible_size(&expected));
                assert!(
                    actual.pixels == expected.pixels,
                    "MOB {index} right={right} frame={frame} rate={rate:?}"
                );
                if rate.is_none() {
                    original_size = Some(size);
                } else if frame == 0 {
                    assert_ne!(original_size, Some(size));
                }
                // 首层隐藏时仍经 draw_controls 画其余可见层，避免单测直接调用 draw 掩盖漏画。
                if index == 11 && frame == 0 && rate.is_none() {
                    scene.states[first].visible = false;
                    let mut with = Canvas::mobile()?;
                    scene.render_frame(&mut assets, &mut font, &mut with)?;
                    scene.actor_effects.remove(&first).unwrap();
                    let mut without = Canvas::mobile()?;
                    scene.render_frame(&mut assets, &mut font, &mut without)?;
                    assert!(
                        with.pixels != without.pixels,
                        "隐藏首层后其余图层的白边丢失 right={right}"
                    );
                }
            }
        }
        let m = &mut dungeon.combat.battle.monsters[0];
        m.hp = 0;
        assert!(m.invincible_brightness().is_none());
        let scene = dungeon.scene(&mut assets, &mut font, &active)?;
        if let Ok(first) = scene.find(&format!("mob-{owner}-{uid}-0")) {
            assert!(!scene.actor_effects.contains_key(&first.index()));
        }
    }
    Ok(())
}

/// 范哲利斯的同一份原 ANI 连续改变横向 IMAGE RATE。只注入无敌，图像、尺寸与延时均来自 PVF。
#[test]
fn invincible_pvf_image_rate() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut dungeon, _) = super::super::room_fixture_test::setup(&mut assets, 0)?;
    let m = &mut dungeon.combat.battle.monsters[0];
    let path = "monster/newmonsters/gbl/vangelis/animation/attack2.ani";
    let mut clip = assets.game_animation(path)?;
    for frame in &mut Arc::make_mut(&mut clip).frames {
        frame.damage_type = Some(2);
    }
    m.animation = CNRDAnimation::new(clip, 0)?;
    let mut scene = Scene::from_document(
        "vangelis",
        dnf_pvf::ui::Document {
            encoding: "utf-8-bom",
            controls: vec![],
        },
        &mut assets,
    )?;
    scene.enable_wide_preview();
    let id = scene.add_control(
        Control::new(
            "vangelis",
            [320, 340],
            Parameters::Animation { path: path.into() },
        )?,
        &mut assets,
    )?;
    let mut cached = Canvas::mobile()?;
    let output = std::env::var_os("DNF_INVINCIBLE_FRAMES").map(std::path::PathBuf::from);
    let mut sizes = Vec::new();
    let mut now = 0;
    for (index, sx) in [1., 1.9, 2., 1.14].into_iter().enumerate() {
        m.animation.advance(now)?;
        assert_eq!(m.animation.frame, Some(index));
        now += m.animation.clip.frames[index].delay_ms;
        let effect = crate::actor_view::BodyEffects::monster(m, 1, 0).unwrap();
        for mirror in [false, true] {
            scene.sync_game_animation(id, &m.animation, mirror, 1.)?;
            let player = scene.players[id.index()].as_ref().unwrap();
            assert_eq!(player.scaled_visual().scale, [sx, 1.]);
            let expected = reference(
                &scene,
                &mut assets,
                0..1,
                0,
                m.invincible_brightness().unwrap(),
            )?;
            cached.begin_frame();
            cached.clear(0);
            effect.draw(&scene, id.index(), &mut assets, &mut cached)?;
            cached.finish_frame();
            assert!(
                cached.pixels == expected.pixels,
                "frame={index} mirror={mirror}"
            );
            if !mirror {
                sizes.push(visible_size(&cached));
                if let Some(dir) = &output {
                    cached.save(&dir.join(format!("vangelis-{index}.png")))?;
                }
            }
        }
    }
    assert!(sizes.windows(2).all(|pair| pair[0] != pair[1]), "{sizes:?}");
    if let Some(dir) = output {
        std::fs::write(dir.join("vangelis.json"), serde_json::to_vec(&sizes)?)?;
    }
    println!("Vangelis Attack2.ani {sizes:?}");
    Ok(())
}
