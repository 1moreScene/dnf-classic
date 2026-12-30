//! 22270 的 13h 从真实主炮判交发出，两席使用不同的角色实例与怪物表。
use super::*;
use crate::character::{StateRequest, movement::MovementDirection, state::CharacterState};
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, HIT, HitPacket, SET_STATE, SetStatePacket};

/// 队员和队长轮流开炮、对侧管理怪物。目标端收到同一消息两次也只能扣一次生命。
#[test]
fn at_launcher_controller_and_target() -> Result<()> {
    let (a, maps) = antberr_archive();
    for seat in [0, 1] {
        let (room, mut source, party) = placement_with_maps(a, maps, 3, 0, 1)?;
        let mut target = Battle::load(a, maps, &room, false, 0)?;
        let (caster, victim) = if seat == 0 { (11, 22) } else { (22, 11) };
        source.install_control(caster, Some(party.clone()), 0);
        target.install_control(victim, Some(party), 0);
        for b in [&mut source, &mut target] {
            let monster = &mut b.monsters[0];
            monster.next_think = 10000;
            monster.hp = 100000;
            monster.set_master(Some(victim), 0);
        }
        let [x, y, _] = source.monsters[0].position();
        let right = x >= 450;
        let point = [(x + if right { -320 } else { 320 }) as f32, y as f32, 0.];
        let make = |local: bool| -> Result<PlayerCharacter> {
            let mut p = PlayerCharacter::load_job(a, 5, point, 0, 0, 60, 2)?;
            p.install_skills(a, &[[97, 1]])?;
            p.runtime.resources.facing = if right {
                MovementDirection::Right
            } else {
                MovementDirection::Left
            };
            p.runtime.network_identity = Some([0x111, caster]);
            p.runtime.controlling = local;
            p.objects.install_scene([0x111, caster], !local, [].into());
            p.update(0, &Default::default(), None)?;
            p.runtime.damage.clock = || 0;
            p.receive_state(&StateRequest {
                state: CharacterState::from_native(44),
                arguments: vec![0],
                priority: 1,
                sent: true,
            })?;
            Ok(p)
        };
        let (mut local, mut peer) = (make(true)?, make(false)?);
        let mut receiver = PlayerCharacter::load_job(a, 0, point, 0, 0, 60, 0)?;
        receiver.runtime.network_identity = Some([0x111, victim]);
        let mut delivered = 0;
        for t in (0..=8000).step_by(10) {
            local.update(t, &Default::default(), None)?;
            // 第二轮主炮已收到发射状态，观察席的动画尚未来得及推进到发射帧。
            if seat == 0 || !peer.objects.instances.iter().any(|o| o.received_state == Some(5)) {
                peer.update(t, &Default::default(), None)?;
            }
            let mut out = vec![];
            local.apply_notifications(Some(&mut out))?;
            local.objects.publish_creations(seat, &mut out)?;
            for msg in out.drain(..) {
                match msg.opcode {
                    CREATE_PASSIVE_OBJECT => {
                        assert!(peer.receive_ancient_trigger(&msg.body, seat)?)
                    }
                    SET_STATE => {
                        let packet = SetStatePacket::decode_body(&msg.body)?;
                        if packet.network_id == 0x111 {
                            peer.receive_state(&StateRequest {
                                state: CharacterState::from_native(packet.state.into()),
                                arguments: packet.arguments,
                                priority: 1,
                                sent: true,
                            })?;
                        } else {
                            peer.objects.receive_object_state(&packet, t)?;
                        }
                    }
                    _ => {}
                }
            }
            let Some(o) = local.objects.instances.iter().find(|o| {
                o.received_state == Some(5) && o.attack_enabled && !o.attack_boxes().is_empty()
            }) else {
                continue;
            };
            let uid = o.network_identity().unwrap();
            local.runtime.attributes.stuck_on_attack = -1000.;
            source.update(&mut local, &room.collision, t, &[&receiver])?;
            source.collect_peer([0x111, caster], [0; 2], t, &mut out)?;
            for msg in out.iter().filter(|m| m.opcode == HIT) {
                let packet = HitPacket::decode_body(&msg.body)?;
                if packet.attacker != uid {
                    continue;
                }
                assert!(!packet.stuck);
                assert!(target.receive_hit(&mut peer, packet.clone())?);
                assert!(!target.receive_hit(&mut peer, packet)?);
                delivered += 1;
            }
            if delivered >= 2 {
                break;
            }
        }
        assert_eq!(delivered, 2, "seat {seat} monster at {x},{y}");
        assert_eq!(source.monsters[0].hp, 100000);
        assert!(source.monsters[0].take_damage_reports().is_empty());
        assert!(target.monsters[0].hp < 100000);
        assert_eq!(target.monsters[0].take_damage_reports().len(), delivered);
    }
    Ok(())
}
