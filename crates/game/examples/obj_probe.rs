//! 本机 50325 OBJ 的场景、追踪、时钟和销毁回放。仅更换内存中的测试参数。
use anyhow::Result;
use dnf_game::{
    action::{Candidate, Command, Key, Kind},
    passive_object::{ObjectDefinition, ObjectWorld, visibility::ObjectScene},
};
use dnf_pvf::{Archive, KeyMaterial, passive_object::PassiveObjectDocument};
use serde_json::{Value, json};
use std::sync::Arc;

/// 建立互不共享运动和触发器的房间，在每次采样前为其安装同一份活动对象快照。
fn scene(target: [i32; 3]) -> Arc<[Candidate]> {
    let actor = Candidate {
        key: Key::Character([0x111, 1]),
        network: Some([0x111, 1]),
        kind: Kind::Character(0),
        team: Some(0),
        position: [0; 3],
        right: true,
        level: 1,
        hp: Some(1),
        max: Some(1),
        mp: None,
        alive: true,
        confused: false,
        master: None,
        ai_target: None,
        velocity: None,
        attack: None,
    };
    let monster = Candidate {
        key: Key::Monster([0, 2]),
        network: Some([0, 2]),
        kind: Kind::Monster(62110),
        position: target,
        team: Some(100),
        ..actor
    };
    vec![
        actor,
        Candidate {
            key: Key::Monster([0, 3]),
            network: Some([0, 3]),
            team: Some(200),
            kind: Kind::Monster(1),
            ..actor
        },
        monster,
    ]
    .into()
}

/// 8085 的原始速度、角度和动画，分别检查控制端、受控端、离场及不限制角速度分支。
fn trace(a: &Archive, remote: bool, turn: f32, tolerance: f32, time: i32, x: i32) -> Result<Value> {
    let mut d = ObjectDefinition::load(a, 8085)?;
    assert_eq!(d.document.team, Some(100));
    let h = d.document.homing.as_mut().unwrap();
    h.max_rotation = Some(turn);
    h.diff_rotation = Some(tolerance);
    h.time = Some(time);
    let mut world = ObjectWorld::default();
    let owner = [0x111, 1];
    world.install_scene(owner, remote, scene([x, 100, 0]));
    world.create_stationary(d.into(), [0; 3], true, 1, 0, (0xf001, Some(7)))?;
    let mut states = vec![];
    for now in [0, 100, 200, 201, 250, 301] {
        let room = match now {
            301 => Arc::from([]),
            200.. => scene([300, -100, 0]),
            _ => scene([x, 100, 0]),
        };
        world.install_scene(owner, remote, room);
        world.advance(now, [0; 3], true)?;
        let o = &world.instances[0];
        states.push(json!([
            now,
            o.position(),
            o.motion.velocity,
            o.animation.as_ref().unwrap().rotation,
            o.homing
        ]));
    }
    Ok(json!([states, world.take_messages().len()]))
}

/// 30508 同时声明命中和普通销毁生成表。先命中两次再回收不能叠加两表。
fn children(a: &Archive, hit: bool) -> Result<Value> {
    let mut world = ObjectWorld::default();
    world.create(
        ObjectDefinition::load(a, 30508)?.into(),
        [3., 4., 5.],
        false,
        0,
    )?;
    let o = &mut world.instances[0];
    if hit {
        o.hit(0)?;
        o.hit(0)?;
    }
    let live = !o.dead;
    o.destroy()?;
    world.advance(1, [0; 3], true)?;
    let spawns = world
        .outputs
        .iter()
        .filter_map(|(_, _, _, cmd)| match cmd {
            Command::Create(c) => Some((c.index, c.position)),
            _ => None,
        })
        .collect::<Vec<_>>();
    Ok(json!([live, spawns]))
}

/// 30508 在两端各回放两次命中，只有控制端发出一份创建，接收端按原主人验收并拒绝重放。
fn peer_child(a: &Archive) -> Result<Value> {
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, StationaryObjectPacket};
    let mut local = ObjectWorld::default();
    let mut remote = ObjectWorld::default();
    let owner = [0x111, 1];
    for (world, receiver) in [(&mut local, false), (&mut remote, true)] {
        world.install_scene(owner, receiver, scene([40, 100, 0]));
        world.create_stationary(
            ObjectDefinition::load(a, 30508)?.into(),
            [3, 4, 5],
            false,
            1,
            0,
            (0xf001, Some(7)),
        )?;
        world.instances[0].hit(0)?;
        world.instances[0].hit(0)?;
        world.advance(0, [0; 3], true)?;
    }
    dnf_game::particle_scene::ParticleScene::default().advance(a, &mut local, 0)?;
    let mut received = vec![];
    for message in local
        .take_messages()
        .into_iter()
        .filter(|m| m.opcode == CREATE_PASSIVE_OBJECT)
    {
        let packet = StationaryObjectPacket::<0>::decode_body(&message.body)?;
        received.push((
            packet.index,
            packet.owner,
            packet.position,
            remote.awaits_child(&packet),
            remote.receive_child(a, &packet, 0)?,
            remote.receive_child(a, &packet, 0)?,
        ));
    }
    Ok(json!([received, remote.take_messages().len()]))
}

/// 真实双粒子声明的两条延迟分别跨过边界，来源对象不受其父坐标影响。
fn particles(a: &Archive) -> Result<Value> {
    let path = "passiveobject/actionobject/monster/dimensiongate/bakal/bakal/b_br.obj";
    let doc = PassiveObjectDocument::parse_for_playback(&a.read(path)?)?;
    let mut world = ObjectWorld::default();
    let def = ObjectDefinition::from_document(a, 0, path.into(), doc)?;
    world.create(def.into(), [10., 20., 30.], false, 0)?;
    let mut result = vec![];
    for now in [400, 401, 500, 501, 502] {
        world.advance(now, [110, 120, 130], true)?;
        let offsets = world
            .outputs
            .drain(..)
            .filter_map(|(_, _, _, c)| match c {
                Command::FollowingParticle(path, offset) => Some((path, offset)),
                _ => None,
            })
            .collect::<Vec<_>>();
        result.push(json!([world.instances[0].position(), offsets]));
    }
    Ok(json!(result))
}

/// 从真实 MAP 选取一个机关行，使用原坐标、无父对象的地图和靠近机关的角色推进 ACT。
fn trap(a: &Archive, path: &str, index: u32) -> Result<Value> {
    let map = dnf_pvf::town::Map::parse(&a.read(path)?)?;
    let row = map
        .passive_objects
        .iter()
        .find(|r| r[0] == index as i32)
        .unwrap();
    let point = [row[1], row[2], row[3]];
    let mut actor = scene(point)[0];
    actor.position = point;
    let mut world = ObjectWorld::default();
    world.install_map_scene(Arc::from([actor]));
    let d = ObjectDefinition::load(a, index)?;
    assert!(d.document.trap);
    world.create(d.into(), point.map(|v| v as f32), true, 0)?;
    let mut states = vec![];
    for ms in [4999, 5000, 5001, 7601, 10000, 10001, 10002] {
        world.advance(ms, [0; 3], true)?;
        let summons = world
            .directed
            .drain(..)
            .filter_map(|(_, _, cmd)| match cmd {
                Command::SpawnSummon(s) => Some((s.index, s.position, s.team)),
                _ => None,
            })
            .collect::<Vec<_>>();
        let children = world
            .outputs
            .drain(..)
            .filter_map(|(_, _, _, cmd)| match cmd {
                Command::Create(c) => Some((c.index, c.position)),
                _ => None,
            })
            .collect::<Vec<_>>();
        states.push(json!([
            world
                .instances
                .iter()
                .map(|o| o.animation_path())
                .collect::<Vec<_>>(),
            summons,
            children
        ]));
    }
    Ok(json!([point, states]))
}

/// 控制端和副本用相同的 MAP 行，检查负生命、重复通知、缺字段及换房主。
fn damage_state(a: &Archive) -> Result<Vec<i32>> {
    use dnf_protocol::peer::{MAP_OBJECT_NETWORK, SET_STATE, SetStatePacket};
    let (path, mut doc) = PassiveObjectDocument::load(a, 5000)?;
    doc.hp_max = Some(28);
    doc.hp_destroy = false;
    let d = Arc::new(ObjectDefinition::from_document(a, 5000, path, doc)?);
    // 旧实现曾把独立标签和未识别的销毁条件同时当作父对象存活检查。
    let mut standalone = ObjectWorld::default();
    let mut raw = ObjectDefinition::load(a, 5000)?;
    raw.document.hp_max = Some(28);
    raw.document.die_with_parent = true;
    raw.document.following_immortal = true;
    raw.document.destroy.condition = "[parent dead]".into();
    standalone.create(raw.into(), [0.; 3], true, 0)?;
    standalone.instances[0].damage(1, true, 0)?;
    standalone.advance(1, [0; 3], false)?;
    assert_eq!(standalone.instances[0].hp, Some(27));
    let mut host = ObjectWorld::default();
    let mut replica = ObjectWorld::default();
    for (w, remote) in [(&mut host, false), (&mut replica, true)] {
        w.install_map_control(Arc::from([]), remote);
        w.create_stationary(d.clone(), [0; 3], true, 0, 0, (MAP_OBJECT_NETWORK, Some(7)))?;
        w.take_messages();
    }
    host.instances[0].damage_contact(None, 35, false, [60, 23, 42], true, 1)?;
    assert_eq!(host.instances[0].hp, Some(28));
    host.instances[0].damage_contact(None, 35, false, [60, 23, 42], false, 2)?;
    let msg = host
        .take_messages()
        .into_iter()
        .find(|m| m.opcode == SET_STATE)
        .unwrap();
    let packet = SetStatePacket::decode_body(&msg.body)?;
    let mut bad = packet.clone();
    bad.arguments.pop();
    assert!(replica.receive_object_state(&bad, 2).is_err());
    assert_eq!(replica.instances[0].hp, Some(28));
    for _ in 0..2 {
        replica.receive_object_state(&packet, 2)?;
    }
    assert_eq!(replica.instances[0].hp, Some(-7));
    for world in [&mut host, &mut replica] {
        let numbers = world.take_damage_numbers([0x111, 1]).collect::<Vec<_>>();
        assert_eq!(numbers.len(), 1);
        assert_eq!(numbers[0].position, [60, 1, 42]);
        assert_eq!((numbers[0].value, numbers[0].flags), (35, 0));
        assert_eq!(world.take_damage_numbers([0x111, 1]).count(), 0);
    }
    let mut heal = packet.clone();
    heal.arguments = vec![12, 5, 22, 33, 44, 0x111, 1];
    replica.receive_object_state(&heal, 3)?;
    assert_eq!(
        replica
            .take_damage_numbers([0x111, 1])
            .next()
            .unwrap()
            .flags,
        4
    );
    let mut hit = heal;
    hit.arguments[1] = 1;
    replica.receive_object_state(&hit, 4)?;
    assert_eq!(
        replica
            .take_damage_numbers([0x111, 1])
            .next()
            .unwrap()
            .flags,
        1
    );
    assert!(replica.take_messages().is_empty());
    replica.install_map_control(Arc::from([]), false);
    assert!(replica.receive_object_state(&packet, 3).is_err());
    Ok(packet.arguments)
}

/// 用同一模板创建两份对象，只有第一份消费派生类追加数据。
fn derived_data(a: &Archive) -> Result<Value> {
    let mut out = vec![];
    for (index, data) in [
        (23012, vec![100, 0, 220, 5, 60, 0, 0, 0]),
        (21025, vec![17, 1, 7, 0, 125, 0]),
        (23016, vec![75, 0, 246, 255]),
    ] {
        let mut world = ObjectWorld::default();
        let d = Arc::new(ObjectDefinition::load(a, index)?);
        for _ in 0..2 {
            world.create(d.clone(), [0.; 3], true, 0)?;
        }
        let first = &mut world.instances[0];
        assert!(first.apply_creation_data(&data[..1]).is_err());
        first.apply_creation_data(&data)?;
        let scale = first.body_scale();
        let excluded = first.excludes_target([0x111, 7]);
        let attack = first.attack.as_ref().map(|a| (a.damage, a.damage_bonus));
        assert_eq!(world.instances[1].body_scale(), 1.);
        let mut resets = vec![];
        if index == 23012 {
            for now in [0, 99, 100, 199, 200, 450, 451] {
                world.instances[0].history.objects.insert(123);
                world.advance(now, [0; 3], true)?;
                resets.push(world.instances[0].history.objects.is_empty());
            }
        }
        out.push(json!([index, scale, excluded, attack, resets]));
    }
    Ok(json!(out))
}

/// 对照 6B8C7C 后四种不同长度的尾部，截断时不得改写已装入的 ATK。
fn explosion_data(a: &Archive) -> Result<Value> {
    let def = Arc::new(ObjectDefinition::load(a, 23016)?);
    let mut out = vec![];
    use dnf_game::character::active_status::ActiveStatus::{Burn, Curse, Poison};
    for kind in [Some(Burn), Some(Curse), Some(Poison), None] {
        let status = kind.map_or(dnf_pvf::active_status::NONE as u8, |s| s as u8);
        let mut world = ObjectWorld::default();
        world.create(def.clone(), [0.; 3], true, 0)?;
        let obj = &mut world.instances[0];
        let atk = obj.attack.get_or_insert_with(Default::default);
        atk.stuck = 5.;
        atk.active_status[0] = Default::default();
        let mut bytes = vec![75, 0, 246, 255, status];
        bytes.extend(25.5f32.to_le_bytes());
        bytes.extend(3.75f32.to_le_bytes());
        if kind.is_some() {
            bytes.extend(2000i32.to_le_bytes());
            bytes.extend(77i32.to_le_bytes());
            if kind == Some(Burn) {
                bytes.extend((-3i32).to_le_bytes());
                bytes.push(205);
                bytes.extend(91i32.to_le_bytes());
            } else if kind == Some(Curse) {
                bytes.extend(22i32.to_le_bytes());
            }
        }
        bytes.extend((-1.5f32).to_le_bytes());
        bytes.extend([0, 17, 1, 7, 0]);
        assert!(obj.apply_creation_data(&bytes[..bytes.len() - 1]).is_err());
        assert_eq!(obj.body_scale(), 1.);
        obj.apply_creation_data(&bytes)?;
        let atk = obj.attack.as_ref().unwrap();
        out.push(json!([
            bytes,
            atk.active_status[0],
            atk.stuck,
            obj.excludes_target([0x111, 7])
        ]));
    }
    Ok(json!(out))
}

/// 全部 OBJ 文件使用同一份原始 PVF。
fn main() -> Result<()> {
    let a = Archive::open("dnf-client/Script.pvf", &KeyMaterial::default())?;
    let scoped = PassiveObjectDocument::parse(b"[homing] [max rotation] 22.5 [homing velocity] 8.5 -0.25 [homing follow] `[MONSTER]` [team] 1 [/homing] [follow parent] 3 4 5")?;
    assert_eq!(scoped.diagnostics.len(), 3);
    assert_eq!(scoped.team, None);
    let h = scoped.homing.unwrap();
    assert_eq!((h.max_rotation, h.velocity), (Some(22.5), [8.5, -0.25]));
    for id in [51320, 51322, 8104, 8800, 8809] {
        assert!(PassiveObjectDocument::load(&a, id)?.1.must_be_destroyed());
    }
    assert!(!PassiveObjectDocument::load(&a, 5000)?.1.must_be_destroyed());
    let mut chaos = PassiveObjectDocument::parse(b"[quest type] `[chaos object]`")?;
    assert_eq!(
        chaos.quest_type(),
        Some(dnf_pvf::passive_object::QuestType::ChaosObject)
    );
    chaos.trap = true;
    assert!(chaos.must_be_destroyed());
    let mut counts = [0; 5];
    let mut registered_errors = std::collections::BTreeMap::new();
    // 每一条登记编号都走实际工厂。仅按路径创建会绕过编号对应的派生对象。
    let paths = dnf_pvf::appearance::numbered_paths(&a.read("passiveobject/passiveobject.lst")?)?;
    let mut missing = std::collections::BTreeMap::new();
    let mut registered_failures = std::collections::BTreeMap::new();
    let mut registered = 0;
    for (&id, name) in &paths {
        let path = format!("passiveobject/{name}");
        if a.find(&path).is_err() {
            missing.insert(id, path);
            continue;
        }
        let run = (|| -> Result<()> {
            let (owner, doc) = PassiveObjectDocument::load_indexed(&a, id, &paths)?;
            let def = ObjectDefinition::from_document(&a, id, owner, doc)?;
            let diagnostics = !def.resource_issues.is_empty();
            let mut w = ObjectWorld::default();
            w.create(def.into(), [0.; 3], true, 0)?;
            for ms in [16, 100, 500, 1000] {
                w.advance(ms, [0; 3], true)?;
            }
            if id == 8300 {
                assert!(w.instances.iter().all(|o| o.definition.index != id));
                assert!(
                    !w.outputs
                        .iter()
                        .any(|o| matches!(&o.3,Command::Create(c) if c.index==8312))
                );
            }
            if diagnostics || id == 8300 {
                registered_errors.insert(id, path.clone());
            }
            Ok(())
        })();
        match run {
            Ok(()) => registered += 1,
            Err(e) => {
                registered_failures.insert(id, format!("{path}: {e:#}"));
            }
        }
    }
    let mut recovered = std::collections::BTreeMap::new();
    let mut failures = std::collections::BTreeMap::new();
    let mut advanced = 0;
    for entry in a.entries().iter().filter(|e| e.path.ends_with(".obj")) {
        let raw = a.read_entry(entry)?;
        let doc = PassiveObjectDocument::parse_for_playback(&raw)?;
        // 严格引用核查由 object_runtime 独立完成。这里每份均执行真实创建和推进。
        let result = (|| -> Result<()> {
            let def = ObjectDefinition::from_document(&a, 0, entry.path.clone(), doc.clone())?;
            if !def.resource_issues.is_empty() {
                recovered.insert(entry.path.clone(), def.resource_issues.clone());
            }
            let mut world = ObjectWorld::default();
            world.create(def.into(), [0.; 3], true, 0)?;
            for time in [16, 100, 500, 1000] {
                world.advance(time, [0; 3], true)?;
            }
            advanced += 1;
            Ok(())
        })();
        if let Err(e) = result {
            failures.insert(entry.path.clone(), format!("{e:#}"));
        }
        counts[0] += 1;
        counts[1] += usize::from(!PassiveObjectDocument::parse(&raw)?.diagnostics.is_empty());
        counts[2] += usize::from(!doc.diagnostics.is_empty());
        counts[3] += usize::from(doc.homing.is_some());
        counts[4] += doc
            .particles
            .iter()
            .filter(|p| p.follow_parent.is_some())
            .count();
    }
    let mut timer = ObjectWorld::default();
    timer.create(ObjectDefinition::load(&a, 8752)?.into(), [0.; 3], true, 0)?;
    let mut times = vec![];
    for ms in [9999, 10000, 10001] {
        timer.advance(ms, [0; 3], true)?;
        times.push(timer.instances.len());
    }
    let t = PassiveObjectDocument::load(&a, 8165)?.1;
    let s = PassiveObjectDocument::load(&a, 8705)?.1;
    let barrel = PassiveObjectDocument::load(&a, 5000)?.1;
    let modes = (0..=11)
        .map(|mode| {
            let view = ObjectScene {
                mode: Some(mode),
                event: Some(mode),
                observer: true,
                ..Default::default()
            };
            (
                view.admits(&t),
                view.admits(&s),
                view.observer_alpha(barrel.observer_alpha),
            )
        })
        .collect::<Vec<_>>();
    let mut traces = vec![];
    for remote in [false, true] {
        for (turn, tolerance, time) in [
            (360., 180., 0),
            (0., 180., 0),
            (90., 89., 200),
            (22.5, 360., 0),
        ] {
            traces.push(trace(&a, remote, turn, tolerance, time, 41)?);
        }
    }
    let traps = [
        trap(&a, "map/icepalace/l4(0,1)icepalace.map", 8809)?,
        trap(&a, "map/icepalace/l2(1,0)icepalace.map", 8800)?,
        trap(&a, "map/ricuceiling/(2,2)ricu.map", 8104)?,
    ];
    println!(
        "{}",
        json!({
            "traps": traps,
            "damage_state": damage_state(&a)?,
            "derived":derived_data(&a)?,
            "explosion":explosion_data(&a)?,
            "counts": counts,
            "registered_errors":registered_errors,
            "registry":{"total":paths.len(),"advanced":registered,"missing":missing,"failed":registered_failures},
            "playback": { "advanced": advanced, "failures": failures, "recovered": recovered },
            "axis": trace(&a, false, 0., 180., 0, 40)?,
            "times": times,
            "traces": traces,
            "particles": particles(&a)?,
            "children": [children(&a, false)?, children(&a, true)?],
            "peer_child": peer_child(&a)?,
            "modes": modes,
        })
    );
    Ok(())
}
