use super::*;

/// 原 MAP 的缩小、放大与装备层走同一绘制路径。比较翻面后的局部重绘、全帧及隐藏外观后的像素。
#[test]
fn monster_scale_pixels() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    for (map, id, rate) in [
        (607, 13, 0.95),
        (1001, 14, 0.8),
        (5802, 1030, 1.3),
        (5007, 50069, 120. * 0.01),
    ] {
        let (mut d, mut a) = room_fixture(&mut assets, map, 40)?;
        let battle = &mut d.combat.battle;
        battle.monsters.retain(|m| m.info.monster_index == id);
        battle.monsters.truncate(1);
        let m = &battle.monsters[0];
        let [owner, uid] = m.identity();
        let [x, y, _] = m.position();
        let count = m.layers().len();
        if matches!(id, 13 | 14 | 1030) {
            assert!(count > 1, "{id}");
        }
        d.world.follow_world([x, y]);
        let mut retained = Canvas::desktop()?;
        for right in [true, false] {
            d.combat.battle.monsters[0].right = right;
            let mut scene = d.scene(&mut assets, &mut font, &mut a)?;
            scene.render(&mut assets, &mut font, &mut retained)?;
            let mut fresh = Canvas::desktop()?;
            scene.render(&mut assets, &mut font, &mut fresh)?;
            assert!(fresh.pixels == retained.pixels, "{id} {right}");
            for n in 0..count {
                let node = scene.find(&format!("mob-{owner}-{uid}-{n}"))?;
                let layer = scene.players[node.index()].as_ref().unwrap();
                assert_eq!(layer.scaled_visual().scale, [rate; 2], "{id} {n}");
                scene.set_alpha(node, 0)?;
            }
            let mut hidden = Canvas::desktop()?;
            scene.render(&mut assets, &mut font, &mut hidden)?;
            assert!(fresh.pixels != hidden.pixels, "{id} {right}");
        }
    }
    Ok(())
}

/// 用真实 05 收包选主体，核对两方向的附层像素、逐帧倍率和重绘。虫王的收刺阶段必须撤下背景。
#[test]
fn monster_scale_layer_pixels() -> Result<()> {
    use dnf_protocol::peer::{ObjectMessage, SetStatePacket};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    for (map, id, state, slot) in [
        (5206, 17, 8, 2),
        (3818, 251, 8, 5),
        (6809, 1085, 20, 0),
        (6809, 1085, 24, 0),
    ] {
        let (mut d, mut a) = room_fixture(&mut assets, map, 56)?;
        let b = &mut d.combat.battle;
        b.monsters.retain(|m| m.info.monster_index == id);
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
        let m = &b.monsters[0];
        let [network_id, object_id] = m.identity();
        let [x, y, _] = m.position();
        let rate = m.motion_scale();
        d.world.follow_world([x, y]);
        let packet = |state| {
            ObjectMessage::State(SetStatePacket {
                network_id,
                object_id,
                state,
                arguments: if state == 8 { vec![slot] } else { vec![] },
            })
        };
        assert!(b.receive_object(other, packet(state), d.world.collision_map())?);
        // LaserAttackAxeGrow 的第一帧无图，70 毫秒后才进入第一张光效。
        if id == 17 {
            assert_eq!(b.monsters[0].attached[0].0.clock.frame, Some(0));
            for now in [0, 80, 160] {
                a.player.runtime.resources.now_ms = now;
                b.update(&mut a.player, d.world.collision_map(), now, &[])?;
            }
        }
        let mut retained = Canvas::desktop()?;
        let name = format!("mob-sub-{network_id}-{object_id}-0");
        for right in [false, true] {
            d.combat.battle.monsters[0].right = right;
            let mut scene = d.scene(&mut assets, &mut font, &mut a)?;
            let node = scene.find(&name)?;
            let layer = scene.players[node.index()].as_ref().unwrap();
            let mut expected = layer.visual().scale.map(|s| s * rate);
            if !right {
                expected[0] = -expected[0];
            }
            let (frame, img) = layer.drawing_frame(!right);
            assert_eq!(frame.scale, expected, "{id} {state}");
            assert!(img.is_some(), "{id} {state}");
            scene.render(&mut assets, &mut font, &mut retained)?;
            let mut full = Canvas::desktop()?;
            scene.render(&mut assets, &mut font, &mut full)?;
            assert!(retained.pixels == full.pixels, "{id} {right}");
            scene.set_alpha(node, 0)?;
            let mut hidden = Canvas::desktop()?;
            scene.render(&mut assets, &mut font, &mut hidden)?;
            assert!(full.pixels != hidden.pixels, "{id} {state} {right}");
        }
        if id == 1085 {
            assert!(
                d.combat
                    .battle
                    .receive_object(other, packet(21), d.world.collision_map())?
            );
            assert!(d.combat.battle.monsters[0].attached.is_empty());
            // 普通换招后仍保留前后景，钻地完成才隐藏，出土时重新出现。
            let names =
                [true, false].map(|back| format!("mob-stones-{network_id}-{object_id}-{back}"));
            for next in [18, 0, 17] {
                assert!(d.combat.battle.receive_object(
                    other,
                    packet(next),
                    d.world.collision_map()
                )?);
                let mut scene = d.scene(&mut assets, &mut font, &mut a)?;
                for name in &names {
                    assert_eq!(scene.find(name).is_ok(), next != 0);
                }
                if next == 17 {
                    let mut full = Canvas::desktop()?;
                    scene.render(&mut assets, &mut font, &mut full)?;
                    for name in &names {
                        let node = scene.find(name)?;
                        let layer = scene.players[node.index()].as_ref().unwrap();
                        assert_eq!(layer.scaled_visual().scale, [rate; 2]);
                        scene.set_alpha(node, 0)?;
                    }
                    let mut hidden = Canvas::desktop()?;
                    scene.render(&mut assets, &mut font, &mut hidden)?;
                    assert!(full.pixels != hidden.pixels);
                }
            }
        }
    }
    Ok(())
}
