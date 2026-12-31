//! 洛兰两席经 05、15、13、17 对照恶魔之手两击及升天阵单击。
use super::*;
use crate::character::{
    StateRequest, casting::Casting, movement::MovementDirection, state::CharacterState,
};
use dnf_protocol::peer::{
    DESTROY_OBJECT, DestroyObjectPacket, HIT, HitPacket, StationaryObjectPacket,
};

/// 两侧从同版 CHR、SKL、OBJ 独立加载，观察者只收到对应状态。
fn caster(pvf: &Archive, point: [i32; 3], local: bool, id: u8) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(pvf, 4, point.map(|x| x as f32), 0, 0, 60, 3)?;
    p.runtime.network_identity = Some([0x111, 11]);
    p.runtime.controlling = local;
    p.objects.install_scene([0x111, 11], !local, Arc::from([]));
    p.install_skills(pvf, &[[id, 20]])?;
    p.update(0, &Default::default(), None)?;
    p.runtime.resources.facing = MovementDirection::Right;
    p.runtime.damage.clock = || 0;
    let s = &p.runtime.skills.skills[&i32::from(id)];
    let prepare = Casting::arguments(
        i32::from(id),
        s.casting_time(&mut p.skill_environment.modifier),
        s.static_data(0, None),
        2,
    )
    .to_vec();
    for arguments in [prepare, vec![1]] {
        p.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments,
            priority: 1,
            sent: true,
        })?;
    }
    Ok(p)
}

/// 两个控制席推进同一只怪，重复接收不应多算 13，每段由同一件 OBJ 发出。
#[test]
fn priest_area_monster_hits() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    for (skill, expected) in [(64, 2), (99, 1)] {
        let (room, mut host, group) = placement_with_maps(pvf, maps, 3, 0, 1)?;
        let mut guest = Battle::load(pvf, maps, &room, false, 0)?;
        host.install_control(11, Some(group.clone()), 0);
        guest.install_control(22, Some(group), 0);
        for b in [&mut host, &mut guest] {
            let m = &mut b.monsters[0];
            m.next_think = 10000;
            m.hp = 1000000;
            m.set_master(Some(11), 0);
        }
        let [x, y, _] = host.monsters[0].position();
        let mut p = caster(pvf, [x - 130, y, 0], true, skill)?;
        let mut mirror = caster(pvf, [x - 130, y, 0], false, skill)?;
        let mut observer =
            PlayerCharacter::load_job(pvf, 4, [(x - 200) as f32, y as f32, 0.], 0, 0, 60, 0)?;
        observer.runtime.network_identity = Some([0x111, 22]);
        let mut wire = Vec::new();
        p.objects.publish_creations(0, &mut wire)?;
        assert_eq!(wire.len(), 1);
        let data = wire.pop().unwrap().body;
        if skill == 64 {
            assert!(mirror.receive_skill_object(
                StationaryObjectPacket::<16>::decode_body(&data)?,
                0,
                0
            )?);
        } else {
            assert!(mirror.receive_skill_object(
                StationaryObjectPacket::<10>::decode_body(&data)?,
                0,
                0
            )?);
        }
        let id = p.objects.instances[0].network_identity().unwrap();
        let target = host.monsters[0].identity();
        let mut hits = vec![];
        let mut removed = false;
        for now in (10..=4000).step_by(10) {
            for actor in [&mut p, &mut mirror] {
                actor.runtime.resources.now_ms = now;
                actor.runtime.attributes.stuck_on_attack = -1000.;
                actor.objects.advance_on_map(
                    now,
                    actor.runtime.position(),
                    true,
                    Some(&room.collision),
                )?;
            }
            host.update(&mut p, &room.collision, now, &[&observer])?;
            host.collect_peer([0x111, 11], [0; 2], now, &mut wire)?;
            p.objects.publish_removals(&mut wire)?;
            for msg in wire.drain(..) {
                match msg.opcode {
                    HIT => {
                        let hit = HitPacket::decode_body(&msg.body)?;
                        if hit.target != target || hit.attacker != id {
                            continue;
                        }
                        assert!(guest.receive_hit(&mut mirror, hit.clone())?);
                        assert!(!guest.receive_hit(&mut mirror, hit)?);
                        hits.push(now);
                    }
                    DESTROY_OBJECT if DestroyObjectPacket::decode_body(&msg.body)?.0 == id => {
                        mirror.objects.receive_destroy(id)?;
                        removed = true;
                    }
                    _ => {}
                }
            }
            if removed {
                break;
            }
        }
        assert!(removed, "{skill} 未注销");
        assert_eq!(hits.len(), expected, "{skill} {hits:?}");
        assert_eq!(
            host.monsters[0]
                .take_damage_reports()
                .iter()
                .filter(|r| r.attacker == id && r.applied > 0)
                .count(),
            expected
        );
        assert!(guest.monsters[0].take_damage_reports().is_empty());
        assert_eq!(guest.monsters[0].hp, 1000000);
        assert!(host.monsters[0].hp < guest.monsters[0].hp);
    }
    Ok(())
}
