//! 523F20 的等级分派和 4BFB20 的 0E 正文经两个真实 MAP 怪物实例往返。
use super::*;
use crate::{
    attack::AttackActiveStatus,
    character::active_status::{ActiveStatus::Poison, ActiveStatusSource},
    random::SeededRandom,
};

/// 目标一级、施加者六十级时，普通场景能中毒。切换房间模式后，即使沿用接收端已分配的槽也必须重新判定。
#[test]
fn status_projection_monster_mode_and_removal() -> Result<()> {
    let (a, maps) = antberr_archive();
    let (room, mut host, group) = placement_with_maps(a, maps, 3, 0, 1)?;
    let mut peer = Battle::load(a, maps, &room, false, 0)?;
    host.install_control(11, Some(group.clone()), 0);
    peer.install_control(22, Some(group), 0);
    host.monsters[0].set_master(Some(11), 0);
    peer.monsters[0].set_master(Some(11), 0);
    let mut p = actor(a, 11, [180, 60, 0])?;
    p.runtime.level = 60;
    let source = ActiveStatusSource::character(&p.runtime)?;
    let slot = AttackActiveStatus {
        status: Poison as i32,
        level: 1,
        probability: 100.,
        duration: 4000,
        parameters: vec![100],
        ..Default::default()
    };
    let seed = (0..)
        .find(|&seed| (1000..2000).contains(&(SeededRandom { seed }.next_value() % 10000)))
        .unwrap();
    let m = &mut host.monsters[0];
    let id = m.identity();
    for mode in [3, 4, 6, 7, 9, 10] {
        p.runtime.resources.statuses.mode = mode;
        p.runtime.damage.random.borrow_mut().seed = seed;
        m.install_hit_statuses(
            &mut p.runtime,
            std::slice::from_ref(&slot),
            [0x111, 11],
            None,
            0,
            None,
            false,
            false,
        )?;
        let states = m.statuses.as_mut().unwrap();
        assert_eq!(states.mode, mode);
        assert_eq!(states.outgoing.len(), usize::from(mode == 3), "模式 {mode}");
        assert_eq!(states.has(Poison), mode == 3, "模式 {mode}");
        if mode != 3 {
            continue;
        }
        let clear = AttackActiveStatus {
            level: 1,
            duration: 0,
            ..Default::default()
        };
        assert!(states.request_monster_status(id, Poison, &clear, source, 1)?);
        assert!(!states.has(Poison));
        let wire = transfer(
            0,
            states
                .outgoing
                .drain(..)
                .map(|p| p.message())
                .collect::<Result<_>>()?,
        )?;
        assert_eq!(wire.len(), 2);
        for (i, msg) in wire.iter().enumerate() {
            let packet = ActiveStatusPacket::decode_body(&msg.body)?;
            assert_eq!(
                (packet.status, packet.level),
                (Poison as u8, u16::from(i == 0))
            );
            assert_eq!(packet.duration == 0, i == 1);
            assert!(!peer.receive_monster_status(a, 33, &packet, source, i as i32)?);
            assert!(peer.receive_monster_status(a, 11, &packet, source, i as i32)?);
            let received = peer.monsters[0].statuses.as_ref().unwrap();
            assert_eq!(received.has(Poison), i == 0);
            assert!(received.outgoing.is_empty());
        }
    }
    Ok(())
}

/// 用 15 的正文分别创建本地和接收端临时物件。偏移一格的 13 必须被拒绝，正确接触仍走原受击结算。
#[test]
fn status_projection_temporary_contact() -> Result<()> {
    use crate::{
        character::active_status::StatusAttack,
        collision::CollisionBox,
        combat::{character_hit::receive_status_hit, hit_dispatch::quantize_hit_contact},
    };
    use dnf_protocol::peer::{HitPacket, StatusObjectPacket};
    let (a, maps) = antberr_archive();
    let (_, battle, _) = placement_with_maps(a, maps, 3, 0, 1)?;
    let mut source = actor(a, 11, [180, 60, 0])?;
    let owner = source.runtime.network_identity.unwrap();
    let contact = CollisionBox {
        origin: [200., 60., 50.],
        size: [5., 10., 15.],
    };
    for attack in [
        StatusAttack::Stone {
            damage: 50,
            owner: Some(owner),
        },
        StatusAttack::Lightning {
            damage: 50,
            attacker: owner,
            contact,
        },
        StatusAttack::Burn {
            damage: 50,
            filter_team: false,
        },
    ] {
        let mut original: Option<Vec<u8>> = None;
        for local in [true, false] {
            let mut target = actor(a, 22, [200, 60, 0])?;
            target.runtime.controlling = true;
            target.runtime.resources.motions.advance(0)?;
            let mut packet = if let Some(body) = original.as_deref() {
                StatusObjectPacket::decode_body(body)?
            } else {
                attack.packet(&target.runtime)?
            };
            let mut object =
                StatusAttack::create(a, &mut target.objects, &mut packet, local.then_some(1), 0)?;
            original = Some(packet.message().body);
            let [x, y, z, w, d, h] = packet.contact.map(f32::from);
            let (contact_x_bits, contact_remaining) = quantize_hit_contact(CollisionBox {
                origin: [x, y, z],
                size: [w, d, h],
            });
            let mut hit = HitPacket {
                attacker: packet.identity,
                target: packet.target,
                contact_x_bits,
                contact_remaining,
                stuck: false,
                random_seed: 0,
            };
            hit.contact_remaining[0] += 1;
            assert!(
                !receive_status_hit(&hit, None, &mut target, &battle.rules, &mut object)?.received
            );
            hit.contact_remaining[0] -= 1;
            let before = target.runtime.hp.value;
            let source = packet
                .owner
                .map(|_| &mut source as &mut dyn crate::combat::character_hit::HitCharacter);
            let result = receive_status_hit(&hit, source, &mut target, &battle.rules, &mut object)?;
            assert!(
                result.received && target.runtime.hp.value < before,
                "物件 {} 本机 {local}",
                packet.index
            );
            assert!(result.report.is_some());
        }
    }
    Ok(())
}
