use super::*;

/// 原图 6203 的控制端和观察端同经 05 进入攻击。以移除单个粒子前后的像素确认原位特效确实画出。
#[test]
fn hakudo_pixels() -> Result<()> {
    use dnf_game::particle_scene::Visual;
    use dnf_protocol::peer::{ObjectMessage, SetStatePacket};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    for (slot, fx) in [(3, "changeeffect.ani"), (4, "warpcloud.ani")] {
        let (mut d, mut a) = room_fixture(&mut assets, 6203, 52)?;
        let b = &mut d.combat.battle;
        b.monsters.retain(|m| m.info.monster_index == 50084);
        assert_eq!(b.monsters.len(), 1);
        let other = a.actor_id + 1;
        b.install_control(
            a.actor_id,
            Some(dnf_protocol::party::Party {
                id: 1,
                title: 0,
                capacity: 4,
                members: [Some(other), Some(a.actor_id), None, None],
                leader: 0,
            }),
            0,
        );
        let m = &mut b.monsters[0];
        let [x, y, _] = m.position();
        let [network_id, object_id] = m.identity();
        a.player.runtime.physics.axes[0].position = (x + 210) as f32;
        a.player.runtime.physics.axes[1].position = y as f32;
        a.player.runtime.hit_enabled = false;
        d.world.follow_world([x + 100, y]);
        assert!(b.receive_object(
            other,
            ObjectMessage::State(SetStatePacket {
                network_id,
                object_id,
                state: 8,
                arguments: vec![slot]
            }),
            d.world.collision_map()
        )?);
        b.install_control(a.actor_id, None, 0);
        let mut canvas = Canvas::desktop()?;
        for now in (0..=480).step_by(20) {
            a.player.runtime.resources.now_ms = now;
            d.combat
                .battle
                .update(&mut a.player, d.world.collision_map(), now, &[])?;
            a.player
                .particles
                .advance(&assets.pvf, &mut a.player.objects, now)?;
            if !matches!(now, 80 | 480) {
                continue;
            }
            let m = &d.combat.battle.monsters[0];
            if slot == 4 {
                assert!(m.layers()[m.body_layer()].contains("/dog"));
            } else {
                assert_eq!(m.position(), [x + 260, y, 0]);
            }
            let mut scene = d.scene(&mut assets, &mut font, &mut a)?;
            scene.render(&mut assets, &mut font, &mut canvas)?;
            let mut fresh = Canvas::desktop()?;
            scene.render(&mut assets, &mut font, &mut fresh)?;
            assert!(canvas.pixels == fresh.pixels);
            if let Some(dir) = std::env::var_os("DNF_HAKUDO_FRAMES") {
                canvas.save(&std::path::PathBuf::from(dir).join(format!("{slot}-{now}.png")))?;
            }
            if now == 80 {
                let parts = &mut a.player.particles.particles;
                let i = parts
                    .iter()
                    .position(
                        |p| matches!(&p.visual,Visual::Animation(path,_) if path.ends_with(fx)),
                    )
                    .expect("原地动画");
                let effect = parts.remove(i);
                let mut without = Canvas::desktop()?;
                d.scene(&mut assets, &mut font, &mut a)?.render(
                    &mut assets,
                    &mut font,
                    &mut without,
                )?;
                assert!(canvas.pixels != without.pixels, "{fx}");
                a.player.particles.particles.insert(i, effect);
            }
        }
    }
    Ok(())
}
