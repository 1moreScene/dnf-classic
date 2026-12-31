//! 以真实地下城怪物作为两端相同目标，覆盖 13 → 15 → 05 → 13 → 05 各次投递。
use super::*;
use crate::character::state::CharacterState;
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, SET_STATE, SetStatePacket};

/// 将真实物件 05 完整解码后交观察席，不借用控制端坐标或碰撞历史。
fn deliver_state(
    p: &mut PlayerCharacter,
    q: &mut PlayerCharacter,
    state: u8,
    now: i32,
) -> Result<()> {
    let messages = p.objects.take_messages();
    let msg = messages
        .iter()
        .find(|m| m.opcode == SET_STATE)
        .context("没有炫纹状态通知")?;
    let packet = SetStatePacket::decode_body(&msg.body)?;
    assert_eq!(packet.state, state);
    q.objects.receive_object_state(&packet, now)
}

/// 固定第一次接触为一伤害保留受体，随后使用炫纹自动装入的真实 ATK 和真实怪物减伤。
#[test]
fn battle_mage_chaser_monster_replay() -> Result<()> {
    let (a, room, mut battle, group) = placement_fixture(7101, 0, 60)?;
    let mut replica = Battle::load(&a, &MapCatalog::load(&a)?, &room, false, 0)?;
    let mut players = Vec::new();
    let owner = [0x111, 11];
    for (b, remote) in [(&mut battle, false), (&mut replica, true)] {
        b.install_control(if remote { 22 } else { 11 }, Some(group), 0);
        let t = &mut b.monsters[0];
        t.animation.advance(0)?;
        let [x, y, z] = t.position();
        let mut p =
            PlayerCharacter::load_job(&a, 3, [(x - 90) as f32, y as f32, z as f32], 0, 0, 60, 3)?;
        p.runtime.network_identity = Some(owner);
        p.skill_environment.network_identity = Some(owner);
        p.install_skills(&a, &[[1, 1], [5, 1], [39, 1]])?;
        p.runtime.controlling = !remote;
        p.runtime.resources.facing = facing(true);
        p.objects.install_scene(owner, remote, [].into());
        p.runtime.action.state = CharacterState::NormalAttack;
        p.runtime.action.attack_index = 2;
        p.runtime.resources.install_attack(Some(&AttackInfo {
            attack_enemy: true,
            absolute_damage: 1,
            stuck: -100.,
            hit_direction: 2,
            ..Default::default()
        }));
        let packet = crate::global::network::SendHitObjectPacket(
            &mut p,
            owner,
            t.identity(),
            CollisionBox::from_bounds([x, y, z, 1, 1, 1]),
            false,
        );
        assert!(t.receive_attack(&mut p, &packet, !remote, &b.rules, &mut b.effects, None)?);
        assert!(!t.receive_attack(&mut p, &packet, !remote, &b.rules, &mut b.effects, None)?);
        p.runtime.action.state = CharacterState::Standing;
        b.install_native_targets(&mut p, &[])?;
        players.push(p);
    }
    let [p, q] = players.as_mut_slice() else {
        unreachable!()
    };
    assert_eq!(p.objects.instances.len(), 1);
    assert!(q.objects.instances.is_empty());
    let mut creations = vec![];
    p.objects.publish_creations(0, &mut creations)?;
    let packet = creations
        .iter()
        .find(|v| v.opcode == CREATE_PASSIVE_OBJECT)
        .context("缺少炫纹 15")?;
    assert!(q.receive_mage_stationary_body(&packet.body, 0, 0)?);
    let id = battle.monsters[0].identity();
    let args = [i32::from(id[0]), i32::from(id[1]), 400];
    p.objects.instances[0].request_chaser(3, &args, 0)?;
    deliver_state(p, q, 3, 0)?;
    for now in (10..=400).step_by(10) {
        for who in [&mut *p, &mut *q] {
            who.update(now, &Default::default(), None)?;
        }
        assert_eq!(
            p.objects.instances[0].position(),
            q.objects.instances[0].position()
        );
    }
    let key = crate::action::Key::Monster(id);
    assert!(!q.objects.instances[0].has_native_contact_for(key));
    let (bounds, _) = p.objects.instances[0]
        .take_native_contact_for(key)
        .context("缺少真实怪物炫纹直击")?;
    let oid = p.objects.instances[0].network_identity().unwrap();
    let packet = crate::global::network::SendHitObjectPacketWithNoStuck(p, oid, id, bounds);
    let hp = battle.monsters[0].hp;
    for (b, who, local) in [(&mut battle, &mut *p, true), (&mut replica, &mut *q, false)] {
        let target = &mut b.monsters[0];
        assert!(target.receive_attack(who, &packet, local, &b.rules, &mut b.effects, None)?);
        assert!(!target.receive_attack(who, &packet, local, &b.rules, &mut b.effects, None)?);
    }
    assert!(battle.monsters[0].hp < hp);
    deliver_state(p, q, 4, 400)?;
    let mp = p.usage.mp.value;
    for who in [&mut *p, &mut *q] {
        who.update(410, &Default::default(), None)?;
        assert!(!who.objects.instances[0].native_contact_only());
        assert!(
            who.objects.instances[0]
                .history
                .objects
                .contains(&battle.monsters[0].hit_key())
        );
    }
    assert!(p.usage.mp.value < mp);
    Ok(())
}
