//! 石巨人塔原始 MAP 出生行。
use super::*;

/// 检查塔内所有直接放置的模板均能装入原槽及附加资料。
#[test]
fn tower_golem_placements() -> Result<()> {
    for (map, row, id) in [
        (2001, 0, 33),
        (2001, 1, 50094),
        (2001, 2, 78),
        (2001, 3, 76),
        (2001, 4, 34),
        (2002, 0, 75),
        (2005, 3, 3001),
        (2008, 0, 38),
        (2008, 4, 39),
        (2008, 5, 37),
        (2009, 2, 50008),
        (2010, 0, 77),
    ] {
        let (_, _, mut b, _) = placement_fixture(map, row, 25)?;
        let m = &mut b.monsters[0];
        assert_eq!(m.info.monster_index, id);
        assert!(m.golem.is_some() || m.doll_master.is_some());
        if m.golem.is_some() {
            m.set_mode_clock(9, 1);
            assert_eq!(
                m.equipment_value(3, 100),
                if matches!(id, 75 | 76 | 78) { 100 } else { 80 }
            );
            assert_eq!(m.equipment_value(2, 100), 100);
            m.set_mode_clock(13, 2);
            assert_eq!(m.equipment_value(3, 100), 100);
        }
    }
    Ok(())
}

/// 按原房间行重新分配频道 UID，两席各自载入模板。保留同房全部操控师。
fn tower_room(map: u16, rows: &[u8]) -> Result<(Archive, Room, Battle, Battle)> {
    let (pvf, mut room, _, group) = map_fixture(map, 25)?;
    let maps = MapCatalog::load(&pvf)?;
    let MapInfo::Create(data) = &mut room.start.info else {
        unreachable!()
    };
    let original = data.monsters[0].clone();
    data.monsters = rows
        .iter()
        .map(|&n| {
            let entry = maps.maps[&map].map.dungeon.placement(n).unwrap();
            MapMonster {
                monster_index: entry.index as u16,
                monster_unique_id: 10000 + u16::from(n),
                list_index: n,
                monster_type: if entry.index == 3001 { 3 } else { 0 },
                ..original.clone()
            }
        })
        .collect();
    let mut a = Battle::load(&pvf, &maps, &room, false, 0)?;
    let mut b = Battle::load(&pvf, &maps, &room, false, 0)?;
    a.install_control(11, Some(group), 0);
    b.install_control(22, Some(group), 0);
    for battle in [&mut a, &mut b] {
        for m in &mut battle.monsters {
            m.set_master(Some(11), 0);
        }
    }
    Ok((pvf, room, a, b))
}

/// 2005 原八行，先杀操控师，再对比两端六个原位灵魂、未替换的领主和原频道销毁资格。
#[test]
fn tower_golem_conversion() -> Result<()> {
    let (pvf, room, mut host, mut peer) = tower_room(2005, &[0, 1, 2, 3, 4, 5, 6, 7])?;
    let map = &room.collision;
    let [x, y, _] = host.monsters[2].position();
    let mut local = actor(&pvf, 11, [x, y, 0])?;
    let mut other = actor(&pvf, 22, [x, y, 0])?;
    let mut scene = death::DeathScene::load(&pvf)?;
    let m = &mut host.monsters[2];
    m.hp = 1;
    assert!(!m.choose_doll_cast([x + 250, y, 0], Some(&local), 10000, || panic!())?);
    for b in [&mut host, &mut peer] {
        b.monsters[2].confirm_death()?;
        b.monsters[2].advance_death(400, &mut vec![]);
    }
    let removed = host.monsters[2].info.clone();
    peer.resolve_monster_summons(&pvf, map, &mut other, &mut scene.scene, 400)?;
    assert_eq!(peer.monsters.len(), 8);
    host.resolve_monster_summons(&pvf, map, &mut local, &mut scene.scene, 400)?;
    assert_eq!(host.monsters.len(), 14);
    for msg in &host.summons.created {
        if msg.opcode != SUMMON_MONSTER {
            continue;
        }
        let packet = SummonPacket::decode_body(&msg.body)?;
        let m = host
            .monsters
            .iter()
            .find(|m| m.identity() == packet.source)
            .unwrap();
        assert!(declared_removal_destruction(
            &pvf,
            std::slice::from_ref(&removed),
            &m.info
        )?);
        assert!(m.act_destroyed);
        assert_eq!(packet.monsters[0].index, 77);
        assert_eq!(packet.monsters[0].position.map(i32::from), m.position());
        assert_eq!(packet.monsters[0].level, m.info.monster_level);
        assert_eq!(packet.team, m.team());
        let mut wrong = packet.clone();
        wrong.monsters[0].index = 3001;
        assert!(!peer.receive_summon(&pvf, map, &local, wrong, 400)?);
        assert!(peer.receive_summon(&pvf, map, &local, packet.clone(), 400)?);
        assert!(!peer.receive_summon(&pvf, map, &local, packet, 400)?);
    }
    local.runtime.hp.dead = true;
    for b in [&mut host, &mut peer] {
        assert_eq!(b.monsters.len(), 14);
        let boss = &mut b.monsters[3];
        assert!(!declared_removal_destruction(
            &pvf,
            std::slice::from_ref(&removed),
            &boss.info
        )?);
        assert_eq!(boss.motion_scale(), 1.5);
        assert_eq!(
            boss.golem.as_ref().unwrap().focus,
            Some(crate::action::Key::Character([0x111, 11]))
        );
        for (k, n) in [(2, 60), (3, 60), (10, 120), (11, 120)] {
            assert_eq!(boss.equipment_value(k, 100), n);
        }
        if b.local_actor() == 11 {
            b.update(&mut local, map, 401, &[&other])?;
        } else {
            b.update(&mut other, map, 401, &[&local])?;
        }
        assert_eq!(b.monsters[3].equipment_value(2, 100), 100);
        assert!(b.monsters[3].golem.as_ref().unwrap().focus.is_none());
        for m in &mut b.monsters[..8] {
            m.confirm_death()?;
        }
        assert!(!b.open());
    }
    host.resolve_monster_summons(&pvf, map, &mut local, &mut scene.scene, 800)?;
    assert_eq!(host.monsters.len(), 14);
    Ok(())
}

/// 2010 原始灵魂自己进入状态 17，检测位移和到期爆炸，不能生成第二只灵魂。
#[test]
fn tower_golem_spirit() -> Result<()> {
    let (pvf, room, mut host, mut peer) = tower_room(2010, &[0])?;
    let m = &mut host.monsters[0];
    m.set_master(Some(11), 0);
    let [x, y, _] = m.position();
    let mut local = actor(&pvf, 11, [x + 50, y, 0])?;
    let mut remote = actor(&pvf, 22, [x + 50, y, 0])?;
    remote.runtime.hit_enabled = false;
    local.runtime.hit_enabled = false;
    m.probe_attack(1, 0)?;
    let mut dash = false;
    let mut blasts = 0;
    let mut reports = 0;
    for now in (0..=18000).step_by(20) {
        reports += host
            .update(&mut local, &room.collision, now, &[&remote])?
            .len();
        let m = &host.monsters[0];
        if m.state == State::Custom(0) && m.attack_motion.axes.is_some() {
            assert_eq!(m.state_packet().state, 17);
            dash |= m.position()[0] != x;
        }
        peer.update(&mut remote, &room.collision, now, &[&local])?;
        let mut messages = vec![];
        host.collect_peer([0x111, 11], [0; 2], now, &mut messages)?;
        for msg in messages {
            if msg.opcode != dnf_protocol::peer::CREATE_PASSIVE_OBJECT
                && let Some(object) =
                    ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| peer.motion(id))?
            {
                peer.receive_object(11, object, &room.collision)?;
            }
            if let Ok(p) = dnf_protocol::peer::StationaryObjectPacket::<0>::decode_body(&msg.body)
                && p.index == 30055
            {
                assert!(
                    peer.receive_laser(11, &p, &room.collision, now)?,
                    "{now} {:?} {:?} {:?}",
                    peer.monsters[0].state,
                    peer.monsters[0].position(),
                    p.position
                );
                assert!(!peer.receive_laser(11, &p, &room.collision, now)?);
                assert!(now > 15000);
                assert_eq!(p.parameter, 150);
                assert_eq!(p.position[2], 50);
                blasts += 1;
            }
        }
    }
    assert!(dash);
    assert_eq!((blasts, reports), (1, 1));
    assert!(declared_destruction(
        &pvf,
        &[host.monsters[0].info.clone()],
        &host.monsters[0].info
    )?);
    Ok(())
}

/// 6C0860 正常命中后更换 ANI，移动时沿用相对位置，重复通知和 STUCK 均不得重启。
#[test]
fn tower_golem_bronze() -> Result<()> {
    use dnf_protocol::peer::{ParticleMovement, PassiveObjectPacket};
    let (pvf, room, mut host, mut peer) = tower_room(2001, &[4])?;
    peer.monsters[0].probe_attack(1, 0)?;
    let m = &mut host.monsters[0];
    m.set_master(Some(11), 0);
    let [x, y, _] = m.position();
    let mut local = actor(&pvf, 11, [x + 100, y, 0])?;
    let mut remote = actor(&pvf, 22, [x + 200, y, 0])?;
    remote.runtime.hit_enabled = false;
    local.runtime.hit_enabled = false;
    m.probe_attack(1, 0)?;
    let mut contact = None;
    let mut blasts = vec![];
    for now in (0..=5000).step_by(20) {
        host.update(&mut local, &room.collision, now, &[&remote])?;
        peer.update(&mut remote, &room.collision, now, &[&local])?;
        let m = &mut host.monsters[0];
        if contact.is_none()
            && let Some(o) = m
                .objects
                .instances
                .iter_mut()
                .find(|o| o.definition.index == 30009)
        {
            let p = host
                .summons
                .created
                .iter()
                .find_map(|msg| {
                    PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body).ok()
                })
                .context("missing 30009")?;
            assert!(peer.receive_native_throw(11, &p, &room.collision, now)?);
            let target = local.runtime.network_identity.unwrap();
            let mut hit = hit::contact_packet(
                &mut local,
                o.peer_id.unwrap(),
                target,
                CollisionBox {
                    origin: [x as f32, y as f32, 42.],
                    size: [8., 8., 12.],
                },
                true,
            );
            let pos = local.runtime.position();
            assert!(!o.bind_bronze(&hit, pos, now)?);
            hit.stuck = false;
            local.runtime.resources.now_ms = now;
            assert!(peer.receive_hit(&mut local, hit.clone())?);
            assert!(!peer.receive_hit(&mut local, hit.clone())?);
            assert!(o.bind_bronze(&hit, pos, now)?);
            assert!(!o.bind_bronze(&hit, pos, now)?);
            assert!(!o.attack_enabled);
            let [a, b, c] = o.position();
            assert_eq!(b, y + 1);
            assert!((45..=50).contains(&c));
            o.follow_bronze(std::iter::once((Some(target), [pos[0] + 20, y, 0])))?;
            assert_eq!(o.position(), [a + 20, b, c]);
            contact = Some((now, [a, b, c]));
            m.switch(State::Waiting, now)?;
        }
        for msg in std::mem::take(&mut host.summons.created) {
            if let Ok(p) = dnf_protocol::peer::StationaryObjectPacket::<0>::decode_body(&msg.body)
                && p.index == 30045
            {
                assert_eq!(p.owner, Some(m.identity()));
                assert!(peer.receive_followup(11, &p, now)?);
                assert!(!peer.receive_followup(11, &p, now)?);
                assert_eq!(p.parameter, 0);
                blasts.push((now, p.position.map(i32::from)));
            }
        }
    }
    let (start, pos) = contact.context("missing bronze bullet")?;
    assert_eq!(blasts, [(start + 2000, pos)]);
    Ok(())
}

/// 一帧主体不截短十一帧武器。左右两种锤子在第 5 帧共同产生判定框和一次冲击波。
#[test]
fn tower_golem_arm() -> Result<()> {
    let (pvf, room, mut host, _) = tower_room(2001, &[2, 3])?;
    let mut local = actor(&pvf, 11, [300, 300, 0])?;
    local.runtime.hit_enabled = false;
    for m in &mut host.monsters {
        m.right = m.info.monster_index == 78;
        m.probe_attack(0, 0)?;
        assert_eq!(m.animation.clip.frames.len(), 1);
    }
    let mut strikes = [0; 2];
    for now in (0..=2450).step_by(10) {
        host.update(&mut local, &room.collision, now, &[])?;
        for (n, m) in host.monsters.iter().enumerate() {
            if strikes[n] != 0 {
                continue;
            }
            if m.objects
                .instances
                .iter()
                .any(|o| o.definition.index == 30022)
            {
                assert_eq!(m.animation.frame, Some(0));
                assert!(
                    m.layers()
                        .iter()
                        .enumerate()
                        .any(|(i, _)| m.layer_animation(i).frame == Some(5))
                );
                assert!(!m.animation.current_frame().unwrap().attack_boxes.is_empty());
                strikes[n] = now;
            }
        }
    }
    assert!(strikes.iter().all(|&n| n > 0), "{strikes:?}");
    Ok(())
}

/// 806C12 蓄力转到槽四后由角色轴移动。
#[test]
fn tower_golem_tackle() -> Result<()> {
    let (pvf, room, mut host, _) = tower_room(2005, &[3])?;
    let m = &mut host.monsters[0];
    let [x, y, _] = m.position();
    let mut local = actor(&pvf, 11, [x - 200, y, 0])?;
    local.runtime.hit_enabled = false;
    m.right = false;
    m.probe_attack(1, 0)?;
    let mut moved = false;
    for now in (0..=5000).step_by(20) {
        host.update(&mut local, &room.collision, now, &[])?;
        let m = &host.monsters[0];
        if m.golem_sliding() && m.position()[0] < x {
            moved = true;
            break;
        }
    }
    assert!(moved);
    Ok(())
}

/// 2015 有两名操控师。钢铁人偶师和岩石人偶师先各召一只，再只移除第一名操控师。
#[test]
fn tower_golem_two_masters() -> Result<()> {
    use dnf_protocol::peer::{ParticleMovement, PassiveObjectPacket};
    let (pvf, room, mut host, _) = tower_room(2015, &[0, 1, 4, 5])?;
    let map = &room.collision;
    let [x, y, _] = host.monsters[0].position();
    let mut local = actor(&pvf, 11, [x + 80, y, 0])?;
    let mut remote = actor(&pvf, 22, [x + 100, y, 0])?;
    for p in [&mut local, &mut remote] {
        p.runtime.hit_enabled = false;
    }
    let mut scene = death::DeathScene::load(&pvf)?;
    for i in [0, 3] {
        host.monsters[i].control.target = Some(crate::action::Key::Character([0x111, 11]));
        host.monsters[i].start_doll_cast(0, 0)?;
    }
    let mut now = 0;
    while host.monsters.len() < 6 && now < 2000 {
        now += 16;
        host.update(&mut local, map, now, &[&remote])?;
        host.resolve_monster_summons(&pvf, map, &mut local, &mut scene.scene, now)?;
    }
    assert_eq!(host.monsters.len(), 6);
    for m in &mut host.monsters[4..] {
        assert!(matches!(m.info.monster_index, 31 | 32));
        m.set_master(Some(11), now);
        m.probe_attack(1, now)?;
    }
    let mut counts = [0; 2];
    for _ in 0..300 {
        if counts[0] == 5 && counts[1] > 1 {
            break;
        }
        now += 16;
        host.update(&mut local, map, now, &[&remote])?;
        for msg in std::mem::take(&mut host.summons.created) {
            if let Ok(p) = PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body) {
                match p.index {
                    30002 => {
                        counts[0] += 1;
                        assert!((-35..=35).contains(&p.motion.rotation[0]));
                    }
                    30027 => counts[1] += 1,
                    _ => {}
                }
            }
        }
    }
    assert_eq!(counts[0], 5);
    assert!(counts[1] > 1);
    for i in [1, 2] {
        host.monsters[i].confirm_death()?;
        now += 500;
        host.monsters[i].advance_death(now, &mut vec![]);
        host.resolve_monster_summons(&pvf, map, &mut local, &mut scene.scene, now)?;
        assert_eq!(
            host.monsters
                .iter()
                .filter(|m| m.info.monster_index == 77)
                .count(),
            2
        );
        assert_eq!(host.summons.removed.len(), 2);
        if i == 1 {
            assert!(host.monsters[2].hp > 0);
        }
    }
    Ok(())
}

/// 2003 起始房，角色静止。跟随指令可以改变普通方向，但跨过视野边缘不能逐帧往返。
#[test]
fn tower_golem_master_heading() -> Result<()> {
    for interval in [4, 16, 33] {
        let (pvf, room, mut battle, _) = tower_room(2003, &[0, 1, 2])?;
        let mut hero = actor(&pvf, 11, [366, 341, 0])?;
        hero.runtime.hit_enabled = false;
        hero.runtime.damage.clock = || 0;
        hero.runtime.damage.random.borrow_mut().seed = 0;
        let mut redirected = false;
        for now in (0..6000).step_by(interval) {
            let previous = battle.monsters[1].pending_walk(now);
            battle.update(&mut hero, &room.collision, now, &[])?;
            let m = &battle.monsters[1];
            let pending = m.pending_walk(now);
            if let Some(Walk::Direction(step)) = pending
                && m.walking_velocity[0] != 0.
            {
                assert_eq!(
                    step[0],
                    m.walking_velocity[0].signum() as i32,
                    "{interval}ms @ {now}"
                );
                assert_eq!(m.right, step[0] > 0);
            }
            if previous.is_some() && previous != pending {
                assert!(m.native_ai_mode_due(now), "{interval}ms @ {now}");
                redirected |= m.doll_master.as_ref().unwrap().linked.is_some() && pending.is_some();
            }
        }
        assert!(redirected, "{interval}ms");
    }
    Ok(())
}
