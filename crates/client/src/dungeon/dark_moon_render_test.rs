//! 暗月降临的实景头顶动画。直接用原图包的 1、0 号图像验证客户端的图层提交。
use super::*;
use crate::canvas::SpriteStyle;
use dnf_game::{
    action::{Candidate, Key, Kind},
    jobs::player::PlayerCharacter,
};
use dnf_protocol::party::Party;
use std::sync::Arc;

const ICON: &str = "Common/CommonEffect/BuffIcon.img";

/// 只保留现场已同步的两层，独立按指定 IMG 索引合成，检查图像替换、裁剪与透明度。
fn check_pixels(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    layers: &[usize],
    alpha: u8,
    clipped_x: i32,
) -> Result<()> {
    for state in &mut scene.states {
        state.visible = false;
    }
    let icon = assets.sprite(ICON, 1)?;
    let glow = assets.sprite(ICON, 0)?;
    assert_eq!((icon.width, icon.height, icon.trim), (23, 32, [19, 14]));
    let mut partial = Canvas::mobile()?;
    for x in [320, clipped_x] {
        let mut reference = Canvas::mobile()?;
        let at = [x, 240];
        let rgba = [255, 255, 255, alpha];
        for &i in layers {
            let id = scene.id(i)?;
            scene.set_visible(id, false)?;
            scene.set_position(id, at)?;
        }
        scene.render(assets, font, &mut reference)?;
        let at = [x + reference.ime_origin_x(), at[1]];
        reference.sprite_anchored(
            &icon,
            at,
            [-30, -30],
            SpriteStyle {
                rgba,
                ..Default::default()
            },
        );
        reference.sprite_anchored(
            &glow,
            at,
            [-30, -30],
            SpriteStyle {
                rgba,
                effect: 2,
                ..Default::default()
            },
        );
        for &i in layers {
            scene.set_visible(scene.id(i)?, true)?;
        }
        partial.begin_frame();
        scene.render_frame(assets, font, &mut partial)?;
        partial.finish_frame();
        assert!(
            reference.pixels == partial.pixels,
            "图标像素不一致 x={x} alpha={alpha}"
        );
        assert!(partial.pixels.iter().any(|&p| p != partial.pixels[0]));
    }
    Ok(())
}

/// 实际快捷键和 1A 选中施法者及洛兰怪物。怪物由另一席控制，保持双方原位以便比较投影。
#[test]
fn dark_moon_icons() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount_swordman()?;
    assets.mount("common-skill-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    for facing in [MovementDirection::Right, MovementDirection::Left] {
        let (mut room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
        let owner = [0x111, active.actor_id];
        room.combat.battle.install_control(
            owner[1],
            Some(Party {
                id: 1,
                title: 0,
                capacity: 4,
                leader: 0,
                members: [Some(11), Some(owner[1]), None, None],
            }),
            0,
        );
        let enemy = room.combat.battle.monsters[0]
            .object_candidate()
            .context("缺少洛兰怪物")?;
        let [x, y, _] = enemy.position;
        let mut p = PlayerCharacter::load_job(
            &assets.pvf,
            0,
            [(x - 120) as f32, y as f32, 0.],
            0,
            0,
            60,
            2,
        )?;
        p.runtime.network_identity = Some(owner);
        p.runtime.resources.facing = facing;
        p.install_skills(&assets.pvf, &[[30, 3]])?;
        let entries = &mut p.runtime.skill_input.entries;
        let i = entries
            .iter()
            .position(|s| *s == Some(30))
            .context("缺少暗月快捷键")?;
        entries.swap(0, i);
        let me = Candidate {
            key: Key::Character(owner),
            network: Some(owner),
            kind: Kind::Character(0),
            team: Some(0),
            position: p.runtime.position(),
            ..enemy
        };
        p.objects
            .install_scene(owner, false, Arc::from([me, enemy]));
        let mut ch = room.view.character.clone();
        ch.growth = 18;
        ch.level = 60;
        room.view = ActorView::prepare(&mut assets, &mut p, ch)?;
        room.world.follow_world([x - 60, y]);
        active.player = p;
        let mut input = BindingInputContext::default();
        let mut canvas = Canvas::mobile()?;
        let mut released = None;
        let mut checked = vec![];
        for now in (10..=11000).step_by(10) {
            let p = &mut active.player;
            let b = &mut p.skill_environment.bindings;
            input.primary.set_key(b.shortcuts[0], now == 10);
            let keys = b.sample(&mut input, &mut p.runtime, true);
            p.update(now, &keys, None)?;
            p.apply_local_notifications()?;
            if p.runtime.common_skills.has_area_changes() {
                assert!(released.replace(now).is_none());
                room.combat
                    .battle
                    .deliver_area_changes(std::iter::once(&mut *p))?;
            }
            let Some(start) = released else { continue };
            let age = now - start;
            if !matches!(age, 0 | 400 | 1000 | 8800 | 9100 | 10000) {
                continue;
            }
            checked.push(age);
            room.combat
                .battle
                .update(p, room.world.collision_map(), now, &[])?;
            let m = &room.combat.battle.monsters[0];
            let targets = [
                ("common-skill-", p.runtime.position(), p.runtime.height),
                ("mob-buff-", m.position(), m.hit_height()),
            ];
            let mut scene = room.scene(&mut assets, &mut font, &active)?;
            let mut full = Canvas::mobile()?;
            scene.render(&mut assets, &mut font, &mut full)?;
            canvas.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut canvas)?;
            canvas.finish_frame();
            assert!(full.pixels == canvas.pixels, "重绘不一致 {age} {facing:?}");
            if age == 400 {
                // 保留全部实景遮挡，仅把一个目标换成此前误用的第 6 帧，差异必须出现在该目标头顶。
                for (prefix, mut base, height) in targets {
                    base[2] += height + 30;
                    let [cx, cy] = room.world.screen_position(base, Layer::Normal);
                    let i = scene
                        .document()
                        .controls
                        .iter()
                        .position(|c| c.name.starts_with(prefix))
                        .context("缺少头顶图标")?;
                    let previous = scene.players[i]
                        .as_mut()
                        .unwrap()
                        .image_override
                        .replace((ICON.into(), 6));
                    let mut wrong = Canvas::mobile()?;
                    scene.render(&mut assets, &mut font, &mut wrong)?;
                    scene.players[i].as_mut().unwrap().image_override = previous;
                    let mut changed = 0;
                    for (n, (a, b)) in full.pixels.iter().zip(&wrong.pixels).enumerate() {
                        if a != b {
                            assert!(((n % full.width) as i32 - full.ime_origin_x() - cx).abs() <= 30);
                            assert!(((n / full.width) as i32 - cy).abs() <= 30);
                            changed += 1;
                        }
                    }
                    assert!(changed > 0, "实景中未绘制 {prefix} 主图");
                }
            }
            for (prefix, mut base, height) in targets {
                base[2] += height + 30;
                let anchor = room.world.screen_position(base, Layer::Normal);
                let layers = scene
                    .document()
                    .controls
                    .iter()
                    .enumerate()
                    .filter_map(|(i, c)| c.name.starts_with(prefix).then_some(i))
                    .collect::<Vec<_>>();
                let count = match age {
                    0 => 3,
                    1000 | 10000 => 0,
                    _ => 2,
                };
                assert_eq!(layers.len(), count, "{prefix} {age}");
                for (n, &i) in layers.iter().enumerate() {
                    assert_eq!(scene.states[i].position, anchor);
                    let layer = scene.players[i].as_ref().unwrap();
                    let (path, index) = layer.visual().image.context("头顶动画缺图像")?;
                    let expected = [
                        (ICON, 1),
                        (ICON, 0),
                        ("Common/CommonEffect/SelfBuff.img", 23),
                    ];
                    assert_eq!((path.as_str(), index), expected[n]);
                    assert_eq!(layer.image_override.is_some(), n == 0);
                }
                if count == 2 {
                    let alpha = match age {
                        8800 => 50,
                        9100 => 128,
                        _ => 255,
                    };
                    let view = scene.screen_view();
                    let edge = if facing == MovementDirection::Right {
                        view.left + view.width - 1
                    } else {
                        view.left
                    };
                    check_pixels(&mut scene, &mut assets, &mut font, &layers, alpha, edge)?;
                }
            }
        }
        assert_eq!(checked, [0, 400, 1000, 8800, 9100, 10000]);
    }
    Ok(())
}
