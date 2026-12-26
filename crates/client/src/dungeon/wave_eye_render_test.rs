//! 实际地图、角色装扮、位图和负缩放均通过场景绘制，不需要打开窗口。
use super::*;
use dnf_game::jobs::player::PlayerCharacter;
use std::collections::BTreeSet;

/// 验证两种朝向的起手、范围、变异技、刺轮、终结眼、玻璃破碎及退出层。
#[test]
fn swordman_render_wave_eye() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount_swordman()?;
    let mut font = Font::new(assets.font()?)?;
    for (facing, group) in [
        (MovementDirection::Left, 0),
        (MovementDirection::Right, 8),
        (MovementDirection::Left, 8),
        (MovementDirection::Right, 0),
    ] {
        assets.apply_channel_age("123", group);
        let (mut room, mut active) = meteor_test::setup(&mut assets, 0)?;
        let [x, y] = room.world.ground_position([
            if facing == MovementDirection::Right {
                120
            } else {
                520
            },
            340,
        ]);
        active.player =
            PlayerCharacter::load_job(&assets.pvf, 0, [x as f32, y as f32, 0.], 0, 0, 60, 4)?;
        let p = &mut active.player;
        p.install_skills(&assets.pvf, &[[20, 5], [21, 5], [22, 5], [52, 5], [88, 1]])?;
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 169,
                id: 3037,
                additional: 7,
                ..Default::default()
            });
        p.runtime.resources.facing = facing;
        p.particles.quality = if facing == MovementDirection::Left {
            2
        } else {
            0
        };
        for (n, id) in [52, 88, 20, 21, 22].into_iter().enumerate() {
            let entries = &mut p.runtime.skill_input.entries;
            let from = entries
                .iter()
                .position(|e| e == &Some(id))
                .context("missing shortcut")?;
            entries.swap(n, from);
        }
        room.view = ActorView::prepare(&mut assets, p, room.view.character.clone())?;
        let mut input = dnf_game::input::BindingInputContext::default();
        let mut objects = BTreeSet::new();
        let mut canvas = Canvas::new(640, 480)?;
        for now in (10..=13800).step_by(10) {
            let p = &mut active.player;
            let b = &mut p.skill_environment.bindings;
            for (n, key) in b.shortcuts.iter().enumerate().take(5) {
                input.primary.set_key(
                    *key,
                    [
                        (100, 0),
                        (1100, 1),
                        (3500, 2),
                        (4500, 3),
                        (5500, 4),
                        (8500, 1),
                    ]
                    .contains(&(now, n)),
                );
            }
            let keys = b.sample(&mut input, &mut p.runtime, true);
            p.update(now, &keys, None)?;
            p.apply_local_notifications()?;
            if now == 6800 {
                p.receive_state(&StateRequest {
                    state: CharacterState::NormalAttack,
                    arguments: vec![2],
                    priority: 1,
                    sent: true,
                })?;
            }
            if ![
                1200, 1550, 1700, 2500, 3200, 3650, 4650, 4820, 5600, 5860, 6000, 7000, 7200, 7500,
                8600, 9500, 10700, 11200, 12200, 12310, 12500, 12700, 13800,
            ]
            .contains(&now)
            {
                continue;
            }
            objects.extend(p.objects.instances.iter().map(|o| o.definition.index));
            let mut scene = room.scene(&mut assets, &mut font, &active)?;
            if group == 8 && facing == MovementDirection::Left && matches!(now, 3200 | 11200 | 12200) {
                super::super::wide_effects_test::wave_eye(&scene, &mut assets, &mut font, now)?;
            }
            let screens = scene
                .document()
                .controls
                .iter()
                .filter(|c| c.name.starts_with("map-skill-layer-"))
                .count();
            if now == 3200 {
                assert_eq!(screens, 2);
                let radii = active
                    .player
                    .effects
                    .animations
                    .iter()
                    .filter(|a| a.attached && a.animation.flip_type == Some(3));
                assert_eq!(
                    radii
                        .filter(|a| (a.scale - 350. / 248.).abs() < 1e-5)
                        .count(),
                    2
                );
            }
            if now == 11200 {
                let eyes = active
                    .player
                    .objects
                    .instances
                    .iter()
                    .flat_map(|o| o.wave_eye_layers());
                let tn = eyes
                    .filter(|e| e.path.to_ascii_lowercase().contains("finisheyetn"))
                    .count();
                assert_eq!(tn, if group == 8 { 48 } else { 0 });
                assert!(
                    scene
                        .document()
                        .controls
                        .iter()
                        .filter(|c| c.name.starts_with("wave-eye-"))
                        .count()
                        >= 48
                );
            }
            if now == 13800 {
                assert_eq!(screens, 0);
            }
            let mut full = Canvas::new(640, 480)?;
            scene.render(&mut assets, &mut font, &mut full)?;
            canvas.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut canvas)?;
            canvas.finish_frame();
            assert!(canvas.pixels == full.pixels, "{facing:?} {now}");
            if now == 11200 && group == 8 {
                let slots = scene
                    .document()
                    .controls
                    .iter()
                    .enumerate()
                    .filter_map(|(i, c)| {
                        c.strings
                            .iter()
                            .any(|s| s.to_ascii_lowercase().contains("finisheyetn"))
                            .then_some(i)
                    })
                    .collect::<Vec<_>>();
                assert_eq!(slots.len(), 48);
                for i in slots {
                    scene.states[i].visible = false;
                }
                let mut hidden = Canvas::new(640, 480)?;
                scene.render(&mut assets, &mut font, &mut hidden)?;
                assert!(hidden.pixels != full.pixels, "TN eye was invisible");
            }
        }
        assert_eq!(objects, BTreeSet::from([20055, 20056, 20057, 20058]));
    }
    Ok(())
}
