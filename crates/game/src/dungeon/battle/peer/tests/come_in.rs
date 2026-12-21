//! 用真实 MAP 行、角色快照和 NUDP 往返复核入场、退出和重同步。
use super::*;
use crate::character::runtime_resources::ActionOutput;

/// 当前端在范围外，另一席从边界进入后离开。两端各自推进，首个 04 不能令怪物提前站立。
#[test]
fn monster_entrance_peer() -> Result<()> {
    let (pvf, room, mut host, group) = map_fixture(13001, 48)?;
    let (_, _, mut peer, _) = map_fixture(13001, 48)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let mut local = actor(&pvf, 11, [972, 357, 0])?;
    let mut remote = actor(&pvf, 22, [541, 346, 0])?;
    let map = &room.collision;
    let mut sent = vec![];
    for (now, x, y, hidden) in [
        (0, 541, 346, false),
        (100, 540, 347, false),
        (200, 540, 346, true),
        (300, 540, 346, false),
        (599, 541, 346, false),
        (600, 541, 346, false),
        (601, 541, 346, false),
        (2249, 541, 346, false),
        (2250, 541, 346, false),
    ] {
        remote.runtime.physics.axes[0].position = x as f32;
        remote.runtime.physics.axes[1].position = y as f32;
        remote.effects.camouflaged = hidden;
        host.update(&mut local, map, now, &[&remote])?;
        peer.update(&mut remote, map, now, &[&local])?;
        let mut packets = Vec::new();
        host.collect_peer([0x111, 11], [0; 2], now, &mut packets)?;
        for msg in transfer(0, packets)? {
            if !matches!(msg.opcode, MOTION | SET_STATE | SET_HP) {
                continue;
            }
            let packet =
                ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| peer.motion(id))?.unwrap();
            if let ObjectMessage::State(p) = &packet {
                sent.push((now, p.state));
            }
            assert!(peer.receive_object(11, packet, map)?);
        }
        for (battle, p) in [(&host, &local), (&peer, &remote)] {
            let m = &battle.monsters[0];
            assert_eq!(m.position(), [240, 196, 0]);
            assert_eq!(m.animation.is_paused(), now < 300);
            assert_eq!(
                m.state,
                if now < 2250 {
                    State::ComeIn
                } else {
                    State::Waiting
                }
            );
            assert_eq!(
                m.animation.current_frame().unwrap().damage_boxes.is_empty(),
                now < 2250
            );
            let calls = p
                .runtime
                .resources
                .outputs
                .iter()
                .filter(
                    |s| matches!(s,ActionOutput::SoundResource(name) if name=="BELIEVER_FIND_01"),
                )
                .count();
            assert_eq!(calls, usize::from(now >= 600), "at {now}");
        }
    }
    assert_eq!(sent, [(2250, 0)]);
    Ok(())
}

/// 选取另四种带标记的实际模板；扩展动作首帧的椅子和人物在第二帧同时撤销。
#[test]
fn monster_entrance_variants() -> Result<()> {
    for (map, row, id) in [
        (13008, 4, 56406),
        (13032, 0, 61111),
        (13032, 1, 56104),
        (16001, 2, 61711),
    ] {
        let (pvf, room, mut battle, _) = placement_fixture(map, row, 48)?;
        battle.install_control(11, None, 0);
        let m = &battle.monsters[0];
        assert_eq!(m.info.monster_index, id);
        assert_eq!(m.state, State::ComeIn);
        let [x, y, z] = m.position();
        assert_eq!(z, 0);
        let mut player = actor(&pvf, 11, [x + 301, y, 0])?;
        let duration = m.animation.clip.duration_ms();
        for now in [0, 1000, 1499, 1500, 1000 + duration] {
            if now == 1000 {
                player.runtime.physics.axes[0].position = x as f32;
            }
            battle.update(&mut player, &room.collision, now, &[])?;
            let m = &battle.monsters[0];
            assert_eq!(m.animation.is_paused(), now == 0);
            assert_eq!(
                m.state == State::ComeIn,
                now < 1000 + duration,
                "{id} {now}"
            );
            if id == 61711 && now < 1500 {
                let (_, layers) = m.entrance_layers().unwrap();
                let layers = layers.map(|(sub, _)| sub).collect::<Vec<_>>();
                assert_eq!(layers.len(), 2);
                assert!(layers.iter().any(|l| l.path.ends_with("/chair1.ani")));
            } else {
                assert!(m.entrance_layers().is_none());
            }
        }
    }
    Ok(())
}
