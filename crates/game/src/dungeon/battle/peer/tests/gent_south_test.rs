//! 根特南门两组领主、混编前锋和巨枪多里安的原地图回放。
use super::*;

/// 保留 MAP 中的领主类型。两席共用只读归档，各自装配模板、冷却和动作实例。
fn south_fixture(
    map: u16,
    row: u8,
    level: u8,
) -> Result<(&'static Archive, Room, Battle, dnf_protocol::party::Party)> {
    let (pvf, maps) = antberr_archive();
    let (mut room, mut battle, party) = placement_with_maps(pvf, maps, map, row, level)?;
    if maps.maps[&map]
        .map
        .dungeon
        .placement(row)
        .unwrap()
        .monster_type
        .kind
        == "[boss]"
        && let MapInfo::Create(info) = &mut room.start.info
    {
        info.monsters[0].monster_type = 3;
        battle = Battle::load(pvf, maps, &room, false, 0)?;
    }
    Ok((pvf, room, battle, party))
}

/// GT-9600 九次创建。第二枚制导弹沿路径遇到 MAP 的路灯，移走该实例后才会产生第九次落地爆炸。
#[test]
fn antberr_gent_south_missiles() -> Result<()> {
    for removed in [false, true] {
        south_chain(
            10021,
            2,
            63,
            4,
            removed,
            &[(48012, 9), (8192, 9), (8030, if removed { 9 } else { 8 })],
        )?;
    }
    south_chain(10021, 2, 63, 6, false, &[(8700, 1)])?;
    south_chain(10021, 2, 63, 9, false, &[(8614, 4), (8030, 4)])?;
    south_chain(
        10021,
        2,
        63,
        10,
        false,
        &[(8191, 1), (48012, 7), (8192, 7), (8030, 7)],
    )
}

/// 前锋卫队长普通和领主身份，地裂双对象与上勾拳命中。
#[test]
fn antberr_gent_south_chain() -> Result<()> {
    south_chain(10073, 3, 63, 1, false, &[(40002, 1)])?;
    south_chain(10073, 3, 63, 2, false, &[(21031, 1), (21032, 1)])?;
    south_chain(10019, 3, 60, 3, false, &[(40002, 1)])
}

/// 巨枪多里安分别走命中和自然到期两条子对象创建链。
#[test]
fn antberr_gent_south_dorian() -> Result<()> {
    south_chain(10076, 1, 60, 0, false, &[(8332, 1), (22239, 1)])?;
    south_chain(10076, 1, 60, 1, false, &[(8848, 1), (8849, 1)])
}

/// 从原动作驱动到物件的末次触发。命中回调只在实际进入主体攻击帧或物件出场后注入一次。
fn south_chain(
    map: u16,
    row: u8,
    level: u8,
    slot: usize,
    remove_lamp: bool,
    expected: &[(u32, usize)],
) -> Result<()> {
    let (pvf, mut room, mut b, _) = south_fixture(map, row, level)?;
    if remove_lamp {
        let blockers = &mut room.collision.passive_objects;
        let len = blockers.len();
        blockers.retain(|body| body.footprint.position != [934, 465, 0]);
        assert_eq!(blockers.len() + 1, len);
    }
    b.install_control(11, None, 0);
    let m = &mut b.monsters[0];
    let [x, y, z] = m.position();
    let right = x < room.collision.columns() as i32 * 8;
    let pos = [x + if right { 100 } else { -100 }, y, z];
    let mut p = actor(pvf, 11, pos)?;
    let target = super::candidate_test::character(11, 0, pos);
    p.runtime.hit_enabled = false;
    p.objects
        .install_scene([0x111, 11], false, Arc::from([target]));
    m.set_master(Some(11), 0);
    m.control.target = Some(target.key);
    m.right = right;
    m.probe_attack(slot, 0)?;
    let mut seen = BTreeMap::new();
    let mut particles = crate::particle_scene::ParticleScene::default();
    let mut pulled = false;
    let mut contacted = false;
    let mut homing = false;
    let mut last_actions = std::collections::BTreeSet::new();
    for now in (0..=7200).step_by(20) {
        p.runtime.resources.now_ms = now;
        b.update(&mut p, &room.collision, now, &[])?;
        b.resolve_monster_summons(pvf, &room.collision, &mut p, &mut particles, now)?;
        let m = &mut b.monsters[0];
        m.next_think = 20000;
        if matches!(map, 10073 | 10019)
            && matches!(slot, 1 | 3)
            && !contacted
            && m.animation
                .current_frame()
                .is_some_and(|f| !f.attack_boxes.is_empty())
        {
            m.actor_event(&p, ai::Event::Attack(false), now)?;
            contacted = true;
        }
        p.particles
            .advance_monster_particles(pvf, &mut m.objects, &mut m.object_particles, now)?;
        pulled |= p.runtime.appendages.pulling();
        for o in &mut m.objects.instances {
            let index = o.definition.index;
            // 8614 的 RocketBlast 末动作沿用原编号，不能再次按实体导弹注入命中。
            if o.definition.is_pooled() {
                last_actions.insert((index, o.id));
                continue;
            }
            if let Some(&(_, start, birth)) = seen.get(&o.id) {
                if index == 8192 && now - start == 200 {
                    let distance = |[x, y, _]: [i32; 3]| (x - pos[0]).abs() + (y - pos[1]).abs();
                    if distance(birth) > 100 {
                        assert!(
                            distance(o.position()) < distance(birth),
                            "{birth:?} {:?} {pos:?}",
                            o.position()
                        );
                        homing = true;
                    }
                }
                continue;
            }
            seen.insert(o.id, (index, now, o.position()));
            match index {
                21031 => {
                    assert_eq!(
                        o.attached.iter().map(|l| l.layer).collect::<Vec<_>>(),
                        [1, 2]
                    );
                    assert_eq!(o.animation.as_ref().unwrap().flip_type, None);
                }
                21032 => assert_eq!(o.animation.as_ref().unwrap().flip_type, Some(3)),
                40002 => assert_eq!(o.position(), [pos[0], pos[1], 60]),
                8332 | 8614 => o.hit_result(now, false)?,
                8848 => assert_eq!(o.attached.len(), 19),
                8849 => {
                    let (_, start, birth) = seen.values().find(|v| v.0 == 8848).unwrap();
                    assert_eq!(now - start, 5000);
                    assert_eq!(
                        o.position(),
                        [birth[0] + if right { 500 } else { -500 }, birth[1], 65]
                    );
                    assert_eq!(o.attached.len(), 1);
                    assert_eq!(o.attached[0].layer, -15);
                }
                _ => {}
            }
        }
        b.finish_solo_frame()?;
    }
    if map == 10021 && slot == 4 {
        assert!(homing);
    }
    if map == 10021 && slot == 9 {
        assert_eq!(last_actions.iter().filter(|(id, _)| *id == 8614).count(), 4);
    }
    if map == 10076 && slot == 1 {
        assert!(pulled, "{seen:?}");
    }
    for &(index, count) in expected {
        assert_eq!(
            seen.values().filter(|v| v.0 == index).count(),
            count,
            "map={map} slot={slot} index={index}: {seen:?}"
        );
    }
    Ok(())
}

/// 末动作连续六次用同一行为发出独立的 1070，坐标来自控制席随机区间。
#[test]
fn antberr_gent_south_last_action() -> Result<()> {
    let (pvf, room, mut host, group) = south_fixture(10021, 2, 63)?;
    let (_, _, mut peer, _) = south_fixture(10021, 2, 63)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let mut local = actor(pvf, 11, [410, 284, 0])?;
    let mut other = actor(pvf, 22, [430, 290, 0])?;
    let map = &room.collision;
    let mut scene = crate::particle_scene::ParticleScene::default();
    let mut seen = vec![];
    for now in (0..=2400).step_by(100) {
        host.update(&mut local, map, now, &[&other])?;
        if now == 0 {
            let m = &mut host.monsters[0];
            m.apply_damage(
                m.hp,
                Some(11),
                &AttackInfo::default(),
                MovementDirection::Left,
                0,
                now,
            )?;
        }
        host.resolve_monster_summons(pvf, map, &mut local, &mut scene, now)?;
        let mut out = vec![];
        host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        for msg in transfer(0, out)? {
            if msg.opcode == CREATE_PASSIVE_OBJECT {
                let p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                let origin = peer.monsters[0].death.as_ref().unwrap().origin;
                assert_eq!(p.index, 1070);
                assert!((i32::from(p.position[0]) - origin[0]).abs() <= 100);
                assert_eq!(i32::from(p.position[1]), origin[1]);
                assert!((0..=200).contains(&p.position[2]));
                for axis in 0..3 {
                    let mut bad = p.clone();
                    bad.position[axis] += 300;
                    assert_ne!(peer.receive_last_child(pvf, 11, &bad, now)?, Some(true));
                }
                assert_eq!(peer.receive_last_child(pvf, 22, &p, now)?, Some(false));
                assert_eq!(
                    peer.receive_last_child(pvf, 11, &p, now)?,
                    Some(true),
                    "{now} {p:?}"
                );
                assert_eq!(peer.receive_last_child(pvf, 11, &p, now)?, Some(false));
                seen.push(now);
                if seen.len() == 6 {
                    let mut extra = p.clone();
                    extra.identity[1] += 10;
                    assert_eq!(peer.receive_last_child(pvf, 11, &extra, now)?, Some(false));
                }
            } else if let Some(obj) =
                ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| peer.motion(id))?
            {
                assert!(peer.receive_object(11, obj, map)?);
            }
        }
        peer.update(&mut other, map, now, &[&local])?;
        peer.resolve_monster_summons(pvf, map, &mut other, &mut scene, now)?;
        if now == 300 {
            peer.monsters[0].confirm_death()?;
            host.monsters[0].confirm_death()?;
        }
    }
    assert_eq!(seen, [1500, 1600, 1700, 1800, 1900, 2000]);
    Ok(())
}

/// GT-9600 的机枪在连续八帧各创建两处落点，同一时刻转交的 33h、15h 不能互相覆盖。
#[test]
fn antberr_gent_south_gatling() -> Result<()> {
    south_salvo(0, [8, 16, 0])?;
    south_salvo(4, [9, 9, 9])
}

/// 第 4 槽每个触发器调用三次相同行为。先核对 24 字节预警，再核对九枚带单位比例的 8192。
fn south_salvo(slot: usize, expected: [usize; 3]) -> Result<()> {
    use dnf_protocol::peer::{WarningChild, WarningData};
    let (pvf, room, mut host, group) = south_fixture(10021, 2, 63)?;
    let (_, _, mut peer, _) = south_fixture(10021, 2, 63)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let [x, y, _] = host.monsters[0].position();
    let pos = [x - 70, y, 0];
    let mut local = actor(pvf, 11, pos)?;
    let mut remote = actor(pvf, 22, pos)?;
    let target = super::candidate_test::character(11, 0, pos);
    for (player, monster) in [
        (&mut local, &mut host.monsters[0]),
        (&mut remote, &mut peer.monsters[0]),
    ] {
        player.runtime.hit_enabled = false;
        player.objects.install_scene(
            player.runtime.network_identity.unwrap(),
            false,
            Arc::from([target]),
        );
        monster.set_master(Some(11), 0);
        monster.control.target = Some(target.key);
        monster.right = false;
        monster.probe_attack(slot, 0)?;
        monster.next_think = 20000;
    }
    let mut counts = [0; 3];
    let mut scene = crate::particle_scene::ParticleScene::default();
    for now in (0..=3500).step_by(100) {
        local.runtime.resources.now_ms = now;
        remote.runtime.resources.now_ms = now;
        host.update(&mut local, &room.collision, now, &[&remote])?;
        host.resolve_monster_summons(pvf, &room.collision, &mut local, &mut scene, now)?;
        peer.update(&mut remote, &room.collision, now, &[&local])?;
        let mut out = vec![];
        host.collect_peer([0x111, 11], [0, 0], now, &mut out)?;
        for msg in transfer(0, out)? {
            match msg.opcode {
                DO_BEHAVIOR => {
                    let p = BehaviorPacket::decode_body(&msg.body)?;
                    assert!(peer.receive_monster_behavior(11, &p, now)?, "{now} {p:?}");
                    // 8192 自己也会按帧发送烟雾行为。这里仅统计怪物攻击槽内的创建行为。
                    if p.source != host.monsters[0].identity() {
                        assert!(peer.has_object(p.source));
                        continue;
                    }
                    counts[0] += 1;
                    if slot == 0 || counts[0] % 3 == 0 {
                        assert!(
                            !peer.receive_monster_behavior(11, &p, now)?,
                            "{now} {p:?} {counts:?}"
                        );
                    }
                }
                CREATE_PASSIVE_OBJECT => {
                    let p = PassiveObjectHeader::decode(&msg.body)?;
                    let owner = p.owner.unwrap();
                    if let Ok(child) = WarningChild::decode(&msg.body) {
                        assert_eq!(p.index, 8192);
                        assert!(
                            peer.receive_monster_warning_child(11, &child, now)?,
                            "8192 t={now}"
                        );
                        assert!(!peer.receive_monster_warning_child(11, &child, now)?);
                        counts[2] += 1;
                        continue;
                    }
                    if slot == 4 {
                        let mut marker = StationaryObjectPacket::<24>::decode_body(&msg.body)?;
                        assert_eq!(marker.index, 48012);
                        let mut data = WarningData::header(&marker.data)?;
                        assert_eq!(data.index, 8192);
                        assert!((400..=500).contains(&data.position[2]));
                        data.position[2] = 501;
                        marker.data = data.encode();
                        assert!(!peer.receive_monster_creation(
                            11,
                            owner,
                            p.identity,
                            &marker.message(),
                            now,
                            &remote.objects
                        )?);
                    } else {
                        assert_eq!(p.index, 8177);
                    }
                    assert!(
                        peer.receive_monster_creation(
                            11,
                            owner,
                            p.identity,
                            &msg,
                            now,
                            &remote.objects
                        )?,
                        "{now} {}",
                        p.index
                    );
                    assert!(!peer.receive_monster_creation(
                        11,
                        owner,
                        p.identity,
                        &msg,
                        now,
                        &remote.objects
                    )?);
                    counts[1] += 1;
                }
                DESTROY_OBJECT => {
                    let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
                    // 双席同帧跑完 8177 的 [on end of animation] 时，17h 不得二次销毁或重建。
                    let live = |battle: &Battle| {
                        battle.monsters[0]
                            .objects
                            .instances
                            .iter()
                            .any(|o| o.peer_id == Some(id) && !o.dead)
                    };
                    let active = live(&peer);
                    assert_eq!(
                        peer.receive_object(11, ObjectMessage::Destroy(id), &room.collision)?,
                        active
                    );
                    assert!(!live(&peer));
                }
                _ => {}
            }
        }
        if counts == expected {
            break;
        }
    }
    assert_eq!(counts, expected);
    Ok(())
}

/// 原 AI 的前后范围、半血反抓和伤害窗口，独立于指定发动的动作回放。
#[test]
fn antberr_gent_south_ai() -> Result<()> {
    for (map, row, expected) in [
        (10019, 3, &[(80, 2), (200, 3), (310, -1)][..]),
        (10073, 3, &[(80, 2), (200, 3), (310, -1)]),
        (10073, 0, &[(60, 0), (190, -1), (-40, -1)]),
        (10076, 1, &[(60, 1), (280, 0), (-120, -1)]),
    ] {
        let (_, _, mut battle, _) = south_fixture(map, row, 60)?;
        let m = &mut battle.monsters[0];
        m.right = true;
        let [x, y, z] = m.position();
        m.switch(State::Waiting, 0)?;
        for &(dx, slot) in expected {
            m.next_think = 0;
            let target = [x + dx, y, z];
            let result = m.decide_attack(target, 0, 3000, || 0, |m, q| m.query(q, target));
            assert_eq!(
                result.map_or(-1, |i| m.data.skills[i].index as i32),
                slot,
                "{map} {row} {dx}"
            );
        }
        if map == 10076 {
            m.advance_script_armor(0, true)?;
            assert!(!m.script_protects(true));
            m.hp = m.max_hp() * 49 / 100;
            m.advance_script_armor(20, true)?;
            assert!(m.script_protects(true));
            m.advance_script_armor(30020, true)?;
            assert!(m.script_protects(true));
            m.advance_script_armor(30021, true)?;
            assert!(!m.script_protects(true));
        }
        if row == 3 {
            let pos = [x + 60, y, z];
            assert!(!m.hit_event(pos, 0, ai::Event::Hit(false), 3100, || 0, |_| false)?);
            m.hp = m.max_hp() / 2;
            assert!(m.hit_event(pos, 0, ai::Event::Hit(false), 3200, || 0, |_| false)?);
            assert_eq!(m.state, State::Attack(m.data.attack_slot(0).unwrap()));
        }
    }
    let (_, _, mut battle, _) = south_fixture(10021, 2, 63)?;
    let m = &mut battle.monsters[0];
    let pos = m.position();
    m.switch(State::Waiting, 0)?;
    m.ai_events.window.add_damage(9999, 2200);
    assert!(!m.hit_event(pos, 0, ai::Event::Hit(false), 2210, || 0, |_| false)?);
    m.ai_events.window.add_damage(1, 2220);
    assert!(m.hit_event(pos, 0, ai::Event::Hit(false), 2230, || 0, |_| false)?);
    assert_eq!(m.state, State::Attack(m.data.attack_slot(3).unwrap()));
    m.switch(State::Waiting, 2240)?;
    assert!(!m.hit_event(pos, 0, ai::Event::Cube(0, false), 2250, || 0, |_| false)?);
    assert!(m.hit_event(pos, 0, ai::Event::Cube(1, false), 2260, || 0, |_| false)?);
    assert_eq!(m.state, State::Attack(m.data.attack_slot(6).unwrap()));
    Ok(())
}

/// 实测两个占 10 的行走词条共用一次抽取，重装后可再抽。行为台词不经场合概率。
#[test]
fn antberr_gent_south_speech() -> Result<()> {
    use dnf_pvf::character::TextValue;
    let (_, _, mut battle, _) = south_fixture(10073, 0, 60)?;
    let m = &mut battle.monsters[0];
    for (i, (draw, expected)) in [
        (20, None),
        (10, Some("speech_on_big_soldier_2")),
        (0, Some("speech_on_big_soldier_1")),
    ]
    .into_iter()
    .enumerate()
    {
        m.switch(State::Waiting, i as i32 * 2)?;
        m.switch(State::Moving, i as i32 * 2 + 1)?;
        let mut draws = 0;
        let line = m.take_speech(|| {
            draws += 1;
            draw
        });
        assert_eq!(draws, 1);
        assert_eq!(
            line.and_then(|line| match line {
                TextValue::Reference { table: 7, key } => Some(key.as_str()),
                _ => None,
            }),
            expected
        );
        if expected.is_some() {
            m.enter_triggers(&[0], i as i32 * 2 + 1, false)?;
            assert!(m.take_speech(|| panic!("同一动作重复发言")).is_none());
        }
    }
    let (pvf, room, mut battle, _) = south_fixture(10021, 2, 63)?;
    battle.install_control(11, None, 0);
    let m = &mut battle.monsters[0];
    let [x, y, _] = m.position();
    let mut p = actor(pvf, 11, [x - 240, y, 0])?;
    p.runtime.hit_enabled = false;
    m.set_master(Some(11), 0);
    m.probe_attack(3, 0)?;
    assert!(
        matches!(m.take_speech(||99),Some(TextValue::Reference{table:7,key})if key=="An090512_43")
    );
    battle.update(&mut p, &room.collision, 0, &[])?;
    let m = &mut battle.monsters[0];
    for i in 0..2 {
        assert!(
            m.action_files
                .contains_key(&crate::action::TriggerAction::Damage(i))
        );
    }
    for kind in [5, 32] {
        assert_eq!(m.equipment_value(kind, 100), 3100);
    }
    m.probe_attack(9, 1)?;
    let mut lines = vec![];
    for now in (1..5000).step_by(20) {
        battle.update(&mut p, &room.collision, now, &[])?;
        if let Some(TextValue::Reference { table: 7, key }) = battle.monsters[0].take_speech(|| 99)
        {
            lines.push(key.clone());
        }
        if lines.len() == 5 {
            break;
        }
    }
    assert_eq!(lines, ["Re_14", "Re_15", "Re_16", "Re_17", "Re_18"]);
    let m = &mut battle.monsters[0];
    for (now, expected) in [(14999, 3100), (15000, 100)] {
        m.advance_equipment(now, true)?;
        for kind in [5, 32] {
            assert_eq!(m.equipment_value(kind, 100), expected);
        }
    }
    Ok(())
}

/// PARTY TARGET 选择零号席，与怪物当前目标分离。首枚预警继续以原标记物本身作为受体。
#[test]
fn antberr_gent_south_party_target() -> Result<()> {
    let (pvf, room, mut host, group) = south_fixture(10021, 2, 63)?;
    let (_, _, mut peer, _) = south_fixture(10021, 2, 63)?;
    host.install_control(11, Some(group), 0);
    peer.install_control(22, Some(group), 0);
    let [x, y, _] = host.monsters[0].position();
    let first = super::candidate_test::character(11, 0, [x - 100, y, 0]);
    let second = super::candidate_test::character(22, 1, [x + 120, y, 0]);
    let mut local = actor(pvf, 11, first.position)?;
    let mut remote = actor(pvf, 22, second.position)?;
    for (player, m) in [
        (&mut local, &mut host.monsters[0]),
        (&mut remote, &mut peer.monsters[0]),
    ] {
        player.runtime.hit_enabled = false;
        player.objects.install_scene(
            player.runtime.network_identity.unwrap(),
            false,
            Arc::from([first, second]),
        );
        m.set_master(Some(11), 0);
        m.control.target = Some(second.key);
        m.probe_attack(10, 0)?;
    }
    let mut marker = None;
    let mut targets = vec![];
    let mut scene = crate::particle_scene::ParticleScene::default();
    for now in (0..=1000).step_by(20) {
        local.runtime.resources.now_ms = now;
        remote.runtime.resources.now_ms = now;
        host.update(&mut local, &room.collision, now, &[&remote])?;
        host.resolve_monster_summons(pvf, &room.collision, &mut local, &mut scene, now)?;
        peer.update(&mut remote, &room.collision, now, &[&local])?;
        let mut out = vec![];
        host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        for msg in transfer(0, out)? {
            match msg.opcode {
                DO_BEHAVIOR => {
                    let p = BehaviorPacket::decode_body(&msg.body)?;
                    if p.source != host.monsters[0].identity() {
                        continue;
                    }
                    assert!(
                        peer.receive_monster_behavior_in_room(11, &p, now, &remote.objects)?,
                        "{now} {p:?}"
                    );
                    targets.extend(p.targets);
                }
                CREATE_PASSIVE_OBJECT => {
                    let p = PassiveObjectHeader::decode(&msg.body)?;
                    assert!(
                        peer.receive_monster_creation(
                            11,
                            p.owner.unwrap(),
                            p.identity,
                            &msg,
                            now,
                            &remote.objects
                        )?,
                        "{now} {}",
                        p.index
                    );
                    if p.index == 8191 {
                        let birth = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                        assert_eq!(birth.position.map(i32::from), [x - 100, y, 130]);
                        assert!(remote.effects.visible_flashes(|_| true).next().is_none());
                        let mut flashes = local.effects.visible_flashes(|_| false);
                        let flash = flashes.next().context("标记受体的底层闪屏")?;
                        assert_eq!(flash.layer, dnf_pvf::town::Layer::Bottom);
                        assert!(flashes.next().is_none());
                        assert_eq!(flash.spans, [500, 3000, 500]);
                        assert_eq!(flash.sample(250), Some([0, 0, 0, 75]));
                        assert_eq!(flash.sample(3500), Some([0, 0, 0, 150]));
                        assert_eq!(flash.sample(4000), None);
                        marker = Some(p.identity);
                    } else {
                        assert_eq!(p.index, 48012);
                        assert_eq!(targets, [first.network.unwrap(), marker.unwrap()]);
                        return Ok(());
                    }
                }
                _ => {}
            }
        }
    }
    anyhow::bail!("未收到第一枚跟随标记的预警")
}
