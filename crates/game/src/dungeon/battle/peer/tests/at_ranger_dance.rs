//! 两席互换施放者，用同一张图上的两个受体检查范围弹贯穿、历史、15h/05h 次序与伤害控制权。
use super::*;
use crate::{character::state::CharacterState, input::BindingInputContext};
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, HIT, HitPacket, SET_STATE, passive_network,
};

/// 使用实表造角色。仅在测试技能实例上把范围收窄到两只怪物都可命中的位置，末发与退出在同一帧。
fn ranger(pvf: &Archive, owner: [u16; 2], point: [i32; 3], peer: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(pvf, 5, point.map(|v| v as f32), 0, 0, 60, 1)?;
    p.runtime.network_identity = Some(owner);
    p.skill_environment.network_identity = p.runtime.network_identity;
    p.runtime.controlling = !peer;
    p.objects.install_scene(owner, peer, Arc::from([]));
    p.install_skills(pvf, &[[9, 1], [11, 5]])?;
    p.runtime.skill_input.entries[0] = Some(9);
    let skill = p.runtime.skills.skills.get_mut(&9).unwrap();
    skill.data.static_data[4..7].copy_from_slice(&[2, 2, 3]);
    skill.data.level_info[1][0] = 1;
    skill.data.level_info[2][0] = 1;
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 5,
            ..Default::default()
        });
    p.runtime.damage.clock = || 0;
    p.runtime.attributes.stuck_on_attack = -1000.;
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 两个本地房间共用同一个地图快照，第一席控制受体。施放席可单独切换。
pub(super) fn rooms(
    pvf: &Archive,
    maps: &MapCatalog,
    source: u16,
    other: u16,
) -> Result<(Room, Battle, Battle, [i32; 3])> {
    let (mut room, _, group) = placement_with_maps(pvf, maps, 3, 0, 1)?;
    let MapInfo::Create(data) = &mut room.start.info else {
        unreachable!()
    };
    let mut second = data.monsters[0].clone();
    second.monster_unique_id += 1;
    data.monsters.push(second);
    let mut from = Battle::load(pvf, maps, &room, false, 0)?;
    let mut to = Battle::load(pvf, maps, &room, false, 0)?;
    from.install_control(source, Some(group), 0);
    to.install_control(other, Some(group), 0);
    let [x, y, _] = from.monsters[0].position();
    for battle in [&mut from, &mut to] {
        for (i, m) in battle.monsters.iter_mut().enumerate() {
            m.next_think = 10000;
            m.hp = 100000;
            m.position = [(x + i as i32 * 12) as f32, y as f32, 0.];
            m.set_master(Some(11), 0);
            m.animation.advance(0)?;
        }
    }
    Ok((room, from, to, [x, y, 0]))
}

/// 解码真正发出的 13 并重放一次。每次合法命中只允许目标控制席接收一次。
pub(super) fn transfer_hits(
    to: &mut Battle,
    replica: &mut PlayerCharacter,
    wire: &mut Vec<dnf_protocol::nudp::PeerMessage>,
) -> Result<Vec<HitPacket>> {
    let mut hits = Vec::new();
    for msg in wire.drain(..).filter(|m| m.opcode == HIT) {
        let p = HitPacket::decode_body(&msg.body)?;
        assert!(
            !p.stuck,
            "unexpected STUCK from {:?} to {:?}",
            p.attacker, p.target
        );
        assert!(to.receive_hit(replica, p.clone())?, "rejected hit {p:?}");
        assert!(
            !to.receive_hit(replica, p.clone())?,
            "accepted hit twice {p:?}"
        );
        hits.push(p);
    }
    Ok(hits)
}

/// 两个房间都收到相同的命中。属性由受体控制者唯一结算，对应生命通知只能出现在该席。
pub(super) fn check_hp(from: &mut Battle, to: &mut Battle, source: u16, expected: &[usize]) {
    for (battle, controls) in [(from, source == 11), (to, source != 11)] {
        assert_eq!(battle.monsters.len(), expected.len());
        for (m, &count) in battle.monsters.iter_mut().zip(expected) {
            assert_eq!(m.hp < 100000, controls && count > 0);
            assert_eq!(
                m.take_damage_reports().len(),
                if controls { count } else { 0 }
            );
        }
    }
}

/// 由本地玩家调用真实战斗更新。另一席通过 13 接收，只有怪物控制者写入 HP。
#[test]
fn at_ranger_dance_party() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    for (seat, source, other) in [(0, 11, 22), (1, 22, 11)] {
        let (room, mut from, mut to, [x, y, _]) = rooms(pvf, maps, source, other)?;
        let owner = [0x111, source];
        let mut actor = ranger(pvf, owner, [x, y, 0], false)?;
        let mut replica = ranger(pvf, owner, [x, y, 0], true)?;
        let mut observer =
            PlayerCharacter::load_job(pvf, 2, [(x - 150) as f32, y as f32, 0.], 0, 0, 60, 0)?;
        observer.runtime.network_identity = Some([0x111, other]);
        let mut wire = vec![];
        let mut order = vec![];
        for now in [1, 11] {
            let mut input = BindingInputContext::default();
            let b = &mut actor.skill_environment.bindings;
            input.primary.set_key(b.shortcuts[0], now == 1);
            let held = b.sample(&mut input, &mut actor.runtime, true);
            actor.update(now, &held, Some(&room.collision))?;
            replica.update(now, &Default::default(), Some(&room.collision))?;
            actor.apply_notifications(Some(&mut wire))?;
            actor.objects.publish_creations(seat, &mut wire)?;
            for msg in wire.drain(..) {
                let Some(packet) = ObjectMessage::decode(&msg, [0; 2], owner, |_| None)? else {
                    continue;
                };
                if matches!(msg.opcode, CREATE_PASSIVE_OBJECT | SET_STATE) {
                    order.push(msg.opcode);
                }
                if msg.opcode == CREATE_PASSIVE_OBJECT {
                    assert!(!replica.receive_object(
                        ObjectMessage::decode(&msg, [0; 2], owner, |_| None)?.unwrap(),
                        1 - seat,
                        &room.collision,
                        &mut None
                    )?);
                    assert!(replica.receive_object(
                        ObjectMessage::decode(&msg, [0; 2], owner, |_| None)?.unwrap(),
                        seat,
                        &room.collision,
                        &mut None
                    )?);
                    assert!(!replica.receive_object(packet, seat, &room.collision, &mut None)?);
                } else {
                    assert!(replica.receive_object(packet, seat, &room.collision, &mut None)?);
                }
            }
        }
        assert_eq!(order, [SET_STATE, CREATE_PASSIVE_OBJECT, SET_STATE]);
        for p in [&actor, &replica] {
            assert_eq!(p.runtime.action.state, CharacterState::Standing);
            let bullet = &p.objects.instances[0];
            assert_eq!(bullet.network_identity().unwrap()[0], passive_network(seat));
            assert!(bullet.animation_path().ends_with("/atrandomshoot.ani"));
        }
        let bullet = actor.objects.instances[0].network_identity().unwrap();
        from.update(&mut actor, &room.collision, 11, &[&observer])?;
        from.collect_peer(owner, [0; 2], 11, &mut wire)?;
        // 队员发射时，怪物控制席的范围 ANI 先播完。延迟交付的两份 13 仍须各结算一次。
        if seat == 1 {
            replica.objects.advance(501, replica.runtime.position(), true)?;
        }
        let mut targets = std::collections::BTreeSet::new();
        for packet in transfer_hits(&mut to, &mut replica, &mut wire)? {
            assert_eq!(packet.attacker, bullet);
            assert!(targets.insert(packet.target));
        }
        assert_eq!(targets.len(), 2);
        check_hp(&mut from, &mut to, source, &[1, 1]);
        if seat == 1 {
            assert!(replica.objects.instances[0].attack_boxes().is_empty());
        }
        actor.objects.advance(501, actor.runtime.position(), true)?;
        actor.objects.publish_removals(&mut wire)?;
        assert_eq!(
            wire.iter().filter(|m| m.opcode == DESTROY_OBJECT).count(),
            1
        );
        for msg in &wire {
            if msg.opcode == DESTROY_OBJECT {
                let packet = ObjectMessage::decode(msg, [0; 2], owner, |_| None)?.unwrap();
                assert!(replica.receive_object(packet, seat, &room.collision, &mut None)?);
            }
        }
        replica
            .objects
            .advance(501, replica.runtime.position(), true)?;
        assert!(actor.objects.instances.is_empty() && replica.objects.instances.is_empty());
    }
    Ok(())
}
