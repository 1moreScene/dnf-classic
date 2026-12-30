//! 71B400、67D271 与 5F65F0 共用同一个真实枪械、技能和物件时钟。
use super::*;
use crate::{
    character::{active_status::ActiveStatus, input::LogicalKey},
    combat::{character_hit::receive_attack_hit, damage::DamageRules},
};
use dnf_protocol::peer::HitPacket;

/// 53 的眩晕列和 99 的感电列设置成不同的值，两端各自安装。
pub(super) fn goddess(a: &Archive, remote: bool, rank: u8) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 5, [700., 300., 0.], 0, 0, 60, 4)?;
    let owner = [0x111, 11];
    p.runtime.network_identity = Some(owner);
    p.runtime.controlling = !remote;
    p.runtime.physics.locally_controlled = !remote;
    p.objects.install_scene(owner, remote, [].into());
    p.install_skills(a, &[[53, rank], [57, 5], [99, 1]])?;
    p.runtime.skill_input.entries[0] = Some(NAPALM);
    p.runtime.resources.facing = if rank == 1 {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    if rank == 7 {
        let s = p.runtime.skills.skills.get_mut(&53).unwrap();
        for (n, c) in s.data.static_data.iter_mut().enumerate() {
            *c += n as i32 + 1;
        }
        for (n, c) in s.data.level_info.iter_mut().enumerate() {
            c[6] += n as i32 + 1;
        }
        s.data.level_info[1][0] += 7;
    }
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 10,
            ..Default::default()
        });
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 从已登记的爆炸复制真实接触。持续区域上不允许登记额外 42006。
fn contact(a: &Archive, p: &mut PlayerCharacter, rules: &DamageRules) -> Result<()> {
    let target = [0x111, 13];
    let mut other = goddess(a, p.runtime.controlling, 1)?;
    other.runtime.network_identity = Some(target);
    let i = p
        .objects
        .instances
        .iter()
        .position(|o| o.definition.index == 22259)
        .unwrap();
    let mut o = p.objects.instances.remove(i);
    let packet = HitPacket {
        attacker: o.local_identity(),
        target,
        contact_x_bits: 700f32.to_bits(),
        contact_remaining: [300, 60, 20, 0, 10],
        stuck: false,
        random_seed: 173,
    };
    assert!(receive_attack_hit(&packet, p, &mut other, rules, Some(&mut o))?.received);
    assert!(o.gunner_contact_pending());
    p.objects.instances.insert(i, o);
    Ok(())
}

/// 两种施放速度下实测双端、击中停顿、满蓄、未蓄和落地后 99 的新值。99 的 15h 来源必须是 22259。
#[test]
fn at_spitfire_photon_charge_and_hit() -> Result<()> {
    let a = crate::test_archive()?;
    let rules = DamageRules::load(&a)?;
    for rank in [1, 7] {
        let mut host = goddess(&a, false, rank)?;
        let mut peer = goddess(&a, true, rank)?;
        // 04h 尚未追上控制端。提前和正常收到的 15h 都应取发射端的枪口。
        peer.runtime.physics.axes[0].position += 11.;
        peer.runtime.physics.axes[1].position -= 5.;
        let s = &host.runtime.skills.skills[&53];
        let data = |i| s.level_data(i, s.level, None);
        let rate = |i| {
            if rank == 1 {
                100
            } else {
                s.static_data(i, None)
            }
        };
        let flight = s.attack_percent(0, None) * rate(3) / 100 - 100;
        let diameter = data(1) * rate(4) / 100;
        let radius = data(2) * rate(5) / 100 / 2;
        let duration = data(6);
        let stun = [data(7), data(8), data(9)];
        let mut frames = [false; 3];
        let mut spark = [false; 2];
        host.runtime.damage.clock = || 0;
        host.particles.set_effect_rate(2);
        let mut keys = BindingInputContext::default();
        let mut full = false;
        let mut paused = None;
        let mut counts = [0; 4];
        let mut extra = None;
        let mut hits = AreaHits::default();
        let mut changes = [AuraChanges::default(), AuraChanges::default()];
        for now in (10..duration + 5000).step_by(10) {
            sample(&mut host, &mut keys, now, now == 10 || rank == 7 && !full)?;
            peer.update(now, &Default::default(), None)?;
            let mut out = vec![];
            host.apply_notifications(Some(&mut out))?;
            let progress = host.skill_hold(53).unwrap();
            if rank == 7 && progress.progress > 0. && paused.is_none() {
                host.runtime.pause_for_hit(80)?;
                peer.runtime.pause_for_hit(80)?;
                paused = Some((now, progress.progress));
            }
            if let Some((t, f)) = paused
                && now - t < 80
            {
                assert_eq!(progress.progress, f);
            }
            full |= progress.active && progress.progress == 1.;
            // update 已推进角色所属物件。这里只向场景交付 67DC69 的散点和后续 PTL。
            host.advance_particles(&a)?;
            for particle in &host.particles.particles {
                if let crate::particle_scene::Visual::Animation(path, _) = &particle.visual {
                    let key = path.to_ascii_lowercase();
                    if key.ends_with("/areaspark.ani") {
                        assert!(particle.overlay.is_none());
                        spark[0] = true;
                    }
                    spark[1] |= key.ends_with("/spark1.ani") || key.ends_with("/spark2.ani");
                }
            }
            host.objects.publish_creations(1, &mut out)?;
            host.objects.publish_removals(&mut out)?;
            out.extend(host.objects.take_messages());
            for msg in out {
                match msg.opcode {
                    SET_STATE => {
                        let s = SetStatePacket::decode_body(&msg.body)?;
                        if Some([s.network_id, s.object_id]) == host.runtime.network_identity {
                            peer.receive_state(&StateRequest {
                                state: CharacterState::from_native(s.state.into()),
                                arguments: s.arguments,
                                priority: 1,
                                sent: true,
                            })?;
                        }
                    }
                    CHANGE_SKILL_EFFECT => {
                        let release = SkillEffectPacket::<4>::decode_body(&msg.body)?;
                        assert!(peer.receive_napalm_release(release.clone())?);
                        assert!(!peer.receive_napalm_release(release)?);
                        counts[0] += 1;
                    }
                    CREATE_PASSIVE_OBJECT if PassiveObjectHeader::decode(&msg.body)?.moving => {
                        let p = Packet::decode_particle(&msg.body)?;
                        assert_eq!((p.index, p.data.len(), p.parameter), (22258, 28, duration));
                        assert_eq!(p.motion.right, rank == 1);
                        let mut bad = p.clone();
                        bad.data[23] ^= 1;
                        assert!(!peer.receive_napalm(bad, 1, now)?);
                        assert_ne!(host.runtime.position(), peer.runtime.position());
                        let mut bad = p.clone();
                        bad.motion.gravity ^= 1;
                        assert!(!peer.receive_napalm(bad, 1, now)?);
                        assert!(peer.receive_napalm(p.clone(), 1, now)?);
                        assert_eq!(
                            peer.objects.instances[0].motion.spawn.position,
                            p.motion.position.map(|v| v as f32)
                        );
                        assert!(!peer.receive_napalm(p, 1, now)?);
                        for who in [&mut host, &mut peer] {
                            let o = &who.objects.instances[0];
                            assert!(!o.attack_enabled && !o.gunner_contact_pending());
                            let atk = o.attack.as_ref().unwrap();
                            let slot = &atk.active_status[0];
                            assert_eq!(slot.status, ActiveStatus::Stun as i32);
                            assert_eq!(slot.probability, stun[0] as f32 * 0.1);
                            assert_eq!((slot.level, slot.duration), (stun[1], stun[2]));
                            assert_eq!(
                                atk.damage,
                                who.runtime.skills.skills[&53].fixed_damage(5, None) as f32
                            );
                            // 施放后、落地前改变 99，保持 53 快照。
                            who.runtime
                                .skills
                                .skills
                                .get_mut(&99)
                                .unwrap()
                                .data
                                .level_info[17][0] = 153;
                        }
                        counts[1] += 1;
                    }
                    CREATE_PASSIVE_OBJECT => {
                        let child = StationaryObjectPacket::<2>::decode_body(&msg.body)?;
                        assert_eq!((child.index, child.parameter), (22259, flight));
                        assert_eq!(i32::from(u16::from_le_bytes(child.data)), diameter);
                        assert_eq!(peer.receive_source_child(&child, 1, now)?, Some(true));
                        assert_eq!(peer.receive_source_child(&child, 1, now)?, Some(false));
                        for who in [&mut host, &mut peer] {
                            contact(&a, who, &rules)?;
                        }
                        let mut follow = vec![];
                        assert!(
                            peer.objects
                                .shoot_gunner_contact(1, [0x111, 13], now, &mut follow)?
                                .is_none()
                        );
                        let index = host
                            .objects
                            .shoot_gunner_contact(1, [0x111, 13], now, &mut follow)?
                            .unwrap();
                        assert_eq!(follow.len(), 1);
                        let (p, tail) =
                            StationaryObjectPacket::<0>::decode_stationary_data(&follow[0].body)?;
                        assert_eq!(
                            (p.index, p.owner, tail.len()),
                            (42006, host.runtime.network_identity, 42)
                        );
                        assert_eq!(
                            peer.objects.receive_reinforcement(
                                &p,
                                tail,
                                passive_network(1),
                                now
                            )?,
                            Some(true)
                        );
                        for who in [&host, &peer] {
                            let atk = who.objects.instances[index].attack.as_ref().unwrap();
                            assert_eq!(atk.damage_bonus, 53);
                            assert_eq!(atk.active_status[0].status, ActiveStatus::Lightning as i32);
                        }
                        let o = &mut host.objects.instances[index];
                        assert!(o.take_single_contact([0x111, 13]).is_some());
                        o.finish_native_contact_attempt()?;
                        extra = Some(p.identity);
                        counts[2] += 1;
                    }
                    DESTROY_OBJECT => {
                        let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
                        peer.objects.receive_destroy(id)?;
                        if Some(id) != extra {
                            counts[3] += 1;
                        }
                    }
                    _ => {}
                }
            }
            if let Some(o) = host
                .objects
                .instances
                .iter()
                .find(|o| o.definition.index == 22258 && o.attack_enabled)
            {
                assert_eq!(o.attached.len(), 2);
                assert!((o.attached[0].scale - radius as f32 / 225.).abs() < 0.0001);
                let path = o.attached[0].path.to_ascii_lowercase();
                let index = ["areaappear1.ani", "area1.ani", "areadisappear1.ani"]
                    .iter()
                    .position(|name| path.ends_with(name))
                    .unwrap();
                frames[index] = true;
                assert!(
                    o.attached
                        .iter()
                        .all(|layer| layer.clock.alpha_override.is_none())
                );

                // 22259 只验证初爆和感电。持续电场由 22258 自己选择光环成员并交付 13h。
                let (mut candidate, member) = target(2, 1, o.position());
                candidate.key = Key::Character(member.identity);
                candidate.kind = Kind::Apc;
                for (who, updates) in [&mut host, &mut peer].into_iter().zip(&mut changes) {
                    updates.begin(&[member]);
                    updates.source(&who.runtime, who.skill_environment.modifier.mode);
                    who.objects.install_scene(
                        who.runtime.network_identity.unwrap(),
                        !who.runtime.controlling,
                        vec![candidate].into(),
                    );
                    who.objects.scan_object_auras(now, 0, &[member], updates);
                }
                let area = host.objects.instances.iter_mut()
                    .find(|obj| obj.definition.index == 22258).unwrap();
                if let Some((bounds, flags)) = area.take_native_contact_for(candidate.key) {
                    assert_eq!(flags, [1, 1]);
                    hits.receive(&mut peer, area, member.identity, bounds, rank == 7);
                }
            }
            if counts[3] >= 2 {
                break;
            }
        }
        assert_eq!(full, rank == 7);
        assert_eq!(frames, [true; 3]);
        hits.verify();
        assert_eq!(spark, [true; 2]);
        assert_eq!(counts, [1, 1, 1, 2]);
        assert!(peer.objects.take_messages().is_empty());
    }
    Ok(())
}

/// 指令序列启动后保持 SKILL，换房应撤销射击、附层和待发送许可。
#[test]
fn at_spitfire_photon_command_leave() -> Result<()> {
    let a = crate::test_archive()?;
    let mut p = goddess(&a, false, 1)?;
    let mut keys = BindingInputContext::default();
    let b = &p.skill_environment.bindings;
    let sequence = [
        LogicalKey::Left,
        LogicalKey::Down,
        LogicalKey::Right,
        LogicalKey::Skill,
    ]
    .map(|k| b.keys[&(k as i32)].key);
    let mut started = false;
    for now in (20..=2000).step_by(20) {
        for (i, key) in sequence.into_iter().enumerate() {
            let at = 20 + 40 * i as i32;
            keys.primary
                .set_key(key, if i == 3 { now >= at } else { now == at });
        }
        let held = p
            .skill_environment
            .bindings
            .sample(&mut keys, &mut p.runtime, true);
        p.update(now, &held, None)?;
        p.apply_local_notifications()?;
        if p.skill_hold(53).unwrap().progress > 0. {
            started = true;
            p.leave_room_objects(now)?;
            p.place_in_scene(1234, now, [420, 340])?;
            break;
        }
    }
    assert!(started);
    assert!(!p.skill_hold(53).unwrap().active);
    assert!(p.objects.instances.is_empty() && p.take_napalm_release().is_none());
    Ok(())
}
