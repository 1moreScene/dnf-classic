//! 两个真实 PVP 副本分别控制枪手和对手。目标席发出父弹命中，枪手席发出强化临时物件及其直接命中。
use super::*;
use dnf_game::{
    character::{active_status::ActiveStatus, input::LogicalKey, movement::MovementDirection},
    input::BindingInputContext,
};
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, HIT, HitPacket, PassiveObjectHeader, SET_STATE,
    StationaryObjectPacket,
};

/// 装填后普攻，改变 99 的感电列，确认两边的实际临时命中只消费一次。
#[test]
fn at_spitfire_reinforcement_duel() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut roster = [(EMPTY, OPEN); 8];
    roster[0] = (21, 2);
    roster[1] = (11, 1);
    let skills = Some((11, 5, 0x14, vec![[30, 5], [99, 1]]));
    let (mut host, mut actor, _) =
        setup_players(&mut assets, roster, &maps, 50025, 11, skills.clone())?;
    let (mut peer, mut victim, _) = setup_players(&mut assets, roster, &maps, 50025, 21, skills)?;
    for (room, local) in [(&mut host, &mut actor), (&mut peer, &mut victim)] {
        room.pvp.as_mut().unwrap().opening.age = START_MS;
        for person in [&mut *local, &mut room.others[0].active] {
            let r = &mut person.player.runtime;
            r.set_pvp_standing_protection(false);
            r.damage.clock = || 0;
            let caster = person.actor_id == 11;
            r.resources.facing = if caster {
                MovementDirection::Right
            } else {
                MovementDirection::Left
            };
            let x = if caster { 360. } else { 510. };
            for (axis, v) in r.physics.axes.iter_mut().zip([x, 300., 0.]) {
                axis.position = v;
                axis.velocity = 0.;
            }
            if caster {
                let cols = &mut r.skills.skills.get_mut(&99).unwrap().data.level_info;
                cols[18][0] = 1000;
                cols[20][0] = 3210;
            }
            person.player.update(41000, &Default::default(), None)?;
        }
        room.outgoing.clear();
    }
    let target = victim.player.runtime.network_identity.unwrap();
    actor.player.runtime.skill_input.entries[0] = Some(30);
    let mut keyboard = BindingInputContext::default();
    let mut shot = None;
    let mut parent_hits = 0;
    for now in (41010..45000).step_by(10) {
        let b = &mut actor.player.skill_environment.bindings;
        keyboard.primary.set_key(b.shortcuts[0], now == 41010);
        keyboard
            .primary
            .set_key(b.keys[&(LogicalKey::Attack as i32)].key, now == 42610);
        let keys = b.sample(&mut keyboard, &mut actor.player.runtime, true);
        actor.player.update(now, &keys, None)?;
        for p in [
            &mut victim.player,
            &mut peer.others[0].active.player,
            &mut host.others[0].active.player,
        ] {
            p.update(now, &Default::default(), None)?;
        }
        for (room, local) in [(&mut host, &mut actor), (&mut peer, &mut victim)] {
            room.combat.battle.install_player_native_targets(&mut [
                &mut local.player,
                &mut room.others[0].active.player,
            ])?;
        }
        let mut wire = vec![];
        actor.player.apply_notifications(Some(&mut wire))?;
        for p in [&mut actor.player, &mut peer.others[0].active.player] {
            p.runtime.attributes.stuck_on_attack = -1000.;
        }
        actor.player.objects.publish_creations(1, &mut wire)?;
        for msg in wire {
            if !matches!(msg.opcode, SET_STATE | CREATE_PASSIVE_OBJECT) {
                continue;
            }
            if msg.opcode == CREATE_PASSIVE_OBJECT {
                let header = PassiveObjectHeader::decode(&msg.body)?;
                assert!(header.moving);
            }
            assert!(peer.receive(11, msg, &mut victim, &assets.pvf)?, "t={now}");
        }
        for p in [&mut actor.player, &mut peer.others[0].active.player] {
            for o in p.objects.instances.iter_mut().filter(|o| o.silver_bullet()) {
                o.attack.as_mut().unwrap().stuck = -1000.;
                shot = Some(o.local_identity());
            }
        }
        peer.pvp_collisions(&mut victim, &assets.pvf)?;
        for msg in std::mem::take(&mut peer.outgoing) {
            if msg.opcode != HIT {
                continue;
            }
            let hit = HitPacket::decode_body(&msg.body)?;
            assert_eq!(Some(hit.attacker), shot);
            assert_eq!(hit.target, target);
            assert!(!hit.stuck);
            parent_hits += 1;
            assert!(host.receive(21, msg, &mut actor, &assets.pvf)?);
        }
        if parent_hits == 0 {
            continue;
        }
        let mut child = None;
        let mut direct = 0;
        let hp = victim.player.runtime.hp.value;
        actor.player.objects.publish_removals(&mut host.outgoing)?;
        for msg in std::mem::take(&mut host.outgoing) {
            match msg.opcode {
                CREATE_PASSIVE_OBJECT => {
                    let (packet, tail) =
                        StationaryObjectPacket::<0>::decode_stationary_data(&msg.body)?;
                    assert_eq!((packet.owner, packet.index, tail.len()), (actor.player.runtime.network_identity, 42006, 42));
                    assert_eq!(Some(packet.identity[0]), shot.map(|id| id[0]));
                    assert_ne!(packet.owner, shot);
                    child = Some(packet.identity);
                    assert!(peer.receive(11, msg.clone(), &mut victim, &assets.pvf)?);
                    assert!(!peer.receive(11, msg, &mut victim, &assets.pvf)?);
                    let o = peer.others[0]
                        .active
                        .player
                        .objects
                        .instances
                        .iter()
                        .find(|o| o.network_identity() == child)
                        .unwrap();
                    let status = &o.attack.as_ref().unwrap().active_status[0];
                    assert_eq!(
                        (status.status, status.duration),
                        (ActiveStatus::Lightning as i32, 3210)
                    );
                }
                HIT => {
                    let hit = HitPacket::decode_body(&msg.body)?;
                    assert_eq!((Some(hit.attacker), hit.target), (child, target));
                    assert!(peer.receive(11, msg.clone(), &mut victim, &assets.pvf)?);
                    let after = victim.player.runtime.hp.value;
                    assert!(after < hp);
                    assert!(!peer.receive(11, msg, &mut victim, &assets.pvf)?);
                    assert_eq!(after, victim.player.runtime.hp.value);
                    direct += 1;
                }
                DESTROY_OBJECT => {
                    assert!(peer.receive(11, msg, &mut victim, &assets.pvf)?);
                }
                _ => {}
            }
        }
        assert_eq!(direct, 1);
        assert!(!peer.outgoing.iter().any(|msg| msg.opcode == HIT));
        break;
    }
    assert!(shot.is_some());
    assert_eq!(parent_hits, 1);
    Ok(())
}
