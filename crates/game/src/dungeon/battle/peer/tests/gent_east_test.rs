//! 根特东门怪物动作链、召唤和受体回放。
use super::*;

/// 同组只装载一次 PVF 和目录，各房间单独建立怪物、冷却和网络记录。
fn east_fixture(
    map: u16,
    row: u8,
    level: u8,
) -> Result<(&'static Archive, Room, Battle, dnf_protocol::party::Party)> {
    let (pvf, maps) = antberr_archive();
    let (room, b, party) = placement_with_maps(pvf, maps, map, row, level)?;
    Ok((pvf, room, b, party))
}

/// 只指定首次动作。此后每帧消费真实的脚本命令、目标、粒子和创建队列，机器人自行寻敌和攻击。
#[test]
fn antberr_gent_east_actions() -> Result<()> {
    let mut failures = vec![];
    for (map, row, lvl, slot) in [
        (10002, 4, 62, 0),
        (10009, 5, 59, 0),
        (10002, 2, 59, 0),
        (10002, 4, 62, 2),
        (10009, 5, 59, 1),
        (10002, 2, 59, 1),
        (10002, 4, 62, 3),
        (10002, 4, 62, 4),
        (10002, 4, 62, 7),
        (10008, 5, 59, 0),
        (10008, 5, 59, 1),
        (10002, 4, 62, 5),
        (10002, 4, 62, 6),
        (10002, 4, 62, 8),
        (10002, 4, 62, 9),
    ] {
        let (pvf, room, mut b, _) = east_fixture(map, row, lvl)?;
        b.install_control(11, None, 0);
        let m = &mut b.monsters[0];
        let id = m.info.monster_index;
        let [x, y, _] = m.position();
        let right = x < room.collision.columns() as i32 * 8;
        let pos = [x + if right { 65 } else { -65 }, y, 0];
        let mut p = actor(pvf, 11, pos)?;
        let mut target = super::candidate_test::character(11, 0, pos);
        p.runtime.hit_enabled = false;
        m.control.target = Some(target.key);
        m.right = right;
        m.switch(State::Attack(m.data.attack_slot(slot).unwrap()), 0)?;
        // 测试一次完整连招。保留动作内换招，隔离下次独立的 Action.ai 抽签。
        m.next_think = 10000;
        let mut scene = crate::particle_scene::ParticleScene::default();
        let mut objects = BTreeMap::new();
        let mut skills = vec![];
        let mut robots = 0;
        let mut empowered = 0;
        let mut height = 0;
        let mut distance = 0;
        let mut hit_box = false;
        let mut turned = false;
        let mut resets = 0;
        let end = if slot == 2 { 9000 } else { 4500 };
        for now in (0..=end).step_by(20) {
            p.runtime.resources.now_ms = now;
            // SpiderMineWait 第 1 帧开始时远离地雷，中途进入 150 范围。
            if id == 56106 {
                target.position[0] = if now < 2500 { x - 500 } else { pos[0] };
                p.runtime.physics.axes[0].position = target.position[0] as f32;
            }
            let targets = std::iter::once(target)
                .chain(b.monsters.iter().filter_map(Monster::object_candidate))
                .collect::<Vec<_>>();
            p.objects
                .install_scene([0x111, 11], false, Arc::from(targets));
            b.update(&mut p, &room.collision, now, &[])?;
            b.resolve_monster_summons(pvf, &room.collision, &mut p, &mut scene, now)?;
            let m = &b.monsters[0];
            if let State::Attack(i) = m.state {
                let n = m.data.skills[i].index;
                if skills.last() != Some(&n) {
                    skills.push(n);
                }
                height = height.max(m.position()[2]);
                distance = distance.max((m.position()[0] - x).abs());
                turned |= m.animation.frame == Some(9) && m.right != right;
                hit_box |= m
                    .animation
                    .current_frame()
                    .is_some_and(|f| !f.attack_boxes.is_empty());
                if let Some(exec) = &m.act_movement {
                    resets += exec.resets.len();
                }
            }
            robots = robots.max(b.monsters.iter().filter(|m| m.rx78.is_some()).count());
            empowered = empowered.max(
                b.monsters
                    .iter()
                    .filter(|m| {
                        m.rx78.is_some() && m.max_hp() == 6 * m.data.hp && m.hp == m.max_hp()
                    })
                    .count(),
            );
            for m in &mut b.monsters {
                let owner = m.identity();
                p.particles.advance_monster_particles(
                    pvf,
                    &mut m.objects,
                    &mut m.object_particles,
                    now,
                )?;
                for o in &m.objects.instances {
                    objects
                        .entry((owner, o.id))
                        .or_insert((o.definition.index, o.position(), now));
                }
            }
            b.finish_solo_frame()?;
        }
        let count = |index| objects.values().filter(|(idx, _, _)| *idx == index).count();
        let ok = match (id, slot) {
            (61112 | 61113 | 56106, 0) => distance > 0 && turned && hit_box,
            (61112, 2) => robots == 4 && empowered == 4 && count(22214) > 0,
            (61112, 3) => count(8552) == 3,
            (61112, 4) => count(48029) == 1 && count(30015) == 3,
            (61112, 5 | 6) => skills.contains(&1) && skills.iter().any(|s| matches!(s, 7..=9)),
            (61112, 7) => height > 0 && count(8613) == 1 && count(8561) == 1,
            (61112, 8) => distance > 0 && hit_box && resets >= 2,
            (61112, 9) => height > 0 && hit_box && resets >= 2,
            (56106, 1) => {
                count(8032) == 4
                    && count(8064) > 0
                    && objects
                        .values()
                        .all(|(idx, _, t)| *idx != 8064 || *t >= 3700)
            }
            (61113, 1) => skills.contains(&2) && distance > 0 && hit_box,
            (56501, 0) => count(8200) == 1,
            (56501, 1) => count(8200) == 6 && skills.ends_with(&[2, 3, 4, 5, 6]),
            _ => false,
        };
        if !ok {
            failures.push(format!("id={id} slot={slot} skills={skills:?} jump={height} travel={distance} turned={turned} boxes={hit_box} resets={resets} robots={robots} strengthened={empowered} objects={objects:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    Ok(())
}

/// Die.act 虽只有十四条创建声明，但前两条按相反次序复用，观察端应接纳十六份不同身份。
#[test]
fn antberr_gent_east_death() -> Result<()> {
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, StationaryObjectPacket};
    let (pvf, room, mut b, party) = east_fixture(10002, 4, 62)?;
    let (_, _, mut guest, _) = east_fixture(10002, 4, 62)?;
    b.install_control(11, Some(party), 0);
    guest.install_control(22, Some(party), 0);
    let [x, y, z] = b.monsters[0].position();
    let mut p = actor(pvf, 11, [x, y, 0])?;
    let other = actor(pvf, 22, [x, y, 0])?;
    for battle in [&mut b, &mut guest] {
        let m = &mut battle.monsters[0];
        m.set_master(Some(11), 0);
        m.right = true;
        m.confirm_death()?;
    }
    let mut scene = crate::particle_scene::ParticleScene::default();
    let mut seen = vec![];
    for now in (0..=2100).step_by(10) {
        b.update(&mut p, &room.collision, now, &[&other])?;
        b.resolve_monster_summons(pvf, &room.collision, &mut p, &mut scene, now)?;
        let mut out = vec![];
        b.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        for msg in transfer(0, out)?
            .into_iter()
            .filter(|v| v.opcode == CREATE_PASSIVE_OBJECT)
        {
            let packet = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
            assert_eq!(packet.index, 8198);
            assert_eq!(guest.receive_last_child(pvf, 11, &packet, now)?, Some(true));
            assert_eq!(
                guest.receive_last_child(pvf, 11, &packet, now)?,
                Some(false)
            );
            let [a, b, c] = packet.position.map(i32::from);
            assert_eq!(b, y);
            seen.push((now, a - x, c - z));
        }
    }
    assert_eq!(
        seen,
        [
            (850, 20, 40),
            (850, 0, 40),
            (1000, 0, 40),
            (1000, 20, 40),
            (1080, 36, 70),
            (1180, 38, 100),
            (1280, 38, 140),
            (1360, 81, 180),
            (1440, 165, 260),
            (1520, 215, 250),
            (1600, 145, 198),
            (1680, 191, 129),
            (1760, 230, 47),
            (1840, 220, 21),
            (1840, 210, 0),
            (1840, 230, 30),
        ]
    );
    Ok(())
}

/// 原 ACT 的第 8 号触发器自复位后仍有完成标志。外部复位、循环回到第零帧才允许再次释放。
#[test]
fn antberr_gent_east_trigger() -> Result<()> {
    use crate::action::{Command, Event, Program, State, Subject, playback_document};
    let (pvf, _, b, _) = east_fixture(10002, 4, 62)?;
    let raw = pvf.read("monster/newmonsters/heaven/captainshured/action/jumprollingattack2.act")?;
    let program = Program::monster_movement(&playback_document(&raw)?, false)?;
    let mut state = State::new(&program, 0);
    let mut s = Subject {
        frame: 7,
        me: b.monsters[0].instance_candidate(),
        objects: &[],
        master: None,
        hit: None,
        attacker: None,
        removed: None,
    };
    let mut vars = BTreeMap::new();
    let mut random = crate::random::SeededRandom { seed: 1 };
    for (now, event, z, expected) in [
        (0, Event::Frame(7), 20, 0),
        (20, Event::Tick, 10, 2),
        (40, Event::Tick, 8, 0),
        (60, Event::Tick, 0, 0),
        (80, Event::Tick, 0, 2),
        (100, Event::Frame(0), 0, 0),
        (120, Event::Frame(7), 0, 2),
    ] {
        if now == 80 {
            state.sent_behavior(&program, 5, &s, &mut vars, &mut random, now)?;
        }
        if let Event::Frame(f) = event {
            s.frame = f as i32;
        }
        s.me.position[2] = z;
        let commands = state.dispatch(&program, event, now, &mut vars, &mut random, &s);
        let count = commands
            .iter()
            .filter(|c| matches!(c, Command::Create(_)))
            .count();
        assert_eq!(count, expected, "time={now} height={z}");
    }
    Ok(())
}

/// 两台摩托的 Move 与 Rest 都使用 time1。攻击打断动作后，各自沿用第一次写入的时刻。
#[test]
fn antberr_gent_east_rest() -> Result<()> {
    for (map, row, moving, rest) in [(10002, 2, 8000, 6000), (10009, 5, 9000, 3000)] {
        let (_, room, mut b, _) = east_fixture(map, row, 59)?;
        b.install_control(11, None, 0);
        let m = &mut b.monsters[0];
        let mut random = crate::random::SeededRandom { seed: 1 };
        let mut advance = |m: &mut Monster, now| -> Result<()> {
            m.action_trigger(crate::action::Event::Tick, now);
            m.advance_act_movement(&room.collision, now, 0, &mut vec![], true, &[], &mut random)?;
            Ok(())
        };
        let mut start = 1000;
        m.switch(State::Moving, start)?;
        for (state, duration, final_state) in [
            (State::Moving, moving, State::Custom(0)),
            (State::Custom(0), rest, State::Waiting),
        ] {
            advance(m, start)?;
            m.switch(State::Attack(m.data.attack_slot(0).unwrap()), start + 100)?;
            advance(m, start + 100)?;
            m.switch(state, start + 1000)?;
            advance(m, start + 1000)?;
            start += duration;
            advance(m, start - 1)?;
            assert_eq!(m.state, state, "id={} t={start}", m.info.monster_index);
            advance(m, start)?;
            assert_eq!(
                m.state, final_state,
                "id={} t={start}",
                m.info.monster_index
            );
        }
    }
    Ok(())
}

/// 保留 Action.ai 的攻击区域、随机数比较、冷却和友方计数，逐次推进原思考间隔。
#[test]
fn antberr_gent_east_decisions() -> Result<()> {
    for (map, row, index, choices) in [
        (
            10002,
            4,
            61112,
            &[
                (-80, 0, 0, 0),
                (-80, 0, 40, 5),
                (-80, 0, 70, 6),
                (-80, 90, 80, 2),
                (150, 0, 0, 2),
                (150, 0, 45, 3),
                (150, 0, 78, 4),
            ][..],
        ),
        (10002, 2, 61113, &[(-80, 0, 0, 0), (90, 0, 0, 1)]),
        (10009, 5, 56106, &[(-80, 0, 0, 0), (90, 0, 0, 1)]),
        (10008, 5, 56501, &[(150, 0, 0, 0), (350, 0, 0, 1)]),
        (10002, 0, 61494, &[(100, 0, 0, 1)]),
        (10070, 1, 61494, &[(100, 0, 0, 1)]),
    ] {
        let (_, _, mut b, _) = east_fixture(map, row, 59)?;
        let m = &mut b.monsters[0];
        assert_eq!(m.info.monster_index, index);
        m.right = true;
        let [x, y, _] = m.position();
        for (i, &(dx, dy, sample, expected)) in choices.iter().enumerate() {
            let mut rng = [0, sample, 0].into_iter();
            let selected = m.decide_attack(
                [x + dx, y + dy, 0],
                0,
                (1 + i as i32) * 10000,
                || rng.next().unwrap_or(0),
                |_, _| 1,
            );
            assert_eq!(
                selected.map(|v| m.data.skills[v].index),
                Some(expected),
                "id={index} dx={dx} dy={dy} sample={sample}"
            );
        }
    }
    Ok(())
}

/// 医疗兵在 0 到 3 帧持续检查，在第 3 帧只回复符合原名单的低血量友方一次。
#[test]
fn antberr_gent_east_medic() -> Result<()> {
    let (pvf, room, mut b, _) = east_fixture(10002, 0, 59)?;
    for (row, rate) in [(1, 30), (3, 20), (2, 10)] {
        let (_, _, mut a, _) = east_fixture(10002, row, 59)?;
        let mut soldier = a.monsters.remove(0);
        soldier.info.monster_unique_id += u16::from(row);
        soldier.hp = soldier.max_hp() * rate / 100;
        b.monsters.push(soldier);
    }
    b.install_control(11, None, 0);
    let mut p = actor(pvf, 11, b.monsters[0].position())?;
    let before = b.monsters.iter().map(|m| m.hp).collect::<Vec<_>>();
    let scene = b
        .monsters
        .iter()
        .filter_map(Monster::object_candidate)
        .collect::<Vec<_>>();
    let m = &mut b.monsters[0];
    m.switch(State::Attack(m.data.attack_slot(1).unwrap()), 0)?;
    m.advance_act_movement(
        &room.collision,
        1,
        0,
        &mut vec![1, 2, 3],
        true,
        &scene,
        &mut crate::random::SeededRandom { seed: 1 },
    )?;
    b.resolve_act_targets(&mut p, &room.collision, 1)?;
    for (i, m) in b.monsters.iter().enumerate() {
        let restored = if i == 2 { m.max_hp() * 20 / 100 } else { 0 };
        assert_eq!(
            m.hp,
            before[i] + restored,
            "id={:?} hp={before:?}",
            m.identity()
        );
    }
    Ok(())
}

/// 61112 从 16h 直接召唤到 05h 跳扑、15h 引爆和两个 17h，观察席只接收一份。
#[test]
fn antberr_gent_east_robot_peer() -> Result<()> {
    use crate::character::runtime_resources::ActionOutput;
    use crate::particle_scene::Visual;
    use dnf_protocol::peer::{
        CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, SUMMON_MONSTER,
        StationaryObjectPacket,
    };
    let (pvf, room, mut b, party) = east_fixture(10002, 4, 62)?;
    let (_, _, mut guest, _) = east_fixture(10002, 4, 62)?;
    b.install_control(11, Some(party), 0);
    guest.install_control(22, Some(party), 0);
    let [x, y, _] = b.monsters[0].position();
    let mut player = actor(pvf, 11, [x + 120, y, 0])?;
    let mut other = actor(pvf, 22, [x + 200, y, 0])?;
    player.update(0, &Default::default(), Some(&room.collision))?;
    player.runtime.hit_enabled = false;
    other.runtime.hit_enabled = false;
    let m = &mut b.monsters[0];
    m.switch(State::Attack(m.data.attack_slot(2).unwrap()), 0)?;
    b.update(&mut player, &room.collision, 0, &[&other])?;
    b.resolve_act_summons(pvf, &room.collision, &mut player, 0)?;
    let mut out = Vec::new();
    b.collect_peer([0x111, 11], [0; 2], 0, &mut out)?;
    for msg in transfer(0, out)?
        .into_iter()
        .filter(|msg| msg.opcode == SUMMON_MONSTER)
    {
        let p = SummonPacket::decode_body(&msg.body)?;
        assert_eq!(p.source, b.monsters[0].identity());
        assert!(guest.receive_summon(pvf, &room.collision, &player, p, 0)?);
    }
    for battle in [&mut b, &mut guest] {
        assert_eq!(battle.monsters.len(), 5);
        let original = battle.monsters[1].data.clone();
        for m in &mut battle.monsters[1..] {
            assert_eq!(m.info.monster_index, 60002);
            assert!(m.rx78.is_some() && m.summon.as_ref().unwrap().launch.is_some());
            assert!(Arc::ptr_eq(&m.data, &original));
            m.set_master(Some(11), 0);
        }
    }
    let origin = b.monsters[1].identity();
    let mut explosion = None;
    let mut removed = vec![];
    for now in (20..=1980).step_by(20) {
        if now == 1000 {
            let m = &mut b.monsters[1];
            assert!(m.summon.as_ref().unwrap().launch.is_none());
            m.right = true;
            m.switch(State::Attack(m.data.attack_slot(0).unwrap()), now)?;
            assert!(m.attack_motion.axes.unwrap()[2].velocity > 0.);
            assert!(!m.attached.is_empty());
            // 使角色落在本次跳扑的原爆心，判交仍须来自 22214 的攻击框。
            player.runtime.hit_enabled = true;
            player.runtime.physics.axes[0].position = m.position[0] + 65.;
            player.runtime.physics.axes[1].position = m.position[1];
        }
        player.runtime.resources.now_ms = now;
        b.update(&mut player, &room.collision, now, &[&other])?;
        let mut out = Vec::new();
        b.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        for msg in transfer(0, out)? {
            if msg.opcode == CREATE_PASSIVE_OBJECT
                && let Ok(p) = StationaryObjectPacket::<4>::decode_body(&msg.body)
                && p.index == 22214
            {
                assert_eq!(p.owner, Some(origin));
                assert_eq!(p.data, [100, 0, 0, 0]);
                assert!(explosion.replace(p.identity).is_none());
                assert!(!guest.receive_rx78_explosion(22, &p, &mut other.particles, now)?);
                let mut bad = p.clone();
                bad.data[0] = 99;
                assert!(!guest.receive_rx78_explosion(11, &bad, &mut other.particles, now)?);
                assert!(
                    guest.receive_rx78_explosion(11, &p, &mut other.particles, now)?,
                    "t={now} packet={p:?} guest={:?} state={:?}",
                    guest.monsters[1].position(),
                    guest.monsters[1].state
                );
                assert!(!guest.receive_rx78_explosion(11, &p, &mut other.particles, now)?);
                // CNFireExplosion 走 native_character_contacts，其命中历史保留域和角色 UID。
                let [domain, uid] = player.runtime.network_identity.unwrap();
                let target = (u32::from(domain) << 16) | u32::from(uid);
                assert!(b.monsters[1].objects.instances.iter().any(|o| {
                    o.peer_id == Some(p.identity) && o.history.objects.contains(&target)
                }));
                let [x, y, z] = p.position.map(f32::from);
                for scene in [&player.particles, &other.particles] {
                    let quakes = scene.particles.iter().filter_map(|particle| {
                        matches!(&particle.visual, Visual::Animation(path, _) if path.ends_with("/earthquake.ani"))
                            .then_some((particle.motion.spawn.position, particle.motion.right))
                    }).collect::<Vec<_>>();
                    assert_eq!(quakes, [([x, y + 1., z], p.direction.initial_right())]);
                }
                // 控制席已走过 Battle::update 的声音交付，观察席停在收包后。
                assert_eq!(player.runtime.resources.outputs.iter().filter(|v|
                    matches!(v, ActionOutput::SoundResource(tag) if tag == "ROBOT_EX_01")
                ).count(), 1);
                assert_eq!(
                    guest.monsters[1]
                        .native
                        .sounds
                        .iter()
                        .filter(|&&s| s == "ROBOT_EX_01")
                        .count(),
                    1
                );
                for battle in [&b, &guest] {
                    let m = &battle.monsters[1];
                    assert!(!m.visible() && m.object_candidate().is_none());
                    let o = m
                        .objects
                        .instances
                        .iter()
                        .find(|o| o.peer_id == Some(p.identity))
                        .unwrap();
                    assert!(o.attack.is_some() && o.inherited_attack.is_some());
                    assert_eq!(o.position(), p.position.map(i32::from));
                }
            } else if msg.opcode == DESTROY_OBJECT {
                let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
                if id == origin || Some(id) == explosion {
                    assert!(guest.receive_object(
                        11,
                        ObjectMessage::Destroy(id),
                        &room.collision
                    )?);
                    removed.push(id);
                }
            } else if let Some(obj) =
                ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| guest.motion(id))?
            {
                let same = match &obj {
                    ObjectMessage::State(s) => [s.network_id, s.object_id] == origin,
                    ObjectMessage::Motion(m) => m.object == origin,
                    _ => false,
                };
                if same {
                    assert!(guest.receive_object(11, obj, &room.collision)?);
                }
            }
        }
        if removed.contains(&origin) {
            break;
        }
    }
    assert_eq!(
        removed,
        [explosion.context("missing RX78 explosion")?, origin]
    );
    Ok(())
}
