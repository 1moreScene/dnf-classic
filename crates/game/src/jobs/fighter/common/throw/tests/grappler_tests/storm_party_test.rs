//! 原末日风暴 21017 由玩家或 APC 创建，受体追加应经过物件身份分派。
use super::*;
use crate::dungeon::battle::{Apc, Battle};
use dnf_protocol::peer::{CHANGE_SKILL_EFFECT, SkillEffectPacket};

/// 复用柔道家夹具提供两名有效目标。由控制席命中回调发出 1Ah，观察席只登记首个受体。
fn storm_packets(
    p: &mut PlayerCharacter,
    peer: &mut PlayerCharacter,
    now: i32,
    second: [u16; 2],
) -> Result<(StationaryObjectPacket<21>, PeerMessage)> {
    for actor in [&mut *p, &mut *peer] {
        assert_eq!(actor.runtime.network_identity, Some(OWNER));
        targets(actor, &[TARGET, second]);
    }
    assert_eq!(p.runtime.action.state.native_code(), 22);
    touch(p, true)?;
    let req = p
        .runtime
        .pending_request()
        .context("missing Typhoon request")?
        .clone();
    p.apply_local_notifications()?;
    peer.receive_state(&request(CharacterState::from_native(22), vec![63]))?;
    assert!(peer.bind_peer_grab(TARGET, 38));
    peer.receive_state(&req)?;
    frame(p, now + 10, false)?;
    let mut out = vec![];
    p.objects.publish_creations(0, &mut out)?;
    assert_eq!(out.len(), 1);
    let object = &mut p.objects.instances[0];
    assert!(!object.collecting_typhoon(second, true));
    assert!(object.collecting_typhoon(second, false));
    object.typhoon_hit(second, false, false);
    assert!(!object.collecting_typhoon(second, false));
    assert!(p.body_hold(second).flatten().is_some());
    out.extend(p.objects.take_messages());
    let sent = Battle::typhoon_transfer(out)?;
    assert_eq!(sent.len(), 2);
    let create = StationaryObjectPacket::<21>::decode_body(&sent[0].body)?;
    assert_eq!(create.index, 21017);
    assert_eq!(create.owner, Some(OWNER));
    assert_eq!(sent[1].opcode, CHANGE_SKILL_EFFECT);
    let fx = SkillEffectPacket::<5>::decode_body(&sent[1].body)?;
    assert_eq!((fx.identity, fx.skill, fx.data[4]), (create.identity, 2, 4));
    Ok((create, sent[1].clone()))
}

/// 比较同样的两名受体，分别经队员、APC 战斗分派以及 APC 本体收件。
#[test]
fn fighter_grappler_storm_party_apc() -> Result<()> {
    let a = archive()?;
    let second = [0x211, 2];
    let mut local = PlayerCharacter::load_initial(&a, [420., 300., 0.], 0, 0)?;
    local.runtime.network_identity = Some([0x111, 22]);
    let mut battle = Battle::typhoon_room(&a, OWNER[1])?;
    let mut p = grappler(&a, 63, true)?;
    let mut peer = grappler(&a, 63, false)?;
    frame(&mut p, 1, true)?;
    let (create, player_msg) = storm_packets(&mut p, &mut peer, 1, second)?;
    assert!(peer.receive_skill_object(create, 0, 11)?);
    assert!(peer.body_hold(TARGET).is_some() && peer.body_hold(second).is_none());
    let player_ok = battle.receive_remote_skill_effect(
        OWNER[1],
        0,
        &mut peer,
        &mut local,
        &player_msg.body,
        None,
        11,
    )?;
    let repeat = battle.receive_remote_skill_effect(
        OWNER[1],
        0,
        &mut peer,
        &mut local,
        &player_msg.body,
        None,
        11,
    )?;
    assert!(player_ok && !repeat && peer.body_hold(second).flatten().is_some());

    let mut battle = Battle::typhoon_room(&a, 11)?;
    let mut member = PlayerCharacter::load_initial(&a, [380., 300., 0.], 0, 0)?;
    member.runtime.network_identity = Some([0x111, 11]);
    member.runtime.controlling = false;
    member.objects.remote = true;
    let (mut source, mut replica, now) = Apc::typhoon_pair(&a, &local)?;
    let (create, msg) = storm_packets(&mut source.player, &mut replica.player, now, second)?;
    battle.apcs.push(replica);
    assert!(battle.remote_apc(11, OWNER).is_some());
    assert!(battle.receive_apc_skill_object(11, now + 10, create)?);
    let victim = &mut battle.apcs[0].player;
    assert!(victim.body_hold(TARGET).is_some() && victim.body_hold(second).is_none());
    // 同一受体要求消息归属本席且宽度完整，退场或重发不得重置轨迹。
    let packet = SkillEffectPacket::<5>::decode_body(&msg.body)?;
    let short = SkillEffectPacket {
        identity: packet.identity,
        skill: packet.skill,
        data: [0; 4],
    }
    .message();
    assert!(!battle.receive_remote_skill_effect(
        11,
        0,
        &mut member,
        &mut local,
        &short.body,
        None,
        now + 10
    )?);
    assert!(!battle.receive_remote_skill_effect(
        22,
        1,
        &mut member,
        &mut local,
        &msg.body,
        None,
        now + 10
    )?);
    assert!(battle.apcs[0].player.body_hold(second).is_none());
    assert!(battle.receive_remote_skill_effect(
        11,
        0,
        &mut member,
        &mut local,
        &msg.body,
        None,
        now + 10
    )?);
    assert!(battle.apcs[0].player.body_hold(second).flatten().is_some());
    assert!(!battle.receive_remote_skill_effect(
        11,
        0,
        &mut member,
        &mut local,
        &msg.body,
        None,
        now + 10
    )?);
    battle.apcs[0].player.objects.instances[0].dead = true;
    assert!(!battle.receive_remote_skill_effect(
        11,
        0,
        &mut member,
        &mut local,
        &msg.body,
        None,
        now + 10
    )?);
    Ok(())
}
