//! 同一个怪物，两份真实战斗表。固定两次接触，判交帧另由 OBJ 回放验证。
use super::*;
use crate::{
    character::{
        StateRequest, casting::Casting, movement::MovementDirection, state::CharacterState,
    },
    collision::CollisionBox,
};

/// 建立 05h 的身份和发射层级。怪物的管理席与物件的施放席始终不同。
fn caster(a: &Archive, uid: u16, local: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 5, [180., 60., 0.], 0, 0, 60, 4)?;
    p.install_skills(a, &[[57, 5], [98, 1], [99, 1]])?;
    p.runtime.controlling = local;
    p.runtime.physics.locally_controlled = local;
    p.runtime.network_identity = Some([0x111, uid]);
    p.runtime.resources.facing = MovementDirection::Right;
    p.objects.install_scene([0x111, uid], !local, [].into());
    let s = &p.runtime.skills.skills[&98];
    let prep = Casting::arguments(
        98,
        s.casting_time(&mut p.skill_environment),
        s.static_data(0, None),
        1,
    );
    for arguments in [prep.to_vec(), vec![1]] {
        p.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments,
            priority: 1,
            sent: true,
        })?;
    }
    Ok(p)
}

/// 每帧按真实先后次序分发场景消息，队友只接收。
fn frame(p: &mut PlayerCharacter, q: &mut PlayerCharacter, seat: u8, now: i32) -> Result<()> {
    for actor in [&mut *p, &mut *q] {
        actor.runtime.resources.now_ms = now;
        actor.objects.advance(now, [0; 3], true)?;
    }
    let mut out = vec![];
    p.objects.publish_creations(seat, &mut out)?;
    p.objects.publish_removals(&mut out)?;
    for m in out {
        match m.opcode {
            CREATE_PASSIVE_OBJECT => assert!(q.receive_emp_storm(&m.body, seat, now)?),
            SET_STATE => q
                .objects
                .receive_object_state(&SetStatePacket::decode_body(&m.body)?, now)?,
            DESTROY_OBJECT => q
                .objects
                .receive_destroy(DestroyObjectPacket::decode_body(&m.body)?.0)?,
            _ => continue,
        };
    }
    Ok(())
}

/// 触发 13h 确认，双方共享目标身份；拒绝 STUCK、重复和伪造的场地发起席。
#[test]
fn at_spitfire_emp_target_controller() -> Result<()> {
    for (seat, source, receiver, stuck) in
        [(0, 11, 22, false), (1, 22, 11, false), (1, 22, 11, true)]
    {
        let (a, room, mut cast_side, party) = fixture()?;
        let mut target_side = Battle::load(&a, &MapCatalog::load(&a)?, &room, false, 0)?;
        cast_side.install_control(source, Some(party.clone()), 0);
        target_side.install_control(receiver, Some(party), 0);
        for b in [&mut cast_side, &mut target_side] {
            let m = &mut b.monsters[0];
            m.position = [480., 60., 0.];
            m.set_master(Some(receiver), 0);
            m.hp = 1_000_000;
        }
        let mut p = caster(&a, source, true)?;
        let mut q = caster(&a, source, false)?;
        let target = cast_side.monsters[0].identity();
        let mut landed = None;
        let mut tested = false;
        for now in (0..=4600).step_by(20) {
            frame(&mut p, &mut q, seat, now)?;
            let index = if landed.is_none() { 22278 } else { 22280 };
            let Some(o) = p
                .objects
                .instances
                .iter()
                .find(|o| o.definition.index == index && !o.attack_boxes().is_empty())
            else {
                continue;
            };
            if landed.is_some_and(|start| now - start < 200) {
                continue;
            }
            let attacker = o.network_identity().unwrap();
            let bounds = CollisionBox::from_bounds([480, 60, 20, 1, 1, 1]);
            let hit = crate::global::network::SendHitObjectPacket(
                &mut p,
                attacker,
                target,
                bounds,
                stuck && index == 22278,
            );
            assert!(cast_side.monsters[0].receive_attack(
                &mut p,
                &hit,
                false,
                &cast_side.rules,
                &mut cast_side.effects,
                None
            )?);
            assert!(target_side.receive_hit(&mut q, hit.clone())?);
            assert!(!target_side.receive_hit(&mut q, hit)?);
            if index == 22278 {
                landed = Some(now);
                continue;
            }
            let bolt = q
                .objects
                .instances
                .iter_mut()
                .find(|o| o.definition.index == 22279)
                .unwrap();
            bolt.attack.as_mut().unwrap().stuck = -100.;
            let id = bolt.network_identity().unwrap();
            cast_side.resolve_controlled_areas(&mut p, now, true)?;
            assert!(cast_side.hits.is_empty());
            let before = target_side.monsters[0].hp;
            for _ in 0..2 {
                target_side.resolve_controlled_areas(&mut q, now, true)?;
            }
            assert!(target_side.hits.is_empty());
            assert!(cast_side.take_target_requests(target).is_empty());
            assert_eq!(target_side.monsters[0].hp, before);
            let mut requests = target_side.take_target_requests(target);
            assert_eq!(requests.len(), usize::from(!stuck));
            if let Some(request) = requests.pop() {
                let packet = target_side.prepare_monster_direct(&mut q, &request, now)?.unwrap();
                assert_eq!(target_side.monsters[0].hp, before);
                assert!(target_side.receive_monster_direct(&mut q, &request, &packet, now)?);
                assert!(!request.valid());
                assert!(!target_side.receive_monster_direct(&mut q, &request, &packet, now)?);
                assert_eq!(
                    (packet.attacker, packet.target, packet.stuck),
                    (id, target, false)
                );
                assert!(target_side.monsters[0].hp < before);
                assert!(!cast_side.receive_area_hit(33, &mut p, &packet)?);
                assert!(!cast_side.receive_hit(&mut p, packet.clone())?);
                assert!(cast_side.receive_area_hit(receiver, &mut p, &packet)?);
                assert!(!cast_side.receive_area_hit(receiver, &mut p, &packet)?);
            }
            let reports = target_side.monsters[0].take_damage_reports();
            assert_eq!(
                reports.iter().filter(|v| v.attacker == id).count(),
                usize::from(!stuck)
            );
            assert!(cast_side.monsters[0].take_damage_reports().is_empty());
            tested = true;
            break;
        }
        assert!(tested, "missing EMP area after landing {landed:?}");
    }
    Ok(())
}
