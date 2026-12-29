//! 手弩的 675F10 位移碰撞与 6791A0 注销，使用正式的 PTL、15 和 17。
use super::*;
use crate::{
    collision::CollisionBox,
    jobs::{basic::BasicJob, gunner::Gunner},
    particle::Emitter,
    world::CNRDMap,
};
use dnf_protocol::peer::{DESTROY_OBJECT, DestroyObjectPacket, PassiveObjectPacket};

/// 以归档内的手弩模板发射。固定随机输入以便对比两席的终点和角度。
fn bullet(
    p: &mut PlayerCharacter,
    gun: &Gunner,
    mode: usize,
    right: bool,
    silver: bool,
    direct: bool,
) -> Result<PassiveObjectPacket> {
    let owner = p.runtime.network_identity.unwrap();
    p.objects.install_scene(owner, false, Arc::from([]));
    if silver {
        BulletBuff::read(&p.runtime, &mut p.skill_environment).apply(&mut p.runtime, 0)?;
    }
    let emitter = &gun.emitters[mode];
    let origin = [if right { 200. } else { 24. }, 100., 80.];
    emitter.emit(&mut Emitter::new(0), &mut p.objects, 0, origin, right, || 0)?;
    let o = &mut p.objects.instances[0];
    gun.install_shot(
        o,
        &mut p.runtime,
        &mut p.skill_environment.modifier,
        mode,
        direct.then_some(6),
        false,
    )?;
    emitter.register_emission(o, owner)?;
    let mut out = vec![];
    p.objects.publish_creations(0, &mut out)?;
    assert_eq!(out.len(), 1);
    PassiveObjectPacket::decode_body(&out[0].body)
}

/// 平射在非零高度越过实际地图边界，跳射不传地图，直接按 PTL 的高度越过地面。
#[test]
fn gunner_ammo_bowgun_collision() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let gun = Gunner::load(&a, BasicJob::Gunner, GunnerWeapon::Bowgun)?;
    let wall = CNRDMap {
        tiles: vec![vec![[0; 14]; 80]],
        extended_tiles: vec![],
        virtual_movable_area: vec![],
        passive_objects: vec![],
    };
    for (mode, map, now) in [(0, Some(&wall), 100), (2, None, 240)] {
        for (right, silver) in [(true, false), (false, false), (true, true), (false, true)] {
            let (mut p, mut peer) = (player(&a)?, player(&a)?);
            let packet = bullet(&mut p, &gun, mode, right, silver, false)?;
            let id = packet.identity;
            let owner = p.runtime.position();
            peer.runtime.controlling = false;
            peer.objects
                .install_scene(packet.owner, true, Arc::from([]));
            if silver {
                BulletBuff::read(&peer.runtime, &mut peer.skill_environment)
                    .apply(&mut peer.runtime, 0)?;
            }
            let copy = gun.emitters[mode].receive_emission(&mut peer.objects, 0, packet)?;
            gun.install_shot(
                copy,
                &mut peer.runtime,
                &mut peer.skill_environment.modifier,
                mode,
                None,
                false,
            )?;
            for actor in [&mut p, &mut peer] {
                assert!(actor.objects.instances[0].collision.is_none());
                actor.objects.advance_on_map(now, owner, true, map)?;
            }
            assert!(p.objects.instances.is_empty());
            assert!(peer.objects.effects.is_empty());
            let position = peer.objects.instances[0].position();
            assert_eq!(position[2] < 0, mode == 2);
            assert!(peer.objects.instances[0].motion_emitters.is_empty());
            peer.objects.advance_on_map(now + 20, owner, true, map)?;
            assert_eq!(peer.objects.instances[0].position(), position);
            let mut out = vec![];
            p.objects.publish_removals(&mut out)?;
            p.objects.publish_removals(&mut out)?;
            assert_eq!(out.len(), 1);
            assert_eq!(out[0].opcode, DESTROY_OBJECT);
            assert_eq!(DestroyObjectPacket::decode_body(&out[0].body)?.0, id);
            peer.objects.receive_destroy(id)?;
            peer.objects.receive_destroy(id)?;
            peer.objects.advance_on_map(now + 40, owner, true, map)?;
            let path = if silver {
                "/silverbowgun.ani"
            } else {
                "/normalbowgun.ani"
            };
            let rotation = p.objects.effects[0].animation.rotation;
            for actor in [&mut p, &mut peer] {
                assert!(actor.objects.instances.is_empty());
                assert_eq!(actor.objects.effects.len(), 1);
                let tail = &actor.objects.effects[0];
                assert!(tail.path.ends_with(path));
                assert_eq!(tail.position, position);
                assert_eq!(tail.right, right);
                assert_eq!(tail.animation.rotation, rotation);
                assert!(tail.follow_target.is_none());
                actor.objects.advance(5000, owner, true)?;
                assert!(actor.objects.effects.is_empty());
            }
        }
    }
    Ok(())
}

/// 没有位移碰撞时，吞弹不补箭尾，到期不回用贯穿目标，踏射的直接接触只生成一份。
#[test]
fn gunner_ammo_bowgun_exit() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let gun = Gunner::load(&a, BasicJob::Gunner, GunnerWeapon::Bowgun)?;
    for (contact, direct) in [(false, false), (true, false), (true, true)] {
        let mut p = player(&a)?;
        p.install_skills(&a, &[[6, 1], [30, 1]])?;
        let packet = bullet(&mut p, &gun, 0, true, true, direct)?;
        let owner = p.runtime.position();
        let o = &mut p.objects.instances[0];
        if contact {
            o.bullet_contact(
                [0x111, 99],
                [200, 100, 0],
                CollisionBox::from_bounds([200, 100, 80, 10, 10, 10]),
                None,
                0,
                || 0,
            )?;
        }
        if !contact || direct {
            o.destroy()?;
            o.destroy()?;
        }
        p.objects.advance(packet.motion.life, owner, true)?;
        assert!(p.objects.instances.is_empty());
        assert_eq!(p.objects.effects.len(), usize::from(direct));
        if direct {
            assert!(p.objects.effects[0].path.ends_with("/silverbowgun.ani"));
            // 弹体朝右但与受体同 X，679E60 的 setl 写 0，直接箭尾朝左。
            assert!(!p.objects.effects[0].right);
        }
    }
    Ok(())
}

/// 同一枚银弹先贯穿第一名受体，随后在第二名受体处 STUCK 并停止。两席各只生成一份箭尾。
#[test]
fn gunner_ammo_bowgun_piercing_order() -> Result<()> {
    use crate::combat::{character_hit::receive_attack_hit, damage::DamageRules};
    use dnf_protocol::peer::{HitPacket, StationaryObjectPacket, passive_network};

    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let rules = DamageRules::load(&a)?;
    for (job, kind) in [(2, BasicJob::Gunner), (5, BasicJob::AtGunner)] {
        let gun = Gunner::load(&a, kind, GunnerWeapon::Bowgun)?;
        let (mut host, mut peer) = (player_for(&a, job)?, player_for(&a, job)?);
        let packet = bullet(&mut host, &gun, 0, true, true, false)?;
        let id = packet.identity;
        peer.runtime.controlling = false;
        peer.objects
            .install_scene(packet.owner, true, Arc::from([]));
        BulletBuff::read(&peer.runtime, &mut peer.skill_environment).apply(&mut peer.runtime, 0)?;
        let copy = gun.emitters[0].receive_emission(&mut peer.objects, 0, packet)?;
        gun.install_shot(
            copy,
            &mut peer.runtime,
            &mut peer.skill_environment.modifier,
            0,
            None,
            false,
        )?;

        let mut light = None;
        for shooter in [&mut host, &mut peer] {
            let local = shooter.runtime.controlling;
            let mut shot = shooter.objects.instances.pop().unwrap();
            assert_eq!(shot.piercing_power, Some(15));
            // 92B830 从种子 11 的四次输出模万为 8267、3014、937、6063。
            // 只有先消耗 Z、X，再以 937 判贯穿，才能通过第一位并止于第二位。
            shooter.runtime.damage.clock = || 0;
            shooter.runtime.damage.random.borrow_mut().seed = 11;
            for (target, stuck) in [([0x111, 21], false), ([0x111, 22], true)] {
                let mut victim = player(&a)?;
                victim.runtime.network_identity = Some(target);
                victim.runtime.controlling = !local;
                assert_eq!(
                    victim.runtime.attributes.integer("[piercing resistance]")?,
                    0
                );
                let hit = HitPacket {
                    attacker: id,
                    target,
                    contact_x_bits: 190f32.to_bits(),
                    contact_remaining: [100, 75, 20, 0, 10],
                    stuck,
                    random_seed: 123,
                };
                let result =
                    receive_attack_hit(&hit, shooter, &mut victim, &rules, Some(&mut shot))?;
                assert!(result.received);
                assert_eq!(shot.dead, local && stuck);
            }
            shooter.objects.instances.push(shot);
            let mut out = vec![];
            if local {
                assert!(
                    shooter
                        .objects
                        .shoot_bullet_impact(0, [0x111, 22], 0, &mut out)?
                        .is_none()
                );
                let child = shooter
                    .objects
                    .shoot_bullet_impact(0, [0x111, 21], 0, &mut out)?
                    .unwrap();
                let child_packet = StationaryObjectPacket::<21>::decode_body(&out[0].body)?;
                assert_eq!(child_packet.position, [204, 301, 77]);
                shooter.objects.instances[child].finish_native_contact_attempt()?;
                light = Some(child_packet);
            } else {
                let packet = light.as_ref().unwrap();
                assert_eq!(
                    shooter
                        .objects
                        .receive_bullet_contact(packet, passive_network(0), 0)?,
                    Some(true)
                );
                shooter.objects.receive_destroy(packet.identity)?;
                shooter.objects.receive_destroy(id)?;
            }
            let pos = shooter.runtime.position();
            shooter.objects.advance(1, pos, true)?;
            assert!(shooter.objects.instances.is_empty());
            assert_eq!(shooter.objects.effects.len(), 1);
            let arrow = &shooter.objects.effects[0];
            assert_eq!(arrow.follow_target, Some([0x111, 22]));
            assert_eq!(arrow.position, [200, 100, 80]);
            shooter.objects.advance(5000, pos, true)?;
            assert!(shooter.objects.effects.is_empty());
        }
    }
    Ok(())
}
