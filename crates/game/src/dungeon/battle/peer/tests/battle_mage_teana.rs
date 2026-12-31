//! 真实房间里让贝亚娜横扫的首次接触、标记和爆炸各经两席独立消费。
use super::*;
use crate::{character::StateRequest, collision::CollisionBox, jobs::mage::MageState};
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, SkillEffectPacket, StationaryObjectPacket};

/// 保留真实的 CHR 横扫、23024、受体防御和伤害消费者，仅固定首次命中点与 STUCK 抽样。
#[test]
fn battle_mage_teana_monster_replay() -> Result<()> {
    let (a, maps) = antberr_archive();
    let (room, mut host, group) = placement_with_maps(a, maps, 3, 0, 60)?;
    let mut guest = Battle::load(a, maps, &room, false, 0)?;
    let mut players = Vec::new();
    let owner = [0x111, 11];
    let target = host.monsters[0].identity();
    let [x, y, z] = host.monsters[0].position();
    let request = |state, arguments| StateRequest {
        state,
        arguments,
        priority: 0,
        sent: true,
    };
    for (b, remote) in [(&mut host, false), (&mut guest, true)] {
        b.install_control(if remote { 22 } else { 11 }, Some(group), 0);
        let monster = &mut b.monsters[0];
        monster.hp = 100000;
        monster.animation.advance(0)?;
        let mut p =
            PlayerCharacter::load_job(a, 3, [(x - 90) as f32, y as f32, z as f32], 0, 0, 60, 3)?;
        p.runtime.network_identity = Some(owner);
        p.skill_environment.network_identity = Some(owner);
        p.install_skills(a, &[[5, 1], [12, 5], [13, 5], [83, 1], [84, 1]])?;
        p.runtime.controlling = !remote;
        p.runtime.physics.locally_controlled = !remote;
        p.runtime.resources.facing = MovementDirection::Right;
        p.objects.install_scene(owner, remote, [].into());
        for stage in 0..=2 {
            p.receive_state(&request(
                CharacterState::for_job(MageState::ChangeBellatrix),
                vec![stage],
            ))?;
        }
        p.receive_state(&request(CharacterState::Standing, vec![]))?;
        p.receive_state(&request(
            CharacterState::for_job(MageState::BellatrixSwing),
            vec![],
        ))?;
        b.install_native_targets(&mut p, &[])?;
        players.push(p);
    }
    let [p, q] = players.as_mut_slice() else {
        unreachable!()
    };
    let contact = CollisionBox::from_bounds([x, y, z, 1, 1, 1]);
    let first = crate::global::network::SendHitObjectPacketWithNoStuck(p, owner, target, contact);
    for (b, who, local) in [(&mut host, &mut *p, true), (&mut guest, &mut *q, false)] {
        let m = &mut b.monsters[0];
        assert!(m.receive_attack(who, &first, local, &b.rules, &mut b.effects, None)?);
        assert!(!m.receive_attack(who, &first, local, &b.rules, &mut b.effects, None)?);
    }
    let after = host.monsters[0].hp;
    assert!(after < 100000);
    let messages = p.take_teana_effects();
    assert_eq!(messages.len(), 1);
    assert!(q.receive_bellatrix_swing(SkillEffectPacket::decode_body(&messages[0].body)?)?);
    for who in [&mut *p, &mut *q] {
        who.receive_state(&request(CharacterState::Standing, vec![]))?;
        who.update(10, &Default::default(), Some(&room.collision))?;
    }
    let mut creations = vec![];
    p.objects.publish_creations(0, &mut creations)?;
    let msg = creations
        .iter()
        .find(|v| v.opcode == CREATE_PASSIVE_OBJECT)
        .context("缺少横扫定点物件")?;
    let packet = StationaryObjectPacket::<37>::decode_body(&msg.body)?;
    assert_eq!((packet.index, packet.parameter), (23024, 3813));
    assert!(q.receive_mage_stationary_body(&msg.body, 0, 10)?);
    let key = crate::action::Key::Monster(target);
    assert!(!q.objects.instances[0].has_native_contact_for(key));
    let (point, flags) = p.objects.instances[0]
        .take_native_contact_for(key)
        .context("缺少横扫指定接触")?;
    assert_eq!(flags, [1, 0]);
    assert!(!p.objects.instances[0].has_native_contact_for(key));
    let explosion =
        crate::global::network::SendHitObjectPacketWithNoStuck(p, packet.identity, target, point);
    for (b, who, local) in [(&mut host, &mut *p, true), (&mut guest, &mut *q, false)] {
        let m = &mut b.monsters[0];
        assert!(m.receive_attack(who, &explosion, local, &b.rules, &mut b.effects, None)?);
        assert!(!m.receive_attack(who, &explosion, local, &b.rules, &mut b.effects, None)?);
    }
    assert!(host.monsters[0].hp < after);
    assert_eq!(guest.monsters[0].hp, 100000);
    Ok(())
}
