//! CNVapor 使用真实 Battle、NUDP 可靠队列和各原报文消费者的两席回放。
use super::*;
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, HIT, HP_DAMAGE, ParticleMovement, PassiveObjectPacket,
    StationaryObjectPacket, WarningChild,
};

/// 两席分别控制自己的角色，另持有队友副本；怪物及其已创建对象始终由第一席控制。
fn fixture(
    slot: usize,
    target: [i32; 3],
) -> Result<(
    Archive,
    Room,
    Battle,
    Battle,
    PlayerCharacter,
    PlayerCharacter,
    PlayerCharacter,
    PlayerCharacter,
)> {
    let (pvf, room, mut host, group) = placement_fixture(7106, 0, 58)?;
    let (_, _, mut peer, _) = placement_fixture(7106, 0, 58)?;
    let maps = MapCatalog::load(&pvf)?;
    let info = MapMonster {
        monster_index: 1051,
        ..host.monsters[0].info.clone()
    };
    let data = Arc::new(Template::load(
        &pvf,
        &Doc::paths(&pvf)?,
        &info,
        &maps.monster_tables,
        &maps.monster_resources,
        Origin::Map(room.monster_difficulty, 0),
    )?);
    host.monsters = vec![Monster::spawn(
        data.clone(),
        info.clone(),
        [500, 300, 0],
        true,
        0,
    )?];
    peer.monsters = vec![Monster::spawn(data, info, [500, 300, 0], true, 0)?];
    host.install_control(11, Some(group.clone()), 0);
    peer.install_control(22, Some(group), 0);
    for battle in [&mut host, &mut peer] {
        battle.monsters[0].set_master(Some(11), 0);
        battle.monsters[0].next_attack = i32::MAX;
    }
    let m = &mut host.monsters[0];
    m.right = true;
    m.switch(
        State::Attack(m.data.attack_slot(slot).context("missing vapor attack")?),
        0,
    )?;
    m.animation
        .seek_to_frame(if slot == 4 { 5 } else { 2 }, 0)?;
    m.animation.advance(0)?;
    let mut local = actor(&pvf, 11, [100, 300, 0])?;
    let mut remote = actor(&pvf, 22, target)?;
    let mut local_copy = actor(&pvf, 11, [100, 300, 0])?;
    let mut remote_copy = actor(&pvf, 22, target)?;
    local.runtime.controlling = true;
    remote.runtime.controlling = true;
    for p in [&mut local_copy, &mut remote_copy] {
        p.runtime.controlling = false;
        p.objects.remote = true;
    }
    for p in [&mut local, &mut remote, &mut local_copy, &mut remote_copy] {
        p.update(0, &Default::default(), Some(&room.collision))?;
    }
    Ok((
        pvf,
        room,
        host,
        peer,
        local,
        remote,
        local_copy,
        remote_copy,
    ))
}

/// 客户端同样先按 15 的原声明分派，再把 04/05/13/17 交给正式 Battle 接收入口。
fn receive(
    pvf: &Archive,
    map: &CNRDMap,
    battle: &mut Battle,
    sender: u16,
    actor: &mut PlayerCharacter,
    copy: &mut PlayerCharacter,
    message: &PeerMessage,
    now: i32,
) -> Result<()> {
    if message.opcode == CREATE_PASSIVE_OBJECT {
        if let Ok(p) = PassiveObjectPacket::<ParticleMovement>::decode_particle(&message.body) {
            ensure!(
                battle.receive_vapor_bubble(sender, &p, now)? == Some(true),
                "rejected bubble 15"
            );
            return Ok(());
        }
        if let Ok(p) = StationaryObjectPacket::<24>::decode_body(&message.body) {
            ensure!(
                battle.receive_monster_warning(pvf, sender, &p, map, now)?,
                "rejected warning 15"
            );
            return Ok(());
        }
        if let Ok(p) = StationaryObjectPacket::<0>::decode_body(&message.body) {
            ensure!(
                battle.receive_vapor_object(sender, &p, now)? == Some(true),
                "rejected vapor 15"
            );
            return Ok(());
        }
        let p = WarningChild::decode(&message.body)?;
        ensure!(
            battle.receive_monster_warning_child(sender, &p, now)?,
            "rejected warning child 15"
        );
        return Ok(());
    }
    if message.opcode == SET_STATE {
        let p = SetStatePacket::decode_body(&message.body)?;
        for victim in [&mut *actor, &mut *copy] {
            if let Some(accepted) = battle.receive_native_state(sender, &p, victim, map)? {
                ensure!(accepted, "rejected native 05");
                return Ok(());
            }
        }
    }
    if message.opcode == HIT {
        let p = HitPacket::decode_body(&message.body)?;
        for victim in [&mut *actor, &mut *copy] {
            if let Some(accepted) = battle.receive_native_contact(sender, &p, victim, map, now)? {
                ensure!(accepted, "rejected native 13");
                return Ok(());
            }
        }
        if p.target[0] == 0x211 {
            ensure!(
                battle.monster_hit(actor, sender, &p, now)?,
                "rejected monster 13"
            );
        }
        return Ok(());
    }
    if message.opcode == HP_DAMAGE {
        let p = HpDamagePacket::decode_body(&message.body)?;
        for victim in [&mut *actor, &mut *copy] {
            let before = victim.runtime.hp.value;
            let controlled = victim.runtime.controlling;
            if let Some(accepted) = battle.receive_native_damage(sender, &p, victim, map)? {
                ensure!(accepted, "rejected native 14");
                if controlled {
                    assert_eq!(
                        victim.runtime.hp.value, before,
                        "14 overwrote controlling target HP"
                    );
                }
                return Ok(());
            }
        }
        return Ok(());
    }
    if let Some(event) =
        ObjectMessage::decode(message, [0; 2], [0x111, sender], |id| battle.motion(id))?
    {
        if event.identity()[0] != 0x111 {
            ensure!(
                battle.receive_object(sender, event, map)?,
                "rejected object message {}",
                message.opcode
            );
        }
    }
    Ok(())
}

/// 同一份真实两席输入分别交付正常一帧延迟和早于接收端阶段推进的边界，不替 13 偷改原阶段。
fn bubble_peer_case(early: bool) -> Result<(i32, i32)> {
    use crate::character::state::CharacterState;
    let (pvf, room, mut host, mut peer, mut local, mut remote, mut local_copy, mut remote_copy) =
        fixture(3, [570, 300, 80])?;
    let maximum = remote.runtime.attributes.integer("[hp max]")?;
    let before = remote.runtime.hp.value;
    let mut initial = Vec::new();
    let mut hits = Vec::new();
    let mut reports = Vec::new();
    let mut removed = false;
    let mut captured = false;
    let mut released = false;
    let mut object = None;
    let mut minimum = before;
    for now in (0..=9500).step_by(20) {
        if now > 0 {
            for p in [&mut local, &mut remote, &mut local_copy, &mut remote_copy] {
                p.update(now, &Default::default(), Some(&room.collision))?;
            }
        }
        host.monsters[0].next_attack = i32::MAX;
        peer.monsters[0].next_attack = i32::MAX;
        if now > 0 && !early {
            peer.update(&mut remote, &room.collision, now, &[&local_copy])?;
        }
        host.update(&mut local, &room.collision, now, &[&remote_copy])?;
        host.apply_native_actor_commands(&mut remote_copy, &room.collision)?;
        let mut packets = Vec::new();
        host.collect_peer([0x111, 11], [0; 2], now, &mut packets)?;
        for message in transfer(0, packets)? {
            if now == 0 {
                initial.push(message.opcode);
            }
            if message.opcode == CREATE_PASSIVE_OBJECT {
                if let Ok(p) =
                    PassiveObjectPacket::<ParticleMovement>::decode_particle(&message.body)
                {
                    object = Some(p.identity);
                }
            }
            if message.opcode == HIT {
                let p = HitPacket::decode_body(&message.body)?;
                if Some(p.attacker) == object {
                    hits.push((now, p));
                }
            }
            if message.opcode == HP_DAMAGE {
                let p = HpDamagePacket::decode_body(&message.body)?;
                if Some(p.attacker) == object {
                    reports.push((now, p));
                }
            }
            if message.opcode == DESTROY_OBJECT
                && Some(DestroyObjectPacket::decode_body(&message.body)?.0) == object
            {
                removed = true;
            }
            receive(
                &pvf,
                &room.collision,
                &mut peer,
                11,
                &mut remote,
                &mut local_copy,
                &message,
                now,
            )?;
        }
        if now == 0 {
            let create = initial
                .iter()
                .position(|op| *op == CREATE_PASSIVE_OBJECT)
                .context("missing bubble creation")?;
            let state = initial
                .iter()
                .position(|op| *op == SET_STATE)
                .context("missing first capture 05")?;
            let hit = initial
                .iter()
                .position(|op| *op == HIT)
                .context("missing first capture 13")?;
            assert!(create < state && state < hit, "{initial:?}");
            assert_eq!(remote.runtime.action.state, CharacterState::Down);
            assert!(!peer.monsters[0].objects.instances[0].particle.is_some());
        }
        if now == 0 || early {
            peer.update(&mut remote, &room.collision, now, &[&local_copy])?;
        }
        peer.apply_native_actor_commands(&mut local_copy, &room.collision)?;
        let mut replies = Vec::new();
        peer.collect_peer([0x111, 22], [0; 2], now, &mut replies)?;
        for message in transfer(1, replies)? {
            receive(
                &pvf,
                &room.collision,
                &mut host,
                22,
                &mut local,
                &mut remote_copy,
                &message,
                now,
            )?;
        }
        minimum = minimum.min(remote.runtime.hp.value);
        captured |= remote.runtime.action.state == CharacterState::Down;
        if captured && now > 7000 && remote.runtime.action.state != CharacterState::Down {
            released = true;
        }
    }
    assert!(captured && released && removed);
    assert_eq!(hits.len(), 2, "{hits:?}");
    assert_eq!(hits[0].0, 0);
    assert_eq!(hits[1].0, 7000);
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert_eq!(reports[0].1.damage, maximum * 30 / 100);
    assert!(host.monsters[0].objects.instances.is_empty());
    assert!(peer.monsters[0].objects.instances.is_empty());
    Ok((before - minimum, maximum * 30 / 100))
}

/// 原高位攻击框、首次更新前 05/13、七秒后正常一帧传输、14 控制门与 17 完整交付。
#[test]
fn noirpera_vapor_bubble_two_seats() -> Result<()> {
    let (damage, expected) = bubble_peer_case(false)?;
    assert_eq!(damage, expected);
    Ok(())
}

/// 原消息先于世界更新；本地仍是阶段一的早包不扣血，真实跨席时钟与延迟尚未动态观测。
#[test]
fn noirpera_vapor_bubble_early_phase2_packet() -> Result<()> {
    let (damage, expected) = bubble_peer_case(true)?;
    assert!(expected > 0);
    assert_eq!(damage, 0);
    Ok(())
}

/// 蒸汽通过两席 Battle 的普通 04 修正，云通过实际预警 15 创建雷，观察席不会自行重复创建。
#[test]
fn noirpera_vapor_steam_cloud_two_seats() -> Result<()> {
    for (slot, index, target, limit) in [
        (2, 30514, [1000, 300, 0], 2000),
        (4, 30515, [650, 300, 0], 5000),
    ] {
        let (pvf, room, mut host, mut peer, mut local, mut remote, mut local_copy, mut remote_copy) =
            fixture(slot, target)?;
        let mut motions = 0;
        let mut markers = 0;
        let mut bolts = 0;
        let mut object = None;
        for now in (0..=limit).step_by(20) {
            if now > 0 {
                for p in [&mut local, &mut remote, &mut local_copy, &mut remote_copy] {
                    p.update(now, &Default::default(), Some(&room.collision))?;
                }
            }
            host.monsters[0].next_attack = i32::MAX;
            peer.monsters[0].next_attack = i32::MAX;
            host.update(&mut local, &room.collision, now, &[&remote_copy])?;
            let mut out = Vec::new();
            host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
            for message in transfer(0, out)? {
                if message.opcode == CREATE_PASSIVE_OBJECT {
                    if let Ok(p) = StationaryObjectPacket::<0>::decode_body(&message.body) {
                        if p.index == index {
                            object = Some(p.identity);
                        }
                    }
                    if StationaryObjectPacket::<24>::decode_body(&message.body).is_ok() {
                        markers += 1;
                    }
                    if WarningChild::decode(&message.body).is_ok() {
                        bolts += 1;
                    }
                }
                if message.opcode == MOTION {
                    if ObjectMessage::decode(&message, [0; 2], [0x111, 11], |id| peer.motion(id))?
                        .is_some_and(|p| Some(p.identity()) == object)
                    {
                        motions += 1;
                    }
                }
                receive(
                    &pvf,
                    &room.collision,
                    &mut peer,
                    11,
                    &mut remote,
                    &mut local_copy,
                    &message,
                    now,
                )?;
            }
            peer.update(&mut remote, &room.collision, now, &[&local_copy])?;
            if index == 30514 {
                let id = object.context("missing steam 15")?;
                let a = host.monsters[0]
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.peer_id == Some(id))
                    .context("missing host steam")?;
                let b = peer.monsters[0]
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.peer_id == Some(id))
                    .context("missing peer steam")?;
                for (a, b) in a.motion.velocity.into_iter().zip(b.motion.velocity) {
                    assert!((a - b).abs() < 0.001);
                }
            }
            assert!(
                !peer
                    .summons
                    .created
                    .iter()
                    .any(|p| p.opcode == CREATE_PASSIVE_OBJECT),
                "observer spawned duplicate at {now}"
            );
        }
        if index == 30514 {
            assert!(motions > 5);
        } else {
            assert!(markers > 0 && bolts > 0, "markers={markers} bolts={bolts}");
        }
    }
    Ok(())
}
