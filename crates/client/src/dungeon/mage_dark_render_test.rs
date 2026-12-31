//! 854×480 正式地下城场景。两侧实际人物、地面附层、独立图形、飞行 PTL 和爆炸共用原绘制器。
use super::*;
use dnf_game::jobs::player::PlayerCharacter;

/// 全量和局部重绘逐帧对比。抽走当前攻击物件核对可见性，最后检查已发出粒子也能自行回收。
#[test]
fn mage_elementalist_dark_frames() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("common-skill-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    for facing in [MovementDirection::Left, MovementDirection::Right] {
        for (id, prepare, release, motion, rate, limit, last) in [
            (26, 800, 700, 1, 4, 1000, 8400),
            (31, 200, 10000, 3, 4, 500, 1200),
            (58, 1200, 800, 1, 0, 1500, 6600),
        ] {
            let (mut room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
            let mut pos = active.player.runtime.position();
            pos[0] = room.world.collision_map().columns() as i32 * 8;
            room.world.follow_world([pos[0], pos[1]]);
            let mut p =
                PlayerCharacter::load_job(&assets.pvf, 3, pos.map(|n| n as f32), 2, 0, 60, 1)?;
            p.runtime.network_identity = Some([0x111, active.actor_id]);
            p.runtime.resources.facing = facing;
            p.install_skills(&assets.pvf, &[[id as u8, 1]])?;
            let mut ch = room.view.character.clone();
            ch.job = 3;
            ch.level = 60;
            ch.growth = 1;
            ch.appearance.clear();
            room.view = ActorView::prepare(&mut assets, &mut p, ch)?;
            let cast = |p: &mut PlayerCharacter, arguments| {
                p.receive_state(&StateRequest {
                    state: CharacterState::Casting,
                    arguments,
                    priority: 1,
                    sent: true,
                })
            };
            p.runtime.controlling = false;
            cast(
                &mut p,
                vec![
                    0, 0, id, prepare, release, motion, 4, rate, 1000, 1000, -1, limit,
                ],
            )?;
            active.player = p;
            let mut retained = Canvas::desktop()?;
            let mut visible = std::collections::BTreeSet::new();
            let mut particles = false;
            let start = prepare + limit;
            let mut marks = vec![
                0,
                prepare,
                start - 100,
                start,
                start + 100,
                start + 300,
                start + 500,
                start + last,
            ];
            marks.extend(match id {
                26 => vec![
                    start + 700,
                    start + 900,
                    start + 6200,
                    start + 7500,
                    start + 7520,
                    start + 7640,
                    start + 7780,
                ],
                31 => vec![start + 600, start + 660],
                _ => vec![
                    start + 600,
                    start + 900,
                    start + 4500,
                    start + 4920,
                    start + 5120,
                    start + 5420,
                ],
            });
            for now in (0..=start + last).step_by(20) {
                let p = &mut active.player;
                p.update(now, &Default::default(), None)?;
                if now == start {
                    p.runtime.controlling = true;
                    cast(p, vec![1, limit])?;
                    if id == 31 {
                        let floor = p
                            .objects
                            .effects
                            .iter()
                            .find(|e| e.path.ends_with("sunburstfloor2.ani"))
                            .unwrap();
                        assert!(floor.independent && floor.ground);
                        assert_eq!(floor.right, facing == MovementDirection::Right);
                    }
                }
                if now > start {
                    p.apply_local_notifications()?;
                }
                p.advance_particles(&assets.pvf)?;
                particles |= p.particles.particles.iter().any(|particle| {
                    if let dnf_game::particle_scene::Visual::Animation(path, _) = &particle.visual {
                        path.contains("blackhole")
                    } else {
                        false
                    }
                });
                if !marks.contains(&now) {
                    continue;
                }
                let stage = p
                    .objects
                    .instances
                    .first()
                    .map(|o| o.received_state.unwrap_or(0));
                if id == 26
                    && let Some(o) = p.objects.instances.first()
                {
                    room.world.follow_world([o.position()[0], pos[1]]);
                }
                let mut full = Canvas::desktop()?;
                {
                    let mut scene = room.scene(&mut assets, &mut font, &active)?;
                    retained.begin_frame();
                    scene.render_frame(&mut assets, &mut font, &mut retained)?;
                    retained.finish_frame();
                    scene.render(&mut assets, &mut font, &mut full)?;
                }
                assert!(
                    retained.pixels == full.pixels,
                    "id={id} {facing:?} now={now}"
                );
                // Void1 的 8 是空图，只有 Void2 同帧定位正确才能看见第一帧退场。
                let void_jump = id == 26 && matches!(now - start, 700 | 7500);
                if void_jump {
                    assert!(stage.is_some(), "Void {facing:?} {now}");
                }
                if let Some(stage) = stage
                    && (void_jump || !visible.contains(&stage))
                {
                    let objects = std::mem::take(&mut active.player.objects.instances);
                    let mut baseline = Canvas::desktop()?;
                    room.scene(&mut assets, &mut font, &active)?.render(
                        &mut assets,
                        &mut font,
                        &mut baseline,
                    )?;
                    active.player.objects.instances = objects;
                    if void_jump {
                        assert!(full.pixels != baseline.pixels, "Void {facing:?} {now}");
                    }
                    if full.pixels != baseline.pixels {
                        visible.insert(stage);
                    }
                }
            }
            assert!(!visible.is_empty(), "missing pixels id={id} {facing:?}");
            if id == 58 {
                assert!(particles, "missing BlackHoleExp PTL");
                assert_eq!(visible.into_iter().collect::<Vec<_>>(), vec![2, 3, 4]);
            }
            if id == 31 {
                assert_eq!(active.player.runtime.action.state, CharacterState::Standing);
            }
            assert!(active.player.objects.instances.is_empty(), "id={id}");
            assert!(active.player.objects.effects.is_empty());
            assert!(active.player.particles.particles.is_empty());
            assert_eq!(
                active
                    .player
                    .particles
                    .generator_count_with_objects(&active.player.objects),
                0
            );
            assert!(!active.player.effects.animations.iter().any(|a| a.attached));
        }
    }
    Ok(())
}
