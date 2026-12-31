//! 用同一张地下城地图的真实角色入口检查两类波动阵。
use super::*;
use dnf_game::{
    action::{Candidate, Key, Kind},
    input::BindingInputContext,
    jobs::player::PlayerCharacter,
    passive_object::HoldTarget,
};
/// 逐次经过技能准备、命中、拘束、爆炸和退场，双向比较全图及局部重绘。
#[test]
fn wave_area_render() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount_swordman()?;
    let mut font = Font::new(assets.font()?)?;
    for facing in [MovementDirection::Right, MovementDirection::Left] {
        for present in [false, true] {
            let right = facing == MovementDirection::Right;
            let (mut room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
            let [x, y] = room.world.ground_position([420, 340]);
            let mut p =
                PlayerCharacter::load_job(&assets.pvf, 0, [x as f32, y as f32, 0.], 0, 0, 60, 4)?;
            let owner = [0x111, 11];
            let foe = [0x111, 22];
            p.runtime.network_identity = Some(owner);
            p.install_skills(&assets.pvf, &[[47, 1], [57, 1], [74, 1]])?;
            p.runtime.resources.facing = facing;
            let me = Candidate {
                key: Key::Character(owner),
                network: Some(owner),
                kind: Kind::Character(0),
                team: Some(0),
                position: [x, y, 0],
                right,
                level: 60,
                hp: Some(1000),
                max: Some(1000),
                mp: None,
                alive: true,
                confused: false,
                master: None,
                ai_target: None,
                attack: None,
                velocity: None,
            };
            let victim = Candidate {
                key: Key::Character(foe),
                network: Some(foe),
                kind: Kind::Character(1),
                team: Some(1),
                position: [x + if right { 125 } else { -125 }, y, 0],
                ..me
            };
            p.objects
                .install_scene(owner, false, std::sync::Arc::from([me]));
            let mut ch = room.view.character.clone();
            ch.growth = 4;
            ch.level = 60;
            room.view = ActorView::prepare(&mut assets, &mut p, ch)?;
            active.player = p;
            let mut canvas = Canvas::mobile()?;
            let mut input = BindingInputContext::default();
            let mut now = 0;
            let mut seen = std::collections::BTreeSet::new();
            let mut circles = false;
            let mut target = PlayerCharacter::load_job(
                &assets.pvf,
                0,
                victim.position.map(|n| n as f32),
                0,
                0,
                60,
                4,
            )?;
            target.runtime.network_identity = Some(foe);
            target.runtime.controlling = true;
            target.runtime.resources.facing = facing.opposite();
            let mut ch = room.view.character.clone();
            ch.slot = foe[1];
            ch.growth = 0;
            // 对端必须进副本对象表，由 scene_with_layers 一起按脚底 Y 排序，不能画完电球再补角色。
            if present {
                let data = dnf_protocol::player::PlayerData {
                    details: vec![room_fixture_test::swordman_details(&assets, foe[1], 60)?],
                    ..Default::default()
                };
                room.install_remote(&mut assets, foe[1], 1, &[(foe[1], ch)].into(), &data, 0)?;
                let member = &mut room.others[0];
                member.view =
                    ActorView::prepare(&mut assets, &mut target, member.view.character.clone())?;
                std::mem::swap(&mut member.active.player, &mut target);
            }
            let mut ordered = false;
            let mut inactive = target;
            let hp = inactive.runtime.hp.value;
            let mut smash = false;
            let mut stuck = -1;
            let mut clock: fn() -> u32 = || 0;
            let mut hits = 0;
            for (skill, duration) in [(57, 4300), (47, 1600), (74, 8500)] {
                if !present && skill != 57 {
                    continue;
                }
                let p = &mut active.player;
                p.skill_environment.inventory.refresh(false);
                p.skill_environment
                    .inventory
                    .observe(&dnf_protocol::inventory::Item {
                        id: 3037,
                        slot: 169,
                        additional: 8,
                        ..Default::default()
                    });
                let entries = &mut p.runtime.skill_input.entries;
                let slot = entries
                    .iter()
                    .position(|s| *s == Some(skill))
                    .context("missing shortcut")?;
                entries.swap(0, slot);
                for tick in (0..duration).step_by(20) {
                    now += 20;
                    let target = if present {
                        &mut room.others[0].active.player
                    } else {
                        &mut inactive
                    };
                    let p = &mut active.player;
                    if present {
                        target.update(
                            now,
                            &Default::default(),
                            Some(room.world.collision_map()),
                        )?;
                        target.apply_local_notifications()?;
                        let foe_body = HoldTarget::character(&target.runtime);
                        p.objects.hold_targets = foe_body.into_iter().collect();
                        p.objects.install_scene(
                            owner,
                            false,
                            std::sync::Arc::from([
                                me,
                                Candidate {
                                    position: target.runtime.position(),
                                    ..victim
                                },
                            ]),
                        );
                    }
                    input
                        .primary
                        .set_key(p.skill_environment.bindings.shortcuts[0], tick == 0);
                    let keys =
                        p.skill_environment
                            .bindings
                            .sample(&mut input, &mut p.runtime, true);
                    p.update(now, &keys, Some(room.world.collision_map()))?;
                    p.apply_local_notifications()?;
                    p.skill_environment.inventory.take_request();
                    p.advance_particles(&assets.pvf)?;
                    smash |= p.runtime.action.state == CharacterState::JobSpecific(31)
                        && p.runtime
                            .resources
                            .current_motion()
                            .is_some_and(|(m, _)| m.index == 13);
                    let hold = p.wave_hold(foe);
                    if present {
                        if target
                            .runtime
                            .update_object_hold(hold.is_some(), false, None)
                        {
                            target.apply_local_notifications()?;
                        }
                        target.runtime.apply_forced_position(
                            hold.flatten(),
                            room.world.collision_map(),
                            &[],
                        )?;
                    } else {
                        assert!(p.objects.instances.is_empty() && hold.is_none());
                        assert!(p.wave_visuals().next().is_none());
                    }
                    let mut objects = std::mem::take(&mut p.objects.instances);
                    for o in &mut objects {
                        seen.insert(o.definition.index);
                        if o.shock_contact(foe, victim.position, 100).is_some() {
                            let packet = crate::actor_hit::attempt_player_hit(
                                p,
                                target,
                                Some(o),
                                None,
                                [0, 1],
                                crate::actor_hit::HitTiming {
                                    last_hit: None,
                                    last_stuck: &mut stuck,
                                    clock: &mut clock,
                                },
                            )?;
                            if let Some(hit) = packet {
                                assert_eq!(hit.target, foe);
                                hits += 1;
                            }
                        }
                    }
                    p.objects.instances = objects;
                    circles |= p
                        .effects
                        .animations
                        .iter()
                        .any(|a| a.ground && a.attached && a.animation.flip_type == Some(3));
                    if tick % 240 != 0 && tick != duration - 20 {
                        continue;
                    }
                    let dx = if tick > 1400 {
                        if right { -160 } else { 160 }
                    } else {
                        0
                    };
                    room.world.follow_world([x + dx, y]);
                    let mut scene = room.scene(&mut assets, &mut font, &active)?;
                    if present {
                        for object in active
                            .player
                            .objects
                            .instances
                            .iter()
                            .filter(|o| o.definition.index == 20021)
                        {
                            let actor = &room.others[0];
                            assert_eq!(
                                object.position()[1],
                                actor.active.player.runtime.position()[1] + 1
                            );
                            let prefix = format!("appearance-{}-", actor.view.character.slot);
                            let last = scene
                                .document()
                                .controls
                                .iter()
                                .rposition(|c| c.name.starts_with(&prefix))
                                .context("missing wave target")?;
                            let ball = scene.find(&format!(
                                "action-test-object-{}-{}-0",
                                room.view.character.slot, object.id
                            ))?;
                            assert!(
                                last < ball.index(),
                                "20021 must cover the target at {tick} {facing:?}"
                            );
                            ordered = true;
                        }
                    }
                    let mut full = Canvas::mobile()?;
                    scene.render(&mut assets, &mut font, &mut full)?;
                    canvas.begin_frame();
                    scene.render_frame(&mut assets, &mut font, &mut canvas)?;
                    canvas.finish_frame();
                    assert!(canvas.pixels == full.pixels, "{skill} {tick} {facing:?}");
                    if let Some(dir) = std::env::var_os("DNF_WAVE_AREA_FRAMES") {
                        let sample = if present { "target" } else { "empty" };
                        full.save(
                            &std::path::PathBuf::from(dir)
                                .join(format!("{skill}-{sample}-{tick}-{facing:?}.png")),
                        )?;
                    }
                }
            }
            assert!(smash);
            if present {
                assert_eq!(seen, std::collections::BTreeSet::from([20021, 20038]));
                assert_eq!(hits, 6);
                assert!(circles && ordered);
            } else {
                assert!(seen.is_empty());
                assert_eq!(hits, 0);
                assert_eq!(inactive.runtime.hp.value, hp);
            }
            assert!(active.player.objects.instances.is_empty());
        }
    }
    Ok(())
}
