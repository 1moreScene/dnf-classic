//! 按 6047F0 实参验证怪物炸弹的落地动作、派生 15h 和控制席注销。
use super::*;
use crate::character::active_status::ActiveStatus;
use crate::passive_object::ObjectDefinition;
use dnf_protocol::peer::{StationaryObjectPacket, passive_network};

/// 从落地帧开始隔离复核所有配对。两个同类弹体的位置、方向不同，接收次序与创建次序相反。
#[test]
fn kagel_bomb_followup() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    let (_, mut host, group) = placement_with_maps(pvf, maps, 10065, 2, 61)?;
    let (_, mut peer, _) = placement_with_maps(pvf, maps, 10065, 2, 61)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let net = passive_network(0);
    let owner = host.monsters[0].identity();
    let mut player = actor(pvf, 11, [300, 190, 0])?;
    let pairs = [
        (8339, 8340, Some(ActiveStatus::Hold)),
        (8341, 8342, Some(ActiveStatus::Sleep)),
        (8343, 8344, Some(ActiveStatus::Stone)),
        (8345, 8346, Some(ActiveStatus::Stun)),
        (30006, 30008, None),
        (30019, 30020, None),
        (30023, 30024, None),
        (30077, 30078, None),
        (30370, 30371, None),
        (30006, 30008, None),
    ];
    for (battle, remote) in [(&mut host, false), (&mut peer, true)] {
        let m = &mut battle.monsters[0];
        let me = m.instance_candidate();
        m.objects.install_scene(owner, remote, Arc::from([me]));
        for (i, (index, _, _)) in pairs.iter().enumerate() {
            let id = 100 + i as u16;
            m.objects.create_stationary(
                ObjectDefinition::load(pvf, *index)?.into(),
                [300 + 10 * i as i32, 190, 0],
                i % 2 == 0,
                0,
                0,
                (net, Some(id)),
            )?;
            if !remote {
                m.objects.published.insert([net, id]);
            }
        }
        m.objects.advance(1, me.position, true)?;
        for (bomb, (_, child, _)) in m.objects.instances.iter().zip(pairs) {
            assert!(!bomb.attack_enabled && bomb.followup(true).is_none());
            assert_eq!(bomb.followup(false).unwrap().0.index, child);
        }
        m.objects.advance(1201, me.position, true)?;
    }
    let m = &mut host.monsters[0];
    for _ in 0..2 {
        m.publish_followup_range(&mut player, &mut host.summons, 0, true, 1201, false)?;
    }
    assert_eq!(host.summons.created.len(), pairs.len());
    for (i, msg) in host.summons.created.iter().enumerate().rev() {
        let packet = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
        let (_, child, status) = pairs[i];
        assert_eq!(u32::from(packet.index), child);
        assert_eq!((packet.owner, packet.parameter), (Some(owner), 0));
        assert_eq!(packet.position, [300 + 10 * i as i16, 190, 0]);
        assert_eq!(packet.direction, (i % 2 == 0).into());
        let mut wrong = packet.clone();
        wrong.position[0] += 1;
        assert!(!peer.receive_followup(11, &wrong, 1201)?);
        assert!(!peer.receive_followup(22, &packet, 1201)?);
        assert!(peer.receive_followup(11, &packet, 1201)?);
        assert!(!peer.receive_followup(11, &packet, 1201)?);
        for battle in [&host, &peer] {
            let objects = &battle.monsters[0].objects.instances;
            let explosion = objects
                .iter()
                .find(|o| o.peer_id == Some(packet.identity))
                .unwrap();
            assert!(explosion.attack_enabled && !explosion.attack_boxes().is_empty());
            assert_eq!(explosion.attached.len(), 3);
            let attack = explosion.attack.as_ref().unwrap();
            if let Some(status) = status {
                assert_eq!(attack.active_status[0].status, status as i32);
                assert_eq!(attack.damage_bonus, 30);
            }
        }
    }
    host.monsters[0]
        .objects
        .advance(2401, [300, 190, 0], true)?;
    assert!(host.monsters[0].objects.instances.is_empty());
    Ok(())
}
