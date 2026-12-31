//! 原始职业动作、15h、13h、14h 与被抛身体的双方战斗回放。
use super::*;
use crate::{character::StateRequest, jobs::mage::MageState};
use dnf_protocol::peer::PassiveObjectHeader;

/// 一次控制端和一次观察端登记，同一身份在两边使用原技能等级和武器层。
fn witch(a: &Archive, skill: u8, local: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 3, [400., 230., 0.], 4, 0, 60, 4)?;
    p.install_skills(a, &[[skill, 1]])?;
    p.runtime.network_identity = Some([0x111, 11]);
    p.skill_environment.network_identity = p.runtime.network_identity;
    p.runtime.controlling = local;
    p.objects.install_scene([0x111, 11], !local, [].into());
    p.runtime.damage.clock = || 0;
    p.runtime.attributes.weapon_attack[1].base = 100;
    p.refresh_attributes()?;
    let state = if skill == 103 {
        MageState::AntiGravityStarter
    } else {
        MageState::FluoreColliderCast
    };
    p.receive_state(&StateRequest {
        state: CharacterState::for_job(state),
        arguments: vec![0, 2],
        priority: 1,
        sent: true,
    })?;
    Ok(p)
}

/// 688CA0 的受体方浮空、68853A 的施术者方身体碰撞和 5D5040 落地各发一次。
#[test]
fn witch_devices_monster_hits() -> Result<()> {
    for skill in [103, 105] {
        let (a, room, mut host, party) = map_fixture(3, 60)?;
        let mut guest = Battle::load(&a, &MapCatalog::load(&a)?, &room, false, 0)?;
        host.install_control(11, Some(party), 0);
        guest.install_control(22, Some(party), 0);
        for b in [&mut host, &mut guest] {
            let m = &mut b.monsters[0];
            m.set_master(Some(11), 0);
            m.position = [470., 230., 0.];
            m.next_think = i32::MAX;
            m.animation.advance(0)?;
            m.hp = m.max_hp();
        }
        let mut actor = witch(&a, skill, true)?;
        let mut peer = witch(&a, skill, false)?;
        if skill == 105 {
            use crate::action::{Candidate, Key, Kind};
            let owner = [0x111, 11];
            let me = Candidate {
                key: Key::Character(owner),
                network: Some(owner),
                kind: Kind::Character(3),
                team: Some(0),
                position: actor.runtime.position(),
                right: true,
                level: 60,
                hp: Some(actor.runtime.hp.value),
                max: None,
                mp: None,
                alive: true,
                confused: false,
                master: None,
                ai_target: None,
                attack: None,
                velocity: None,
            };
            for (p, local) in [(&mut actor, true), (&mut peer, false)] {
                p.objects.install_scene(
                    owner,
                    !local,
                    [
                        me,
                        host.monsters[0].object_candidate().context("目标已退场")?,
                    ]
                    .into(),
                );
                p.objects.hold_targets = host.monsters[0].hold_target().into_iter().collect();
            }
        }
        let mut hits = 0;
        let mut connected = false;
        for now in (10..8500).step_by(20) {
            for p in [&mut actor, &mut peer] {
                p.update(now, &Default::default(), None)?;
            }
            if let Some(mut q) = actor.runtime.pending_request().cloned() {
                q.sent = true;
                peer.receive_state(&q)?;
            }
            let effects = actor.take_device_effects();
            actor.apply_local_notifications()?;
            let mut packets = Vec::new();
            actor.objects.publish_creations(0, &mut packets)?;
            for msg in packets {
                assert!(peer.receive_mage_stationary_body(&msg.body, 0, now)?);
            }
            for msg in effects {
                assert!(peer.receive_device_effect(&msg.body)?);
                if msg.body[4] == 0 {
                    assert_eq!(msg.body.len(), 14);
                    assert!(!peer.receive_device_effect(&msg.body)?);
                    connected = true;
                }
            }
            let Some(o) = actor
                .objects
                .instances
                .iter()
                .find(|o| matches!(o.definition.index, 23047 | 23054) && o.attack_enabled)
            else {
                continue;
            };
            let m = &host.monsters[0];
            let target = m.identity();
            let bounds = if skill == 105 {
                assert!(connected, "碰撞机先命中后选敌，时刻 {now}");
                if o.history.objects.contains(&m.hit_key()) {
                    continue;
                }
                assert_eq!(o.scene_effects.len(), 5);
                let remote = peer
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.definition.index == 23054)
                    .unwrap();
                assert_eq!(remote.scene_effects.len(), 5);
                assert_eq!(remote.scene_effects[0].path, o.scene_effects[0].path);
                assert_eq!(
                    remote.scene_effects[4].position,
                    o.scene_effects[4].position
                );
                let frame = m.animation.current_frame().context("无受击帧")?;
                crate::collision::intersect_animation_boxes(
                    o.attack_box_slice(),
                    o.position(),
                    o.motion.right,
                    &frame.damage_boxes,
                    m.position(),
                    m.right,
                )
            } else {
                o.shock_contact(target, m.position(), m.hit_height())
            }
            .context("missing device contact")?;
            let attacker = o.peer_id.unwrap();
            let packet = crate::global::network::SendHitObjectPacketWithNoStuck(
                &mut actor, attacker, target, bounds,
            );
            let packet = HitPacket::decode_body(&packet.encode_body())?;
            assert!(
                host.receive_hit(&mut actor, packet.clone())?,
                "技能 {skill} {now}"
            );
            assert!(guest.receive_hit(&mut peer, packet.clone())?);
            assert!(!host.receive_hit(&mut actor, packet)?);
            let reports = host.monsters[0].take_damage_reports();
            assert_eq!(reports.len(), 1, "技能 {skill} {now}");
            let report = HpDamagePacket::decode_body(&reports[0].message().body)?;
            assert!(report.damage > 0 && report.applied > 0);
            assert!(guest.receive_damage(11, report, &room.collision)?);
            hits += 1;
            if skill == 105 {
                if host.monsters[0].eligible_for_grab() {
                    assert!(actor.wave_hold(target).is_some() && peer.wave_hold(target).is_some());
                }
                if hits == 3 {
                    break;
                }
                continue;
            }
            assert_eq!(host.monsters[0].state, State::Damage);
            for (n, z, expected) in [(0, 0., Some(23048)), (1, 80., None), (2, 0., Some(23049))] {
                host.monsters[0].position[2] = z;
                guest.monsters[0].position[2] = z;
                let mut out = vec![];
                host.sync_body_hits(&mut actor, true, now + n)?;
                actor.objects.publish_creations(0, &mut out)?;
                assert_eq!(out.len(), usize::from(expected.is_some()), "阶段 {n}");
                if let Some(index) = expected {
                    let body = &out[0].body;
                    assert_eq!(PassiveObjectHeader::decode(body)?.index, index);
                    assert!(!guest.receive_gravity_hit(&mut peer, 1, body, now + n)?);
                    assert!(guest.receive_gravity_hit(&mut peer, 0, body, now + n)?);
                    assert!(!guest.receive_gravity_hit(&mut peer, 0, body, now + n)?);
                    for p in [&actor, &peer] {
                        let child = p
                            .objects
                            .instances
                            .iter()
                            .find(|o| o.definition.index == u32::from(index))
                            .unwrap();
                        assert!(child.excludes_target(target));
                    }
                }
            }
            break;
        }
        assert_eq!(hits, if skill == 103 { 1 } else { 3 }, "技能 {skill}");
    }
    Ok(())
}
