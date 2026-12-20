//! 在实际地图上绘制鬼神附加层、墓碑、卡洛与怖拉修，检查状态切换及边缘裁剪。
use super::*;
use dnf_game::{
    character::input::LogicalKey, input::BindingInputContext, jobs::player::PlayerCharacter,
};

/// 两个朝向分别从施法到消失，逐次对照离屏全图和局部重绘。
#[test]
fn soulbringer_render_skills() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount_swordman()?;
    assets.mount("common-skill-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    for facing in [MovementDirection::Right, MovementDirection::Left] {
        let (mut room, mut active) = meteor_test::setup(&mut assets, 0)?;
        let [x, y] = room.world.ground_position([420, 340]);
        let mut p =
            PlayerCharacter::load_job(&assets.pvf, 0, [x as f32, y as f32, 0.], 0, 0, 60, 2)?;
        p.runtime.network_identity = Some([0x111, 22]);
        p.install_skills(
            &assets.pvf,
            &[
                [5, 8],
                [6, 6],
                [18, 5],
                [30, 1],
                [44, 6],
                [75, 2],
                [82, 1],
                [84, 6],
                [87, 1],
            ],
        )?;
        p.runtime.resources.facing = facing;
        let mut ch = room.view.character.clone();
        ch.growth = 18;
        ch.level = 60;
        room.view = ActorView::prepare(&mut assets, &mut p, ch)?;
        // BlacheSplash.ptl 的 [display effect rate] 仅在第三档非零。
        p.particles.set_effect_rate(2);
        active.player = p;
        let mut air_shots = std::collections::BTreeSet::new();
        let mut bursts = std::collections::BTreeMap::new();
        let mut smoke = false;
        let mut recovery = false;
        let mut recovered_tail = false;
        let mut spread = 0;
        let mut waves = std::collections::BTreeSet::new();
        let mut canvas = Canvas::new(640, 480)?;
        let mut device = BindingInputContext::default();
        let mut now = 0;
        let mut seen = std::collections::BTreeSet::new();
        for (skill, duration) in [
            (30, 2600),
            (5, 3000),
            (44, 4600),
            (82, 8600),
            (18, 1800),
            (84, 2100),
            (75, 2200),
            (87, 12500),
        ] {
            let p = &mut active.player;
            assert_eq!(
                p.runtime.action.state,
                CharacterState::Standing,
                "before skill {skill} at {now}"
            );
            let entries = &mut p.runtime.skill_input.entries;
            let index = entries
                .iter()
                .position(|s| *s == Some(skill))
                .context("missing shortcut")?;
            entries.swap(0, index);
            p.skill_environment.inventory.refresh(false);
            p.skill_environment
                .inventory
                .observe(&dnf_protocol::inventory::Item {
                    slot: 73,
                    id: 3037,
                    additional: 9998,
                    ..Default::default()
                });
            for tick in (0..duration).step_by(20) {
                now += 20;
                let p = &mut active.player;
                let bindings = &mut p.skill_environment.bindings;
                device.primary.set_key(
                    bindings.shortcuts[0],
                    tick == 0 || skill == 5 && tick < 800 || skill == 82 && tick == 4700,
                );
                device.primary.set_key(
                    bindings.keys[&(LogicalKey::Jump as i32)].key,
                    skill == 82 && tick == 2700,
                );
                let airborne = p.runtime.action.state == CharacterState::Jump
                    && p.runtime.action.jump_phase
                        == dnf_game::character::state::JumpPhase::Airborne;
                device.primary.set_key(
                    bindings.keys[&(LogicalKey::Attack as i32)].key,
                    skill == 82 && (tick == 1800 || (airborne && tick < 4500)),
                );
                let held = bindings.sample(&mut device, &mut p.runtime, true);
                p.update(now, &held, Some(room.world.collision_map()))?;
                p.apply_local_notifications()?;
                p.skill_environment.inventory.take_request();
                room.view.advance_career(p, now)?;
                p.advance_particles(&assets.pvf)?;
                // 死亡点由命中回调交付。两种朝向下比较出生、移动、旋转尾层和增益图标。
                if !recovery && let Some(body) = p.objects.instances.iter()
                    .find(|o| o.definition.index == 20054 && !o.dead)
                {
                    p.object_kill(body.local_identity(), body.position(), p.runtime.height);
                    recovery = true;
                }
                for obj in &p.objects.instances {
                    seen.insert(obj.definition.index);
                    if obj.definition.index == 20046 {
                        air_shots.insert(obj.id);
                    }
                    if obj.definition.index == 20054 {
                        for layer in &obj.attached {
                            if let Some(name) = layer.path.rsplit('/').next() {
                                waves.insert(name.to_ascii_lowercase());
                            }
                        }
                    }
                }
                if skill == 87 {
                    for particle in &p.particles.particles {
                        use dnf_game::particle_scene::Visual;
                        let Visual::Animation(path, clock) = &particle.visual else {
                            continue;
                        };
                        let name = path.rsplit('/').next().unwrap().to_ascii_lowercase();
                        if tick == duration - 20 {
                            assert!(!path.to_ascii_lowercase().contains("/blache/"), "{path}");
                        }
                        if particle.motion.spawn.at != now {
                            continue;
                        }
                        match name.as_str() {
                            "swampsplash.ani" => {
                                spread += 1;
                                assert_eq!(particle.motion.position[2], 0.);
                            }
                            "smokeparticle.ani" => smoke = true,
                            "splashparticle.ani" => {
                                let body = p
                                    .objects
                                    .instances
                                    .iter()
                                    .find(|o| o.definition.index == 20054)
                                    .context("missing Blache")?;
                                let frame = body.animation.as_ref().unwrap().frame.unwrap();
                                let [x, _, z] = body.position();
                                let [px, _, pz] = particle.motion.spawn.position;
                                assert!(matches!(frame, 3 | 9));
                                let dx = if (frame == 3) == body.motion.right {
                                    -150
                                } else {
                                    150
                                };
                                assert!((px - (x + dx) as f32).abs() <= 150.);
                                assert_eq!(pz, (z + 200) as f32);
                                assert_eq!(particle.motion.right, body.motion.right);
                                assert_eq!(clock.rotation.fract(), 0.);
                                assert!((0.0..=6.0).contains(&clock.rotation));
                                *bursts.entry(now).or_insert(0) += 1;
                            }
                            _ => {}
                        }
                    }
                }
                // 同一次普通跳跃逐帧保存每发卡洛，以免漏掉落地前误入的地面普攻。
                if tick % 200 != 0
                    && tick != duration - 20
                    && !(skill == 82 && (2700..=3900).contains(&tick))
                {
                    continue;
                }
                if p.effects.flying.iter().any(|(e, a)| e.path.contains("/blache/balltail")
                    && e.animation.rotation != 0. && *a < 255) {
                    recovered_tail = true;
                }
                let offset = if facing == MovementDirection::Left {
                    120
                } else {
                    -120
                };
                // 起手时裁剪边缘，随后让镜头跟随实际创建的沼泽中心。
                let focus = p
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.definition.index == 20053 && tick >= 1200)
                    .map_or(x + offset, |o| o.position()[0]);
                room.world.follow_world([focus, y]);
                let mut scene = room.scene(&mut assets, &mut font, &active)?;
                if skill == 87 {
                    let fx = &active.player.effects;
                    let total = fx.flying_objects.iter().map(|g| g.len()).sum::<usize>();
                    let controls = scene.document().controls.iter().enumerate()
                        .filter(|(_, c)| c.name.starts_with("flying-") && !c.name.starts_with("flying-monster-"))
                        .map(|(i, _)| i).collect::<Vec<_>>();
                    assert_eq!(controls.len(), total);
                    if let Some(group) = fx.flying_objects.first() {
                        assert_eq!(fx.attached_flying().count(), 0);
                        let body = scene.local_body.unwrap().0.index();
                        let head = &fx.flying[group.start].0;
                        let dy = head.position[1] - active.player.runtime.position()[1];
                        if dy != 0 {
                            assert_eq!(controls[0] < body, dy < 0);
                        }
                        assert!(controls.windows(2).all(|pair| pair[1] == pair[0] + 1));
                    }
                }
                let mut full = Canvas::new(640, 480)?;
                scene.render(&mut assets, &mut font, &mut full)?;
                canvas.begin_frame();
                scene.render_frame(&mut assets, &mut font, &mut canvas)?;
                canvas.finish_frame();
                assert!(full.pixels == canvas.pixels, "{skill} {facing:?} {tick}");
                if let Some(dir) = std::env::var_os("DNF_SOULBRINGER_FRAMES") {
                    full.save(
                        &std::path::PathBuf::from(dir)
                            .join(format!("{skill}-{facing:?}-{tick}.png")),
                    )?;
                }
            }
        }
        assert!(air_shots.len() >= 2, "普通跳跃的空中发射记录 {air_shots:?}");
        assert!(recovery && recovered_tail);
        assert_eq!(spread, 9);
        assert!(smoke);
        assert_eq!(bursts.values().copied().collect::<Vec<_>>(), [8, 8]);
        for name in [
            "wave1.ani",
            "wave2.ani",
            "wave3.ani",
            "wave4.ani",
            "wave5.ani",
            "bite.ani",
            "tile.ani",
            "appearlight.ani",
            "smoke.ani",
        ] {
            assert!(waves.contains(name), "{name}");
        }
        for index in [20014, 20015, 20023, 20040, 20045, 20046, 20053, 20054] {
            assert!(seen.contains(&index), "{index} {seen:?}");
        }
    }
    Ok(())
}
