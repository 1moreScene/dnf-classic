//! 洛兰双席走按键、真实攻击框、拘束、爆炸接触、受体控制与注销。
use super::*;
use crate::input::BindingInputContext;
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, HIT, HitPacket, SET_STATE,
    SetStatePacket, StationaryObjectPacket,
};

/// 两份角色独立推进。只有施放者拥有技能消耗和创建权，怪物受击只由其控制者扣血。
fn brawler(a: &Archive, point: [i32; 3], control: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 1, point.map(|v| v as f32), 0, 0, 60, 3)?;
    p.runtime.network_identity = Some([0x111, 11]);
    p.objects
        .install_scene([0x111, 11], !control, Arc::from([]));
    p.install_skills(a, &[[3, 1]])?;
    p.runtime.skill_input.entries[0] = Some(3);
    p.runtime.resources.facing = MovementDirection::Right;
    p.update(0, &Default::default(), None)?;
    p.runtime.controlling = control;
    p.runtime.physics.locally_controlled = control;
    p.runtime.damage.clock = || 0;
    Ok(p)
}

/// 保持怪物血量足以观察受击和解抓，保留原始 ANI 的大小、受击类型和 ATK。
#[test]
fn fighter_brawler_grab_monster_peer() -> Result<()> {
    let (a, maps) = antberr_archive();
    let (room, mut host, group) = placement_with_maps(a, maps, 3, 0, 1)?;
    let mut guest = Battle::load(a, maps, &room, false, 0)?;
    host.install_control(11, Some(group.clone()), 0);
    guest.install_control(22, Some(group), 0);
    for b in [&mut host, &mut guest] {
        let m = &mut b.monsters[0];
        m.set_master(Some(11), 0);
        m.next_think = 10000;
        m.hp = 100000;
        m.animation.advance(0)?;
    }
    let [x, y, _] = host.monsters[0].position();
    let mut p = brawler(a, [x - 50, y, 0], true)?;
    let mut copy = brawler(a, [x - 50, y, 0], false)?;
    let other = actor(a, 22, [x - 150, y, 0])?;
    let mut binding = BindingInputContext::default();
    let mut created = None;
    let mut removed = false;
    let mut held = false;
    let mut hits = vec![];
    let mut requests = vec![];
    let map = &room.collision;
    for now in (1..=3501).step_by(10) {
        binding
            .primary
            .set_key(p.skill_environment.bindings.shortcuts[0], now == 1);
        let keys = p
            .skill_environment
            .bindings
            .sample(&mut binding, &mut p.runtime, true);
        p.update(now, &keys, Some(map))?;
        copy.update(now, &Default::default(), Some(map))?;
        let mut out = vec![];
        p.apply_notifications(Some(&mut out))?;
        p.objects.publish_creations(0, &mut out)?;
        for message in out.drain(..) {
            match message.opcode {
                SET_STATE => {
                    let packet = SetStatePacket::decode_body(&message.body)?;
                    requests.push((packet.state, packet.arguments.clone()));
                    assert!(copy.receive_object(
                        ObjectMessage::State(packet),
                        0,
                        map,
                        &mut None
                    )?);
                }
                CREATE_PASSIVE_OBJECT => {
                    let packet = StationaryObjectPacket::<37>::decode_body(&message.body)?;
                    assert_eq!(packet.index, 21014);
                    assert!(created.replace(packet.identity).is_none());
                    assert!(copy.receive_skill_object(packet, 0, now)?);
                }
                _ => {}
            }
        }
        p.runtime.attributes.stuck_on_attack = -1000.;
        for player in [&mut p, &mut copy] {
            player
                .objects
                .advance_on_map(now, player.runtime.position(), true, Some(map))?;
            player.particles.advance(a, &mut player.objects, now)?;
        }
        host.update(&mut p, map, now, &[&other])?;
        held |= host.monsters[0].state == State::Held;
        host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        p.objects.publish_removals(&mut out)?;
        for message in out {
            match message.opcode {
                HIT => {
                    let hit = HitPacket::decode_body(&message.body)?;
                    hits.push(hit.attacker);
                    assert!(!hit.stuck);
                    assert!(guest.receive_hit(&mut copy, hit.clone())?);
                    assert!(!guest.receive_hit(&mut copy, hit)?);
                }
                DESTROY_OBJECT => {
                    let id = DestroyObjectPacket::decode_body(&message.body)?.0;
                    if Some(id) == created {
                        removed = true;
                        copy.objects.receive_destroy(id)?;
                    }
                }
                _ => {}
            }
        }
    }
    assert!(held, "{requests:?} {hits:?}");
    assert_eq!(
        hits,
        vec![[0x111, 11], created.context("missing explosion")?]
    );
    assert!(removed);
    assert!(host.monsters[0].hp < 100000);
    assert_eq!(guest.monsters[0].hp, 100000);
    for player in [&mut p, &mut copy] {
        assert!(player.objects.instances.is_empty());
        assert!(player.objects.effects.is_empty());
        assert!(player.particles.particles.is_empty());
        assert_eq!(player.grab_target(), None);
    }
    Ok(())
}
