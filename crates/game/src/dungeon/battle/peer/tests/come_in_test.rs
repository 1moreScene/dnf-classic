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
        for (battle, p) in [(&mut host, &local), (&mut peer, &remote)] {
            let m = &battle.monsters[0];
            assert_eq!(m.info.monster_index, 61101);
            assert_eq!(m.position(), [240, 196, 0]);
            assert_eq!(m.animation.IsPause(), now < 300);
            assert_eq!(m.overhead_offset(), (now >= 2250).then_some(0));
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
            // 300 毫秒解除暂停，首帧再持续 300 毫秒。两席按本机动画取声，不能由玩家重复播放。
            let identity = m.identity();
            let mut calls = 0;
            for (id, x, group, tag) in battle.take_object_audio() {
                if tag == Some("BELIEVER_FIND_01") {
                    assert_eq!((id, x, group), (identity, 240, -1), "at {now}");
                    calls += 1;
                }
            }
            assert_eq!(calls, usize::from(now == 600), "at {now}");
            assert!(battle.take_object_audio().is_empty());
            assert!(!p.runtime.resources.outputs.iter().any(
                |s| matches!(s, ActionOutput::SoundResource(name) if name == "BELIEVER_FIND_01")
            ));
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
            assert_eq!(m.animation.IsPause(), now == 0);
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

/// 7E64C0 在横纵边界内唤醒，7E5930 收回碎石和服装层。两席共用原 MOB 参数。
#[test]
fn monster_entrance_morgan() -> Result<()> {
    for (map_index, row) in [(4235, 5), (4236, 6)] {
        let (pvf, room, mut host, group) = placement_fixture(map_index, row, 43)?;
        let (_, _, mut peer, _) = placement_fixture(map_index, row, 43)?;
        host.install_control(11, Some(group), 0);
        peer.install_control(22, Some(group), 0);
        let [x, y, _] = host.monsters[0].position();
        let duration = host.monsters[0].animation.clip.duration_ms();
        let mut local = actor(&pvf, 11, [x + 201, y, 0])?;
        let mut remote = actor(&pvf, 22, [x + 200, y + 201, 0])?;
        for (now, dy, hidden) in [
            (0, 201, false),
            (1, 200, true),
            (2, 200, false),
            (duration + 1, 201, false),
            (duration + 2, 201, false),
        ] {
            remote.runtime.physics.axes[1].position = (y + dy) as f32;
            remote.effects.camouflaged = hidden;
            host.update(&mut local, &room.collision, now, &[&remote])?;
            peer.update(&mut remote, &room.collision, now, &[&local])?;
            for b in [&host, &peer] {
                let m = &b.monsters[0];
                assert_eq!(m.info.monster_index, 402);
                assert_eq!(m.rising(), now < duration + 2, "{now}");
                assert_eq!(m.act_effects.curse.is_some(), now >= duration + 2);
                if now < 2 {
                    assert!(m.animation.IsPause() && m.right);
                    assert_eq!(m.animation.frame, Some(0));
                } else if now == 2 {
                    assert_eq!(
                        m.attached.iter().map(|(a, _)| a.layer).collect::<Vec<_>>(),
                        [-100, 100, 200]
                    );
                } else if now == duration + 2 {
                    assert!(m.attached.is_empty());
                    assert!(
                        m.layers()
                            .iter()
                            .any(|p| p.ends_with("/ghoulthrowerclothes/stay.ani"))
                    );
                }
            }
        }
        let m = &host.monsters[0];
        let pos = m.position();
        local.runtime.physics.axes[0].position = pos[0] as f32;
        local.runtime.physics.axes[1].position = pos[1] as f32;
        local.runtime.resources.motions.advance(duration + 2)?;
        remote.runtime.physics.axes[0].position = (pos[0] + 500) as f32;
        for offset in [3, 8002, 8003, 9503, 9504] {
            host.advance_monster_auras(&mut local, &[], duration + offset)?;
            peer.advance_monster_auras(&mut remote, &[&local], duration + offset)?;
            assert!(peer.take_native_contacts().is_empty());
            let hits = host.take_native_contacts();
            assert_eq!(hits.len(), usize::from(offset == 9504), "{offset}");
            if let Some((p, _)) = hits.first() {
                assert_eq!((p.index, p.parameter), (42005, 300));
                // 另一席多推进两帧才收到 15h，不能抢先消耗受体控制端的检查。
                for delay in [20, 40] {
                    peer.advance_monster_auras(&mut remote, &[&local], duration + offset + delay)?;
                }
                assert!(peer.native_contact_source(11, p).is_some());
                assert!(peer.native_contact_source(22, p).is_none());
                local.runtime.physics.axes[0].position = (pos[0] + 401) as f32;
                peer.advance_monster_auras(&mut remote, &[&local], duration + offset + 100)?;
                assert!(peer.native_contact_source(11, p).is_none());
            }
        }
    }
    Ok(())
}
