//! 在地下城实际地图上检查角色技能生成对象的遮挡顺序。
use super::*;
use crate::{canvas::Canvas, font::Font};
use dnf_game::character::{StateRequest, movement::MovementDirection, state::CharacterState};

/// 模拟银光落刃着地，主体、尘土和闪光必须一起进入底层，且仍有可见像素。
#[test]
fn swordman_render_ashen_fork() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount_swordman()?;
    let mut font = Font::new(assets.font()?)?;
    for facing in [MovementDirection::Right, MovementDirection::Left] {
        let (mut room, mut active) = meteor_test::setup(&mut assets, 0)?;
        let actor = &mut active.player;
        actor.install_skills(&assets.pvf, &[[16, 1]])?;
        actor.runtime.resources.facing = facing;
        let [x, y] = room.world.ground_position([320, 340]);
        assert!(
            actor
                .runtime
                .teleport(room.world.collision_map(), [x, y, 400])
        );
        actor.receive_state(&StateRequest {
            state: CharacterState::JobSpecific(25),
            arguments: vec![],
            priority: 1,
            sent: true,
        })?;
        for now in (20..=1200).step_by(20) {
            actor.update(now, &Default::default(), None)?;
            actor.apply_local_notifications()?;
            if actor
                .objects
                .instances
                .iter()
                .any(|o| o.definition.index == 20016)
            {
                break;
            }
        }
        let wave = actor
            .objects
            .instances
            .iter()
            .find(|o| o.definition.index == 20016)
            .context("missing landing wave")?;
        assert_eq!(wave.motion.right, facing == MovementDirection::Right);
        let prefix = format!(
            "action-test-object-{}-{}-",
            room.view.character.slot, wave.id
        );
        let [x, y, _] = wave.position();
        room.world.follow_world([x, y]);
        let landed = actor.runtime.resources.now_ms;
        let mut retained = Canvas::new(640, 480)?;
        for elapsed in [0, 80, 1000] {
            if elapsed > 0 {
                active
                    .player
                    .update(landed + elapsed, &Default::default(), None)?;
                active.player.apply_local_notifications()?;
            }
            let mut scene = room.scene(&mut assets, &mut font, &active)?;
            let mut canvas = Canvas::new(640, 480)?;
            scene.render(&mut assets, &mut font, &mut canvas)?;
            // 连续保留三帧，核对冲击波扩展和消失时局部重绘与完整画面相同。
            retained.begin_frame();
            scene.render_frame(&mut assets, &mut font, &mut retained)?;
            retained.finish_frame();
            assert!(canvas.pixels == retained.pixels, "{facing:?} +{elapsed} ms");
            if let Some(dir) = std::env::var_os("DNF_SWORDMAN_FRAMES") {
                canvas.save(
                    &std::path::PathBuf::from(dir).join(format!("ashen-{facing:?}-{elapsed}.png")),
                )?;
            }
            let layers: Vec<_> = scene
                .document()
                .controls
                .iter()
                .enumerate()
                .filter(|(_, c)| c.name.starts_with(&prefix))
                .map(|(i, _)| i)
                .collect();
            if elapsed == 1000 {
                assert!(layers.is_empty());
                continue;
            }
            assert_eq!(layers.len(), 3);
            let bottom = scene.map_layer_end[Layer::Closeback.draw_order() as usize]
                ..scene.map_layer_end[Layer::Bottom.draw_order() as usize];
            let body = scene.local_body.context("missing character")?.0.index();
            assert!(bottom.end <= body);
            for i in layers {
                assert!(
                    bottom.contains(&i),
                    "wave {i}, bottom {bottom:?}, body {body}"
                );
                scene.set_visible(scene.id(i)?, false)?;
            }
            let mut without_wave = Canvas::new(640, 480)?;
            scene.render(&mut assets, &mut font, &mut without_wave)?;
            assert!(canvas.pixels != without_wave.pixels);
        }
    }
    Ok(())
}
