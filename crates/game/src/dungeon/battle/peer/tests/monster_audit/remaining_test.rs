//! 从独立房间和原 ACT 的前置事件进入攻击，不能用指定槽回放证明选招。
use super::*;

/// 870A76 和 872A45 必须写到 50B7C3 真正读取的槽。两个登记号独立建房，避免共享消耗位。
#[test]
fn monster_slot_300_overgrowth_update() -> Result<()> {
    let (pvf, _, _, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    for id in [1052, 61427] {
        let (room, info, data, pos) = isolated_template(&pvf, &maps, [1, 10, 0, id, 58, 0])?;
        let mut found = BTreeSet::new();
        for seed in 1..=24 {
            let mut b = Battle::load(&pvf, &maps, &room, false, 0)?;
            let mut m = Monster::spawn(data.clone(), info.clone(), pos, true, 0)?;
            assert!(!m.attack_enabled(2) && !m.attack_enabled(3));
            m.hp = m.max_hp() / 4;
            b.monsters.push(m);
            let mut p = actor(&pvf, 11, [0; 3])?;
            let report = simulate(&pvf, &room, &mut b, &mut p, None, Some((seed, 80, 0)))?;
            for slot in [2, 3] {
                if let Some(at) = report["entries"][slot.to_string()].as_i64() {
                    assert!(at >= 3000);
                    if found.insert(slot) {
                        println!("MOB {id} 槽 {slot} 随机种子 {seed} 时间 {at}");
                    }
                }
            }
            if found.len() == 2 {
                break;
            }
        }
        assert_eq!(found, BTreeSet::from([2, 3]), "{id}");
    }
    Ok(())
}

use crate::action::{self, Command, Event, Key, Kind, Message, Program, Subject};

/// 分开执行每个发令者。动作表来自真实模板，额外物件为被调用 ACT 的独立输入。
fn run_source(p: &Program, owner: &Monster, external: Option<Kind>, seed: u32) -> Vec<Value> {
    let mut random = crate::random::SeededRandom { seed };
    let mut state = action::State::new(p, 0);
    let mut vars = BTreeMap::new();
    let receiver = owner.instance_candidate();
    let [x, y, _] = receiver.position;
    let id = owner.info.monster_index;
    let mut actor = super::super::candidate_test::character(11, 0, [x + 20, y, 0]);
    if id == 61804 {
        actor.position[0] = x + 300;
    }
    let npc = |serial, kind| {
        let identity = [0x211, serial];
        action::Candidate {
            key: Key::Monster(identity),
            network: Some(identity),
            kind: Kind::Monster(kind),
            team: Some(100),
            ..receiver
        }
    };
    let mut friend = npc(
        12,
        match id {
            61329 => 61328,
            61422 => 61004,
            _ => id.into(),
        },
    );
    let mut me = receiver;
    if let Some(kind) = external {
        me = match kind {
            Kind::Monster(n) => npc(21, n),
            Kind::Passive(_) => action::Candidate {
                key: Key::Passive(None, 0),
                network: None,
                kind,
                ..receiver
            },
            _ => unreachable!(),
        };
    }
    me.ai_target = Some(actor.key);
    friend.max = Some(100);
    friend.hp = Some(100);
    state.grabbable.insert(actor.key, true);
    let mut commands = vec![];
    let mut events = vec![(0, Event::Enter)];
    for frame in 0..=20 {
        let ms = frame as i32 * 10 + 1;
        events.push((ms, Event::Frame(frame)));
        if frame == 0 && matches!(id, 56501 | 61456) {
            for _ in 0..20 {
                events.push((ms, Event::Damage));
                events.push((ms, Event::Tick));
            }
        }
        if frame == 3 && matches!(id, 61522 | 61147 | 61149) {
            events.push((ms, Event::AttackSuccess));
        }
        events.push((ms + 1, Event::Tick));
    }
    for t in [
        799, 800, 801, 1510, 1999, 2000, 2001, 2999, 3000, 3001, 4999, 5000, 5001, 14999, 15000,
        15001, 16000, 16001,
    ] {
        events.push((t, Event::Tick));
    }
    let mut frame = 0;
    let mut hit = None;
    // 56412 的处理动作无 MOTION。只在真实可到达的受击事件上检查召唤者 HP。
    if id == 56412 {
        events = vec![
            (1, Event::Damage),
            (12, Event::Damage),
            (if seed % 2 == 0 { 52 } else { 1510 }, Event::Damage),
        ];
    }
    for (ms, event) in events {
        if let Event::Frame(f) = event {
            frame = f as i32;
        }
        if id == 61528 && frame > 0 {
            actor.position[2] = [50, 130, 170][seed as usize % 3];
        }
        if id == 61528 && seed % 3 == 0 {
            actor.position[2] = 50;
        }
        if id == 56412 {
            friend.hp = Some(if ms < 10 {
                71
            } else if ms < (if seed % 2 == 0 { 50 } else { 1510 }) {
                70
            } else {
                35
            });
        }
        if matches!(id, 61001 | 61002) && frame == 2 {
            me.position[2] = 200;
        }
        if event == Event::AttackSuccess {
            hit = Some(if id == 61522 { actor.key } else { friend.key });
        }
        let mut scene = vec![actor];
        if external.is_some() {
            scene.push(receiver);
        } else if matches!(id, 61329 | 61422 | 61147 | 61149 | 56412) {
            scene.push(friend);
        }
        let subject = Subject {
            me,
            objects: &scene,
            frame,
            master: (id == 56412).then_some(friend.key),
            hit,
            attacker: Some(actor.key),
            removed: None,
        };
        let mut done = false;
        for command in state.dispatch(p, event, ms, &mut vars, &mut random, &subject) {
            let command = match command {
                Command::Directed(c, cmd) if c.key == receiver.key => *cmd,
                c if external.is_none() => c,
                _ => continue,
            };
            let (slot, op) = match command {
                Command::AttackAction(action::Number::Fixed(n), end) => {
                    done |= !end;
                    (n, if end { "END" } else { "NOW" })
                }
                Command::Message(Message::Attack(n)) => (n, "34"),
                _ => continue,
            };
            commands.push(json!([
                slot,
                op,
                ms,
                frame,
                format!("{event:?}"),
                seed,
                me.position[2],
                actor.position[2],
                friend.hp
            ]));
        }
        if done {
            break;
        }
    }
    commands
}

/// 每个动作从初始触发器状态启动。输出每个槽首次发令、当帧有序命令及受体的状态 8 参数。
#[test]
#[ignore = "由 tests/test_monster_ai_300.py 传入上轮的发令者和原槽"]
fn monster_slot_300_sources() -> Result<()> {
    let dir = std::path::PathBuf::from(std::env::var("MONSTER_AI_300")?);
    let cases: Vec<(u16, String, Option<u32>)> =
        serde_json::from_slice(&std::fs::read(dir.join("sources-plan.json"))?)?;
    let (pvf, _, _, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let mut output = std::fs::File::create(dir.join("commands.jsonl"))?;
    for (id, label, external) in cases {
        let (room, info, data, pos) = isolated_template(&pvf, &maps, [1, 10, 0, id, 60, 0])?;
        let m = Monster::spawn(data.clone(), info.clone(), pos, true, 0)?;
        let loaded;
        let kind = external.map(|n| {
            if label.starts_with("monster/") {
                Kind::Monster(n)
            } else {
                Kind::Passive(n)
            }
        });
        let p = if external.is_some() {
            loaded =
                Program::compile_for_playback(&action::playback_document(&pvf.read(&label)?)?)?;
            &loaded
        } else if label == "处理动作" {
            &data.proc_action.as_ref().unwrap().program
        } else {
            let motion = match label.as_str() {
                "坐下" => data.sitting.as_ref(),
                "待机" => Some(&data.idle),
                "移动" => data.walk.as_ref(),
                "受击1" => data.damage[0].as_ref(),
                "受击2" => data.damage[1].as_ref(),
                "倒地" => data.down.as_ref(),
                l if l.starts_with("攻击") => data
                    .attack_slot(l[6..].parse()?)
                    .map(|i| &data.skills[i].motion),
                _ => data
                    .action_files
                    .iter()
                    .find(|((_, path), _)| path == &label)
                    .map(|(_, m)| m.as_ref()),
            }
            .with_context(|| format!("动作 {id} {label}"))?;
            motion
                .movement
                .as_deref()
                .or(motion.messages.as_deref())
                .context("未装入 ACT")?
        };
        let mut seen = BTreeSet::new();
        let mut result = vec![];
        for seed in 0..24 {
            let row = run_source(p, &m, kind, seed);
            if row.is_empty()
                || !seen.insert(
                    row.iter()
                        .map(|c| (c[0].as_i64().unwrap(), c[2].as_i64().unwrap()))
                        .collect::<Vec<_>>(),
                )
            {
                continue;
            }
            let mut b = Battle::load(&pvf, &maps, &room, false, 0)?;
            let origin = Monster::spawn(data.clone(), info.clone(), pos, true, 0)?;
            if id == 56412 {
                // 没有召唤者会先由 Move.act 转入 1 或 2，不能代表处理动作检查时的受体。
                let child = origin.spawn_copy([0x211, 771], pos, origin.team(), 0)?;
                b.monsters.extend([child, origin]);
            } else {
                b.monsters.push(origin);
            }
            b.install_control(11, None, 0);
            b.monsters[0].set_master(Some(11), 0);
            let target = b.monsters[0].identity();
            let mut actual = vec![];
            for event in &row {
                let ms = event[2].as_i64().unwrap() as i32;
                let slot = event[0].as_i64().unwrap() as i32;
                // 56412 的两次触发既测紧邻也测第一段实际播完。第二次不能越过忙碌门。
                if id == 56412 && ms >= 1510 {
                    let mut player = actor(&pvf, 11, pos)?;
                    // 此处隔离验证 34h 消费者。推进真实主体至完成，用退出回调恢复待机。
                    for now in (20..=ms).step_by(20) {
                        player.runtime.resources.now_ms = now;
                        b.update(&mut player, &room.collision, now, &[])?;
                    }
                }
                let before = b.monsters[0].state_packet().state;
                if event[1] == "34" {
                    b.publish_ai_command(
                        None,
                        target,
                        dnf_protocol::peer::SummonCommand::Attack(slot),
                        ms,
                    );
                } else if event[1] == "NOW" {
                    b.monsters[0].directed_attack(slot, ms)?;
                }
                let packet = b.monsters[0].state_packet();
                actual.push(json!([packet.state, packet.arguments.first(), before]));
            }
            result.push(json!([row, actual]));
        }
        writeln!(output, "{}", json!([id, label, result]))?;
    }
    Ok(())
}

/// 875CAD、867748 走同一个真实角色倒地动作。前者独立请求，后者还需另一个站立对象通过普通候选判定。
#[test]
fn monster_slot_300_downed() -> Result<()> {
    use crate::character::{action_entry::ActionMotion, state::CharacterState};
    let (pvf, _, _, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    for id in [1073, 1074, 1075, 1076, 55006, 55009] {
        let (room, info, data, origin) = isolated_template(&pvf, &maps, [1, 10, 0, id, 50, 0])?;
        let [x, y, _] = origin;
        let mut first = actor(&pvf, 11, [x + 4, y, 0])?;
        let second = actor(&pvf, 22, [x + 4, y, 0])?;
        let motions = &mut first.runtime.resources.motions;
        motions.setCurrentAnimation(motions.body_motion(ActionMotion::DamageDown, 0))?;
        let last = motions.getCurrentAnimation().unwrap().1.clip.frames.len() as i32 - 1;
        motions.seek_frame(last, 0)?;
        motions.advance(0)?;
        first.runtime.action.state = CharacterState::Damage;
        let mut b = Battle::load(&pvf, &maps, &room, false, 0)?;
        b.install_control(11, None, 0);
        let bantu = id == 55009;
        let slot = if bantu { 2 } else { 1 };
        let now = if bantu { 3001 } else { 100 };
        first.runtime.damage.clock = || 0;
        for (dx, dy, ok) in if bantu {
            vec![(4, 0, true)]
        } else {
            vec![
                (50, 9, false),
                (49, 10, false),
                (49, 9, true),
                (-49, -9, true),
            ]
        } {
            first.runtime.physics.axes[0].position = (x + dx) as f32;
            first.runtime.physics.axes[1].position = (y + dy) as f32;
            let mut found = false;
            for seed in 0..if bantu { 256 } else { 12 } {
                b.monsters.clear();
                let mut m = Monster::spawn(data.clone(), info.clone(), origin, true, 0)?;
                m.set_master(Some(11), 0);
                m.control.target = Some(Key::Character([0x111, 11]));
                b.monsters.push(m);
                first.runtime.resources.now_ms = now;
                first.runtime.damage.random.borrow_mut().seed = seed;
                let others = if bantu { vec![&second] } else { vec![] };
                b.update(&mut first, &room.collision, now, &others)?;
                let packet = b.monsters[0].state_packet();
                if packet.state == 8 && packet.arguments == [slot] {
                    println!("MOB {id} 槽 {slot} 距离 {dx},{dy} 随机种子 {seed} 时间 {now}");
                    found = true;
                    break;
                }
            }
            assert_eq!(found, ok, "{id} {dx},{dy}");
        }
    }
    Ok(())
}

/// 87C240 以真实移动、出生时钟和控制者选槽。87ABD0 在 HP 门之外另有首次无色门。
#[test]
fn monster_slot_300_thief() -> Result<()> {
    let (pvf, _, _, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    for id in [1071, 50087] {
        let (room, info, data, pos) = isolated_template(&pvf, &maps, [1, 10, 0, id, 52, 0])?;
        let mut b = Battle::load(&pvf, &maps, &room, false, 0)?;
        let mut m = Monster::spawn(data.clone(), info.clone(), pos, true, 0)?;
        m.hp = 1;
        m.advance_counter();
        let hit = AttackInfo {
            damage_reaction: 1,
            ..Default::default()
        };
        assert!(!m.counter_on_hit(&hit, false, 2000, || 0)?);
        b.monsters.push(m);
        b.install_control(11, None, 0);
        b.monsters[0].set_master(Some(11), 0);
        let p = actor(&pvf, 11, pos)?;
        p.cube_events.set(vec![(1, false)]);
        b.prepare_ai_events(&p, &[], 2000)?;
        assert!(b.monsters[0].counter_on_hit(&hit, false, 2000, || 0)?);
        assert_eq!(b.monsters[0].state_packet().arguments, [2]);
        let mut found = false;
        for seed in 1..=8 {
            let mut b = Battle::load(&pvf, &maps, &room, false, 0)?;
            b.monsters
                .push(Monster::spawn(data.clone(), info.clone(), pos, true, 0)?);
            let mut p = actor(&pvf, 11, pos)?;
            let r = simulate(&pvf, &room, &mut b, &mut p, None, Some((seed, 200, 0)))?;
            if let Some(at) = r["entries"]["4"].as_i64() {
                assert!(at > 3000);
                println!("MOB {id} 槽 4 随机种子 {seed} 时间 {at}");
                found = true;
                break;
            }
        }
        assert!(found, "{id}");
    }
    Ok(())
}

/// 61116 的第六帧写入 END，沿用实际 ANI 完成事件消费，避免把赋值当作换招。
#[test]
fn monster_slot_300_fire_lugaru() -> Result<()> {
    let (pvf, _, _, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let (room, info, data, pos) = isolated_template(&pvf, &maps, [1, 10, 0, 61116, 50, 0])?;
    // 原四档根都没有到 1 的初次入口，先核对无外来请求时不会擅自切入。
    let mut b = Battle::load(&pvf, &maps, &room, false, 0)?;
    b.monsters
        .push(Monster::spawn(data.clone(), info.clone(), pos, true, 0)?);
    let mut p = actor(&pvf, 11, pos)?;
    let r = simulate(&pvf, &room, &mut b, &mut p, None, Some((1, 120, 0)))?;
    assert!(r["entries"]["1"].is_null() && r["entries"]["2"].is_null());
    // 从前置动作 1 的初始状态播放实际 ANI，直到由 [END] 进入下一招。测试不指定后继动作。
    for right in [true, false] {
        let mut found = false;
        for seed in 1..=16 {
            let mut b = Battle::load(&pvf, &maps, &room, false, 0)?;
            b.monsters
                .push(Monster::spawn(data.clone(), info.clone(), pos, true, 0)?);
            let mut p = actor(&pvf, 11, pos)?;
            let first = data.attack_slot(1).unwrap();
            let r = simulate(
                &pvf,
                &room,
                &mut b,
                &mut p,
                Some((first, right)),
                Some((seed, 120, 0)),
            )?;
            if r["states"].as_array().unwrap().contains(&json!(2)) {
                assert!(r["exited"] == true && r["ms"].as_i64().unwrap() > 0);
                found = true;
                break;
            }
        }
        assert!(found, "61116 未消费攻击 1 的 END，朝右 {right}");
    }
    Ok(())
}

/// 87B9E0 由真实目标和共享随机入口发动。先隔着 50，再把目标移至 49，不能把原槽 2 当普通攻击开放。
#[test]
fn monster_slot_300_thief_chase() -> Result<()> {
    let (pvf, _, _, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    for id in [50092, 50506, 1070, 50093] {
        let (room, info, data, pos) = isolated_template(&pvf, &maps, [1, 10, 0, id, 52, 0])?;
        let mut b = Battle::load(&pvf, &maps, &room, false, 0)?;
        b.install_control(11, None, 0);
        let mut p = actor(&pvf, 11, pos)?;
        p.runtime.damage.clock = || 0;
        p.runtime.hit_enabled = false;
        for timeout in [false, true] {
            let mut found = false;
            for seed in 1..=128 {
                let mut m = Monster::spawn(data.clone(), info.clone(), pos, true, 0)?;
                m.set_master(Some(11), 0);
                m.control.target = Some(Key::Character([0x111, 11]));
                let speed = m.movement_rate();
                b.monsters.clear();
                b.monsters.push(m);
                let tick = |b: &mut Battle, p: &mut PlayerCharacter, now, dx| -> Result<()> {
                    let [x, y, _] = b.monsters[0].position();
                    p.runtime.physics.axes[0].position = (x + dx) as f32;
                    p.runtime.physics.axes[1].position = y as f32;
                    p.runtime.resources.now_ms = now;
                    b.update(p, &room.collision, now, &[]).map(|_| ())
                };
                p.runtime.damage.random.borrow_mut().seed = seed;
                // 50506 的普通 3 在 500 内也能发动，先在其射程外启跑。
                tick(&mut b, &mut p, 6000, 600)?;
                if !b.monsters[0].thief_chasing() {
                    continue;
                }
                let m = &b.monsters[0];
                assert!(m.super_armor() && m.movement_rate() > speed);
                assert_eq!(m.native_ai_mode.mode, 25);
                assert_eq!(m.attack_motion.extra, Some(1));
                tick(&mut b, &mut p, 6020, 50)?;
                assert!(b.monsters[0].thief_chasing());
                if timeout {
                    tick(&mut b, &mut p, 12000, 600)?;
                } else {
                    tick(&mut b, &mut p, 6040, 49)?;
                }
                let m = &b.monsters[0];
                assert!(!m.thief_chasing());
                assert_eq!(m.movement_rate(), speed);
                let packet = m.state_packet();
                assert_eq!(
                    packet.state == 8 && packet.arguments == [2],
                    !timeout,
                    "{id} {packet:?}"
                );
                if !timeout {
                    assert_eq!(m.hold_slot().is_some(), id != 50506);
                    let mut peer = Monster::spawn(data.clone(), info.clone(), pos, true, 0)?;
                    peer.receive(&room.collision, ObjectMessage::State(packet))?;
                    assert_eq!(peer.state_packet().arguments, [2]);
                }
                println!("MOB {id} 追击 随机种子 {seed} 超时 {timeout}");
                found = true;
                break;
            }
            assert!(found, "未启动追击 {id}");
        }
    }
    Ok(())
}

/// 7F7650 在尖叫之前跳过 3。7F7490 不因 STUCK 撤销已收到的许可。
#[test]
fn monster_slot_300_huntress_scream() -> Result<()> {
    let (pvf, _, _, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let (room, info, data, pos) = isolated_template(&pvf, &maps, [1, 10, 0, 1091, 38, 0])?;
    for scream in [false, true] {
        let mut b = Battle::load(&pvf, &maps, &room, false, 0)?;
        b.monsters
            .push(Monster::spawn(data.clone(), info.clone(), pos, true, 0)?);
        let mut player = actor(&pvf, 11, pos)?;
        b.install_control(11, None, 0);
        if scream {
            b.siroco_scream(0)?;
        }
        assert_eq!(b.monsters[0].huntress_scream, scream);
        let r = simulate(&pvf, &room, &mut b, &mut player, None, Some((1, 50, 0)))?;
        assert_eq!(r["entries"]["3"].is_number(), scream, "{r}");
        if scream {
            let m = &mut b.monsters[0];
            m.start_native_slot(3, 21000)?;
            m.actor_event(&player, ai::Event::Attack(true), 21001)?;
            assert!(m.huntress_scream);
            m.actor_event(&player, ai::Event::Attack(false), 21002)?;
            assert!(!m.huntress_scream);
        }
    }
    Ok(())
}

/// 56412 处理动作无动画。由召唤者真实身份、受击事件、处理动作及 34h 消费者完成检查。
#[test]
fn monster_slot_300_proc_damage() -> Result<()> {
    let (pvf, _, _, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let (room, info, data, pos) = isolated_template(&pvf, &maps, [1, 10, 0, 56412, 60, 0])?;
    let mut b = Battle::load(&pvf, &maps, &room, false, 0)?;
    let mut player = actor(&pvf, 11, pos)?;
    let owner = Monster::spawn(data.clone(), info, pos, true, 0)?;
    let child = owner.spawn_copy([0x211, 771], pos, owner.team(), 0)?;
    b.monsters.extend([owner, child]);
    b.install_control(11, None, 0);
    let source = b.monsters[0].identity();
    b.monsters[1].set_master(Some(11), 0);
    assert_eq!(b.monsters[1].source(), Some(source));
    for (now, hp, damage, expected) in [
        (1, 75, true, 0),
        (10, 69, false, 0),
        (12, 69, true, 3),
        (1500, 34, false, 0),
        (1510, 34, true, 4),
    ] {
        let owner = &mut b.monsters[0];
        owner.hp = (owner.max_hp() as i64 * hp / 100) as i32;
        if now == 1500 {
            for t in (20..=now).step_by(20) {
                player.runtime.resources.now_ms = t;
                b.update(&mut player, &room.collision, t, &[])?;
            }
        }
        if damage {
            b.monsters[1].action_trigger(Event::Damage, now);
        }
        b.advance_proc_actions(&mut player, &[], now)?;
        b.resolve_act_targets(&mut player, &room.collision, now)?;
        let packet = b.monsters[1].state_packet();
        if expected == 0 {
            assert_eq!(packet.state, 0, "{now} {packet:?}");
        } else {
            assert_eq!(packet.arguments, [expected], "{now} {packet:?}");
        }
    }
    Ok(())
}

/// 87A857 的滑动交由 04 传递。观察端必须先安装 05，再用控制端的实际方向、速度和剩余时间。
#[test]
fn monster_slot_300_backstep_peer() -> Result<()> {
    let (pvf, _, _, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    for id in [1071, 50087] {
        let (room, info, data, pos) = isolated_template(&pvf, &maps, [1, 10, 0, id, 52, 0])?;
        for sign in [-1, 1] {
            let mut b = Battle::load(&pvf, &maps, &room, false, 0)?;
            let mut m = Monster::spawn(data.clone(), info.clone(), pos, true, 0)?;
            m.set_master(Some(11), 0);
            m.control.target = Some(Key::Character([0x111, 11]));
            m.next_attack = 6000;
            b.monsters.push(m);
            b.install_control(11, None, 0);
            let mut p = actor(&pvf, 11, pos)?;
            p.runtime.damage.clock = || 0;
            p.runtime.damage.random.borrow_mut().seed = 1;
            let mut sent = false;
            for now in (0..6000).step_by(20) {
                let [x, y, _] = b.monsters[0].position();
                p.runtime.physics.axes[0].position = (x + sign * 180) as f32;
                p.runtime.physics.axes[1].position = y as f32;
                p.runtime.resources.now_ms = now;
                b.update(&mut p, &room.collision, now, &[])?;
                let m = &mut b.monsters[0];
                if m.state_packet().arguments != [4] {
                    continue;
                }
                assert!(now > 3000);
                let mut remote = Monster::spawn(data.clone(), info.clone(), pos, true, 0)?;
                let mut packets = vec![];
                m.collect([0x111, 11], [0; 2], now, &mut packets)?;
                for msg in packets.iter().filter(|msg| matches!(msg.opcode, 4 | 5)) {
                    let obj = ObjectMessage::decode(msg, [0; 2], [0x111, 11], |_| None)?.unwrap();
                    remote.receive(&room.collision, obj)?;
                }
                let a = m.attack_motion.axes.unwrap()[0];
                let r = remote.attack_motion.axes.context("未还原后退运动")?[0];
                assert_eq!(a.velocity, (-sign * 350) as f32);
                assert_eq!(
                    (r.velocity, r.acceleration, r.acceleration_remaining_ms),
                    (a.velocity, a.acceleration, a.acceleration_remaining_ms)
                );
                assert_eq!(remote.state_packet().arguments, [4]);
                sent = true;
                break;
            }
            assert!(sent, "{id} 朝向 {sign}");
        }
    }
    Ok(())
}

/// 7F7490 之后只提供成功命中事件。实际推进 17、18、职业时钟和 4 的退出，不直接指定职业动作。
#[test]
fn monster_slot_300_huntress_jobs() -> Result<()> {
    use dnf_protocol::peer::{
        CREATE_PASSIVE_OBJECT, ParticleMovement, PassiveObjectPacket, SUMMON_MONSTER, SummonPacket,
    };
    let (pvf, _, _, group) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let (room, info, data, pos) = isolated_template(&pvf, &maps, [1, 10, 0, 1091, 38, 0])?;
    let map = &room.collision;
    let mut completed = vec![];
    for right in [true, false] {
        for job in 0..6 {
            let mut host = Battle::load(&pvf, &maps, &room, false, 0)?;
            let mut peer = Battle::load(&pvf, &maps, &room, false, 0)?;

            for (b, id) in [(&mut host, 11), (&mut peer, 22)] {
                b.monsters
                    .push(Monster::spawn(data.clone(), info.clone(), pos, true, 0)?);
                b.monsters[0].right = right;
                b.install_control(id, Some(group), 0);
                b.monsters[0].set_master(Some(11), 0);
                b.monsters[0].next_attack = 30000;
            }
            let [x, y, _] = pos;
            let mut local = actor(&pvf, 11, [x + if right { 30 } else { -30 }, y, 0])?;
            local.skill_environment.job = job;
            local.runtime.damage.random.borrow_mut().seed = 1;
            local.runtime.controlling = true;
            local.runtime.hit_enabled = true;
            local.update(0, &Default::default(), Some(map))?;
            let mut observer = actor(&pvf, 22, [x + 200, y, 0])?;
            observer.runtime.hit_enabled = false;
            let m = &mut host.monsters[0];
            let initial = m.hp;
            m.start_native_slot(3, 0)?;
            m.actor_event(&local, ai::Event::Attack(false), 0)?;
            assert_eq!(m.state_packet().state, 17);
            assert_eq!(m.state_packet().arguments, [0x111, 11, job]);
            assert!(host.monster_hold([0x111, 11]).is_some());
            let mut scene = crate::particle_scene::ParticleScene::default();
            let mut slots = vec![];
            let mut released = None;
            let mut started = None;
            let mut fired = false;
            let mut contacts = 0;
            let mut victim = actor(&pvf, 11, local.runtime.position())?;
            for now in (0..=6000).step_by(20) {
                let hold = host.monster_hold([0x111, 11]);
                local.update(now, &Default::default(), Some(map))?;
                if local
                    .runtime
                    .update_body_hold(hold, map, hold.is_some(), false, None)
                {
                    local.apply_notifications(None)?;
                }
                if hold.is_some() {
                    assert_eq!(local.runtime.action.state.native_code(), 9);
                }
                local.runtime.resources.now_ms = now;
                host.update(&mut local, map, now, &[&observer])?;
                host.resolve_monster_summons(&pvf, map, &mut local, &mut scene, now)?;
                let m = &host.monsters[0];
                let state = m.state_packet();
                if slots.last() != Some(&state.state) {
                    if slots.last() == Some(&18) {
                        released = Some(now);
                    }
                    slots.push(state.state);
                }
                if state.state == 18 {
                    assert!(host.monster_hold([0x111, 11]).is_none());
                }
                if state.state == 8 && state.arguments == [4] && started.is_none() {
                    assert!(now > released.context("未退出状态 18")? + 300);
                    started = Some(now);
                }
                let mut out = vec![];
                host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
                for msg in transfer(0, out)? {
                    match msg.opcode {
                        dnf_protocol::peer::HIT => {
                            let p = dnf_protocol::peer::HitPacket::decode_body(&msg.body)?;
                            if p.attacker == host.monsters[0].identity() {
                                assert_eq!(p.target, [0x111, 11]);
                                assert_eq!(p.contact_remaining[2..], [0; 3]);
                                assert_eq!(
                                    peer.receive_native_contact(11, &p, &mut victim, map, now)?,
                                    Some(true)
                                );
                                assert_eq!(
                                    peer.receive_native_contact(11, &p, &mut victim, map, now)?,
                                    Some(false)
                                );
                                contacts += 1;
                            }
                        }
                        4 | 5 => {
                            let obj = ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |id| {
                                peer.motion(id)
                            })?
                            .unwrap();
                            if let ObjectMessage::State(ref s) = obj
                                && s.state == 17
                            {
                                let mut bad = s.clone();
                                bad.arguments[2] = 6;
                                assert!(!peer.monsters[0].receive(map, ObjectMessage::State(bad))?);
                            }
                            assert!(
                                peer.receive_object(11, obj, map).with_context(|| format!(
                                    "job={job} now={now} host={:?} peer={:?}",
                                    host.monsters[0].position(),
                                    peer.monsters[0].position()
                                ))?,
                                "{job} {now} {}",
                                msg.opcode
                            );
                        }
                        CREATE_PASSIVE_OBJECT if job == 0 || job == 1 => {
                            let p = PassiveObjectPacket::<ParticleMovement>::decode_particle(
                                &msg.body,
                            )?;
                            assert_eq!(u32::from(p.index), if job == 0 { 20019 } else { 21002 });
                            let mut bad = p.clone();
                            bad.parameter += 1;
                            assert_eq!(peer.receive_huntress_moving(11, &bad, now)?, Some(false));
                            assert_eq!(
                                peer.receive_huntress_moving(11, &p, now)?,
                                Some(true),
                                "{job} {now} {:?} {:?}",
                                p.motion.position,
                                peer.monsters[0].position()
                            );
                            assert_eq!(peer.receive_huntress_moving(11, &p, now)?, Some(false));
                            fired = true;
                        }
                        CREATE_PASSIVE_OBJECT if job == 3 => {
                            assert_eq!(peer.receive_statue_jol(11, &msg.body, now)?, Some(true));
                            assert_eq!(peer.receive_statue_jol(11, &msg.body, now)?, Some(false));
                            fired = true;
                        }
                        SUMMON_MONSTER => {
                            assert!(matches!(job, 2 | 5));
                            let p = SummonPacket::decode_body(&msg.body)?;
                            assert_eq!(p.monsters[0].index, 60002);
                            let mut bad = p.clone();
                            bad.monsters[0].data[0] = 0;
                            assert!(!peer.receive_summon(&pvf, map, &local, bad, now)?);
                            assert!(peer.receive_summon(&pvf, map, &local, p.clone(), now)?);
                            assert!(!peer.receive_summon(&pvf, map, &local, p, now)?);
                            assert_eq!(peer.monsters[1].info.monster_index, 60002);
                            fired = true;
                        }
                        _ => {}
                    }
                }
                if job == 4 && host.monsters[0].hp != initial {
                    assert_eq!(initial - host.monsters[0].hp, 100);
                    fired = true;
                }
                if fired {
                    assert!(now > started.context("提前结算")?);
                    println!("1091 职业 {job} 释放 {released:?} 原槽 4 {started:?} 结算 {now}");
                    break;
                }
            }
            if fired {
                assert_eq!(contacts, 1, "1091 职业 {job}");
                completed.push(job);
            } else {
                let m = &host.monsters[0];
                eprintln!(
                    "未完成 1091 职业 {job} {slots:?} master={:?} hp={} pos={:?} frame={:?} finished={} uid={:?}",
                    m.master(),
                    m.hp,
                    m.position(),
                    m.animation.frame,
                    m.animation.finished,
                    m.identity()
                );
            }
        }
    }
    assert_eq!(completed, [0, 1, 2, 3, 4, 5, 0, 1, 2, 3, 4, 5]);
    Ok(())
}

/// 仅从尖叫与站立目标开始，实际攻击框命中 3 后由状态 17、18 计时进入 4，不注入成功事件。
#[test]
fn monster_slot_300_huntress_contact() -> Result<()> {
    let (pvf, _, _, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let (room, info, data, pos) = isolated_template(&pvf, &maps, [1, 10, 0, 1091, 38, 0])?;
    let map = &room.collision;
    let mut states = BTreeSet::new();
    for (seed, distance) in [(1, 50), (2, 30), (3, 20), (4, 40), (5, 60), (6, 10)] {
        let mut host = Battle::load(&pvf, &maps, &room, false, 0)?;
        host.monsters
            .push(Monster::spawn(data.clone(), info.clone(), pos, true, 0)?);
        host.install_control(11, None, 0);
        let mut local = PlayerCharacter::load_job(&pvf, 0, pos.map(|v| v as f32), 0, 0, 38, 0)?;
        local.runtime.network_identity = Some([0x111, 11]);
        local.runtime.damage.clock = || 0;
        local.runtime.controlling = true;
        local.runtime.hit_enabled = true;
        local.runtime.damage.random.borrow_mut().seed = seed;
        host.siroco_scream(0)?;
        let mut observed = BTreeSet::new();
        let mut bound = false;
        let mut released = false;
        for now in (0..=20000).step_by(20) {
            let hold = host.monster_hold([0x111, 11]);
            local.update(now, &Default::default(), Some(map))?;
            if local
                .runtime
                .update_body_hold(hold, map, hold.is_some(), false, None)
            {
                local.apply_notifications(None)?;
            }
            if hold.is_some() {
                assert_eq!(local.runtime.action.state.native_code(), 9);
            }
            if !bound && hold.is_none() {
                let m = &host.monsters[0];
                let [x, y, _] = m.position();
                local.runtime.physics.axes[0].position =
                    (x + if m.right { distance } else { -distance }) as f32;
                local.runtime.physics.axes[1].position = y as f32;
            }
            host.update(&mut local, map, now, &[])?;
            let m = &host.monsters[0];
            let p = m.state_packet();
            states.insert((p.state, p.arguments.clone()));
            if p.state == 8
                && p.arguments == [3]
                && observed.insert((m.consumed, m.huntress_scream))
            {
                eprintln!(
                    "1091 3 号槽 种子 {seed} 时刻 {now} 消费 {} 尖叫 {} HP {} 玩家 {:?} 位置 {:?} 怪物 {:?} 可抓 {} 帧 {:?}",
                    m.consumed,
                    m.huntress_scream,
                    local.runtime.hp.value,
                    local.runtime.action.state,
                    local.runtime.position(),
                    m.position(),
                    crate::character::grab::Grab::eligible(&local.runtime),
                    m.animation.frame
                );
            }
            if p.state == 17 {
                bound = true;
            }
            if p.state == 18 {
                released = true;
            }
            if p.state == 8 && p.arguments == [4] {
                assert!(bound && released && !m.huntress_scream);
                eprintln!("1091 尖叫后真实命中，种子 {seed} 距离 {distance} 时刻 {now}");
                return Ok(());
            }
        }
    }
    anyhow::bail!("尖叫后未取得 4，过程 {states:?}")
}

/// 角色归 22，怪物归 11。由角色所在席真实判交并发送 13，怪物控制席接收后才能请求抓取。
#[test]
fn monster_slot_300_huntress_remote() -> Result<()> {
    use dnf_protocol::peer::{HIT, HitPacket};
    let (pvf, _, _, group) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let (room, info, data, pos) = isolated_template(&pvf, &maps, [1, 10, 0, 1091, 38, 0])?;
    let map = &room.collision;
    let mut host = Battle::load(&pvf, &maps, &room, false, 0)?;
    let mut peer = Battle::load(&pvf, &maps, &room, false, 0)?;
    for (b, id) in [(&mut host, 11), (&mut peer, 22)] {
        b.monsters
            .push(Monster::spawn(data.clone(), info.clone(), pos, true, 0)?);
        b.install_control(id, Some(group), 0);
        b.monsters[0].set_master(Some(11), 0);
        b.monsters[0].right = true;
        b.siroco_scream(0)?;
        b.monsters[0].start_native_slot(3, 0)?;
    }
    let [x, y, _] = pos;
    let mut victim =
        PlayerCharacter::load_job(&pvf, 0, [(x + 35) as f32, y as f32, 0.], 0, 0, 38, 0)?;
    victim.runtime.network_identity = Some([0x111, 22]);
    victim.runtime.controlling = true;
    victim.runtime.damage.clock = || 0;
    victim.runtime.hit_enabled = true;
    victim
        .runtime
        .attributes
        .set_base("[stuck resistance]", -100000)?;
    let mut copy = actor(&pvf, 22, [x + 35, y, 0])?;
    copy.runtime.controlling = false;
    copy.runtime.hit_enabled = true;
    let other = actor(&pvf, 11, [x - 200, y, 0])?;
    for now in (0..=500).step_by(20) {
        victim.update(now, &Default::default(), Some(map))?;
        peer.update(&mut victim, map, now, &[&other])?;
        let mut out = vec![];
        peer.collect_peer([0x111, 22], [0; 2], now, &mut out)?;
        for msg in transfer(1, out)? {
            if msg.opcode != HIT {
                continue;
            }
            let hit = HitPacket::decode_body(&msg.body)?;
            assert_eq!(hit.target, [0x111, 22]);
            assert_eq!(peer.monsters[0].state_packet().state, 8);
            assert_eq!(
                host.receive_native_contact(22, &hit, &mut copy, map, now)?,
                Some(true)
            );
            let state = host.monsters[0].state_packet();
            assert_eq!(
                (state.state, state.arguments.as_slice()),
                (17, &[0x111, 22, 0][..])
            );
            assert_ne!(
                host.receive_native_contact(22, &hit, &mut copy, map, now)?,
                Some(true)
            );
            assert!(peer.receive_object(11, ObjectMessage::State(state), map)?);
            peer.update(&mut victim, map, now + 20, &[&other])?;
            assert!(peer.monster_hold([0x111, 22]).is_some());
            return Ok(());
        }
    }
    anyhow::bail!("异席未回送盗技幽魂 13")
}

/// 61348 的 CastOverkill 是当前攻击 ACT。AE7AB8 跳过其完成组，不能直接按行为号接上 4。
#[test]
fn monster_slot_300_tispone_cast() -> Result<()> {
    let (pvf, _, _, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let (room, info, data, pos) = isolated_template(&pvf, &maps, [63, 16205, 0, 61348, 60, 0])?;
    for offset in [-300, 300] {
        let mut finished = false;
        for seed in 1..=12 {
            let mut b = Battle::load(&pvf, &maps, &room, false, 0)?;
            let mut m = Monster::spawn(data.clone(), info.clone(), pos, true, 0)?;
            m.audit_attack_entries = Some(Default::default());
            b.monsters.push(m);
            b.install_control(11, None, 0);
            let mut p = actor(&pvf, 11, [pos[0] + offset, pos[1], 0])?;
            p.runtime.hit_enabled = false;
            p.runtime.attack_enabled = false;
            p.runtime.damage.random.borrow_mut().seed = seed;
            let mut start = None;
            let mut stop = None;
            for now in (0..=25000).step_by(20) {
                p.runtime.resources.now_ms = now;
                b.update(&mut p, &room.collision, now, &[])?;
                let m = &b.monsters[0];
                let entries = m.audit_attack_entries.as_ref().unwrap();
                assert!(!entries.contains_key(&4) && !m.audit_replaced_entries.contains_key(&4));
                assert!(
                    m.objects
                        .instances
                        .iter()
                        .all(|o| o.definition.index != 8086)
                );
                if m.casting_gauge_width().is_some() {
                    assert!(entries.contains_key(&1));
                    start.get_or_insert(now);
                } else if let Some(at) = start {
                    stop.get_or_insert(now);
                    if now >= at + 2000 && m.state != State::Attack(data.attack_slot(1).unwrap()) {
                        println!(
                            "61348 横距 {offset} 种子 {seed} 读条 {at} 至 {stop:?} 观察至 {now}，未进入 4"
                        );
                        finished = true;
                        break;
                    }
                }
            }
            if finished {
                break;
            }
        }
        assert!(finished, "61348 未观察到读条结束，横距 {offset}");
    }
    Ok(())
}

/// 505A30 用原地图 799 验证第三列边界。保留全部竞争技能，以实际攻击状态区分两个共用 Cast 的原槽。
#[test]
fn monster_slot_112_objects() -> Result<()> {
    let (pvf, room, mut battle, _) = placement_fixture(7007, 5, 47)?;
    let maps = MapCatalog::load(&pvf)?;
    let world = super::super::underfoot::marve_flowers(&pvf)?;
    let [x, y, _] = world.instances[0].position();
    for (id, level, expected, limit) in [(902, 17, vec![4, 5], 100), (1091, 38, vec![0], 1000)] {
        let (_, info, data, _) = isolated_template(&pvf, &maps, [1, 10, 0, id, level, 0])?;
        // 902 首槽至第三槽对角色是 100%。将角色放到其纵向范围外，仍留在视野内。
        let (dx, dy) = if id == 902 { (10, 132) } else { (120, 0) };
        let mut p = actor(&pvf, 11, [x - dx, y + dy, 0])?;
        p.runtime.hit_enabled = false;
        p.runtime.damage.clock = || 0;
        let mut found = BTreeSet::new();
        for seed in 1..=128 {
            let start = seed * 16000;
            let mut m = Monster::spawn(data.clone(), info.clone(), [x + 10, y, 0], true, start)?;
            m.right = false;
            battle.install_attack_targets(Some(&world));
            for &slot in &expected {
                assert!(m.attack_enabled(slot), "{id}.{slot}");
                let skill = &m.data.skills[m.data.attack_slot(slot).unwrap()];
                let kind = &m.data.attack_kinds[slot];
                assert!(m.attack_kind(skill, kind, battle.map_targets.iter(), || limit - 1));
                assert!(!m.attack_kind(skill, kind, battle.map_targets.iter(), || limit));
                assert!(!m.attack_kind(skill, kind, std::iter::empty(), || 0));
            }
            battle.monsters = vec![m];
            battle.install_control(11, None, start);
            battle.monsters[0].control.target = Some(Key::Character([0x111, 11]));
            p.runtime.damage.random.borrow_mut().seed = seed as u32;
            let now = start + 12001;
            p.runtime.resources.now_ms = now;
            battle.update(&mut p, &room.collision, now, &[])?;
            let m = &battle.monsters[0];
            if let State::Attack(i) = m.state {
                let slot = m.data.skills[i].index;
                if found.insert(slot) {
                    println!("物件目标 {id} 原槽 {slot} 种子 {seed} 时间差 12001");
                }
            }
            if expected.iter().all(|i| found.contains(i)) {
                break;
            }
        }
        assert!(expected.iter().all(|i| found.contains(i)), "{id} {found:?}");
    }
    Ok(())
}

/// +314 和 +678 在两个派生类均使用不同入口。累计伤害、无色、移除和低血量都不能套用 1077。
#[test]
fn monster_slot_112_piper_variants() -> Result<()> {
    let (pvf, _, _, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    for (id, closed) in [
        (1078, vec![1, 2, 6, 8, 9]),
        (1096, vec![1, 2, 4, 5, 6, 7, 8, 9]),
    ] {
        let (room, info, data, pos) = isolated_template(&pvf, &maps, [1, 10, 0, id, 50, 0])?;
        let b = Battle::load(&pvf, &maps, &room, false, 0)?;
        let mut p = actor(&pvf, 11, pos)?;
        let mut m = Monster::spawn(data, info, pos, true, 0)?;
        m.switch(State::Waiting, 0)?;
        m.hp = m.max_hp() / 4;
        for now in [10001, 20002] {
            m.piper_cube(true, now, || panic!("派生类不抽取 8787A0"))?;
            m.piper_removed(50100);
            assert_eq!(m.piper_damage(90001), 90001);
            m.piper_update(&mut p, &room.collision, b.summon_basis, true, now)?;
            assert_eq!(m.state, State::Waiting);
            for &slot in &closed {
                assert!(!m.attack_enabled(slot), "{id}.{slot}");
            }
        }
    }
    Ok(())
}

/// 827940 从正文目标得到坐标。让角色进入第三行范围，两个有效候选仍由 50B83F 取余。
#[test]
fn monster_slot_112_ador() -> Result<()> {
    let (pvf, _, _, _) = fixture()?;
    let maps = MapCatalog::load(&pvf)?;
    let (room, info, data, pos) = isolated_template(&pvf, &maps, [1, 10, 0, 610, 58, 0])?;
    let mut battle = Battle::load(&pvf, &maps, &room, false, 0)?;
    let target = [pos[0] + 30, pos[1], 0];
    let mut p = actor(&pvf, 11, target)?;
    p.runtime.hit_enabled = false;
    p.runtime.damage.clock = || 0;
    for seed in 1..=32 {
        let start = seed * 5000;
        let mut m = Monster::spawn(data.clone(), info.clone(), pos, true, start)?;
        let c = super::super::candidate_test::character(11, 0, target);
        m.notify_ador(0x0d, Some(c), start)?;
        m.advance_native_notifications(start + 499)?;
        assert!(!m.attack_enabled(2));
        m.advance_native_notifications(start + 500)?;
        assert!(m.attack_enabled(2));
        battle.monsters = vec![m];
        battle.install_control(11, None, start);
        battle.monsters[0].control.target = Some(Key::Character([0x111, 11]));
        p.runtime.damage.random.borrow_mut().seed = seed as u32;
        let now = start + 3001;
        p.runtime.resources.now_ms = now;
        battle.update(&mut p, &room.collision, now, &[])?;
        let m = &battle.monsters[0];
        if let State::Attack(i) = m.state
            && m.data.skills[i].index == 2
        {
            println!("610 通知后自动进入原槽 2 种子 {seed}");
            return Ok(());
        }
    }
    anyhow::bail!("610 已开启第三行却没有提交")
}

/// 83B980 的两道技能等级门。通过技能 46 的 16h 装配，按 9、10、14、15 检查原始开关。
#[test]
fn monster_slot_112_luis_skill_level() -> Result<()> {
    for (level, enabled) in [
        (9, [false, false]),
        (10, [true, false]),
        (14, [true, false]),
        (15, [true, true]),
    ] {
        let (pvf, room, mut b, party) = placement_fixture(7106, 0, 60)?;
        b.install_control(11, Some(party), 0);
        let p = super::super::summoner::actor(&pvf, &[[46, level]], false)?;
        super::super::summoner_monsters::install(&pvf, &room, &mut b, &p, 46)?;
        let m = b.monsters.last().unwrap();
        assert_eq!(m.info.monster_index, 902);
        assert_eq!(
            [m.attack_enabled(4), m.attack_enabled(5)],
            enabled,
            "{level}"
        );
    }
    Ok(())
}
