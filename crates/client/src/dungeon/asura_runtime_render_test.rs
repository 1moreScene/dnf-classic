//! 真实房间内使用快捷键再现蓄满、获得刻印、施放杀意波动、受击和发射。
use super::*;
use dnf_game::{
    combat::character_hit::{DefenseHit, HitCharacter},
    jobs::player::PlayerCharacter,
};

/// 比较局部与完整绘制，额外以同一帧去掉通道调制作为基准，防止角色变成纯色剪影。
#[test]
fn swordman_render_asura_runtime() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("common-skill-resources.json")?;
    assets.mount_swordman()?;
    let mut font = Font::new(assets.font()?)?;
    for facing in [MovementDirection::Left, MovementDirection::Right] {
        let (mut room, mut active) = meteor_test::setup(&mut assets, 0)?;
        let [x, y] = room.world.ground_position([420, 340]);
        active.player =
            PlayerCharacter::load_job(&assets.pvf, 0, [x as f32, y as f32, 0.], 0, 0, 60, 4)?;
        let p = &mut active.player;
        p.install_skills(
            &assets.pvf,
            &[[50, 1], [51, 1], [47, 1], [52, 3], [53, 5], [2, 1]],
        )?;
        let slots = &mut p.runtime.skill_input.entries;
        for (i, id) in [50, 47, 52, 2].into_iter().enumerate() {
            let j = slots.iter().position(|e| *e == Some(id)).unwrap();
            slots.swap(i, j);
        }
        room.view = ActorView::prepare(&mut assets, p, room.view.character.clone())?;
        p.runtime.resources.facing = facing;
        let mut input = dnf_game::input::BindingInputContext::default();
        let mut canvas = Canvas::new(640, 480)?;
        let (mut bright, mut dim, mut marks, mut layers, mut bead) =
            (false, false, false, false, false);
        for now in (10..=6800).step_by(10) {
            let p = &mut active.player;
            for (i, down) in [now < 1800, now == 2600, now == 3800, now == 5000]
                .into_iter()
                .enumerate()
            {
                input
                    .primary
                    .set_key(p.skill_environment.bindings.shortcuts[i], down);
            }
            let keys = p
                .skill_environment
                .bindings
                .sample(&mut input, &mut p.runtime, true);
            p.update(now, &keys, None)?;
            p.apply_local_notifications()?;
            if now == 4450 {
                p.before_defense(DefenseHit {
                    attack: &dnf_game::attack::AttackInfo {
                        damage: 50.,
                        damage_reaction: 1,
                        ..Default::default()
                    },
                    direction: MovementDirection::Right,
                    contact: dnf_game::collision::CollisionBox::from_bounds([0, 0, 25, 20, 10, 30]),
                    stuck: false,
                    seed: None,
                    attacker_flags: 0x211,
                })?;
                p.after_defense([0x211, 1])?;
            }
            p.advance_particles(&assets.pvf)?;
            let color = p.effects.motion_color;
            let white = !bright && color == Some([255; 4]);
            let tint = !dim && color == Some([255, 220, 220, 255]);
            let flight = p
                .objects
                .instances
                .iter()
                .any(|o| o.definition.index == 20032);
            if !(white
                || tint
                || flight && !bead
                || matches!(
                    now,
                    110 | 850
                        | 1800
                        | 2450
                        | 2700
                        | 3200
                        | 3600
                        | 4000
                        | 4420
                        | 4500
                        | 4750
                        | 5020
                        | 5200
                        | 5600
                        | 6050
                        | 6800
                ))
            {
                continue;
            }
            marks |= p
                .effects
                .status_layers
                .iter()
                .any(|e| e.path.contains("wavemark/addmark"));
            layers |= p
                .effects
                .status_layers
                .iter()
                .filter(|e| e.path.contains("mindflash"))
                .count()
                == 2;
            bead |= flight;
            room.world.follow_world([x, y]);
            let mut scene = room.scene(&mut assets, &mut font, &active)?;
            let mut full = Canvas::new(640, 480)?;
            scene.render(&mut assets, &mut font, &mut full)?;
            canvas.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut canvas)?;
            canvas.finish_frame();
            assert!(
                full.pixels == canvas.pixels,
                "partial redraw {now} {facing:?}"
            );
            if let Some(dir) = std::env::var_os("DNF_ASURA_FRAMES") {
                let phase = if white { "full" } else if tint { "tint" } else { "frame" };
                full.save(
                    &std::path::PathBuf::from(dir).join(format!("{phase}-{now}-{facing:?}.png")),
                )?;
            }
            if white || tint {
                if tint {
                    assert!(
                        scene
                            .states
                            .iter()
                            .any(|s| s.animation_rgb == Some([None, Some(220), Some(220)])
                                && s.animation_color.is_none())
                    );
                }
                active.player.effects.motion_color = None;
                let mut before = room.scene(&mut assets, &mut font, &active)?;
                let mut baseline = Canvas::new(640, 480)?;
                before.render(&mut assets, &mut font, &mut baseline)?;
                assert_eq!(full.pixels == baseline.pixels, white, "texture tint {now}");
                active.player.effects.motion_color = color;
                bright |= white;
                dim |= tint;
            }
        }
        assert_eq!([bright, dim, marks, layers, bead], [true; 5], "{facing:?}");
    }
    Ok(())
}

/// 洛兰切换杀意波动，性能采样时再验证堕落的盗贼首房内八个目标的实际扣血和绘制。
#[test]
fn asura_runtime_aura_cost() -> Result<()> {
    use std::time::Instant;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("common-skill-resources.json")?;
    assets.mount_swordman()?;
    let mut font = Font::new(assets.font()?)?;
    let measure = std::env::var_os("DNF_AURA_PROFILE").is_some();
    assets.options.game.0[3] = 2;
    for tick in (0..=21_000).step_by(8) {
        assets.effect_monitor.update(2, || tick, || tick);
    }
    let cases = [(false, 1), (true, 1), (false, 8), (true, 8)];
    for (enabled, targets, dungeon) in cases.into_iter()
        .map(|(on, n)| (on, n, meteor_test::LORIEN))
        .chain(measure.then_some((true, 8, meteor_test::ASTRAY_THIEF)))
    {
        let (mut room, mut active) = meteor_test::setup_monsters(&mut assets, 0, targets, dungeon)?;
        let [x, y, _] = room.combat.battle.monsters[0].position();
        let x = x - 55;
        let initial_hp = room.combat.battle.monsters.iter().map(|m| m.hp).collect::<Vec<_>>();
        let mut audio = crate::audio::SceneAudio::default();
        let mut ui = crate::game_ui::GameUi::default();
        let mut player = PlayerCharacter::load_job(&assets.pvf, 0, [x as f32, y as f32, 0.], 0, 0, 60, 4)?;
        player.runtime.network_identity = Some([0x111, active.actor_id]);
        player.runtime.controlling = true;
        player.install_skills(&assets.pvf, &[[52, 10]])?;
        room.view = ActorView::prepare(&mut assets, &mut player, room.view.character.clone())?;
        player.particles.set_effect_rate(2);
        active.player = player;
        room.world.follow_world([x, y]);
        let mut canvas = Canvas::new(640, 480)?;
        let mut samples = Vec::new();
        let step = if measure { 8 } else { 20 };
        let end = if measure { 5000 } else { 3000 };
        for now in (step..=end).step_by(step as usize) {
            let start = Instant::now();
            let p = &mut active.player;
            if enabled && now == step {
                p.receive_state(&StateRequest {
                    state: CharacterState::Buff,
                    arguments: vec![52],
                    priority: 1,
                    sent: true,
                })?;
            }
            // 仅隔离怪物对测试者的攻击，不让测试者在取样期间退出战斗。
            p.runtime.damage_box_enabled = false;
            room.update(&mut assets, &mut active, now, now as u64, false, &mut audio, &mut ui)?;
            audio.actor(u32::from(active.actor_id), &mut active.player);
            drop(audio.drain());
            let simulated = start.elapsed().as_micros();
            let count = active.player.particles.particles.len();
            if now < 1000 || (!measure && now % 200 != 0) {
                continue;
            }
            let setup = Instant::now();
            let mut scene = room.scene(&mut assets, &mut font, &active)?;
            let built = setup.elapsed().as_micros();
            let draw = Instant::now();
            canvas.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut canvas)?;
            canvas.finish_frame();
            let rendered = draw.elapsed().as_micros();
            if now % 1000 == 0 {
                let mut full = Canvas::new(640,480)?;
                scene.render(&mut assets, &mut font, &mut full)?;
                assert!(full.pixels == canvas.pixels, "aura redraw {enabled} {now}");
            }
            samples.push([simulated, built, rendered, count as u128, canvas.frame_damage[1] as u128]);
        }
        let mut median = [0; 5];
        for (i, value) in median.iter_mut().enumerate() {
            samples.sort_unstable_by_key(|v| v[i]);
            *value = samples[samples.len() / 2][i];
        }
        eprintln!("map={} aura={enabled} targets={targets} update/prepare/draw(us)/particles/dirty={median:?}", room.world.map_path);
        samples.sort_unstable_by_key(|v| v[0]+v[1]+v[2]);
        eprintln!("p95={:?} max={:?}", samples[samples.len()*95/100], samples.last());
        if enabled {
            assert!(active.player.has_auras(), "aura ended, hp={} mp={} state={:?}",
                active.player.runtime.hp.value, active.player.usage.mp.value, active.player.runtime.action.state);
            assert!(median[3] > 0);
            let affected = room.combat.battle.monsters.iter().zip(&initial_hp)
                .filter(|(m, hp)| m.hp < **hp).count();
            assert_eq!(affected, targets as usize, "hp={initial_hp:?} pos={:?} enemy={:?}",
                active.player.runtime.position(), room.combat.battle.monsters[0].position());
        }
    }
    Ok(())
}
