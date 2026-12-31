//! 以技能键、两次方向键和同一组对端通知检查鬼影步的主体、穿戴层及前后景。
use super::*;
use dnf_game::{
    character::input::LogicalKey, input::BindingInputContext, jobs::player::PlayerCharacter,
};

/// 检查两次起跑、普通退出和鬼影闪中断，验证两端层时钟，按两个朝向比较局部与完整重绘。
#[test]
fn soulbringer_ghost_step_render() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount_swordman()?;
    assets.mount("common-skill-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    for facing in [MovementDirection::Right, MovementDirection::Left] {
        let (mut room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
        let [x, y] = room.world.ground_position([320, 340]);
        let make = || -> Result<PlayerCharacter> {
            let mut p =
                PlayerCharacter::load_job(&assets.pvf, 0, [x as f32, y as f32, 0.], 0, 0, 60, 2)?;
            p.runtime.network_identity = Some([0x111, 22]);
            p.install_skills(&assets.pvf, &[[18, 1], [60, 1]])?;
            p.runtime.resources.facing = facing;
            for (slot, id) in [18, 60].into_iter().enumerate() {
                let entries = &mut p.runtime.skill_input.entries;
                let key = entries
                    .iter()
                    .position(|v| *v == Some(id))
                    .context("missing shortcut")?;
                entries.swap(slot, key);
            }
            p.skill_environment
                .inventory
                .observe(&dnf_protocol::inventory::Item {
                    slot: 73,
                    id: 3037,
                    additional: 10,
                    ..Default::default()
                });
            Ok(p)
        };
        let mut peer = make()?;
        peer.runtime.controlling = false;
        peer.objects
            .install_scene([0x111, 22], true, Default::default());
        active.player = make()?;
        let mut ch = room.view.character.clone();
        ch.growth = 18;
        ch.level = 60;
        let prefix = format!("appearance-{}-{}-", ch.slot, ch.name);
        room.view = ActorView::prepare(&mut assets, &mut active.player, ch)?;
        let mut canvas = Canvas::mobile()?;
        let mut device = BindingInputContext::default();
        let mut entered = None;
        let mut checks = [false; 8];
        let mut moved = None;
        let mut exited = None;
        let key = if facing == MovementDirection::Left {
            LogicalKey::Left
        } else {
            LogicalKey::Right
        };
        for now in (10..=5300).step_by(10) {
            let p = &mut active.player;
            let b = &mut p.skill_environment.bindings;
            device.primary.set_key(b.shortcuts[0], now == 10);
            device.primary.set_key(b.shortcuts[1], now == 4050);
            device.primary.set_key(
                b.keys[&(key as i32)].key,
                matches!(now, 1800 | 1820..=3180 | 3600 | 3620..=4050),
            );
            let held = b.sample(&mut device, &mut p.runtime, true);
            p.update(now, &held, Some(room.world.collision_map()))?;
            peer.update(now, &Default::default(), Some(room.world.collision_map()))?;
            let req = p.runtime.pending_request().cloned();
            let previous = p.runtime.position();
            let peer_previous = peer.runtime.position();
            p.apply_local_notifications()?;
            if let Some(req) = req {
                use dnf_protocol::peer::{ObjectMessage, SetStatePacket};
                let packet = SetStatePacket {
                    network_id: 0x111,
                    object_id: 22,
                    state: req.state.native_code().try_into()?,
                    arguments: req.arguments.clone(),
                };
                assert!(peer.receive_object(
                    ObjectMessage::State(packet),
                    0,
                    room.world.collision_map(),
                    &mut None
                )?);
                if now > 4050 && req.arguments == [1] {
                    let dust = p
                        .objects
                        .effects
                        .iter()
                        .find(|e| e.path.ends_with("/ghoststepslash/dust.ani"))
                        .unwrap();
                    assert_eq!(dust.position, previous);
                    assert!(dust.independent);
                    // 连续两次起跑可能已经贴墙，从各端自己的出发点逐格核对可达距离。
                    for (side, start) in [(&*p, previous), (&peer, peer_previous)] {
                        let mut foot = side.runtime.collision_footprint();
                        foot.position = start;
                        let delta = if side.runtime.resources.facing == MovementDirection::Right {
                            1
                        } else {
                            -1
                        };
                        let mut last = start[0];
                        for _ in 0..300 {
                            foot.position[0] += delta;
                            if !room.world.collision_map().can_place_character(
                                &foot,
                                side.runtime.floating_height,
                                &[],
                            ) {
                                break;
                            }
                            last = foot.position[0];
                        }
                        assert_eq!(side.runtime.position()[0], last);
                    }
                    assert!(
                        peer.objects
                            .effects
                            .iter()
                            .any(|e| e.independent && e.path == dust.path)
                    );
                    assert!(
                        p.effects
                            .animations
                            .iter()
                            .any(|e| e.attached && e.path.ends_with("/ghoststepslash/move.ani"))
                    );
                    moved = Some(now);
                } else if moved.is_some() && req.arguments.is_empty() {
                    exited.get_or_insert(now);
                }
            }
            let alpha = p.runtime.common_skills.protection_alpha();
            assert_eq!(
                alpha,
                peer.runtime.common_skills.protection_alpha(),
                "peer {now}"
            );
            for side in [&mut *p, &mut peer] {
                let response = side.defense_response(1)?;
                if alpha.is_some() {
                    assert_eq!((response.kind, response.damage_percent), (3, 0));
                    // 单独的鬼影步免疫由原主体重绘和鬼影层表现，不再叠一套通用白边。
                    assert!(side.runtime.invincible_brightness().is_none(), "ghost step {now}");
                    assert_eq!(
                        side.runtime.hit_damage_type(),
                        side.runtime.resources.motions.damage_type()
                    );
                }
            }
            assert_eq!(
                p.effects.body_pass, peer.effects.body_pass,
                "peer redraw {now}"
            );
            let layers = |p: &PlayerCharacter| {
                p.effects
                    .animations
                    .iter()
                    .filter(|e| e.attached && e.path.contains("/ghoststep/"))
                    .map(|e| (e.path.clone(), (e.layer, e.alpha, e.animation.frame)))
                    .collect::<std::collections::BTreeMap<_, _>>()
            };
            let fx = layers(p);
            assert_eq!(fx, layers(&peer), "peer layers {now}");
            let layer = |name: &str| {
                fx.get(&format!(
                    "character/swordman/effect/animation/ghoststep/{name}.ani"
                ))
            };
            if alpha.is_some() {
                entered.get_or_insert(now);
            }
            let elapsed = now - entered.unwrap_or(now + 1);
            let flash = p.effects.body_pass.map(|(_, rgba)| rgba[3]);
            match elapsed {
                0 => {
                    assert_eq!(alpha, Some(100));
                    assert_eq!(flash, Some(255));
                    assert!(layer("ghost3").is_some());
                    assert_eq!(layer("ghost1").unwrap().1, Some(100));
                    assert_eq!(layer("ghost2").unwrap().1, Some(0));
                    checks[0] = true;
                }
                150 => {
                    assert_eq!(layer("ghost1").unwrap().1, Some(177));
                    assert_eq!(layer("ghost2").unwrap().1, Some(127));
                    assert_eq!(flash, Some(191));
                }
                300 => {
                    assert_eq!(alpha, Some(100));
                    assert_eq!(flash, None);
                    assert_eq!(layer("ghost1").unwrap().1, Some(255));
                    checks[1] = true;
                }
                500 => {
                    assert_eq!(alpha, None);
                    assert_eq!(flash, Some(255));
                    assert!(layer("ghostend").is_some() && layer("ghost3").is_none());
                    checks[2] = true;
                }
                800 => {
                    assert_eq!(flash, None);
                    assert_eq!(layer("stay1").unwrap().1, Some(100));
                    assert_eq!(layer("stay2").unwrap().1, Some(0));
                    checks[3] = true;
                }
                _ if now == 4050 => {
                    assert_eq!(alpha, None);
                    assert_eq!(flash, None);
                    assert!(layer("slashready1").is_some() && layer("ghostend").is_none());
                    checks[4] = true;
                }
                _ if moved == Some(now) => checks[5] = true,
                _ if exited == Some(now - 100) => checks[6] = true,
                _ if exited == Some(now - 200) => checks[7] = true,
                _ if !matches!(now, 900 | 1700 | 4030) => continue,
                _ => {}
            }
            let pos = p.runtime.position();
            room.world.follow_world([pos[0], pos[1]]);
            let mut scene = room.scene(&mut assets, &mut font, &active)?;
            if now >= 4050 {
                if exited == Some(now - 200) {
                    assert!(
                        scene.mono_layers.is_empty() && active.player.effects.mono_layer.is_none()
                    );
                } else {
                    let alpha = if exited.is_some() { 64 } else { 128 };
                    assert_eq!(
                        scene.mono_layers,
                        [(dnf_pvf::town::Layer::Bottom.draw_order(), 0, alpha)]
                    );
                }
            }
            let body = scene.local_body.context("missing character")?.0.index();
            let mut count = 0;
            for (i, c) in scene.document().controls.iter().enumerate() {
                if c.name
                    .strip_prefix(&prefix)
                    .is_some_and(|n| n.parse::<usize>().is_ok())
                {
                    count += 1;
                    assert_eq!(
                        scene.states[i].animation_alpha, alpha,
                        "body {now} {}",
                        c.name
                    );
                }
                if let Some(n) = c
                    .name
                    .rsplit('-')
                    .next()
                    .and_then(|s| s.parse::<usize>().ok())
                    && c.name.starts_with("action-test-effect-")
                    && let Some(effect) = active.player.effects.animations.get(n)
                    && effect.path.contains("/ghoststep/")
                {
                    let front = effect.path.ends_with("/ghost3.ani")
                        || effect.path.ends_with("/ghostend.ani");
                    assert_eq!(i > body, front);
                    assert_eq!(scene.states[i].animation_alpha, effect.alpha);
                    if front {
                        assert_eq!(scene.actor_effects.contains_key(&i), flash.is_some());
                    }
                }
            }
            assert!(count > 1);
            let mut full = Canvas::mobile()?;
            scene.render(&mut assets, &mut font, &mut full)?;
            canvas.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut canvas)?;
            canvas.finish_frame();
            assert!(
                full.pixels == canvas.pixels,
                "partial redraw {now} {facing:?}"
            );
            if let Some(dir) = std::env::var_os("DNF_SOULBRINGER_FRAMES") {
                full.save(&std::path::PathBuf::from(dir).join(format!("18-{facing:?}-{now}.png")))?;
            }
            if elapsed == 300 {
                for i in 0..scene.document().controls.len() {
                    if scene.document().controls[i].name.starts_with(&prefix) {
                        scene.states[i].animation_alpha = None;
                    }
                }
                let mut opaque = Canvas::mobile()?;
                scene.render(&mut assets, &mut font, &mut opaque)?;
                assert!(opaque.pixels != full.pixels, "invisible alpha change");
            }
            if now == 4050 {
                // 图层消费者独立检查两个 IMG 帧。真正的阶段 3 由怪物命中回归触发。
                scene.mono_layers.clear();
                let mut uncovered = Canvas::mobile()?;
                scene.render(&mut assets, &mut font, &mut uncovered)?;
                assert!(uncovered.pixels != full.pixels, "black layer missing");
                scene
                    .mono_layers
                    .push((dnf_pvf::town::Layer::Close.draw_order(), 1, 255));
                let mut white = Canvas::mobile()?;
                scene.render(&mut assets, &mut font, &mut white)?;
                assert!(white.pixels != uncovered.pixels && white.pixels != full.pixels);
                canvas.begin_frame();
                scene.render_frame(&mut assets, &mut font, &mut canvas)?;
                canvas.finish_frame();
                assert!(canvas.pixels == white.pixels);
            }
        }
        assert_eq!(checks, [true; 8], "{facing:?}");
    }
    Ok(())
}
