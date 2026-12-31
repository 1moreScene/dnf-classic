use super::*;

/// 牛头巨兽从 05 进入砸地，在原地图比较两侧抬手、蓄力、冲击波与收招的实际像素。
#[test]
fn tau_beast_pixels() -> Result<()> {
    use dnf_protocol::peer::{ObjectMessage, SetStatePacket};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    for right in [false, true] {
        let mut retained = Canvas::desktop()?;
        let (mut d, mut a) = room_fixture(&mut assets, 240, 7)?;
        let b = &mut d.combat.battle;
        b.monsters.retain(|m| m.info.monster_index == 12);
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
        m.right = right;
        let [network_id, object_id] = m.identity();
        let [x, y, _] = m.position();
        d.world.follow_world([x, y]);
        assert!(b.receive_object(
            other,
            ObjectMessage::State(SetStatePacket {
                network_id,
                object_id,
                state: 8,
                arguments: vec![0],
            }),
            d.world.collision_map()
        )?);
        b.install_control(a.actor_id, None, 0);
        a.player.runtime.hit_enabled = false;
        let mut sampled = [false; 5];
        for now in (0..=6000).step_by(20) {
            a.player.runtime.resources.now_ms = now;
            d.combat
                .battle
                .update(&mut a.player, d.world.collision_map(), now, &[])?;
            let m = &d.combat.battle.monsters[0];
            let wave = m
                .objects
                .instances
                .iter()
                .find(|o| !o.dead && o.definition.index == 30022);
            let phase = match m.animation.frame {
                Some(0) => 0,
                Some(2) if m.attached[2].0.clock.frame == Some(2) => 1,
                Some(2) if m.attached[0].0.clock.frame == Some(8) => 2,
                Some(4) if wave.is_some_and(|o| o.object_layers()[0].clock.frame == Some(1)) => 3,
                Some(6) if wave.is_none() => 4,
                _ => continue,
            };
            if std::mem::replace(&mut sampled[phase], true) {
                continue;
            }
            assert_eq!(m.right, right);
            assert_eq!(m.motion_scale(), 1.55);
            let layers = m.layers().len();
            assert_eq!(layers, 3);
            let name = wave.map(|o| format!("mob-{network_id}-{object_id}-object-{}", o.id));
            let mut scene = d.scene(&mut assets, &mut font, &mut a)?;
            for n in 0..layers {
                let id = scene.find(&format!("mob-{network_id}-{object_id}-{n}"))?;
                let owner = scene.players[id.index()].as_ref().unwrap();
                assert_eq!(owner.scaled_visual().scale, [1.55; 2]);
            }
            let mut nodes = vec![];
            for n in 0..4 {
                let id = scene.find(&format!("mob-sub-{network_id}-{object_id}-{n}"))?;
                let layer = scene.players[id.index()].as_ref().unwrap();
                let (f, img) = layer.drawing_frame(!right);
                assert_eq!(img.is_some(), phase == 1 || phase == 2 && n < 2);
                if img.is_some() {
                    assert_eq!(f.position, [-164, -343]);
                    assert_eq!(f.scale, [if right { 2. } else { -2. }, 2.]);
                    nodes.push(id);
                }
            }
            // FlyBombSub 主体只有判定，EarthQuake、EarthQuakeRing 与 FlyBombFlash 才提交像素。
            if let Some(name) = name {
                for j in 0..3 {
                    nodes.push(scene.find(&format!("{name}-layer-{j}"))?);
                }
            }
            scene.render(&mut assets, &mut font, &mut retained)?;
            let mut fresh = Canvas::desktop()?;
            scene.render(&mut assets, &mut font, &mut fresh)?;
            assert!(fresh.pixels == retained.pixels, "{right} {phase}");
            if let Some(dir) = std::env::var_os("DNF_TAU_FRAMES") {
                fresh.save(&std::path::PathBuf::from(dir).join(format!("{right}-{phase}.png")))?;
            }
            for id in nodes {
                scene.set_alpha(id, 0)?;
                let mut without = Canvas::desktop()?;
                scene.render(&mut assets, &mut font, &mut without)?;
                assert!(fresh.pixels != without.pixels, "{right} {phase} {id:?}");
                scene.set_alpha(id, 255)?;
            }
            if phase == 4 {
                break;
            }
        }
        assert_eq!(sampled, [true; 5]);
    }
    Ok(())
}
