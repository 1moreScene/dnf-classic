//! 74 的左右朝向和双轴法阵、落下、爆炸、末轮及退场使用同一正式离屏画幅。
use super::*;
use dnf_game::jobs::player::PlayerCharacter;

/// 逐段比较完整重绘和局部重绘，另关闭当前法阵的双轴展开以验证裁剪后仍贡献真实像素。
#[test]
fn mage_elementalist_awakening_frames() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.mount("common-skill-resources.json")?;
    let mut font = Font::new(assets.font()?)?;
    for facing in [MovementDirection::Left, MovementDirection::Right] {
        let (mut room, mut active) = room_fixture_test::setup(&mut assets, 0)?;
        let mut pos = active.player.runtime.position();
        pos[0] = room.world.collision_map().columns() as i32 * 8;
        room.world.follow_world([pos[0], pos[1]]);
        let mut p = PlayerCharacter::load_job(&assets.pvf, 3, pos.map(|v| v as f32), 4, 0, 60, 1)?;
        p.runtime.network_identity = Some([0x111, active.actor_id]);
        p.runtime.resources.facing = facing;
        p.particles.quality = 2;
        p.install_skills(&assets.pvf, &[[15, 1], [74, 1], [73, 1]])?;
        let mut ch = room.view.character.clone();
        ch.job = 3;
        ch.growth = 1;
        ch.level = 60;
        ch.appearance.clear();
        room.view = ActorView::prepare(&mut assets, &mut p, ch)?;
        p.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments: vec![0, 0, 74, 1500, -1, 2, 4, 0],
            priority: 1,
            sent: true,
        })?;
        active.player = p;
        let mut retained = Canvas::desktop()?;
        let (mut drop, mut explosion, mut final_wave) = (false, false, false);
        let mut folded = false;
        for now in (0..=16500).step_by(20) {
            let p = &mut active.player;
            p.update(now, &Default::default(), None)?;
            p.apply_local_notifications()?;
            p.advance_particles(&assets.pvf)?;
            let first_drop = !drop
                && p.objects
                    .instances
                    .iter()
                    .any(|o| (1..=100).contains(&o.position()[2]));
            let first_explosion =
                !explosion && p.objects.instances.iter().any(|o| o.attached.len() == 3);
            let first_final = !final_wave
                && p.objects
                    .instances
                    .iter()
                    .any(|o| o.attack.as_ref().is_some_and(|a| a.damage_reaction == 2));
            drop |= first_drop;
            explosion |= first_explosion;
            final_wave |= first_final;
            if !(first_drop
                || first_explosion
                || first_final
                || matches!(now, 0 | 300 | 1000 | 4500 | 13000 | 15000 | 16500))
            {
                continue;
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
                "局部重绘残留 {facing:?} {now}"
            );
            if now == 300 {
                let area = active
                    .player
                    .effects
                    .animations
                    .iter()
                    .position(|v| v.attached && v.animation.flip_type == Some(3))
                    .context("缺少魔法阵")?;
                assert!(active.player.effects.animations[area].scale > 1.);
                active.player.effects.animations[area].animation.flip_type = None;
                let mut plain = Canvas::desktop()?;
                room.scene(&mut assets, &mut font, &active)?.render(
                    &mut assets,
                    &mut font,
                    &mut plain,
                )?;
                folded = full.pixels != plain.pixels;
                active.player.effects.animations[area]
                    .animation
                    .set_flip_type(3);
            }
            if first_drop || first_explosion || first_final {
                let objects = std::mem::take(&mut active.player.objects.instances);
                let mut plain = Canvas::desktop()?;
                room.scene(&mut assets, &mut font, &active)?.render(
                    &mut assets,
                    &mut font,
                    &mut plain,
                )?;
                active.player.objects.instances = objects;
                assert!(
                    full.pixels != plain.pixels,
                    "晶石没有可见像素 {facing:?} {now}"
                );
            }
        }
        assert!(
            folded && drop && explosion && final_wave,
            "{facing:?} {folded} {drop} {explosion} {final_wave}"
        );
        assert!(active.player.objects.instances.is_empty());
        assert!(active.player.effects.mono_layer.is_none());
        assert!(active.player.runtime.cursor_effects().next().is_none());
        assert!(
            !active
                .player
                .effects
                .animations
                .iter()
                .any(|a| a.attached && a.animation.flip_type == Some(3))
        );
    }
    Ok(())
}
