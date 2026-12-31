//! 对照 711224、5D1B40 和 5D19D0 的武器图像替换、锚点、旋转及前后遮挡。
use super::*;
use crate::{appearance::AppearanceMotion, canvas::Canvas, font::Font};
use dnf_game::{
    character::{StateRequest, movement::MovementDirection, state::CharacterState},
    jobs::{gunner::GunnerState, player::PlayerCharacter},
};
use dnf_pvf::town::Layer;

/// 使用男枪待机的真实 EQU、LAY 两层。只撤销首帧图像覆盖重绘同一幅画以确认每组像素确实来自这些层。
#[test]
fn gunner_ranger_awakening_weapon() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for name in [
        "gunner-skill",
        "gunner-ranger-awakening",
        "gunner_ranger_rapid",
        "common-skill",
        "character-action",
        "equipment-apc",
        "career",
        "character-effects",
        "equipment-effect",
    ] {
        assets.mount(&format!("{name}-resources.json"))?;
    }
    let mut font = Font::new(assets.font()?)?;
    for (facing, weapon, kind) in [
        (MovementDirection::Right, 31090, 0),
        (MovementDirection::Left, 31337, 1),
    ] {
        let (mut room, mut active) =
            benchmark_room::setup_monsters(&mut assets, 0, 0, benchmark_room::LORIEN)?;
        let [x, y] = room.world.ground_position([420, 340]);
        room.world.follow_world([x, y]);
        let mut ch = room.view.character.clone();
        ch.job = 2;
        ch.level = 60;
        ch.growth = 0x11;
        ch.appearance = dnf_protocol::default_appearance(ch.job)?;
        let row = ch
            .appearance
            .iter_mut()
            .find(|r| r.slot == 9)
            .context("missing gun")?;
        row.item = weapon;
        row.look = weapon;
        let mut p =
            PlayerCharacter::load_job(&assets.pvf, 2, [x as f32, y as f32, 0.], kind, 0, 60, 1)?;
        p.runtime.network_identity = Some([0x111, active.actor_id]);
        p.runtime.resources.facing = facing;
        p.runtime.controlling = false;
        p.runtime.damage.clock = || 0;
        p.install_skills(&assets.pvf, &[[64, 1]])?;
        room.view = ActorView::prepare(&mut assets, &mut p, ch.clone())?;
        let layers = AppearanceMotion::load_runtime_at(&mut assets, &ch, "[waiting motion]", None)?;
        let expected = layers
            .weapon_frame(&mut assets, 12)?
            .context("missing EQU frame")?
            .0;
        let n = layers
            .weapon_priorities
            .iter()
            .position(|&p| p == 2600)
            .context("missing EQU layer")?;
        let first = assets.animation(&layers.layers[layers.weapon_layers[n]])?;
        assert_eq!(first.frames[12].image.as_ref(), Some(&expected));
        active.player = p;
        let p = &mut active.player;
        p.update(0, &Default::default(), None)?;
        p.receive_state(&StateRequest {
            state: CharacterState::for_job(GunnerState::Desperado),
            arguments: vec![0],
            sent: true,
            priority: 0,
        })?;
        let (_, body) = p.runtime.resources.motions.getCurrentAnimation().unwrap();
        let a = body.GetFrameStartTime(1);
        let b = body.GetFrameStartTime(6);
        let c = body.GetFrameStartTime(8);
        let d = body.GetFrameStartTime(10);
        let mut retained = Canvas::desktop()?;
        assert_eq!([retained.width, retained.height], [854, 480]);
        for now in [0, a + (b - a) / 3, b + (c - b) / 2, d] {
            active
                .player
                .update(now, &Default::default(), Some(room.world.collision_map()))?;
            let mut scene = room.scene(&mut assets, &mut font, &active)?;
            let base = scene
                .find(&format!(
                    "appearance-{}-{}-{}",
                    ch.slot, ch.name, layers.body_layer
                ))?
                .index();
            let mut drawn = Vec::new();
            for back in [true, false] {
                for (i, pos, _, clock, _) in active.player.desperado_guns(back) {
                    let n = scene
                        .find(&format!("desperado-gun-{}-{i}", ch.slot))?
                        .index();
                    assert_eq!(n < base, back);
                    assert_eq!(
                        scene.states[n].position,
                        room.world.screen_position(pos, Layer::Normal)
                    );
                    let visual = scene.players[n].as_ref().unwrap();
                    assert_eq!(visual.image_override.as_ref(), Some(&expected));
                    assert_eq!(visual.visual().rotation, clock.rotation);
                    assert!(!scene.mirrored_animations.contains(&n));
                    drawn.push(n);
                }
            }
            assert_eq!(drawn.len(), if now == 0 || now == d { 0 } else { 6 });
            retained.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut retained)?;
            retained.finish_frame();
            let mut full = Canvas::desktop()?;
            scene.render(&mut assets, &mut font, &mut full)?;
            assert!(full.pixels == retained.pixels, "{facing:?} {now}");
            if !drawn.is_empty() {
                for n in drawn {
                    scene.players[n].as_mut().unwrap().image_override = None;
                }
                let mut no_guns = Canvas::desktop()?;
                scene.render(&mut assets, &mut font, &mut no_guns)?;
                assert!(full.pixels != no_guns.pixels, "{facing:?} {now}");
            }
        }
    }
    Ok(())
}
