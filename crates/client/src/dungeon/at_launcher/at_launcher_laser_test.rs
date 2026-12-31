//! 女枪控制席与观察席从正式副本路由收发 93、62、39 和 71，不直接调用接收处理器。
use super::*;

/// 换领队、左右朝向和满蓄条件。先对 93 发一次封印，再按本次条件开启，施放 62 后对照两席攻击。
#[test]
fn at_launcher_laser_party() -> Result<()> {
    let (mut assets, _font) = sources()?;
    for seat in 0..=1 {
        for (skill, object) in [(39, 22017), (71, 22237)] {
            let (mut room, mut local, mut actor, sender, id) = setup(&mut assets, seat, skill)?;
            let p = &mut actor.player;
            let slot = p
                .runtime
                .skill_input
                .entries
                .iter()
                .position(|s| *s == Some(93))
                .context("missing overheat panel slot")? as u8;
            p.runtime.skill_input.entries[1] = Some(62);
            let mut keys = BindingInputContext::default();
            let mut out = vec![];
            let mut seals = vec![];
            let mut release = None;
            let mut created = None;
            let mut retired = 0;
            let mut armed = false;
            let mut vision = false;
            for t in (0..=6200).step_by(20) {
                let map = room.world.collision_map();
                local.player.update(t, &Default::default(), Some(map))?;
                room.others[0]
                    .active
                    .player
                    .update(t, &Default::default(), Some(map))?;
                if t == 20 || seat == 1 && t == 100 {
                    assert_eq!(p.runtime.toggle_skill_command(slot, 93)?, Some(t == 20));
                }
                let b = &mut p.skill_environment.bindings;
                keys.primary.set_key(b.shortcuts[1], t == 40);
                keys.primary
                    .set_key(b.shortcuts[0], t >= 1000 && release.is_none());
                let held = b.sample(&mut keys, &mut p.runtime, true);
                p.update(t, &held, Some(map))?;
                p.apply_notifications(Some(&mut out))?;
                if p.skill_hold(skill)
                    .is_some_and(|h| h.active && h.progress >= if seat == 0 { 0.25 } else { 1. })
                {
                    release.get_or_insert(t + 20);
                }
                p.objects.publish_creations(seat, &mut out)?;
                out.extend(p.objects.take_messages());
                p.objects.publish_removals(&mut out)?;
                for msg in out.drain(..) {
                    let op = msg.opcode;
                    match op {
                        CHANGE_SKILL_EFFECT => {
                            let s = SkillEffectPacket::<1>::decode_body(&msg.body)?;
                            assert_eq!((s.skill, s.identity), (93, id));
                            seals.push(s.data[0]);
                        }
                        CREATE_PASSIVE_OBJECT => {
                            let h = PassiveObjectHeader::decode(&msg.body)?;
                            assert_eq!(
                                (h.owner, h.index, h.identity[0]),
                                (Some(id), object, passive_network(seat))
                            );
                            assert!(created.replace(h.identity).is_none());
                            if skill == 39 {
                                assert_eq!(release, Some(t));
                            }
                        }
                        DESTROY_OBJECT => retired += 1,
                        _ => {}
                    }
                    let object_state = if op == SET_STATE {
                        let packet = dnf_protocol::peer::SetStatePacket::decode_body(&msg.body)?;
                        if packet.network_id == passive_network(seat) {
                            assert_eq!(Some([packet.network_id, packet.object_id]), created);
                            assert_eq!(skill, 71);
                            assert!(matches!(packet.state, 3 | 4));
                            assert_eq!(packet.arguments.len(), if packet.state == 3 { 8 } else { 0 });
                            let mut invalid = packet.clone();
                            invalid.arguments.push(0);
                            let malformed = dnf_protocol::peer::ObjectMessage::State(invalid).message()?;
                            assert!(!room.receive(sender, malformed, &mut local, &assets.pvf)?);
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    };
                    let accepted = room.receive(sender, msg.clone(), &mut local, &assets.pvf)?;
                    if matches!(
                        op,
                        SET_STATE | CHANGE_SKILL_EFFECT | CREATE_PASSIVE_OBJECT | DESTROY_OBJECT
                    ) {
                        assert!(accepted, "seat={seat} skill={skill} t={t} op={op:X}");
                    }
                    if object_state || op == CREATE_PASSIVE_OBJECT {
                        assert!(!room.receive(sender, msg, &mut local, &assets.pvf)?);
                    }
                }
                let remote = &mut room.others[0].active.player;
                p.advance_particles(&assets.pvf)?;
                remote.advance_particles(&assets.pvf)?;
                remote.objects.publish_creations(1 - seat, &mut out)?;
                out.extend(remote.objects.take_messages());
                remote.objects.publish_removals(&mut out)?;
                assert!(out.is_empty(), "observer echoed {out:?}");
                if p.runtime.common_skills.active(62) {
                    assert!(remote.runtime.common_skills.active(62));
                    vision = true;
                }
                for o in p.objects.instances.iter().filter(|o| !o.dead) {
                    let other = remote
                        .objects
                        .instances
                        .iter()
                        .find(|v| v.network_identity() == created && !v.dead)
                        .context("missing peer projectile")?;
                    assert_eq!(
                        (other.received_state, other.motion.right),
                        (o.received_state, seat == 0)
                    );
                    if o.attack_enabled
                        && !o.attack_boxes().is_empty()
                        && (skill == 39 || o.received_state == Some(4))
                    {
                        let left = o.attack.as_ref().context("missing attack")?;
                        let right = other.attack.as_ref().context("missing peer attack")?;
                        assert_eq!(
                            (left.damage, left.damage_bonus, left.stuck),
                            (right.damage, right.damage_bonus, right.stuck)
                        );
                        armed = true;
                    }
                }
            }
            assert_eq!(seals, if seat == 0 { vec![1] } else { vec![1, 0] });
            assert!(release.is_some() && vision && created.is_some() && armed);
            assert_eq!(retired, 1);
            assert!(
                p.objects.instances.is_empty()
                    && room.others[0].active.player.objects.instances.is_empty()
            );
        }
    }
    Ok(())
}
