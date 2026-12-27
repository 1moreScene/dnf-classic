//! 以原始放置、难度和怪物类型重走未覆盖的选招与反应。测试不直接指定要进入的攻击编号。
use super::*;
use crate::action::Key;
use crate::character::active_status::{ActiveStatus, ActiveStatusSource};

/// 每次重新装载单个原 MAP 行，任务领主保留类型 3。四档难度共用只读目录。
fn setup(map: u16, row: u8, rank: u8) -> Result<(&'static Archive, Room, Battle)> {
    static DATA: std::sync::LazyLock<(Archive, MapCatalog)> = std::sync::LazyLock::new(|| {
        let pvf = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &Default::default(),
        )
        .unwrap();
        let maps = MapCatalog::load(&pvf).unwrap();
        (pvf, maps)
    });
    let (pvf, maps) = &*DATA;
    let (dungeon, level) = match map {
        9000..=9005 => (42, if map == 9004 { 48 } else { 45 }),
        9210 => (43, 47),
        9101 | 9106 | 9107 => (44, 50),
        9304..=9308 => (45, 57),
        16011..=16023 => (141, if map == 16019 { 52 } else { 49 }),
        _ => unreachable!(),
    };
    let id = maps.maps[&map]
        .map
        .dungeon
        .placement(row)
        .unwrap()
        .index
        .try_into()?;
    let kind = if (map, row) == (9004, 1) || (map, row) == (9210, 2) || map >= 16019 {
        3
    } else {
        0
    };
    let (room, _) = super::monster_audit::audit_room(
        pvf,
        maps,
        [dungeon, map, row.into(), id, level, kind],
        rank,
    )?;
    let mut battle = Battle::load(pvf, maps, &room, false, 0)?;
    battle.install_control(11, None, 0);
    let m = &mut battle.monsters[0];
    m.set_master(Some(11), 0);
    m.switch(State::Waiting, 4000)?;
    m.control.target = Some(Key::Character([0x111, 11]));
    m.right = true;
    Ok((pvf, room, battle))
}

/// 按角色相对站位驱动 AI，返回原表编号，避免用压缩后的动作数组下标核对。
fn periodic(m: &mut Monster, dx: i32, roll: u32) -> Option<usize> {
    let [x, y, _] = m.position();
    let pos = [x + if m.right { dx } else { -dx }, y, 0];
    m.decide_attack(pos, 0, 5000, || roll, |monster, q| monster.query(q, pos))
        .map(|s| m.data.skills[s].index)
}

/// 读取动作原号，保留未发动和零号之间的区别。
fn current(m: &Monster) -> Option<usize> {
    if let State::Attack(i) = m.state {
        Some(m.data.skills[i].index)
    } else {
        None
    }
}

/// 验证受击、无色和实际命中三条回调都走 Event.ai，使用真实装备的冷却表。
fn event(m: &mut Monster, e: ai::Event, dx: i32, state: i32, roll: u32) -> Result<Option<usize>> {
    let [x, y, _] = m.position();
    m.hit_event(
        [x + if m.right { dx } else { -dx }, y, 0],
        state,
        e,
        5000,
        || roll,
        |_| false,
    )?;
    Ok(current(m))
}

/// 一次只改变一个条件。高难度可通过独立的 AI 表更改返回，故逐档取表。
#[test]
fn charnak_slots_periodic() -> Result<()> {
    for rank in 0..4 {
        for (map, row, hp, dx, roll, expected) in [
            (9000, 3, 49, 300, 0, Some(9)),
            (9000, 3, 51, 300, 0, None),
            (9000, 3, 49, 250, 0, None),
            (9210, 2, 49, 300, 11, Some(5)),
            (9210, 2, 51, 300, 11, None),
            (9210, 2, 49, 300, 10, Some(3)),
            (9101, 5, 39, 100, 0, Some(3)),
            (9101, 5, 41, 100, 0, Some(4)),
            (9307, 2, 100, 400, 0, Some(5)),
            (9308, 0, 39, 300, 0, Some(2)),
            (9308, 0, 41, 300, 0, None),
            (9308, 0, 39, 220, 0, None),
        ] {
            let (_, _, mut b) = setup(map, row, rank)?;
            let m = &mut b.monsters[0];
            m.hp = (i64::from(m.max_hp()) * hp / 100) as i32;
            assert_eq!(
                periodic(m, dx, roll),
                expected,
                "{map}:{row} HP={hp} dx={dx} rank={rank}"
            );
        }
    }
    Ok(())
}

/// Action3.ai 在前三个目标均在范围内时可用，不能代入队伍人数或只统计当前仇恨目标。
#[test]
fn charnak_slots_area() -> Result<()> {
    for map in [16015, 16022] {
        for (third, expected) in [(None, None), (Some(299), Some(4)), (Some(301), None)] {
            let (pvf, _, mut b) = setup(map, 1, 0)?;
            let [x, y, _] = b.monsters[0].position();
            let a = actor(pvf, 11, [x + 260, y, 0])?;
            let second = actor(pvf, 12, [x - 260, y, 0])?;
            let last = third.map(|dx| actor(pvf, 13, [x + dx, y, 0])).transpose()?;
            let mut others = vec![&second];
            others.extend(last.iter());
            b.prepare_ai_events(&a, &others, 4900)?;
            assert_eq!(
                periodic(&mut b.monsters[0], 260, 0),
                expected,
                "{map} {third:?}"
            );
        }
    }
    Ok(())
}

/// 受击和使用无色的判断顺序不同。霍克伊生命低时先选 5，二次转职标志只影响后续分支。
#[test]
fn charnak_slots_cube_priority() -> Result<()> {
    for map in [16011, 16020] {
        for (hp, second, expected) in [(29, true, 5), (29, false, 5), (31, false, 1), (31, true, 4)]
        {
            let (pvf, _, mut b) = setup(map, 1, 0)?;
            let m = &mut b.monsters[0];
            m.hp = (i64::from(m.max_hp()) * hp / 100) as i32;
            let actor = actor(pvf, 11, m.position())?;
            actor.cube_events.set(vec![(1, second)]);
            b.prepare_ai_events(&actor, &[], 5000)?;
            assert_eq!(
                current(&b.monsters[0]),
                Some(expected),
                "{map} hp={hp} second={second}"
            );
            assert!(actor.cube_events.take().is_empty());
        }
    }
    Ok(())
}

/// 真实异常槽 0 至 17 交给 53A600 同义入口。空表、加速、祝福均不触发霍克伊反应。
#[test]
fn charnak_slots_status() -> Result<()> {
    use ActiveStatus::*;
    for s in ActiveStatus::ALL {
        assert_eq!(
            ActiveStatus::ai_matches(18, |x| x == s),
            Some(!matches!(s, Haste | Bless))
        );
        assert_eq!(ActiveStatus::ai_matches(19, |x| x == s), Some(true));
        assert_eq!(ActiveStatus::ai_matches(2, |x| x == s), Some(s == Poison));
    }
    for map in [16011, 16020] {
        for kind in [None, Some(Poison), Some(Haste), Some(Bless)] {
            let (pvf, _, mut b) = setup(map, 1, 0)?;
            let m = &mut b.monsters[0];
            if let Some(kind) = kind {
                let p = actor(pvf, 11, m.position())?;
                let slot = crate::attack::AttackActiveStatus {
                    status: kind as i32,
                    level: 1,
                    duration: 3000,
                    parameters: vec![1; kind.parameter_count()],
                    ..Default::default()
                };
                let source = ActiveStatusSource::character(&p.runtime)?;
                assert!(
                    m.monster_statuses(&p.runtime.resources.statuses)
                        .set_monster(kind, &slot, source, 4999)?
                );
            }
            assert_eq!(
                event(m, ai::Event::Hit(false), 120, 0, 11)?,
                (kind == Some(Poison)).then_some(2),
                "{map} {kind:?}"
            );
        }
    }
    Ok(())
}

/// 受击前的血量、距离、目标状态和无色事件的二次转职标志分别决定原槽。
#[test]
fn charnak_slots_events() -> Result<()> {
    use ai::Event::{Cube, Hit};
    for (map, row, hp, dx, state, e, expected) in [
        (9004, 1, 100, 30, 0, Hit(false), Some(8)),
        (9004, 1, 100, 30, 0, Hit(true), None),
        (9106, 2, 49, 60, 0, Hit(false), Some(4)),
        (9106, 2, 51, 60, 0, Hit(false), Some(5)),
        (9106, 2, 51, 105, 0, Hit(false), None),
        (9304, 2, 100, 190, 0, Hit(false), Some(6)),
        (9304, 2, 100, 120, 0, Hit(false), None),
        (9304, 2, 100, 190, 6, Hit(false), None),
        (9304, 2, 100, 190, 7, Hit(false), None),
        (9305, 2, 100, 190, 0, Cube(1, false), Some(7)),
        (9307, 2, 100, 190, 0, Cube(1, true), Some(5)),
        (9000, 3, 100, 180, 6, Hit(false), None),
        (9000, 3, 100, 211, 0, Hit(false), None),
    ] {
        let (_, _, mut b) = setup(map, row, 0)?;
        let m = &mut b.monsters[0];
        m.hp = (i64::from(m.max_hp()) * hp / 100) as i32;
        assert_eq!(
            event(m, e, dx, state, 0)?,
            expected,
            "{map} {hp} {dx} {state}"
        );
    }
    for (normal, quest, row, dx, e, expected) in [
        (16011, 16020, 1, 100, Cube(1, false), Some(1)),
        (16013, 16021, 1, 200, Hit(false), Some(3)),
        (16013, 16021, 1, 100, Cube(1, false), Some(3)),
        (16015, 16022, 1, 200, Hit(false), Some(2)),
        (16015, 16022, 1, 150, Cube(1, true), Some(3)),
        (16015, 16022, 1, 150, Cube(1, false), Some(4)),
        (16017, 16023, 2, 100, Cube(1, true), Some(6)),
        (16017, 16023, 2, 100, Cube(1, false), None),
    ] {
        for map in [normal, quest] {
            let (_, _, mut b) = setup(map, row, 0)?;
            assert_eq!(
                event(&mut b.monsters[0], e, dx, 0, 0)?,
                expected,
                "{map} {dx}"
            );
        }
    }
    Ok(())
}

/// 保留真实判定框、ATK、命中回调和 ACT 换招。禁止以发出攻击或直接投递 AttackSuccess 作为命中依据。
fn follow(
    pvf: &Archive,
    room: &Room,
    b: &mut Battle,
    dx: i32,
    seed: u32,
    until: i32,
    hittable: bool,
) -> Result<Vec<usize>> {
    let m = &b.monsters[0];
    let [x, y, _] = m.position();
    let pos = [x + if m.right { dx } else { -dx }, y, 0];
    let mut p = actor(pvf, 11, pos)?;
    p.runtime.attributes.set_base("[hp max]", 1000000)?;
    p.runtime.assign_hp(1000000, true);
    p.runtime
        .attributes
        .set_base("[stuck resistance]", -100000)?;
    p.runtime.hit_enabled = hittable;
    p.runtime.damage.clock = || 0;
    p.runtime.damage.random.borrow_mut().seed = seed;
    let mut states = vec![];
    let mut last = None;
    for now in (5000..=until).step_by(10) {
        p.update(now, &Default::default(), Some(&room.collision))?;
        let target = p.runtime.position();
        p.objects.install_scene(
            [0x111, 11],
            false,
            Arc::from([super::scasa::character(11, 0, target)]),
        );
        b.update(&mut p, &room.collision, now, &[])?;
        b.resolve_act_summons(pvf, &room.collision, &mut p, now)?;
        let m = &b.monsters[0];
        let next = current(m);
        if last != next
            && let Some(slot) = next
        {
            states.push(slot);
        }
        if last.is_some() && next.is_none() {
            break;
        }
        last = next;
    }
    Ok(states)
}

/// 受击起手或 Move.act 建立的计伤窗口之后，连招必须依靠真实帧号跳转。
#[test]
fn charnak_slots_sequences() -> Result<()> {
    for map in [9000, 16013, 16021, 16019] {
        let (row, dx, threshold, expected) = match map {
            9000 => (3, 180, 0, vec![6, 1, 7, 8]),
            16019 => (0, 290, 18000, vec![6]),
            _ => (1, 290, 40000, vec![5, 6]),
        };
        let (pvf, room, mut b) = setup(map, row, 0)?;
        let m = &mut b.monsters[0];
        if threshold > 0 {
            m.switch(State::Moving, 4500)?;
            m.ai_events.window.add_damage(threshold, 4999);
        }
        assert_eq!(
            event(m, ai::Event::Hit(false), dx, 0, 0)?,
            Some(expected[0])
        );
        let states = follow(pvf, &room, &mut b, dx, 123, 11000, true)?;
        assert_eq!(states, expected, "{map}");
    }
    Ok(())
}

/// 以状态 4 的受击参数驱动落地、恢复和起身，仅采集倒地后的第一次攻击。
#[test]
fn charnak_slots_down() -> Result<()> {
    for (map, row, expected) in [(16013, 1, 4), (16021, 1, 4), (9304, 2, 8)] {
        let mut observed = std::collections::BTreeSet::new();
        for seed in 0..16 {
            let (pvf, room, mut b) = setup(map, row, 0)?;
            let m = &mut b.monsters[0];
            m.enter_reaction(State::Damage, vec![4, 0, 0, 0, 100], 5000)?;
            let states = follow(pvf, &room, &mut b, 300, seed, 8500, true)?;
            observed.extend(states.first().copied());
            if observed.contains(&expected) {
                break;
            }
        }
        assert!(observed.contains(&expected), "{map} {observed:?}");
    }
    Ok(())
}

/// 先按原站位选招，再让原攻击框与角色交叠。无命中事件时禁止直接进入后继。
#[test]
fn charnak_slots_contact() -> Result<()> {
    for (map, row, start, sequence) in [
        (16017, 2, 300, vec![7, 1]),
        (16023, 2, 300, vec![7, 1]),
        (16019, 0, 300, vec![9, 10, 11]),
    ] {
        for hittable in [false, true] {
            let (pvf, room, mut b) = setup(map, row, 0)?;
            let m = &mut b.monsters[0];
            let [x, _, _] = m.position();
            m.right = x < (room.collision.columns() as i32 * 8);
            let chosen = periodic(m, start, 0).context("原周期未选招")?;
            assert_eq!(chosen, sequence[0]);
            m.switch(State::Attack(m.data.attack_slot(chosen).unwrap()), 5000)?;
            let states = follow(pvf, &room, &mut b, start, 123, 11000, hittable)?;
            let length = sequence.len() - usize::from(!hittable);
            assert_eq!(states, sequence[..length], "{map} 可命中={hittable}");
        }
    }
    Ok(())
}

/// 与原 53A600 全槽循环、7ABBC0 原号和 546354 写入范围分别比对，不能把动画文件同名当作同一招。
#[test]
fn charnak_slots_blocked() -> Result<()> {
    for (map, row, hp, first) in [(9101, 5, 30, 6), (9106, 2, 100, 0)] {
        let (_, _, mut b) = setup(map, row, 0)?;
        let m = &mut b.monsters[0];
        m.hp = (i64::from(m.max_hp()) * hp / 100) as i32;
        let chosen = periodic(m, 40, 0).context("近身周期未选招")?;
        assert_eq!(chosen, first);
        m.switch(State::Attack(m.data.attack_slot(chosen).unwrap()), 5000)?;
        let pos = m.position();
        assert_eq!(m.ai_events.attack_skill, -1);
        assert!(!m.hit_event(pos, 0, ai::Event::Attack(false), 5010, || 0, |_| false)?);
        assert_eq!(current(m), Some(first));
    }
    let (_, _, b) = setup(9307, 2, 0)?;
    let sit = b.monsters[0]
        .data
        .sitting
        .as_ref()
        .context("缺少坐起 ACT")?;
    assert!(
        sit.clip.frames.is_empty(),
        "原档无 Sit.ani，不能执行第 1 帧"
    );
    for map in [16013, 16021] {
        let (pvf, room, mut b) = setup(map, 1, 0)?;
        let m = &mut b.monsters[0];
        m.hp = m.max_hp() / 12;
        m.enter_reaction(State::Damage, vec![4, 0, 0, 0, 100], 5000)?;
        let states = follow(pvf, &room, &mut b, 300, 123, 8500, false)?;
        assert!(!states.contains(&4), "{map} HP 不足 10% 仍翻滚");
    }
    Ok(())
}

/// 由真实倒地、反弹、恢复进入坐起。延后交付 05h，观察席不能按空主体自行切换状态。
#[test]
fn charnak_missing_sit() -> Result<()> {
    use dnf_protocol::peer::{MOTION, SET_STATE};
    let (pvf, room, mut host, group) = placement_fixture(9307, 2, 57)?;
    let mut peer = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &room, false, 0)?;
    host.install_control(11, Some(group.clone()), 0);
    peer.install_control(22, Some(group), 0);
    for b in [&mut host, &mut peer] {
        let m = &mut b.monsters[0];
        assert_eq!(m.info.monster_index, 56452);
        m.set_master(Some(11), 0);
    }
    let pos = host.monsters[0].position();
    let mut p = actor(&pvf, 11, pos)?;
    let mut other = actor(&pvf, 22, pos)?;
    p.runtime.hit_enabled = false;
    other.runtime.hit_enabled = false;
    host.monsters[0].enter_reaction(State::Damage, vec![4, 0, 0, 0, 100], 0)?;
    let mut trace = Vec::new();
    for now in (0..=6000).step_by(20) {
        if now > 0 {
            host.update(&mut p, &room.collision, now, &[&other])?;
            peer.update(&mut other, &room.collision, now, &[&p])?;
        }
        let mut out = Vec::new();
        host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        for msg in transfer(0, out)? {
            if !matches!(msg.opcode, SET_STATE | MOTION) {
                continue;
            }
            let Some(packet) =
                ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| peer.motion(id))?
            else {
                continue;
            };
            if packet.identity() != host.monsters[0].identity() {
                continue;
            }
            if let ObjectMessage::State(s) = &packet {
                if s.state != 4 {
                    assert!(s.arguments.is_empty());
                }
                match s.state {
                    4 => assert!(trace.iter().all(|&(_, state)| state == 4)),
                    1 => assert_eq!(peer.monsters[0].state, State::Damage),
                    0 => {
                        assert_eq!(peer.monsters[0].state, State::Sitting);
                        assert!(peer.monsters[0].animation.finished);
                    }
                    _ => panic!("未声明帧触发了动作 {s:?}"),
                }
                trace.push((now, s.state));
            }
            assert!(peer.receive_object(11, packet, &room.collision)?);
        }
        let m = &host.monsters[0];
        let remote = &peer.monsters[0];
        assert_eq!(remote.state, m.state);
        if m.state == State::Sitting {
            for side in [m, remote] {
                assert!(!side.animation.finished && side.animation.frame.is_none());
                assert!(side.animation.current_frame().is_none());
                assert!(side.animation.clip.frames.is_empty());
            }
        } else if m.state == State::Waiting {
            assert!(trace.len() >= 3, "{trace:?}");
            assert_eq!(&trace[trace.len() - 2..], &[(now - 20, 1), (now, 0)]);
            assert!(
                m.animation.current_frame().is_some() && remote.animation.current_frame().is_some()
            );
            return Ok(());
        }
    }
    anyhow::bail!("坐起未完成 {trace:?}")
}

/// 莫哈妮检查治疗冷却后才会在同一区域选择 3。取原随机比较两端并分别检查第二个冷却。
#[test]
fn charnak_slots_mohini() -> Result<()> {
    for (heal, cast, roll, expected) in [
        (false, false, 30, Some(2)),
        (true, false, 30, Some(3)),
        (true, false, 31, None),
        (true, true, 30, None),
    ] {
        let (_, _, mut b) = setup(9107, 7, 0)?;
        let m = &mut b.monsters[0];
        for (id, cooling) in [(2, heal), (3, cast)] {
            if cooling {
                let slot = m.data.attack_slot(id).unwrap();
                m.attack_timers[slot].start(m.data.skills[slot].cooltime, 4900);
            }
        }
        assert_eq!(periodic(m, 300, roll), expected, "{heal} {cast} {roll}");
    }
    Ok(())
}
