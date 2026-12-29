//! 原技能表、带归属的被动对象、真实 13 回调与 15 编解码。测试不改动归档或角色数据库。
use super::*;
use crate::{
    character::active_status::ActiveStatusSource,
    combat::{
        character_hit::{HitCharacter, receive_attack_hit},
        damage::DamageRules,
    },
    jobs::player::PlayerCharacter,
    skill::{SkillDataSource, SkillModification},
};
use dnf_protocol::peer::{ActiveStatusPacket, HitPacket, passive_network};

const TARGET: Identity = [0x111, 22];

/// 角色和远端各自安装女枪实际技能表，PvP 使用公共平衡参数。
fn expert(a: &Archive, remote: bool, rank: u8, pvp: bool) -> Result<PlayerCharacter> {
    let mut actor = PlayerCharacter::load_job(a, 5, [300., 300., 0.], 0, 0, 60, 4)?;
    actor.runtime.network_identity = Some([0x111, 11]);
    actor.install_skills(a, &[[1, 1], [30, 1], [56, 1], [99, rank]])?;
    if pvp {
        let table = Arc::new(
            dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
                .pvp_equalization()?,
        );
        actor.install_pvp_skills(a, &table, &[])?;
    }
    actor.objects.install_scene([0x111, 11], remote, [].into());
    actor.runtime.controlling = !remote;
    actor.update(0, &Default::default(), None)?;
    actor.runtime.damage.clock = || 0;
    Ok(actor)
}

/// 用真 OBJ 建父实例。银弹、爆炎弹的两个数模拟发射快照，99 在发射后改列。
fn parent(a: &Archive, actor: &mut PlayerCharacter, id: u32, right: bool) -> Result<()> {
    let template = if matches!(id, 42006 | 22213) {
        22001
    } else {
        id
    };
    actor.objects.create_stationary(
        Arc::new(ObjectDefinition::load(a, template)?),
        [200, 100, 80],
        right,
        0,
        0,
        (passive_network(1), Some(55)),
    )?;
    let o = &mut actor.objects.instances[0];
    if matches!(id, 42006 | 22213) {
        o.gunner_bullet = true;
        o.install_elemental_bullet([-61, 7], Arc::new(ObjectDefinition::load(a, id)?), 2, true);
        // 受体防御应答为零和库存用尽都不会登记接触，此时不读取强化技能。
        assert!(
            o.reinforcement(
                TARGET,
                SkillSource {
                    skills: &actor.runtime.skills,
                    modifier: &mut actor.skill_environment.modifier,
                }
            )
            .is_none()
        );
    } else if id == 22219 {
        assert!(
            o.reinforcement(
                TARGET,
                SkillSource {
                    skills: &actor.runtime.skills,
                    modifier: &mut actor.skill_environment.modifier
                }
            )
            .is_none()
        );
        o.apply_creation_data(&[244, 1, 200, 0])?;
        assert!(o.grenade_state(4, 0)?);
    }
    Ok(())
}

/// 同一角色的两发银弹倒序返回，第三发切断 +528。逐一核对创建者和仅一次的接触资格。
#[test]
fn gunner_ammo_parallel_contacts() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let net = passive_network(1);
    let mut host = expert(&a, false, 1, false)?;
    let mut peer = expert(&a, true, 1, false)?;
    let bullet = Arc::new(ObjectDefinition::load(&a, 22001)?);
    let child = Arc::new(ObjectDefinition::load(&a, 42006)?);
    let targets = [TARGET, [0x111, 23], [0x111, 24]];
    let contact = CollisionBox::from_bounds([100, 200, 80, 10, 10, 10]);
    for actor in [&mut host, &mut peer] {
        for (i, target) in targets.into_iter().enumerate() {
            actor.objects.create_stationary(
                bullet.clone(),
                [200, 100, 80],
                true,
                0,
                0,
                (net, Some(55 + i as u16)),
            )?;
            let object = &mut actor.objects.instances[i];
            object.gunner_bullet = true;
            object.install_elemental_bullet([-61, 7], child.clone(), 2, true);
            if i == 2 {
                object.master = None;
            }
            object.bullet_contact(target, [100, 200, 0], contact, Some(&[7]), 1, || 30)?;
        }
    }
    for i in [1, 0, 2] {
        let mut messages = Vec::new();
        let n = host
            .objects
            .shoot_bullet_impact(i, targets[i], 1, &mut messages)?
            .unwrap();
        let packet = StationaryObjectPacket::<21>::decode_body(&messages[0].body)?;
        let shot = host.objects.instances[i].peer_id;
        let role = host.runtime.network_identity;
        assert_eq!(packet.owner, if i == 2 { shot } else { role });
        let mut wrong = packet.clone();
        wrong.owner = if i == 2 { role } else { shot };
        assert_eq!(
            peer.objects.receive_bullet_contact(&wrong, net, 1)?,
            Some(false)
        );
        assert_eq!(
            peer.objects.receive_bullet_contact(&packet, net, 1)?,
            Some(true)
        );
        let parent = if i == 2 {
            Some(peer.objects.instances[i].candidate().key)
        } else {
            role.map(Key::Character)
        };
        assert_eq!(peer.objects.instances[n].candidate().master, parent);
        assert_eq!(
            peer.objects.receive_bullet_contact(&packet, net, 1)?,
            Some(false)
        );
    }
    Ok(())
}

/// 一级、七级 PvP、改动二十六列的十级，核对发射后切换和创建后保持。
#[test]
fn at_spitfire_reinforcement_hit_and_peer() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let rules = DamageRules::load(&a)?;
    for (rank, pvp) in [(1, false), (7, true), (10, false)] {
        for (id, col, start) in [
            (22213, 0, 2),
            (22219, 1, 9),
            (42006, 16, 18),
            (22259, 17, 22),
        ] {
            let mut host = expert(&a, false, rank, pvp)?;
            let mut peer = expert(&a, true, rank, pvp)?;
            let mut row = vec![];
            let mut damage = 0;
            let right = rank != 7;
            for actor in [&mut host, &mut peer] {
                parent(&a, actor, id, right)?;
                let s = actor.runtime.skills.skills.get_mut(&99).unwrap();
                assert_eq!(s.level, i32::from(rank));
                assert_eq!(s.data.level_info.len(), 26);
                let r = usize::from(rank) - 1;
                if rank == 10 {
                    for (n, values) in s.data.level_info.iter_mut().enumerate() {
                        values[r] += n as i32 + 1;
                    }
                    s.data.level_info[start][r] = 10000;
                    s.data.level_info[start + 1][r] = 90;
                }
                row = s.data.level_info.iter().map(|values| values[r]).collect();
                damage = if col == 1 {
                    s.fixed_damage(col, None)
                } else {
                    s.attack_percent(col, None)
                };
                let mut victim = expert(&a, actor.runtime.controlling, 1, false)?;
                victim.runtime.network_identity = Some(TARGET);
                let mut o = actor.objects.instances.pop().unwrap();
                let hit = HitPacket {
                    attacker: o.local_identity(),
                    target: TARGET,
                    contact_x_bits: 190f32.to_bits(),
                    contact_remaining: [100, 75, 20, 0, 10],
                    stuck: false,
                    random_seed: 123,
                };
                let result = receive_attack_hit(&hit, actor, &mut victim, &rules, Some(&mut o))?;
                assert!(result.received, "{id}");
                assert!(o.gunner_contact_pending(), "{id}");
                actor.objects.instances.push(o);
                for values in &mut actor
                    .runtime
                    .skills
                    .skills
                    .get_mut(&99)
                    .unwrap()
                    .data
                    .level_info
                {
                    values[r] = 0;
                }
            }
            let mut out = vec![];
            assert!(
                peer.objects
                    .shoot_gunner_contact(0, TARGET, 1, &mut out)?
                    .is_none()
            );
            assert!(out.is_empty());
            let child = host.objects.shoot_gunner_contact(0, TARGET, 1, &mut out)?;
            assert_eq!(child.is_some(), id != 22213);
            assert!(
                host.objects
                    .shoot_gunner_contact(0, TARGET, 1, &mut out)?
                    .is_none()
            );
            assert_eq!(out.len(), 1);
            let net = passive_network(1);
            let (p, bytes) = StationaryObjectPacket::<0>::decode_stationary_data(&out[0].body)?;
            assert_eq!(p.owner, host.runtime.network_identity);
            assert_eq!(p.identity[0], net);
            assert_eq!(host.objects.instances[1].candidate().master, p.owner.map(Key::Character));
            assert_eq!(p.direction, right.into());
            assert_eq!(p.parameter, if id == 22219 { damage } else { 0 });
            assert_eq!(
                (p.index, bytes.len()),
                match id {
                    22213 => (22213, 30),
                    22219 => (42004, 51),
                    _ => (42006, 42),
                }
            );
            if id == 22213 {
                let packet = StationaryObjectPacket::<30>::decode_body(&out[0].body)?;
                let mut bad = packet.clone();
                bad.data[20] ^= 1;
                assert_eq!(peer.objects.receive_flame(&bad, net, 1)?, Some(false));
                assert_eq!(peer.objects.receive_flame(&packet, net, 1)?, Some(true));
                assert_eq!(peer.objects.receive_flame(&packet, net, 1)?, Some(false));
            } else {
                let mut bad = bytes.to_vec();
                bad[26] ^= 1;
                assert_eq!(
                    peer.objects.receive_reinforcement(&p, &bad, net, 1)?,
                    Some(false)
                );
                assert_eq!(
                    peer.objects.receive_reinforcement(&p, bytes, net + 1, 1)?,
                    Some(false)
                );
                let mut wrong = p.clone();
                wrong.position[0] += 1;
                assert_eq!(
                    peer.objects.receive_reinforcement(&wrong, bytes, net, 1)?,
                    Some(false)
                );
                assert_eq!(
                    peer.objects.receive_reinforcement(&p, bytes, net, 1)?,
                    Some(true)
                );
                assert_eq!(
                    peer.objects.receive_reinforcement(&p, bytes, net, 1)?,
                    Some(false)
                );
                let hit = CNTemporaryHitData::decode(&bytes[..18])?;
                if id == 22219 {
                    assert_eq!(p.position, [0; 3]);
                    assert_eq!(hit.contact.size, [20., 0., 10.]);
                } else {
                    assert_eq!(hit.contact.size, [0.; 3]);
                    assert_eq!(hit.contact.origin, p.position.map(f32::from));
                    assert_eq!(p.position[1], 301);
                }
            }
            let expected = if start < 16 {
                ActiveStatus::Burn
            } else {
                ActiveStatus::Lightning
            };
            for actor in [&mut host, &mut peer] {
                let obj = &actor.objects.instances[1];
                let atk = obj.attack.as_ref().unwrap();
                assert_eq!(
                    atk.damage_bonus,
                    match id {
                        22219 => 0,
                        22259 => damage - 100,
                        _ => damage - 61,
                    }
                );
                if id == 22219 {
                    assert!(!atk.weapon_damage_apply);
                    assert_eq!(atk.damage, damage as f32);
                }
                let status = &atk.active_status[0];
                assert_eq!(status.status, expected as i32);
                assert_eq!(status.probability, row[start] as f32 * 0.1);
                assert_eq!(
                    (status.level, status.duration),
                    (row[start + 1], row[start + 2])
                );
                let mut params = row[start + 3..start + 3 + expected.parameter_count()].to_vec();
                if expected == ActiveStatus::Burn {
                    params[2] = i32::from(params[2] != 0);
                }
                assert_eq!(status.parameters, params);
            }
            if rank == 10 {
                let attack = host.objects.instances[1].attack.clone().unwrap();
                let source = ActiveStatusSource {
                    identity: Some(p.identity),
                    parent: p.owner,
                    level: 60,
                    user: true,
                    ..Default::default()
                };
                for actor in [&mut host, &mut peer] {
                    actor.runtime.apply_attack_statuses(&attack, source)?;
                }
                assert!(host.runtime.has_active_status(expected));
                assert!(!peer.runtime.has_active_status(expected));
                let messages = &host.runtime.resources.statuses.outgoing;
                assert_eq!(messages.len(), 1);
                let status = ActiveStatusPacket::decode_body(&messages[0].message()?.body)?;
                assert!(peer.runtime.receive_active_status(&status, source)?);
                assert!(peer.runtime.has_active_status(expected));
                assert!(peer.runtime.resources.statuses.outgoing.is_empty());
            }
            if let Some(i) = child {
                let obj = &mut host.objects.instances[i];
                assert!(obj.take_single_contact(TARGET).is_some());
                assert!(obj.take_single_contact(TARGET).is_none());
                obj.finish_native_contact_attempt()?;
                assert!(obj.dead);
                peer.objects.receive_destroy(p.identity)?;
            }
        }
    }
    Ok(())
}

/// 火属性异常接受装备和附加对象修正，光属性异常明传空指针。四个伤害入口都取所有者。
#[test]
fn at_spitfire_reinforcement_owner() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for (kind, col, first, fire) in [
        (Ammunition::Flame, 0, 2, true),
        (Ammunition::Grenade, 1, 9, true),
        (Ammunition::Silver, 16, 18, false),
        (Ammunition::Napalm, 17, 22, false),
    ] {
        let mut actor = expert(&a, false, 1, false)?;
        let before = actor.skill_source().weapon_reinforce(kind).unwrap();
        for index in [col, first] {
            actor.skill_environment.modifier.slots[9]
                .equipment
                .push(SkillModification {
                    job: 5,
                    skill: 99,
                    index,
                    source: SkillDataSource::LevelInfo,
                    operation: 0,
                    amount: 10,
                    mode: 3,
                });
        }
        let after = actor.skill_source().weapon_reinforce(kind).unwrap();
        assert_eq!(after.damage, before.damage + 10);
        assert_eq!(after.tail != before.tail, fire);
        actor.skill_environment.modifier.job = 2;
        assert!(actor.skill_source().weapon_reinforce(kind).is_none());
        actor.skill_environment.modifier.job = 5;
        actor.runtime.skills.skills.get_mut(&99).unwrap().level = 0;
        assert!(actor.skill_source().weapon_reinforce(kind).is_none());
    }
    Ok(())
}
