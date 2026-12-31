//! 66A949、669A85 的 4FAF50 由角色控制席发送，受体控制席第一次接受 13 才结算。
use super::*;
use crate::passive_object::at_mechanic::{Armament, Payload};
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, SET_STATE, SetStatePacket,
    StationaryObjectPacket,
};

/// 第二席的母机已经获得一个有效标记。测试从 15 开始，实际 13、05、14 使用独立战斗表。
#[test]
fn at_mechanic_g0_damage_control() -> Result<()> {
    let (a, room, _, party) = placement_fixture(7101, 0, 60)?;
    let maps = MapCatalog::load(&a)?;
    let observer = actor(&a, 11, [100, 230, 0])?;
    let mut owner = Battle::load(&a, &maps, &room, false, 0)?;
    let mut remote = Battle::load(&a, &maps, &room, false, 0)?;
    let mut p = PlayerCharacter::load_job(&a, 5, [420., 230., 0.], 0, 0, 60, 3)?;
    let mut q = PlayerCharacter::load_job(&a, 5, [420., 230., 0.], 0, 0, 60, 3)?;
    let source = [0x111, 22];
    let target = owner.monsters[0].identity();
    for (b, who, id) in [(&mut owner, &mut p, 22), (&mut remote, &mut q, 11)] {
        b.install_control(id, Some(party), 0);
        b.apcs.clear();
        let m = &mut b.monsters[0];
        m.position = [560., 230., 0.];
        m.set_master(Some(11), 0);
        m.animation.advance(0)?;
        m.next_think = i32::MAX;
        m.hp = 100000;
        who.runtime.controlling = id == 22;
        who.runtime.physics.locally_controlled = id == 22;
        who.runtime.network_identity = Some(source);
        who.objects
            .install_scene(source, id != 22, [m.object_candidate().unwrap()].into());
        who.objects.hold_targets = [m.hold_target().unwrap()].into();
        who.install_skills(&a, &[[96, 1]])?;
        who.update(0, &Default::default(), None)?;
        who.runtime.damage.clock = || 0;
        who.runtime.attributes.stuck_on_attack = -1000.;
    }
    let guns = Armament::load(&a)?;
    let data = Payload::read(&p.runtime, &mut p.skill_environment.modifier)?;
    guns.spawn(&p.runtime, &mut p.objects, data, &[target], None, 0)?;
    let mut seen = vec![];
    for now in (0..=14500).step_by(25) {
        for who in [&mut p, &mut q] {
            who.runtime.resources.now_ms = now;
            who.objects.advance(now, who.runtime.position(), true)?;
        }
        let mut out = vec![];
        p.objects.publish_creations(1, &mut out)?;
        for msg in out.drain(..).filter(|m| m.opcode == CREATE_PASSIVE_OBJECT) {
            let (header, bytes) = StationaryObjectPacket::<0>::decode_stationary_data(&msg.body)?;
            match bytes.len() {
                17 => {
                    let data = Payload::read(&q.runtime, &mut q.skill_environment.modifier)?;
                    guns.spawn(
                        &q.runtime,
                        &mut q.objects,
                        data,
                        &[target],
                        Some(header.identity),
                        now,
                    )?;
                }
                9 => assert!(q.receive_skill_object(
                    StationaryObjectPacket::<9>::decode_body(&msg.body)?,
                    1,
                    now
                )?),
                5 => assert!(q.receive_skill_object(
                    StationaryObjectPacket::<5>::decode_body(&msg.body)?,
                    1,
                    now
                )?),
                _ => unreachable!(),
            }
        }
        let count = p.objects.instances.len();
        for index in 0..count {
            let o = &p.objects.instances[index];
            if !o.pending_single_contact(target) {
                continue;
            }
            let skill = o.definition.index;
            let attacker = o.peer_id.unwrap();
            let mut frame = PartyFrame {
                map_targets: &[],
                controller: false,
                others: &[&observer],
                before: &[],
                after: &[],
                seat: 1,
                winds: &mut owner.winds,
                summons: &mut owner.summons,
                monster_hit: None,
                player_object_count: count,
                projectile_count: 0,
                target_hit: &mut owner.target_hit,
                equipment_hits: &mut owner.equipment_hits,
                hits: &mut owner.hits,
                score: &mut owner.score,
            };
            owner.monsters[0].attacked_by(
                &mut p,
                &owner.rules,
                now,
                &mut owner.effects,
                &mut frame,
                Some(index),
            )?;
            assert_eq!(owner.hits.len(), 1, "direct {skill} at {now}");
            let hit = HitPacket::decode_body(&owner.hits.pop().unwrap().encode_body())?;
            assert_eq!((hit.attacker, hit.target), (attacker, target));
            assert!(owner.monsters[0].take_damage_reports().is_empty());
            assert!(remote.receive_hit(&mut q, hit.clone())?);
            assert!(!remote.receive_hit(&mut q, hit)?);
            let reports = remote.monsters[0].take_damage_reports();
            assert_eq!(reports.len(), 1);
            for report in reports {
                assert!(report.applied > 0);
                let packet = HpDamagePacket::decode_body(&report.message().body)?;
                assert!(owner.receive_damage(11, packet, &room.collision)?);
                assert_eq!(owner.monsters[0].hp, remote.monsters[0].hp);
            }
            seen.push(skill);
        }
        out.extend(p.objects.take_messages());
        p.objects.publish_removals(&mut out)?;
        for msg in out {
            match msg.opcode {
                SET_STATE => q
                    .objects
                    .receive_object_state(&SetStatePacket::decode_body(&msg.body)?, now)?,
                DESTROY_OBJECT => q
                    .objects
                    .receive_destroy(DestroyObjectPacket::decode_body(&msg.body)?.0)?,
                _ => {}
            }
        }
    }
    assert_eq!(seen, [22271, 22271, 22272]);
    Ok(())
}
