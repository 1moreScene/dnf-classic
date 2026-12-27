//! 由两个真实的决斗场席位相互投递 13，确认本体接触与指定物件接触各由正确一方发起。
use super::*;
use dnf_game::character::state::CharacterState;
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, HIT, HitPacket, ObjectMessage, SET_STATE};

/// 用受击者回送的普通攻击第三段 13 打开发射窗，之后全程从快捷栏和决斗场通用碰撞入口推进。
#[test]
fn battle_mage_chaser_duel_replay() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut roster = [(EMPTY, OPEN); 8];
    roster[0] = (21, 2);
    roster[1] = (11, 1);
    let mage = Some((11, 3, 3, vec![[1, 1], [5, 9], [39, 1]]));
    let (mut host, mut actor, _) =
        setup_players(&mut assets, roster, &maps, 50025, 11, mage.clone())?;
    let (mut peer, mut victim, _) = setup_players(&mut assets, roster, &maps, 50025, 21, mage)?;
    let id = actor.player.runtime.network_identity.unwrap();
    let target = victim.player.runtime.network_identity.unwrap();
    for (room, local) in [(&mut host, &mut actor), (&mut peer, &mut victim)] {
        room.pvp.as_mut().unwrap().opening.age = START_MS;
        let remote = &mut room.others[0].active;
        for p in [&mut *local, &mut *remote] {
            let r = &mut p.player.runtime;
            r.set_pvp_standing_protection(false);
            r.damage.clock = || 0;
            let x = if p.actor_id == 11 { 300. } else { 410. };
            for (axis, v) in r.physics.axes.iter_mut().zip([x, 300., 0.]) {
                axis.position = v;
                axis.velocity = 0.;
            }
            p.player.update(100, &Default::default(), None)?;
        }
        room.combat
            .battle
            .install_player_native_targets(&mut [&mut local.player, &mut remote.player])?;
        room.outgoing.clear();
    }
    actor.player.runtime.action.state = CharacterState::NormalAttack;
    actor.player.runtime.action.attack_index = 2;
    let body = HitPacket {
        attacker: id,
        target,
        contact_x_bits: 410f32.to_bits(),
        contact_remaining: [300, 30, 1, 1, 1],
        stuck: false,
        random_seed: 128,
    };
    assert!(host.receive(
        21,
        ObjectMessage::Hit(body).message()?,
        &mut actor,
        &assets.pvf
    )?);
    assert_eq!(actor.player.objects.instances.len(), 1);
    actor.player.runtime.action.state = CharacterState::Standing;
    actor.player.runtime.skill_input.entries[0] = Some(39);
    let mut wire = Vec::new();
    actor.player.objects.publish_creations(1, &mut wire)?;
    for msg in wire.drain(..) {
        assert_eq!(msg.opcode, CREATE_PASSIVE_OBJECT);
        assert!(peer.receive(11, msg, &mut victim, &assets.pvf)?);
    }
    let mut device = dnf_game::input::BindingInputContext::default();
    let hp = victim.player.runtime.hp.value;
    let mut hits = 0;
    for now in (110..=520).step_by(10) {
        device.primary.set_key(
            actor.player.skill_environment.bindings.shortcuts[0],
            now == 110,
        );
        let keys = actor.player.skill_environment.bindings.sample(
            &mut device,
            &mut actor.player.runtime,
            true,
        );
        actor.player.update(now, &keys, None)?;
        host.others[0]
            .active
            .player
            .update(now, &Default::default(), None)?;
        victim.player.update(now, &Default::default(), None)?;
        peer.others[0]
            .active
            .player
            .update(now, &Default::default(), None)?;
        actor.player.runtime.attributes.stuck_on_attack = -1000.;
        actor.player.apply_notifications(Some(&mut wire))?;
        host.pvp_collisions(&mut actor, &assets.pvf)?;
        wire.append(&mut host.outgoing);
        wire.extend(actor.player.objects.take_messages());
        for msg in wire.drain(..) {
            if msg.opcode == HIT {
                let packet = HitPacket::decode_body(&msg.body)?;
                assert_eq!(
                    packet.attacker,
                    actor.player.objects.instances[0].local_identity()
                );
                assert_eq!(packet.target, target);
                assert!(!packet.stuck);
                hits += 1;
            } else if msg.opcode != SET_STATE {
                continue;
            }
            let opcode = msg.opcode;
            assert!(
                peer.receive(11, msg, &mut victim, &assets.pvf)?,
                "拒收 {opcode:X} 时间 {now}"
            );
        }
    }
    assert_eq!(hits, 1);
    assert!(victim.player.runtime.hp.value < hp);
    for p in [&actor.player, &peer.others[0].active.player] {
        let o = &p.objects.instances[0];
        assert!(!o.native_contact_only());
        let key = dnf_game::combat::hit_history::HitHistory::party_target(target);
        assert!(o.with_collision_history(|h| h.objects.contains(&key)));
    }
    let after = victim.player.runtime.hp.value;
    peer.pvp_collisions(&mut victim, &assets.pvf)?;
    assert_eq!(victim.player.runtime.hp.value, after);
    Ok(())
}
