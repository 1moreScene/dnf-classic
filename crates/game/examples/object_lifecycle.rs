//! 由 Python 启动的离屏探针。实际归档对象、内存边界用例和两端收发分别验证。
use anyhow::{Result, ensure};
use dnf_game::{
    action::{ActionTarget, Candidate, Command, Event, Key, Kind, Program, State, Subject},
    character::equipment_effects::summon::{SummonRequest, Summons},
    particle_scene::ParticleScene,
    passive_object::{ObjectDefinition, ObjectWorld},
    random::SeededRandom,
};
use dnf_protocol::peer::*;
use dnf_pvf::{Archive, KeyMaterial, action::ActionDocument, equipment::PassiveObjectEffect};
use serde_json::{Value, json};
use std::sync::Arc;
const OWNER: [u16; 2] = [0x111, 9];

/// 席位与网络号故意不同，防止把成员顺序当成席位。
fn member(seat: u8, x: i32) -> Candidate {
    let id = [0x111, 9 + u16::from(seat)];
    Candidate {
        key: Key::Character(id),
        network: Some(id),
        kind: Kind::Character(seat),
        team: Some(0),
        position: [x, 0, 0],
        right: true,
        level: 50,
        hp: Some(25),
        max: Some(100),
        mp: Some(99),
        confused: false,
        master: None,
        ai_target: None,
        velocity: None,
        attack: None,
        alive: true,
    }
}
/// 只改变测试对象的种类和身份，使用正常对象世界的筛选入口。
fn monster(i: u32, x: i32) -> Candidate {
    Candidate {
        key: Key::Summon(i),
        network: None,
        kind: Kind::Monster(i),
        team: Some(100),
        ..member(0, x)
    }
}

/// AE78CB 补帧和 AE78E1 当前帧都能首次处理 FRAME。AE516C 写回 +19 后留帧不能重复创建。
fn tile_frame(program: &Program, subject: &Subject<'_>) -> Result<()> {
    for first in [Event::Frame(0), Event::Tick] {
        let mut state = State::new(program, 0);
        let mut vars = Default::default();
        let mut random = SeededRandom { seed: 0 };
        let mut run = |event, now| state.dispatch(program, event, now, &mut vars, &mut random, subject);
        let commands = run(first, 100);
        ensure!(
            matches!(commands.as_slice(), [Command::Notify(2, 2, ids), Command::Create(v)]
                if ids.as_slice() == [[0xf000, 1]] && v.index == 9716),
            "09_tile 第零帧只能由第三组创建 9716"
        );
        ensure!(run(Event::Tick, 100).is_empty());
        ensure!(run(Event::Tick, 200).is_empty());
    }
    Ok(())
}

/// 真实分组、空计数、席位回退、存取引用与无效选择器。
fn selectors(pvf: &Archive) -> Result<Value> {
    let me = Candidate {
        key: Key::Passive(Some(OWNER), 1),
        network: Some([0xf000, 1]),
        kind: Kind::Passive(51),
        ..member(0, 0)
    };
    let dispatch =
        |doc: &ActionDocument, objects: &[Candidate], event: Event| -> Result<Vec<Command>> {
            let program = Program::compile_for_playback(doc)?;
            let s = Subject {
                me,
                objects,
                frame: 0,
                master: Some(Key::Character(OWNER)),
                attacker: None,
                removed: None,
                hit: None,
            };
            Ok(State::new(&program, 0).dispatch(
                &program,
                event,
                100,
                &mut Default::default(),
                &mut SeededRandom { seed: 0 },
                &s,
            ))
        };
    let path = "passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_purple/action/09_tile.act";
    let raw = pvf.read(path)?;
    let actual = dnf_game::action::playback_document(&raw)?;
    let mut group = vec![member(2, 60)];
    // 原档两组都在 CHECK TIME 终止。第三组第零帧仍可创建物件。
    ensure!(Program::compile(&ActionDocument::parse(&raw)?).is_err());
    tile_frame(&Program::compile_for_playback(&actual)?, &Subject {
        me,
        objects: &group,
        frame: 0,
        master: Some(Key::Character(OWNER)),
        attacker: None,
        removed: None,
        hit: None,
    })?;
    // 独立验证前两组 WHICH 的距离、人数和回退。只在合成用例中移除第三组和 CHECK TIME。
    let mut doc = ActionDocument::parse(&raw)?;
    doc.triggers.truncate(2);
    for row in &mut doc.triggers {
        row.retain(|d| d.tag != "[CHECK TIME]");
    }
    Program::compile(&doc)?;
    let empty = dispatch(&doc, &group, Event::Tick)?;
    ensure!(
        empty
            .iter()
            .any(|c| matches!(c, Command::SetAction(ActionTarget::Custom(0))))
    );
    group[0].position[0] = 61;
    ensure!(dispatch(&doc, &group, Event::Tick)?.is_empty());
    group[0].position[0] = 60;
    for i in 2..10 {
        group.push(Candidate {
            key: Key::Passive(Some(OWNER), i),
            kind: Kind::Passive(9700),
            network: None,
            ..me
        });
    }
    let full = dispatch(&doc, &group, Event::Tick)?;
    ensure!(full.iter().any(|c|matches!(c,Command::Directed(o,cmd) if o.key==group[0].key&&matches!(**cmd,Command::Restore(2,true)))));
    let fallback=ActionDocument::parse(b"[TRIGGER] [WHICH] [PARTY TARGET] 2 1 [DO BEHAVIOR] [CHECKUP OBJECT] 0 [/TRIGGER] [BEHAVIOR] [RESTORE] [HP] 2 [%] [/BEHAVIOR]")?;
    let mut slots = [member(1, 10), member(0, 20), member(3, 40), member(2, 50)];
    slots[3].alive = false;
    let seats = |objects: &[Candidate]| -> Result<Vec<u8>> {
        Ok(dispatch(&fallback, objects, Event::Tick)?
            .into_iter()
            .filter_map(|c| match c {
                Command::Directed(
                    Candidate {
                        kind: Kind::Character(s),
                        ..
                    },
                    _,
                ) => Some(s),
                _ => None,
            })
            .collect())
    };
    let wrap = seats(&slots)?;
    slots[3].alive = true;
    let direct = seats(&slots)?;
    let selected=ActionDocument::parse(b"[TRIGGER] [WHICH] [ALL ENEMY] [CHECKUP] [IS OBJECT TYPE] [MONSTER] [/IS OBJECT TYPE] [IS TEAM] [MONSTER TEAM] [/IS TEAM] [GET TARGET] 1 [DISTANCE] [LOW] [/CHECKUP] [DO BEHAVIOR] [CHECKUP OBJECT] 0 [/TRIGGER] [BEHAVIOR] [DESTROY] [/BEHAVIOR]")?;
    let nearest = dispatch(
        &selected,
        &[monster(10, 7), monster(11, 4), member(0, 1)],
        Event::Tick,
    )?;
    ensure!(matches!(&nearest[..],[Command::Directed(o,_)] if o.key==Key::Summon(11)));
    let save=ActionDocument::parse(b"[TRIGGER] [FRAME] 0 0 [WHICH] [PASSIVE] [CHECKUP] [IS INDEX] 9700 [/IS INDEX] [/CHECKUP] [SAVE TARGET OBJECT] [CHECKUP OBJECT] 10 [/TRIGGER] [TRIGGER] [DO BEHAVIOR] [LOAD TARGET] 10 0 [/TRIGGER] [BEHAVIOR] [DESTROY] [/BEHAVIOR]")?;
    let p = Program::compile(&save)?;
    let mut state = State::new(&p, 0);
    let mut run = |objects: &[Candidate], event, frame, now| {
        state.dispatch(
            &p,
            event,
            now,
            &mut Default::default(),
            &mut SeededRandom { seed: 0 },
            &Subject {
                me,
                objects,
                frame,
                master: None,
                attacker: None,
                removed: None,
                hit: None,
            },
        )
    };
    run(&group, Event::Frame(0), 0, 100);
    ensure!(matches!(&run(&group, Event::Tick, 0, 100)[..],
        [Command::Directed(o, _)] if o.key == group[1].key));
    // 单独 SAVE 没有执行行为，不写 +19。留帧可重选，离开第零帧后 LOAD 才能独立检查旧目标失效。
    ensure!(matches!(&run(&group[2..], Event::Tick, 0, 120)[..],
        [Command::Directed(o, _)] if o.key == group[2].key));
    ensure!(run(&group[3..], Event::Tick, 1, 140).is_empty());
    Ok(json!({"wrap":wrap,"direct":direct,"empty":empty.len(),"full":full.len()}))
}
/// 用同一个归档里的 8082 选择两个召唤物，确认销毁的来源仍交付已发出的远程命令。
fn directed(pvf: &Archive) -> Result<Value> {
    let mut world = ObjectWorld::default();
    world.install_scene(OWNER, false, Arc::from([monster(40, 100), monster(41, 50)]));
    world.create(ObjectDefinition::load(pvf, 8082)?.into(), [0.; 3], true, 0)?;
    world.advance(1, [0; 3], true)?;
    let (_, recipient, c) = world.directed.first().expect("healbox target");
    ensure!(matches!(c, Command::Restore(20, true)));
    let key = recipient.key;
    let mut actors = ObjectWorld::default();
    actors.install_scene(OWNER, false, Arc::from([member(0, 0)]));
    actors.create(
        ObjectDefinition::load(pvf, 8333)?.into(),
        [100., 30., 0.],
        true,
        0,
    )?;
    actors.instances[0].damage(3000, true, 1)?;
    actors.advance(1, [0; 3], true)?;
    let (_, _, Command::SpawnSummon(s)) = actors.directed.first().unwrap() else {
        anyhow::bail!("missing APC")
    };
    let mut summons = Summons::default();
    summons.create_at(
        pvf,
        SummonRequest {
            owner: OWNER,
            target: s.position,
            right: s.right,
            kind: s.kind,
            index: s.index,
            level: s.level,
            limit: 0,
            duration: s.duration,
        },
        1,
        s.team,
        s.circle,
    )?;
    let pos = summons.0[0].position;
    summons.advance(2, &[])?;
    let mut mob = ObjectWorld::default();
    mob.install_scene(OWNER, false, Arc::from([member(0, 0), monster(100, 110)]));
    mob.create(
        ObjectDefinition::load(pvf, 8809)?.into(),
        [100., 30., 0.],
        true,
        0,
    )?;
    mob.advance(10000, [0; 3], true)?;
    ensure!(mob.directed.is_empty());
    mob.advance(10001, [0; 3], true)?;
    let (_, _, Command::SpawnSummon(req)) = mob.directed.first().expect("summoned MOB") else {
        anyhow::bail!("missing MOB")
    };
    summons.create_at(
        pvf,
        SummonRequest {
            owner: OWNER,
            target: req.position,
            right: req.right,
            kind: req.kind,
            index: req.index,
            level: req.level,
            limit: 0,
            duration: req.duration,
        },
        10001,
        req.team,
        req.circle,
    )?;
    ensure!(summons.0[0].waiting.is_some() && summons.0[0].circle.is_empty());
    summons.advance(10002, &[])?;
    Ok(
        json!({"mob":req.index,"heal":format!("{key:?}"),"apc":s.index,"position":pos,"left":summons.0.len()}),
    )
}
/// 使用真实 8854 的命中事件，回放 ACT 行为、所有预警、子对象和标记的离场包。
fn act_warnings(pvf: &Archive) -> Result<usize> {
    let mut a = ObjectWorld::default();
    let mut b = ObjectWorld::default();
    for (world, remote) in [(&mut a, false), (&mut b, true)] {
        world.install_scene(OWNER, remote, Arc::from([member(0, 0)]));
        world.create_stationary(
            ObjectDefinition::load(pvf, 8854)?.into(),
            [103, 80, 31],
            false,
            0,
            0,
            (0xf000, Some(5)),
        )?;
    }
    a.instances[0].hit(0)?;
    let mut total = 0;
    let mut children = 0;
    let mut particles = ParticleScene::default();
    for now in [0, 5000] {
        if now != 0 {
            a.advance(now, [0; 3], true)?;
        }
        particles.advance(pvf, &mut a, now)?;
        for msg in a.take_messages() {
            match msg.opcode {
                DO_BEHAVIOR => b.receive_behavior(&BehaviorPacket::decode_body(&msg.body)?, now)?,
                DESTROY_OBJECT => {
                    b.receive_destroy(DestroyObjectPacket::decode_body(&msg.body)?.0)?
                }
                CREATE_PASSIVE_OBJECT => {
                    if let Ok(p) = StationaryObjectPacket::<24>::decode_body(&msg.body) {
                        let mut bad = p.clone();
                        bad.data[14] ^= 1;
                        ensure!(!b.receive_act_warning(pvf, &bad, now)?);
                        ensure!(
                            b.receive_act_warning(pvf, &p, now)?,
                            "warning {total} {p:?}"
                        );
                        ensure!(!b.receive_act_warning(pvf, &p, now)?);
                        total += 1;
                    } else if let Ok(p) = WarningChild::decode(&msg.body) {
                        ensure!(b.receive_warning_child(&p, now)?);
                        ensure!(!b.receive_warning_child(&p, now)?);
                        children += 1;
                    } else {
                        let p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                        ensure!(b.receive_child(pvf, &p, now)?);
                    }
                }
                _ => anyhow::bail!("unexpected ACT warning event {msg:?}"),
            }
        }
    }
    ensure!(
        total > 0 && children == total,
        "incomplete warning {total}/{children}"
    );
    Ok(total)
}
/// 模式一的 103 字节运动模板位于 24 字节头部之后，子对象到达时才开始飞行。
fn shooting(pvf: &Archive) -> Result<Value> {
    let effect = PassiveObjectEffect {
        index: 48030,
        offset: [0; 3],
        level: 50,
        mode: 1,
        particle: String::new(),
    };
    let mut a = ObjectWorld::default();
    let mut b = ObjectWorld::default();
    a.install_scene(OWNER, false, Arc::from([member(0, 0)]));
    b.install_scene(OWNER, true, Arc::from([member(0, 0)]));
    let id = a.create_equipment(pvf, &effect, [0; 3], [140, 30, 0], false, 0)?;
    let msg = a.register_warning(id, OWNER, 0xf000)?;
    let p = StationaryObjectPacket::<127>::decode_body(&msg.body)?;
    let mut wrong = p.clone();
    wrong.data[42] ^= 1;
    ensure!(
        b.receive_equipment_warning(pvf, &wrong, &effect, 0)
            .is_err()
    );
    b.receive_equipment_warning(pvf, &p, &effect, 0)?;
    b.advance(5000, [0; 3], true)?;
    ensure!(b.instances.len() == 1);
    a.advance(5000, [0; 3], true)?;
    let events = a.take_messages();
    ensure!(events.len() == 2);
    let child = WarningChild::decode(&events[0].body)?;
    ensure!(b.receive_warning_child(&child, 5000)?);
    ensure!(!b.receive_warning_child(&child, 5000)?);
    b.receive_destroy(DestroyObjectPacket::decode_body(&events[1].body)?.0)?;
    for now in [5000, 5100] {
        a.advance(now, [0; 3], true)?;
        b.advance(now, [0; 3], true)?;
        ensure!(a.instances.len() == 1 && b.instances.len() == 1);
        ensure!(a.instances[0].position() == b.instances[0].position());
    }
    let initial = b.instances[0].position();
    let mut impact = None;
    let mut left_particles = ParticleScene::default();
    let mut right_particles = ParticleScene::default();
    for now in (5110..=7000).step_by(10) {
        b.advance(now, [0; 3], true)?;
        right_particles.advance(pvf, &mut b, now)?;
        a.advance(now, [0; 3], true)?;
        left_particles.advance(pvf, &mut a, now)?;
        let packets = a.take_messages();
        if packets.is_empty() {
            continue;
        }
        ensure!(
            packets.len() == 2
                && packets[0].opcode == CREATE_PASSIVE_OBJECT
                && packets[1].opcode == DESTROY_OBJECT
        );
        let p = StationaryObjectPacket::<0>::decode_body(&packets[0].body)?;
        ensure!(
            p.index == 48031
                && p.parameter == 15
                && p.position[2] == 0
                && p.direction == ObjectDirection::Neutral
        );
        ensure!(b.instances.len() == 1 && b.instances[0].definition.index == 48030);
        let mut forged = p.clone();
        forged.parameter = 50;
        ensure!(!b.receive_child(pvf, &forged, now)?);
        ensure!(b.receive_child(pvf, &p, now)?);
        forged = p.clone();
        forged.identity[1] = 77;
        ensure!(!b.receive_child(pvf, &forged, now)?);
        b.receive_destroy(DestroyObjectPacket::decode_body(&packets[1].body)?.0)?;
        b.advance(now, [0; 3], true)?;
        right_particles.advance(pvf, &mut b, now)?;
        ensure!(a.instances.len() == 1 && b.instances.len() == 1);
        ensure!(a.instances[0].local_identity() == b.instances[0].local_identity());
        ensure!(a.instances[0].position() == b.instances[0].position());
        ensure!(
            a.instances[0].attack.as_ref().unwrap().damage
                == b.instances[0].attack.as_ref().unwrap().damage
        );
        ensure!(b.take_messages().is_empty());
        impact = Some(now);
        break;
    }
    let now = impact.ok_or_else(|| anyhow::anyhow!("meteor never landed"))? + 5000;
    a.advance(now, [0; 3], true)?;
    b.advance(now, [0; 3], true)?;
    ensure!(a.instances.is_empty() && b.instances.is_empty());
    Ok(json!([msg.body, events[0].body, initial]))
}
/// 双端回放 46DD44、6CBEBA、4A5DD0。接收端先推进也不能自行生成子对象。
fn warning(pvf: &Archive) -> Result<Value> {
    let effect = PassiveObjectEffect {
        index: 48045,
        offset: [0; 3],
        level: 50,
        mode: 2,
        particle: String::new(),
    };
    let mut a = ObjectWorld::default();
    let mut b = ObjectWorld::default();
    a.install_scene(OWNER, false, Arc::from([member(0, 0)]));
    b.install_scene(OWNER, true, Arc::from([member(0, 0)]));
    let id = a.create_equipment(pvf, &effect, [0; 3], [140, 30, 0], true, 0)?;
    let msg = a.register_warning(id, OWNER, 0xf000)?;
    let p = StationaryObjectPacket::<24>::decode_body(&msg.body)?;
    b.receive_equipment_warning(pvf, &p, &effect, 0)?;
    ensure!(b.receive_equipment_warning(pvf, &p, &effect, 0).is_err());
    b.advance(5000, [0; 3], true)?;
    ensure!(b.instances.len() == 1 && b.instances[0].definition.index == 48012);
    a.advance(5000, [0; 3], true)?;
    let events = a.take_messages();
    ensure!(events.len() == 2, "warning events {events:?}");
    let child = WarningChild::decode(&events[0].body)?;
    ensure!(b.receive_warning_child(&child, 5000)?);
    ensure!(!b.receive_warning_child(&child, 5000)?);
    let WarningChild::Stationary(child) = child else {
        anyhow::bail!("missing stationary child")
    };
    let remove = DestroyObjectPacket::decode_body(&events[1].body)?;
    b.receive_destroy(remove.0)?;
    b.receive_destroy(remove.0)?;
    b.advance(5000, [0; 3], true)?;
    ensure!(a.instances.len() == 1 && b.instances.len() == 1);
    ensure!(b.instances[0].local_identity() == a.instances[0].local_identity());
    ensure!(b.take_messages().is_empty());
    Ok(
        json!({"act":act_warnings(pvf)?,"shooting":shooting(pvf)?,"marker":msg.body,"packet":events[0].body,"child":child.index,"position":child.position,"end":events[1].body}),
    )
}
/// 真实 8260 的动作表与 0x33、0x05、0x17 的控制端边界。
fn peer(pvf: &Archive) -> Result<Value> {
    let mut a = ObjectWorld::default();
    let mut b = ObjectWorld::default();
    for (world, remote) in [(&mut a, false), (&mut b, true)] {
        world.install_scene(OWNER, remote, Arc::from([member(0, 0)]));
        world.create_stationary(
            ObjectDefinition::load(pvf, 8260)?.into(),
            [0; 3],
            true,
            1,
            0,
            (0xf000, Some(17)),
        )?;
    }
    let mut sent = vec![];
    for now in [0, 319, 320, 400] {
        a.advance(now, [0; 3], true)?;
        b.advance(now, [0; 3], true)?;
        for m in a.take_messages() {
            sent.push(m.opcode);
            match m.opcode {
                DO_BEHAVIOR => b.receive_behavior(&BehaviorPacket::decode_body(&m.body)?, now)?,
                SET_STATE => b.receive_object_state(&SetStatePacket::decode_body(&m.body)?, now)?,
                _ => anyhow::bail!("unexpected message"),
            }
        }
        ensure!(b.take_messages().is_empty());
        ensure!(a.instances[0].animation_path() == b.instances[0].animation_path());
    }
    let state = SetStatePacket {
        network_id: 0xf000,
        object_id: 17,
        state: 2,
        arguments: vec![],
    };
    ensure!(a.receive_object_state(&state, 0).is_err());
    b.receive_object_state(&state, 400)?;
    ensure!(b.instances[0].received_state == Some(2));
    ensure!(
        b.receive_object_state(
            &SetStatePacket {
                state: 1,
                ..state.clone()
            },
            0
        )
        .is_err()
    );
    ensure!(
        b.receive_object_state(
            &SetStatePacket {
                object_id: 18,
                ..state
            },
            0
        )
        .is_err()
    );
    let id = [0xf000, 17];
    let packet = BehaviorPacket {
        source: id,
        action: [10, 0],
        trigger: 0,
        behavior: 0,
        targets: vec![id],
    };
    let msg = packet.message()?;
    ensure!(BehaviorPacket::decode_body(&msg.body)? == packet);
    for end in 0..msg.body.len() {
        ensure!(BehaviorPacket::decode_body(&msg.body[..end]).is_err())
    }
    let mut bad = packet.clone();
    bad.targets.push(id);
    ensure!(b.receive_behavior(&bad, 0).is_err());
    bad = packet.clone();
    bad.action = [10, 1];
    ensure!(b.receive_behavior(&bad, 0).is_err());
    let mut c = ObjectWorld::default();
    c.create(ObjectDefinition::load(pvf, 48033)?.into(), [0.; 3], true, 0)?;
    c.instances[0].hit(1)?;
    ensure!(c.instances[0].dead);
    let mut particles = ParticleScene::default();
    particles.advance(pvf, &mut c, 1)?;
    Ok(
        json!({"sent":sent,"message":msg.body,"kind":msg.kind,"opcode":msg.opcode,"temporary":c.instances[0].dead}),
    )
}
/// 核对字符串表发射器、地面预警、子对象参数和动画寿命。
fn classes(pvf: &Archive) -> Result<Value> {
    let mut particles = ParticleScene::default();
    let mut a = ObjectWorld::default();
    a.create(
        ObjectDefinition::load(pvf, 48052)?.into(),
        [3., 7., 0.],
        true,
        0,
    )?;
    ensure!(a.instances[0].definition.document.string_data.len() == 4);
    for now in [0, 16, 50, 100] {
        a.advance(now, [0; 3], true)?;
        particles.advance(pvf, &mut a, now)?;
    }
    let emitted = particles.particles.len();
    a.advance(5000, [0; 3], true)?;
    ensure!(a.instances.is_empty());
    let mut particles = ParticleScene::default();
    let mut b = ObjectWorld::default();
    b.create(
        ObjectDefinition::load(pvf, 8854)?.into(),
        [103., 80., 31.],
        false,
        0,
    )?;
    b.instances[0].hit(0)?;
    particles.advance(pvf, &mut b, 0)?;
    let marker = b
        .instances
        .iter()
        .find(|o| o.definition.index == 48012)
        .expect("warning mark");
    let speed = marker.animation.as_ref().unwrap().speed_percent;
    let position = marker.position();
    b.advance(5000, [0; 3], true)?;
    let stone = b
        .instances
        .iter()
        .find(|o| o.definition.index == 8856)
        .expect("falling stone")
        .position();
    let mut c = ObjectWorld::default();
    c.create_stationary(
        ObjectDefinition::load(pvf, 48049)?.into(),
        [0, 0, 400],
        false,
        2,
        0,
        (0xf000, None),
    )?;
    c.advance(50, [0; 3], true)?;
    let next = c.take_messages();
    ensure!(next.len() == 1);
    let packet = StationaryObjectPacket::<0>::decode_body(&next[0].body)?;
    ensure!(packet.owner == Some([0xf000, 1]));
    let mut remote = ObjectWorld::default();
    remote.install_scene(OWNER, true, Arc::from([member(0, 0)]));
    remote.create_stationary(
        ObjectDefinition::load(pvf, 48049)?.into(),
        [0, 0, 400],
        false,
        2,
        0,
        (0xf000, Some(1)),
    )?;
    remote.advance(50, [0; 3], true)?;
    ensure!(remote.instances.len() == 1);
    ensure!(!remote.receive_child(
        pvf,
        &StationaryObjectPacket {
            parameter: 2,
            ..packet.clone()
        },
        50
    )?);
    ensure!(remote.receive_child(pvf, &packet, 50)?);
    ensure!(!remote.receive_child(pvf, &packet, 50)?);
    ensure!(remote.instances[1].local_identity() == c.instances[1].local_identity());
    let snow = c
        .instances
        .iter()
        .map(|o| (o.level, o.position()[2]))
        .collect::<Vec<_>>();
    c.advance(50, [0; 3], true)?;
    ensure!(c.instances.iter().filter(|o| o.level == 1).count() == 1);
    Ok(
        json!({"attachment":attachment(pvf)?,"rolling":rolling(pvf)?,"vine":vine(pvf)?,"land":land(pvf)?,"derived":derived(pvf)?,"gas":gas(pvf)?,"thunder":thunder(pvf)?,"emitted":emitted,"speed":speed,"marker":position,"stone":stone,"snow":snow}),
    )
}
/// 8229 保存 8238，落地后由 8238 自己执行行为 1；8854 普通落地分支先产生 ACT 请求。
fn cross(pvf: &Archive) -> Result<Value> {
    let mut world = ObjectWorld::default();
    world.install_scene(OWNER, false, Arc::from([member(0, 0), member(1, 100)]));
    for index in [8238, 8229] {
        world.create_stationary(
            ObjectDefinition::load(pvf, index)?.into(),
            [5, 6, 0],
            true,
            1,
            0,
            (0xf000, None),
        )?;
    }
    world.advance(1, [0; 3], true)?;
    let first = world.take_messages();
    let sent = first
        .iter()
        .filter(|m| m.kind == 2 && m.opcode == DO_BEHAVIOR)
        .map(|m| BehaviorPacket::decode_body(&m.body))
        .collect::<Result<Vec<_>>>()?;
    ensure!(sent.len() == 1, "SEND {:?} packets {first:?}", sent.len());
    world.advance(2, [0; 3], true)?;
    let state = world.instances[0].received_state;
    ensure!(
        world.instances[0]
            .attack
            .as_ref()
            .is_some_and(|a| !a.attack_friend)
    );
    let mut mirror = ObjectWorld::default();
    mirror.install_scene(OWNER, true, Arc::from([member(0, 0), member(1, 100)]));
    for (index, id) in [(8238, 1), (8229, 2)] {
        mirror.create_stationary(
            ObjectDefinition::load(pvf, index)?.into(),
            [5, 6, 0],
            true,
            1,
            0,
            (0xf000, Some(id)),
        )?;
    }
    for message in first.into_iter().chain(world.take_messages()) {
        match message.opcode {
            DO_BEHAVIOR => {
                mirror.receive_behavior(&BehaviorPacket::decode_body(&message.body)?, 2)?
            }
            SET_STATE => {
                mirror.receive_object_state(&SetStatePacket::decode_body(&message.body)?, 2)?
            }
            DESTROY_OBJECT => {
                mirror.receive_destroy(DestroyObjectPacket::decode_body(&message.body)?.0)?
            }
            _ => anyhow::bail!("unexpected message {message:?}"),
        }
    }
    ensure!(mirror.instances[0].received_state == state && mirror.take_messages().is_empty());
    ensure!(mirror.instances[0].take_append_hits().is_empty());
    let mut packet = HitPacket {
        attacker: sent[0].source,
        target: OWNER,
        contact_x_bits: 10f32.to_bits(),
        contact_remaining: [11, 6, 0, 0, 0],
        stuck: false,
        random_seed: 0,
    };
    ensure!(!mirror.instances[0].accept_append_hit(&packet));
    packet.contact_remaining[1] = 5;
    ensure!(mirror.instances[0].accept_append_hit(&packet));
    ensure!(!mirror.instances[0].accept_append_hit(&packet));
    packet.target = member(1, 100).network.unwrap();
    ensure!(mirror.instances[0].accept_append_hit(&packet));
    let hits = world.instances[0]
        .take_append_hits()
        .into_iter()
        .map(|(id, b)| (id, b.origin, b.size))
        .collect::<Vec<_>>();
    ensure!(world.instances[0].take_append_hits().is_empty());
    let mut a = ObjectWorld::default();
    let mut b = ObjectWorld::default();
    for (w, remote) in [(&mut a, false), (&mut b, true)] {
        w.install_scene(OWNER, remote, Arc::from([member(0, 0)]));
        w.create_stationary(
            ObjectDefinition::load(pvf, 8854)?.into(),
            [25, 26, 3],
            true,
            4,
            0,
            (0xf000, Some(5)),
        )?;
    }
    let mut particles = ParticleScene::default();
    particles.advance(pvf, &mut a, 0)?;
    let messages = a.take_messages();
    let mut child = None;
    for msg in messages {
        match msg.opcode {
            DO_BEHAVIOR => b.receive_behavior(&BehaviorPacket::decode_body(&msg.body)?, 0)?,
            DESTROY_OBJECT => b.receive_destroy(DestroyObjectPacket::decode_body(&msg.body)?.0)?,
            CREATE_PASSIVE_OBJECT => {
                let packet = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                ensure!(b.receive_child(pvf, &packet, 0)?);
                ensure!(!b.receive_child(pvf, &packet, 0)?);
                child = Some((packet.index, packet.position));
            }
            _ => anyhow::bail!("unhandled object message"),
        }
    }
    ensure!(b.take_messages().is_empty() && child.is_some());
    Ok(
        json!({"hits":hits,"source":sent[0].source,"targets":sent[0].targets,"trigger":sent[0].trigger,"behavior":sent[0].behavior,"state":state,"child":child}),
    )
}
#[path = "object_lifecycle/compiler.rs"]
mod compiler;
#[path = "object_lifecycle/effects.rs"]
mod effects;
#[path = "object_lifecycle/receiver.rs"]
mod receiver;
#[path = "object_lifecycle/room.rs"]
mod room;
/// 输出由独立的 Python 校验器解析，验证双方共用的实际字节序。
fn main() -> Result<()> {
    let pvf = Archive::open("dnf-client/Script.pvf", &KeyMaterial::default())?;
    let a = selectors(&pvf)?;
    let b = directed(&pvf)?;
    let c = warning(&pvf)?;
    let d = peer(&pvf)?;
    let e = classes(&pvf)?;
    let f = cross(&pvf)?;
    let g = effects::probe(&pvf)?;
    let room = room::probe(&pvf)?;
    println!(
        "{}",
        json!({"selectors":a,"directed":b,"warning":c,"peer":d,"classes":e,"cross":f,"effects":g,"room":room,"receiver":receiver::probe(&pvf)?,"compiler":compiler::probe(&pvf)?})
    );
    Ok(())
}

/// 直接从 PVF 取各个构造方式，记录当前攻击和脱离主体继续播放的地震。
fn thunder(pvf: &Archive) -> Result<Value> {
    use dnf_game::passive_object::CameraShake;
    let mut results = Vec::new();
    for (index, level) in [
        (30070, 1),
        (30070, 20),
        (30070, 40),
        (30070, 50),
        (48059, 20),
        (23019, 20),
        (48056, 20),
        (48070, 20),
        (48060, 20),
    ] {
        let mut world = ObjectWorld::default();
        let def = ObjectDefinition::load(pvf, index)?;
        let saved = def.attack.clone().unwrap_or_default();
        world.create_stationary(def.into(), [15, 30, 10], true, level, 0, (0xf000, None))?;
        let a = world.instances[0].attack.as_ref().unwrap();
        let numbers = json!([
            a.damage,
            a.damage_bonus,
            a.active_status[0].probability,
            a.active_status[0].level
        ]);
        let initial = json!([
            saved.damage,
            saved.damage_bonus,
            saved.active_status[0].probability,
            saved.active_status[0].level
        ]);
        let mut shakes = 0;
        let mut sounds = Vec::new();
        let mut camera = CameraShake::default();
        let mut quake = None;
        for now in [0, 25, 50, 75, 100, 150, 200, 300, 500, 1000, 5000] {
            world.advance(now, [0; 3], true)?;
            for (_, _, _, command) in &world.outputs {
                match command {
                    Command::Shake([2, 150]) => {
                        shakes += 1;
                    }
                    Command::Sound(tag) => sounds.push(tag.clone()),
                    _ => {}
                }
            }
            camera.consume(&mut world.outputs, now);
            world.outputs.clear();
            camera.advance(now);
            ensure!(camera.offset.iter().all(|v| (-2..=2).contains(v)));
            if let Some(e) = world.effects.first() {
                ensure!(
                    world.effects.len() == 1
                        && e.path == "passiveobject/common/animation/earthquake.ani"
                );
                quake = Some(e.position);
            }
        }
        ensure!(camera.offset == [0; 2] && world.effects.is_empty() && world.instances.is_empty());
        results.push(json!({"index":index,"level":level,"initial":initial,"numbers":numbers,"shakes":shakes,"sounds":sounds,"quake":quake}));
    }
    Ok(json!(results))
}

/// 原气体工厂中的八个登记号。发射结束后，气体对象先离场，余下粒子自然消失。
fn gas(pvf: &Archive) -> Result<Value> {
    let mut rows = vec![];
    for index in [48003, 48019, 48020, 48021, 48022, 48023, 48025, 48058] {
        let mut world = ObjectWorld::default();
        let mut particles = ParticleScene::default();
        world.install_scene(OWNER, false, Arc::from([member(0, 0)]));
        world.create_stationary(
            ObjectDefinition::load(pvf, index)?.into(),
            [0; 3],
            true,
            5,
            0,
            (0xf000, None),
        )?;
        let slot = world.instances[0].attack.as_ref().unwrap().active_status[0].clone();
        let (mut sounds, mut stops, mut peak) = (0, 0, 0);
        for now in (0..=10000).step_by(25) {
            world.advance(now, [0; 3], true)?;
            particles.advance(pvf, &mut world, now)?;
            peak = peak.max(particles.particles.len());
            for (_, _, _, cmd) in world.outputs.drain(..) {
                match cmd {
                    Command::Sound(name) if name == "CLOUD_KILL_LOOP" => sounds += 1,
                    Command::StopSound => stops += 1,
                    _ => {}
                }
            }
        }
        ensure!(
            world.instances.is_empty()
                && particles.particles.is_empty()
                && sounds == 1
                && stops == 1
                && peak > 0,
            "gas {index} {sounds}/{stops}/{peak}"
        );
        rows.push(json!([index, slot]));
    }
    Ok(json!(rows))
}

/// 缓存缺少附层时，主体时钟仍按三个原始帧推进，在末帧结束时按声明回收。
fn attachment(pvf: &Archive) -> Result<Value> {
    let mut world = ObjectWorld::default();
    world.create_stationary(
        ObjectDefinition::load(pvf, 48073)?.into(),
        [0; 3],
        true,
        0,
        0,
        (0xf000, None),
    )?;
    let mut frames = vec![];
    for now in [0, 139, 140, 209, 210, 279, 280] {
        world.advance(now, [0; 3], true)?;
        if let Some(o) = world.instances.first() {
            ensure!(
                o.attack.is_some()
                    && o.attached.is_empty()
                    && o.definition.missing_effects.len() == 1
            );
            frames.push(o.animation.as_ref().and_then(|a| a.frame));
        } else {
            frames.push(None);
        }
    }
    let messages = world.take_messages();
    ensure!(messages.len() == 1 && messages[0].opcode == DESTROY_OBJECT);
    Ok(json!(frames))
}

/// 33656 的装备 PTL 从高处抛出，落地后只允许一个控制端把首个角度清零并重新开始计时。
fn rolling(pvf: &Archive) -> Result<Value> {
    let effect = PassiveObjectEffect {
        index: 30065,
        offset: [70, 0, 70],
        level: 30,
        mode: 0,
        particle: "Redrock.ptl".into(),
    };
    let mut a = ObjectWorld::default();
    let mut b = ObjectWorld::default();
    a.install_scene(OWNER, false, Arc::from([member(0, 0)]));
    b.install_scene(OWNER, true, Arc::from([member(0, 0)]));
    a.create_equipment_particle(pvf, &effect, [0, 28, 0], true, 0, Some((OWNER, 0xf001)))?;
    let p = PassiveObjectPacket::<ParticleMovement>::decode_particle(&a.take_messages()[0].body)?;
    ensure!(b.receive_equipment_particle(pvf, &p, &effect, 0)?);
    let mut out = None;
    let mut stops = 0;
    let mut hit_effects = 0;
    for now in (0..=2200).step_by(20) {
        a.advance(now, [0; 3], true)?;
        b.advance(now, [0; 3], true)?;
        for msg in a.take_messages() {
            match msg.opcode {
                SET_PARTICLE => {
                    ensure!(out.is_none() && msg.kind == 2);
                    let p = SetParticlePacket::decode_body(&msg.body)?;
                    ensure!(
                        SetParticlePacket::decode_body(&msg.body[..msg.body.len() - 1]).is_err()
                    );
                    let mut invalid = p.clone();
                    invalid.motion.as_mut().unwrap().0[72] = 1;
                    ensure!(!b.receive_particle_change(&invalid, now)?);
                    ensure!(
                        b.receive_particle_change(&p, now)?
                            && !b.receive_particle_change(&p, now)?
                    );
                    out = Some(json!([now, a.instances[0].position(), msg.body]));
                    a.instances[0].hit(now)?;
                    a.instances[0].hit(now)?;
                }
                DESTROY_OBJECT => {
                    b.receive_destroy(DestroyObjectPacket::decode_body(&msg.body)?.0)?
                }
                _ => anyhow::bail!("unexpected red rock message"),
            }
        }
        if let Some(local) = a.instances.first() {
            let remote = &b.instances[0];
            ensure!(local.position() == remote.position());
        }
        for (_, _, _, cmd) in a.outputs.drain(..) {
            match cmd {
                Command::StopSound => stops += 1,
                Command::Particle(_, _) => hit_effects += 1,
                _ => {}
            }
        }
    }
    ensure!(a.instances.is_empty() && b.instances.is_empty() && b.take_messages().is_empty());
    let lamp = PassiveObjectEffect {
        index: 23008,
        offset: [120, 0, 90],
        level: 40,
        mode: 0,
        particle: "Straight.ptl".into(),
    };
    a.create_equipment(pvf, &lamp, [0; 3], [0; 3], true, 2300)?;
    a.advance(2300, [0; 3], true)?;
    let obj = &a.instances[0];
    Ok(json!([
        out,
        stops,
        hit_effects,
        obj.animation_path(),
        obj.attached[0].path,
        obj.attached[0].layer
    ]))
}

/// 同一份藤蔓分别留空和命中，逐次检查释放动作和异常槽的来源。
fn vine(pvf: &Archive) -> Result<Value> {
    use dnf_game::{
        character::{active_status::ActiveStatus, state::CharacterState},
        jobs::player::PlayerCharacter,
    };
    let mut w = ObjectWorld::default();
    w.install_scene(OWNER, false, Arc::from([member(0, 0), member(1, 0)]));
    let mut r = PlayerCharacter::load_job(pvf, 0, [0.; 3], 0, 0, 1, 0)?.runtime;
    r.network_identity = member(1, 0).network;
    let hold = ActiveStatus::Hold;
    for _ in 0..2 {
        w.create_stationary(
            ObjectDefinition::load(pvf, 1030)?.into(),
            [0; 3],
            true,
            0,
            0,
            (0xf000, None),
        )?;
    }
    r.action.state = CharacterState::Jump;
    w.instances[0].bind_vine(&mut r)?;
    ensure!(!r.has_active_status(hold));
    r.action.state = CharacterState::Standing;
    r.physics.axes[2].position = 8.;
    w.instances[0].bind_vine(&mut r)?;
    ensure!(!r.has_active_status(hold));
    r.physics.axes[2].position = 0.;
    w.instances[0].bind_vine(&mut r)?;
    w.instances[0].bind_vine(&mut r)?;
    let held = &r.resources.statuses.get(hold).instances[0];
    let data = json!([held.level, held.duration, held.source.identity]);
    w.advance(1600, [0; 3], true)?;
    let paths: Vec<_> = w
        .instances
        .iter()
        .map(|o| o.animation_path().to_owned())
        .collect();
    w.advance(2000, [0; 3], true)?;
    ensure!(w.instances.len() == 1);
    let mut bindings = vec![];
    r.remove_active_status(hold, false)?;
    w.collect_vine_bindings(&mut bindings);
    ensure!(bindings.len() == 1);
    bindings[0].apply(&mut r)?;
    ensure!(r.has_active_status(hold));
    w.advance(6600, [0; 3], true)?;
    w.advance(7000, [0; 3], true)?;
    bindings.clear();
    w.collect_vine_bindings(&mut bindings);
    ensure!(w.instances.is_empty() && bindings.len() == 1);
    bindings[0].apply(&mut r)?;
    ensure!(!r.has_active_status(hold));

    w.create_stationary(
        ObjectDefinition::load(pvf, 21026)?.into(),
        [5, 7, 0],
        false,
        153,
        7000,
        (0xf000, None),
    )?;
    w.advance(7000, [0; 3], true)?;
    let effect = &w.effects[0];
    let mount = json!([
        w.instances[0].attack.as_ref().unwrap().damage,
        effect.path,
        effect.position,
        effect.right
    ]);
    w.instances[0].hit(7000)?;
    w.advance(7240, [0; 3], true)?;
    ensure!(w.instances.is_empty() && w.effects.is_empty());
    let sounds: Vec<_> = w
        .outputs
        .iter()
        .filter_map(|(_, _, _, cmd)| {
            if let Command::Sound(s) = cmd {
                Some(s)
            } else {
                None
            }
        })
        .collect();
    Ok(json!([data, paths, mount, sounds]))
}

/// 蛛网在地面切换动作。骷髅炸弹必须先从本端移除才能创建爆炸，另一端不得提前创建。
fn land(pvf: &Archive) -> Result<Value> {
    let mut web = ObjectWorld::default();
    web.create(
        ObjectDefinition::load(pvf, 30016)?.into(),
        [20., 30., 1.],
        false,
        0,
    )?;
    web.advance(20, [0; 3], true)?;
    let initial = web.instances[0].piercing_power;
    web.instances[0].motion.position[2] = 0.;
    web.advance(50, [0; 3], true)?;
    let power = web.instances[0].piercing_power;
    let landed = web.instances[0].animation_path().to_owned();
    web.advance(399, [0; 3], true)?;
    ensure!(web.instances.len() == 1);
    web.advance(400, [0; 3], true)?;
    ensure!(web.instances.is_empty());

    let mut a = ObjectWorld::default();
    let mut b = ObjectWorld::default();
    let bomb = Arc::new(ObjectDefinition::load(pvf, 48079)?);
    for (world, remote) in [(&mut a, false), (&mut b, true)] {
        world.install_scene(OWNER, remote, Arc::from([member(0, 0)]));
        world.create_stationary(bomb.clone(), [15, 19, 0], false, 3, 0, (0xf000, Some(12)))?;
        world.advance(3000, [0; 3], true)?;
        ensure!(world.instances[0].action_color().is_none());
        world.advance(3350, [0; 3], true)?;
    }
    let tint = b.instances[0].action_color();
    a.advance(3700, [0; 3], true)?;
    b.advance(3700, [0; 3], true)?;
    let messages = a.take_messages();
    ensure!(messages.len() == 2);
    let id = DestroyObjectPacket::decode_body(&messages[0].body)?.0;
    let child = StationaryObjectPacket::<0>::decode_body(&messages[1].body)?;
    ensure!(!b.awaits_child(&child));
    b.receive_destroy(id)?;
    b.receive_destroy(id)?;
    let mut wrong = child.clone();
    wrong.position[0] += 1;
    ensure!(!b.awaits_child(&wrong));
    ensure!(b.receive_child(pvf, &child, 3700)?);
    ensure!(!b.awaits_child(&child));
    let mut particle = ParticleScene::default();
    let layers: Vec<_> = a.instances[0].attached.iter().map(|v| v.layer).collect();
    let mut peak = 0;
    for now in (3700..=6000).step_by(20) {
        a.advance(now, [0; 3], true)?;
        b.advance(now, [0; 3], true)?;
        particle.advance(pvf, &mut a, now)?;
        peak = peak.max(particle.particles.len());
    }
    ensure!(a.instances.is_empty() && b.instances.is_empty() && b.take_messages().is_empty());
    Ok(json!([
        initial,
        power,
        landed,
        tint,
        child.index,
        child.owner,
        child.position,
        layers,
        peak
    ]))
}

/// 装备引用的不同派生类分别检查初始化、挂接、首帧后的回调和结束条件。
fn derived(pvf: &Archive) -> Result<Value> {
    let mut out = Vec::new();
    for index in [48051, 30039, 30059, 48055, 48062, 30029] {
        let mut world = ObjectWorld::default();
        let z = if index == 30029 { 300 } else { 0 };
        world.create_stationary(
            ObjectDefinition::load(pvf, index)?.into(),
            [20, 30, z],
            true,
            2,
            0,
            (0xf000, None),
        )?;
        let object = &world.instances[0];
        let layers: Vec<_> = object.attached.iter().map(|a| a.layer).collect();
        let bonus = object.attack.as_ref().map(|a| a.damage_bonus);
        let mut sounds = vec![];
        let mut shakes = vec![];
        let mut lowest = z;
        let mut retired = None;
        // IceNiddleGroup.ani 的倒数第二帧单独持续 5000 毫秒。
        for now in (0..=7000).step_by(16) {
            world.advance(now, [0; 3], true)?;
            for (_, _, _, cmd) in world.outputs.drain(..) {
                match cmd {
                    Command::Sound(name) => sounds.push(name),
                    Command::Shake(args) => shakes.push(args),
                    _ => {}
                }
            }
            if let Some(obj) = world.instances.first() {
                lowest = lowest.min(obj.position()[2]);
            } else {
                retired = Some(now);
                break;
            }
        }
        out.push(json!([
            index,
            layers,
            bonus,
            sounds,
            shakes,
            world.instances.len(),
            lowest,
            retired
        ]));
    }
    Ok(json!(out))
}
