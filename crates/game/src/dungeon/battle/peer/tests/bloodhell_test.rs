//! 天帷禁地。取实际领主出生行，独立构造两席和各自的物件世界。
use super::*;
use crate::character::equipment_effects::AuraActor;
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, SET_STATE, SetStatePacket, StationaryObjectPacket,
};

/// 使用 DGN 27 指定的实际等级和身份。
fn pair() -> Result<(Archive, Room, Battle, Battle)> {
    let (pvf, mut room, _, group) = placement_fixture(6017, 6, 39)?;
    let maps = MapCatalog::load(&pvf)?;
    room.monster_difficulty.basis = 39;
    room.monster_difficulty.dungeon_index = Some(27);
    if let MapInfo::Create(info) = &mut room.start.info {
        info.monsters[0].monster_type = 3;
    }
    let mut host = Battle::load(&pvf, &maps, &room, false, 0)?;
    let mut peer = Battle::load(&pvf, &maps, &room, false, 0)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    for b in [&mut host, &mut peer] {
        let m = &mut b.monsters[0];
        assert_eq!(m.info.monster_index, 1043);
        m.set_master(Some(11), 0);
    }
    Ok((pvf, room, host, peer))
}

/// 823D20 冷却失败仍重启计时。仅控制端改回待机，满间隔时允许施放。
#[test]
fn bloodhell_guard_clock() -> Result<()> {
    let (pvf, _, mut host, _) = pair()?;
    let mut a = actor(&pvf, 11, [250, 300, 0])?;
    let m = &mut host.monsters[0];
    let guard = State::Attack(m.data.attack_slot(5).unwrap());
    for now in [4999, 9998, 14998] {
        m.switch(guard, now)?;
        m.advance_leader_effects(&mut a, &[], &[], true, now)?;
        assert_eq!(m.state, if now == 14998 { guard } else { State::Waiting });
    }
    Ok(())
}

/// 真实 Cast 越帧只创建一次。两席确认耐久、附层、受击和破罩延迟。
#[test]
fn bloodhell_guard() -> Result<()> {
    for right in [true, false] {
        let (pvf, room, mut host, mut peer) = pair()?;
        let map = &room.collision;
        let mut a = actor(&pvf, 11, [250, 300, 0])?;
        let other = actor(&pvf, 22, [260, 300, 0])?;
        let m = &mut host.monsters[0];
        m.right = right;
        // 05 只带动作，朝向属于之前的 04。
        peer.monsters[0].right = right;
        m.switch(State::Attack(m.data.attack_slot(5).unwrap()), 5000)?;
        assert!(peer.receive_object(11, ObjectMessage::State(m.state_packet()), map)?);
        let mut created = None;
        for now in (5000..=6200).step_by(10) {
            host.update(&mut a, map, now, &[&other])?;
            for msg in std::mem::take(&mut host.summons.created) {
                if msg.opcode != CREATE_PASSIVE_OBJECT {
                    continue;
                }
                let p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                assert_eq!(p.index, 30517);
                assert!(created.replace(now).is_none());
                let mut bad = p.clone();
                bad.position[0] += 1;
                assert!(!peer.receive_laser(11, &bad, map, now)?);
                bad = p.clone();
                bad.parameter += 1;
                assert!(!peer.receive_laser(11, &bad, map, now)?);
                assert!(peer.receive_laser(11, &p, map, now)?);
                assert!(!peer.receive_laser(11, &p, map, now)?);
                bad = p.clone();
                bad.identity[1] = bad.identity[1].wrapping_add(1);
                assert!(!peer.receive_laser(11, &bad, map, now)?);
            }
            if created.is_some_and(|t| now >= t + 500) {
                break;
            }
        }
        let born = created.context("30517 did not spawn")?;
        for b in [&mut host, &mut peer] {
            let m = &mut b.monsters[0];
            let point = m.position();
            let world = &mut m.objects;
            for now in (born + 510..=born + 800).step_by(10) {
                world.advance_on_map(now, point, true, Some(map))?;
            }
            let o = &world.instances[0];
            assert_eq!(o.hp, Some(3000));
            assert!((o.body_scale() - 1.25).abs() <= f32::EPSILON);
            assert_eq!(
                o.attached
                    .iter()
                    .map(|a| (a.ground, a.scale))
                    .collect::<Vec<_>>(),
                [(true, o.body_scale()), (false, o.body_scale())]
            );
            assert!(!o.damage_boxes().is_empty());
            let [x, y, _] = o.position();
            for (dx, z, yes) in [
                (150, 225, true),
                (151, 0, false),
                (0, 226, false),
                (0, 0, true),
            ] {
                b.monsters[0].position = [(x + dx) as f32, y as f32, z as f32];
                b.refresh_player_guards(&mut a, &[&other])?;
                assert_eq!(b.monsters[0].damage_protected(), yes);
            }
        }
        let hit = born + 810;
        let world = &mut host.monsters[0].objects;
        world.instances[0].damage(3000, true, hit)?;
        let msg = world
            .take_messages()
            .into_iter()
            .find(|m| m.opcode == SET_STATE)
            .context("no guard damage packet")?;
        let state = SetStatePacket::decode_body(&msg.body)?;
        assert!(peer.receive_object(11, ObjectMessage::State(state), map)?);
        for b in [&mut host, &mut peer] {
            let m = &mut b.monsters[0];
            let point = m.position();
            assert_eq!(m.objects.instances[0].hp, Some(0));
            for now in hit..=hit + 3 {
                m.objects.advance_on_map(now, point, true, Some(map))?;
            }
            b.refresh_player_guards(&mut a, &[&other])?;
            assert!(!b.monsters[0].damage_protected());
            let world = &mut b.monsters[0].objects;
            world.advance_on_map(hit + 399, point, true, Some(map))?;
            assert_eq!(world.instances.len(), 1);
            world.advance_on_map(hit + 400, point, true, Some(map))?;
            assert!(world.instances.is_empty());
        }
    }
    Ok(())
}

/// 823E56 的首次检查、状态包、两人的独立成员关系、退出再进入和来源死亡。
#[test]
fn bloodhell_leader_aura() -> Result<()> {
    let (pvf, room, mut host, mut peer) = pair()?;
    let m = &mut host.monsters[0];
    let [x, y, _] = m.position();
    let mut a = actor(&pvf, 11, [x + 300, y, 0])?;
    let other = actor(&pvf, 22, [x + 301, y, 0])?;
    m.switch(State::Waiting, 0)?;
    assert!(!m.try_rebirth_leader_cast(&mut a, 10000)?);
    let mut start = 10001;
    a.runtime.damage.random.borrow_mut().seed = 123;
    while !m.try_rebirth_leader_cast(&mut a, start)? {
        assert!(!m.try_rebirth_leader_cast(&mut a, start + 10000)?);
        start += 10001;
        ensure!(start < 1000000, "leader did not cast");
    }
    assert_eq!(m.state, State::Attack(m.data.attack_slot(1).unwrap()));
    assert!(peer.receive_object(11, ObjectMessage::State(m.state_packet()), &room.collision)?);
    for (b, controlled) in [(&mut host, true), (&mut peer, false)] {
        assert!(b.has_monster_auras());
        for (dt, dx, inside) in [
            (0, 300, true),
            (99, 301, true),
            (100, 301, false),
            (200, 0, true),
            (300, 0, false),
        ] {
            if dt == 300 {
                b.monsters[0].hp = 0;
            }
            a.runtime.physics.axes[0].position = (x + dx) as f32;
            b.monsters[0].advance_leader_effects(&mut a, &[&other], &[], controlled, start + dt)?;
            let actors = [&a, &other].map(|p| AuraActor {
                identity: p.runtime.network_identity.unwrap(),
                position: p.runtime.position(),
                team: 0,
                excluded: false,
            });
            let changes = b.object_aura_changes(start + dt, &actors, std::iter::empty());
            assert_eq!(
                changes.len(),
                usize::from(inside),
                "{controlled} {dt} {changes:?}"
            );
            if inside {
                let (target, c) = &changes[0];
                assert_eq!(*target, [0x111, 11]);
                assert_eq!((c.kind, c.percent, c.value), (3, true, -15.));
            }
        }
        assert!(!b.has_monster_auras());
    }
    Ok(())
}
