//! 无双波接收端的地图地面、牵引和攻击叠层。
use super::*;
use dnf_game::{character::equipment_effects::AuraActor, jobs::player::PlayerCharacter};
use dnf_protocol::peer::{ObjectDirection, StationaryObjectPacket, passive_network};

/// 在副本真实地形、敌人和附层上收状态。比较地面排序、两边裁剪、收招及局部重绘。
#[test]
fn swordman_render_stand_alone_wave() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount_swordman()?;
    let mut font = Font::new(assets.font()?)?;
    for right in [true, false] {
        let (mut room, mut active) = meteor_test::setup(&mut assets, 0)?;
        let [mx, y, _] = room.combat.battle.monsters[0].position();
        let x = if right { mx - 100 } else { mx + 100 };
        active.player =
            PlayerCharacter::load_job(&assets.pvf, 0, [x as f32, y as f32, 0.], 0, 0, 60, 4)?;
        let p = &mut active.player;
        p.install_skills(&assets.pvf, &[[62, 1]])?;
        p.runtime.network_identity = Some([0x111, 22]);
        p.runtime.resources.facing = if right {
            MovementDirection::Right
        } else {
            MovementDirection::Left
        };
        p.runtime.controlling = false;
        p.objects
            .install_scene([0x111, 22], true, Default::default());
        room.view = ActorView::prepare(&mut assets, p, room.view.character.clone())?;
        let mut retained = Canvas::new(640, 480)?;
        room.world.follow_world([x, y]);
        let mut saw_eye = false;
        let mut saw_wave = false;
        for now in (0..=2360).step_by(20) {
            let p = &mut active.player;
            if matches!(now, 0 | 1100 | 2140) {
                p.receive_state(&StateRequest {
                    state: if now < 2140 {
                        CharacterState::JobSpecific(34)
                    } else {
                        CharacterState::Standing
                    },
                    arguments: match now {
                        0 => vec![0],
                        1100 => vec![1, 1],
                        _ => vec![],
                    },
                    priority: 1,
                    sent: true,
                })?;
            }
            if now == 1460 {
                let packet = StationaryObjectPacket {
                    owner: p.runtime.network_identity,
                    identity: [passive_network(1), 7],
                    index: 20027,
                    parameter: 160,
                    direction: ObjectDirection::from(right),
                    position: [x + if right { 30 } else { -30 }, y + 1, 94].map(|n| n as i16),
                    data: 100u16.to_le_bytes(),
                }
                .message();
                assert!(p.receive_mastery_object(&packet.body, 1, now)?);
            }
            if p.charging_stand_alone() {
                let mut actors = vec![AuraActor {
                    identity: [0x111, 22],
                    team: 0,
                    position: p.runtime.position(),
                    excluded: false,
                }];
                let battle = &mut room.combat.battle;
                battle.append_aura_actors(&mut actors);
                battle.advance_pull_fields(
                    now,
                    &actors,
                    std::iter::once(&mut *p),
                    room.world.collision_map(),
                    &[],
                );
            }
            p.update(now, &Default::default(), None)?;
            if now == 1000 {
                let after = room.combat.battle.monsters[0].position()[0];
                assert!(
                    (after - x).abs() < (mx - x).abs(),
                    "enemy {mx} -> {after}, caster {x}"
                );
            }
            if ![
                20, 100, 200, 340, 580, 860, 1000, 1100, 1160, 1260, 1440, 1460, 1580, 1680, 1900,
                2140, 2360,
            ]
            .contains(&now)
            {
                continue;
            }
            let floor = p
                .effects
                .animations
                .iter()
                .position(|e| e.attached && e.ground);
            let eye = p
                .effects
                .animations
                .iter()
                .any(|e| e.attached && e.path.ends_with("charge2.ani"));
            saw_eye |= eye;
            saw_wave |= p
                .objects
                .instances
                .iter()
                .any(|o| o.definition.index == 20027);
            assert_eq!(floor.is_some(), now < 1100);
            if now >= 1100 {
                assert!(!eye);
            }
            if now >= 2140 {
                assert!(
                    !p.effects
                        .animations
                        .iter()
                        .any(|e| e.attached && e.path.contains("standalonewave/"))
                );
            }
            if now == 2360 {
                assert!(p.objects.instances.is_empty());
            }
            room.world.follow_world([
                x + if (340..1000).contains(&now) {
                    if right { 280 } else { -280 }
                } else {
                    0
                },
                y,
            ]);
            let mut scene = room.scene(&mut assets, &mut font, &active)?;
            if let Some(slot) = floor {
                let key = format!("action-test-effect-{}-{slot}", room.view.character.slot);
                let layer = scene
                    .document()
                    .controls
                    .iter()
                    .position(|c| c.name == key)
                    .context("missing ground")?;
                assert!(layer < scene.local_body.context("missing body")?.0.index());
                let clock = &active.player.effects.animations[slot].animation;
                assert_eq!(clock.flip_type, Some(3));
                let rate = clock.image_rate.context("missing floor scale")?;
                assert!(rate[0] > 1. && (rate[1] - rate[0] * 0.86).abs() < 1e-5);
            }
            let mut full = Canvas::new(640, 480)?;
            scene.render(&mut assets, &mut font, &mut full)?;
            retained.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut retained)?;
            retained.finish_frame();
            assert!(retained.pixels == full.pixels, "right={right} now={now}");
            if now == 200 {
                let slot = floor.unwrap();
                active.player.effects.animations[slot].attached = false;
                let mut hidden = Canvas::new(640, 480)?;
                room.scene(&mut assets, &mut font, &active)?.render(
                    &mut assets,
                    &mut font,
                    &mut hidden,
                )?;
                assert!(hidden.pixels != full.pixels);
                active.player.effects.animations[slot].attached = true;
            }
        }
        assert!(saw_eye && saw_wave);
    }
    Ok(())
}
