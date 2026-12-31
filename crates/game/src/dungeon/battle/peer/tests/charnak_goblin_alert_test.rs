//! 同伴通知在受击、死亡、退出退避时取当时的 +2434。用实际地图行和扩充的相邻对象验证计数边界。
use super::*;
use crate::action::Key;
use dnf_protocol::peer::{MONSTER_MESSAGE, MonsterMessagePacket};

/// 5605 的首行 1021，9001 的第五行 8。双方控制不同对象，消息头必须带受令者的控制席。
#[test]
fn charnak_goblin_alert_peer() -> Result<()> {
    let (pvf, room, mut host, group) = placement_fixture(5605, 0, 8)?;
    let maps = MapCatalog::load(&pvf)?;
    let mut guest = Battle::load(&pvf, &maps, &room, false, 0)?;
    let mut local = actor(&pvf, 11, [300, 300, 0])?;
    let mut remote = actor(&pvf, 22, [310, 300, 0])?;
    let old = Key::Character([0x111, 22]);
    let next = Key::Character([0x111, 11]);
    let (_, island, _) = placement_with_maps(&pvf, &maps, 9001, 2, 3)?;
    let (_, flag, _) = placement_with_maps(&pvf, &maps, 9001, 4, 8)?;
    assert_eq!(island.monsters[0].info.monster_index, 3);
    assert_eq!(flag.monsters[0].info.monster_index, 8);
    for (b, seat) in [(&mut host, 11), (&mut guest, 22)] {
        let source = &mut b.monsters[0];
        assert_eq!(source.info.monster_index, 1021);
        source.position = [250., 300., 0.];
        source.set_initial_team(100);
        for uid in 1..=13 {
            let prototype = if uid % 2 == 0 {
                &island.monsters[0]
            } else {
                &flag.monsters[0]
            };
            let mut info = prototype.info.clone();
            info.monster_unique_id = uid;
            info.monster_type = match uid {
                1 => 3,
                2 => 8,
                _ => 0,
            };
            let x = match uid {
                4 => 1051,
                6 => 1050,
                _ => 250,
            };
            let mut m = Monster::spawn(prototype.data.clone(), info, [x, 300, 0], true, 0)?;
            m.set_initial_team(if uid == 3 { 0 } else { 100 });
            m.assign_ai_target(Some(old), 0, false);
            b.monsters.push(m);
        }
        b.install_control(seat, Some(group), 0);
        b.monsters[0].set_master(Some(11), 0);
        for m in &mut b.monsters[1..] {
            m.set_master((m.info.monster_unique_id != 5).then_some(22), 0);
        }
        let m = &mut b.monsters[0];
        m.record_active_attacker(Some([0x111, 11]));
        m.reaction.runtime.clock = || 0;
        // 92B830 在时钟 0、初值 1 时首次余数为 13。
        m.reaction.runtime.random.borrow_mut().seed = 1;
        m.die()?;
        m.record_active_attacker(Some([0x111, 22]));
        m.die()?;
    }
    guest.dispatch_alerts(&mut remote, &[&local], 1000)?;
    assert!(guest.summons.created.is_empty());
    host.dispatch_alerts(&mut local, &[&remote], 1000)?;
    host.dispatch_alerts(&mut local, &[&remote], 1001)?;
    let mut out = vec![];
    host.collect_peer([0x111, 11], [0, 0], 1001, &mut out)?;
    let rows = out
        .iter()
        .filter(|m| m.opcode == MONSTER_MESSAGE)
        .map(|p| MonsterMessagePacket::decode_body(&p.body))
        .collect::<Result<Vec<_>>>()?;
    assert_eq!(
        rows.iter().map(|p| p.object[1]).collect::<Vec<_>>(),
        (6..=12).collect::<Vec<_>>()
    );
    for p in &rows {
        assert_eq!(
            (p.controller, p.command, p.arguments.as_slice()),
            (22, 11, &[0x111, 11][..])
        );
        let mut bad = p.clone();
        bad.controller = 11;
        assert!(!guest.receive_monster_message_with_party(
            11,
            &bad,
            &room.collision,
            &mut remote,
            &[&local],
            1001
        )?);
        assert!(guest.receive_monster_message_with_party(
            11,
            p,
            &room.collision,
            &mut remote,
            &[&local],
            1001
        )?);
    }
    for b in [&mut host, &mut guest] {
        assert!(
            b.monsters[0]
                .objects
                .effects
                .iter()
                .all(|a| !a.path.ends_with("exclamation.ani"))
        );
        assert_eq!(b.monsters[13].control.target, Some(old));
        let m = &mut b.monsters[7];
        assert_eq!(m.control.target, Some(next));
        assert!(
            m.objects
                .effects
                .iter()
                .any(|a| a.path.ends_with("commandreceive.ani"))
        );
        assert!(
            matches!(m.take_speech(||14),Some(dnf_pvf::character::TextValue::Reference{table:7,key})
           if matches!(key.as_str(),"speech_on_situation_610"|"speech_on_situation_615"))
        );
    }
    Ok(())
}

/// 84E5B0 的 10% 边界与 84733B 无人响应。两个坐标分别越过退避终点后只能重发一次。
#[test]
fn charnak_goblin_alert_retry() -> Result<()> {
    let (pvf, _room, mut b, group) = placement_fixture(9005, 0, 16)?;
    b.install_control(11, Some(group), 0);
    let mut player = actor(&pvf, 11, [400, 350, 0])?;
    let m = &mut b.monsters[0];
    assert_eq!(m.info.monster_index, 8);
    m.position = [300., 300., 0.];
    m.set_master(Some(11), 0);
    m.assign_ai_target(Some(Key::Character([0x111, 11])), 0, false);
    m.record_active_attacker(Some([0x111, 11]));
    m.finish_alert(1, || 10)?;
    assert!(m.control.alerts.is_empty());
    m.finish_alert(2, || 9)?;
    assert_eq!(m.control.alerts.len(), 1);
    player.runtime.damage.random.borrow_mut().seed = 1;
    b.dispatch_alerts(&mut player, &[], 2)?;
    let m = &mut b.monsters[0];
    assert_eq!(m.native_ai_mode.mode, 6);
    assert_eq!(m.retreat_axes(3)?, [-1, 1]);
    m.position[1] = 350.;
    assert_eq!(m.retreat_axes(4)?, [-1, 0]);
    m.position[0] = 0.;
    assert_eq!(m.retreat_axes(5)?, [0, 0]);
    assert_eq!(m.native_ai_mode.mode, 13);
    assert_eq!(m.control.alerts.len(), 1);
    b.dispatch_alerts(&mut player, &[], 6)?;
    assert_eq!(b.monsters[0].native_ai_mode.mode, 13);
    assert!(b.monsters[0].control.alerts.is_empty());
    Ok(())
}

/// 3 的 84B481 在非控制席也读取 +2434。先回放有效 13h，再由同一只怪的 05h 死亡触发。
#[test]
fn charnak_goblin_alert_observer() -> Result<()> {
    let (pvf, maps) = antberr_archive();
    for (row, stuck, damage, notify) in [
        (2, false, 1, true),
        (2, true, 1, true),
        (2, false, 0, false),
        (4, false, 1, false),
    ] {
        let (room, mut host, party) = placement_with_maps(pvf, maps, 9001, row, 8)?;
        let mut peer = Battle::load(pvf, maps, &room, false, 0)?;
        let (_, friends, _) = placement_with_maps(pvf, maps, 9001, 4, 8)?;
        for (b, seat) in [(&mut host, 11), (&mut peer, 22)] {
            b.install_control(seat, Some(party), 0);
            let m = &mut b.monsters[0];
            m.set_master(Some(11), 0);
            let mut data = friends.monsters[0].info.clone();
            data.monster_unique_id += 1;
            let mut recipient = Monster::spawn(
                friends.monsters[0].data.clone(),
                data,
                m.position(),
                true,
                0,
            )?;
            recipient.set_initial_team(m.team());
            recipient.set_master(Some(11), 0);
            b.monsters.push(recipient);
        }
        let m = &peer.monsters[0];
        let [x, y, z] = m.position();
        let before = m.hp;
        let mut attacker = actor(pvf, 11, [x, y, z])?;
        let mut observer = actor(pvf, 22, [x, y, z])?;
        attacker.runtime.controlling = false;
        attacker.runtime.resources.motions.attack = AttackInfo {
            weapon_damage_apply: false,
            damage: 0.,
            absolute_damage: damage,
            ..Default::default()
        };
        let packet = crate::global::network::SendHitObjectPacket(
            &mut attacker,
            [0x111, 11],
            m.identity(),
            crate::collision::CollisionBox::from_bounds([x, y, z, 10, 10, 10]),
            stuck,
        );
        assert!(peer.receive_hit(&mut attacker, packet.clone())?);
        assert!(!peer.receive_hit(&mut attacker, packet)?);
        assert_eq!(peer.monsters[0].hp, before);
        peer.dispatch_alerts(&mut observer, &[&attacker], 100)?;
        assert!(peer.summons.created.is_empty());
        let r = &mut peer.monsters[0].reaction.runtime;
        r.clock = || 0;
        r.random.borrow_mut().seed = 1;
        host.monsters[0].die()?;
        let death = host.monsters[0].state_packet();
        assert_eq!(death.state, 5);
        for now in [200, 201] {
            assert!(peer.receive_object(
                11,
                ObjectMessage::State(death.clone()),
                &room.collision
            )?);
            peer.dispatch_alerts(&mut observer, &[&attacker], now)?;
        }
        let mut out = vec![];
        peer.collect_peer([0x111, 22], [0; 2], 201, &mut out)?;
        let rows = out
            .iter()
            .filter(|m| m.opcode == MONSTER_MESSAGE)
            .map(|p| MonsterMessagePacket::decode_body(&p.body))
            .collect::<Result<Vec<_>>>()?;
        assert_eq!(rows.len(), usize::from(notify), "{row} {stuck} {damage}");
        for p in rows {
            assert_eq!(
                (p.object, p.controller, p.command, p.arguments.as_slice()),
                (host.monsters[1].identity(), 11, 11, &[0x111, 11][..])
            );
            assert!(host.receive_monster_message_with_party(
                22,
                &p,
                &room.collision,
                &mut attacker,
                &[&observer],
                201
            )?);
        }
    }
    Ok(())
}
