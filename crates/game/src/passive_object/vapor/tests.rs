//! 原函数逐项对照和实际预警、物理与回收链；不以当前实现生成期望。
use super::*;

const SOURCE: Identity = [0x211, 10000];
const OBJECT: Identity = [0xF000, 67];

/// 真实来源与受体按同一对象序列安装，测试的控制权不影响候选队伍。
fn target(uid: u16, position: [i32; 3], kind: Kind) -> NativeTarget {
    let id = if matches!(kind, Kind::Monster(_)) {
        [0x211, uid]
    } else {
        [0x111, uid]
    };
    NativeTarget {
        candidate: Candidate {
            key: if id[0] == 0x211 {
                Key::Monster(id)
            } else {
                Key::Character(id)
            },
            network: Some(id),
            kind,
            team: Some(if uid == SOURCE[1] { 100 } else { 0 }),
            position,
            right: true,
            level: 58,
            hp: Some(900),
            max: Some(1000),
            mp: None,
            alive: true,
            confused: false,
            master: None,
            ai_target: None,
            attack: None,
            velocity: None,
        },
        state: 9,
        height: 80,
        sleeping: false,
        grabbable: true,
    }
}

/// 每个样本使用独立时钟和实例，定义只读共享，原始 PVF 由同一个正式工厂装载。
fn world(
    definition: Arc<ObjectDefinition>,
    remote: bool,
    targets: Vec<NativeTarget>,
) -> Result<ObjectWorld> {
    let mut w = ObjectWorld::default();
    let source = target(SOURCE[1], [321, 230, 0], Kind::Monster(1051));
    w.install_native_scene(
        SOURCE,
        targets
            .iter()
            .map(|t| t.candidate)
            .chain([source.candidate])
            .collect(),
    );
    w.install_native_targets(targets.into());
    w.remote = remote;
    w.stationary_with_binding(
        ObjectSpawn {
            definition,
            level: 0,
            master: Some(Key::Monster(SOURCE)),
        },
        [321, 230, 0],
        true,
        0,
        Some((OBJECT[0], Some(OBJECT[1]))),
    )?;
    Ok(w)
}

/// 原派生函数记录独立重建，测试不修改固定版本证据来迎合运行结果。
fn evidence() -> Result<serde_json::Value> {
    Ok(serde_json::from_slice(&std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/noirpera-vapor-objects.json"
    ))?)?)
}

/// 240 组原 6C4B10 输出核对发射帧、双计时器、两席及结束门，原十四项参数转成同一 48012。
#[test]
fn noirpera_cloud_original() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let d = Arc::new(ObjectDefinition::load(&pvf, 30515)?);
    for row in evidence()?["cloud_frames"].as_array().unwrap() {
        let count = row["targets"].as_u64().unwrap() as usize;
        let mut w = world(
            d.clone(),
            !row["controls"].as_bool().unwrap(),
            (0..count)
                .map(|i| target(11 + i as u16, [425, 275, 0], Kind::Character(i as u8)))
                .collect(),
        )?;
        let o = &mut w.instances[0];
        let stage = row["stage"].as_u64().unwrap() as usize;
        o.cloud_motion(stage, 0)?;
        o.animation.as_mut().unwrap().finished = row["ended"].as_bool().unwrap();
        o.advance_cloud(row["elapsed"].as_i64().unwrap() as i32)?;
        assert_eq!(
            o.cloud.as_ref().unwrap().stage,
            row["result"].as_u64().unwrap() as usize,
            "{row}"
        );
        assert_eq!(
            o.dead,
            !row["destroyed"].as_array().unwrap().is_empty(),
            "{row}"
        );
        assert_eq!(
            o.cloud.as_ref().unwrap().shots.len(),
            row["created"].as_array().unwrap().len(),
            "{row}"
        );
        assert_eq!(
            o.position(),
            std::array::from_fn(|i| row["position"][i].as_i64().unwrap() as i32),
            "{row}"
        );
        w.create_cloud_warnings(row["elapsed"].as_i64().unwrap() as i32)?;
        let messages = w.take_messages();
        for message in messages
            .iter()
            .filter(|m| m.opcode == dnf_protocol::peer::CREATE_PASSIVE_OBJECT)
        {
            let p = dnf_protocol::peer::StationaryObjectPacket::<24>::decode_body(&message.body)?;
            let h = dnf_protocol::peer::WarningData::header(&p.data)?;
            assert_eq!(
                (p.owner, p.index, p.parameter, p.position),
                (Some(OBJECT), 48012, 1, [425, 275, 0])
            );
            assert_eq!(
                (h.index, h.level, h.direction, h.speed),
                (30070, 10, 4, 100)
            );
        }
    }
    Ok(())
}

/// 原 6C5B10 两席与 STUCK 输入对照，强制状态、百分比 HP 和只由来源席发 14 分开验收。
#[test]
fn noirpera_bubble_original_contact() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let d = Arc::new(ObjectDefinition::load(&pvf, 30513)?);
    for row in evidence()?["bubble"]["contacts"].as_array().unwrap() {
        let mut victim = target(11, [425, 275, 10], Kind::Character(0));
        victim.candidate.hp = Some(row["hp"].as_i64().unwrap() as i32);
        let mut w = world(d.clone(), !row["controls"].as_bool().unwrap(), vec![victim])?;
        let o = &mut w.instances[0];
        o.outputs.clear();
        let stage = row["stage"].as_u64().unwrap() as usize;
        o.bubble.as_mut().unwrap().stage = stage;
        o.bubble.as_mut().unwrap().target = (stage != 3).then_some(victim.candidate.key);
        o.native_contact_target(victim, row["stuck"].as_bool().unwrap(), 0)?;
        assert_eq!(
            o.bubble.as_ref().unwrap().stage,
            row["result"].as_u64().unwrap() as usize,
            "{row}"
        );
        let commands = o.take_native_target_commands();
        let actual_states=commands.iter().filter_map(|c|match &c.action {
            NativeTargetAction::State {state,arguments,priority,force,diagnostic,submit}=>{
                assert_eq!(*submit,stage==3,"{row}");
                Some(serde_json::json!({"kind":"state","state":state,"arguments":arguments,"options":[priority,i32::from(*force),diagnostic]}))},_=>None,
        }).collect::<Vec<_>>();
        let expected_states = row["calls"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c["kind"] == "state")
            .cloned()
            .collect::<Vec<_>>();
        assert_eq!(actual_states, expected_states, "{row}");
        let actual_hp = commands
            .iter()
            .filter_map(|c| match c.action {
                NativeTargetAction::Hp {
                    value,
                    damage,
                    number,
                } => Some((value, damage, number)),
                _ => None,
            })
            .collect::<Vec<_>>();
        let expected_hp = row["calls"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c["kind"] == "hp")
            .map(|c| {
                (
                    c["arguments"][0].as_i64().unwrap() as i32,
                    300,
                    row["controls"].as_bool().unwrap(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(actual_hp, expected_hp, "{row}");
    }
    Ok(())
}

/// 224 组原 6C2650 对照到期、变形/爆破结束、只在控制席提交的手动命中。
#[test]
fn noirpera_bubble_original_frames() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let d = Arc::new(ObjectDefinition::load(&pvf, 30513)?);
    let victim = target(11, [425, 275, 10], Kind::Character(0));
    for row in evidence()?["bubble"]["frames"].as_array().unwrap() {
        let has_target = row["target"].as_bool().unwrap();
        let mut w = world(
            d.clone(),
            !row["controls"].as_bool().unwrap(),
            if has_target { vec![victim] } else { Vec::new() },
        )?;
        let o = &mut w.instances[0];
        o.outputs.clear();
        o.bubble.as_mut().unwrap().stage = row["stage"].as_u64().unwrap() as usize;
        o.bubble.as_mut().unwrap().target = has_target.then_some(victim.candidate.key);
        o.animation.as_mut().unwrap().finished = row["ended"].as_bool().unwrap();
        o.advance_bubble(row["elapsed"].as_i64().unwrap() as i32)?;
        assert_eq!(
            o.bubble.as_ref().unwrap().stage,
            row["result"].as_u64().unwrap() as usize,
            "{row}"
        );
        assert_eq!(
            o.dead,
            row["calls"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["kind"] == "destroy"),
            "{row}"
        );
        let hits = o.take_native_hits();
        let expected = row["calls"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c["kind"] == "hit")
            .collect::<Vec<_>>();
        assert_eq!(hits.len(), expected.len(), "{row}");
        for (hit, original) in hits.iter().zip(expected) {
            assert_eq!(hit.target, victim.candidate.key);
            assert_eq!(
                hit.flags,
                std::array::from_fn(|i| original["flags"][i].as_i64().unwrap() as i32)
            );
        }
        let states=o.take_native_target_commands().into_iter().filter_map(|c|match c.action {
            NativeTargetAction::State {state,arguments,priority,force,diagnostic,submit}=>{
                assert!(!submit,"{row}");
                Some(serde_json::json!({"kind":"state","state":state,"arguments":arguments,"options":[priority,i32::from(force),diagnostic]}))},_=>None,
        }).collect::<Vec<_>>();
        assert_eq!(
            states,
            row["calls"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|c| c["kind"] == "state")
                .cloned()
                .collect::<Vec<_>>(),
            "{row}"
        );
    }
    Ok(())
}

/// 黑云的标记和雷击都以云为直接来源，远端不重选敌人，不重复消费 15，雷击攻击沿原工厂继承。
#[test]
fn noirpera_cloud_warning_peer() -> Result<()> {
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, StationaryObjectPacket, WarningChild};
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let d = Arc::new(ObjectDefinition::load(&pvf, 30515)?);
    let targets = vec![target(11, [425, 275, 0], Kind::Character(0))];
    let mut local = world(d.clone(), false, targets.clone())?;
    let mut peer = world(d, true, targets)?;
    local.instances[0].cloud_motion(1, 0)?;
    local.advance(1000, [321, 230, 0], true)?;
    let packet = local
        .take_messages()
        .into_iter()
        .find(|m| m.opcode == CREATE_PASSIVE_OBJECT)
        .context("missing cloud warning")?;
    let packet = StationaryObjectPacket::<24>::decode_body(&packet.body)?;
    assert_eq!(peer.receive_cloud_warning(&packet, 1000)?, Some(true));
    assert_eq!(peer.receive_cloud_warning(&packet, 1000)?, Some(false));
    let mut child = false;
    for now in (1020..=3500).step_by(20) {
        local.advance(now, [321, 230, 0], true)?;
        for message in local
            .take_messages()
            .into_iter()
            .filter(|m| m.opcode == CREATE_PASSIVE_OBJECT)
        {
            if let Ok(p) = WarningChild::decode(&message.body) {
                assert!(peer.receive_warning_child(&p, now)?);
                assert!(!peer.receive_warning_child(&p, now)?);
                child = true;
            }
        }
        if child {
            break;
        }
    }
    assert!(child);
    let bolt = peer
        .instances
        .iter()
        .find(|o| o.definition.index == 30070)
        .context("missing thunderbolt")?;
    assert_eq!(
        bolt.candidate().master,
        Some(peer.instances[0].candidate().key)
    );
    // 原30070的伤害插值端点int 1、2均为零；120是第一异常槽的概率终点。
    assert_eq!(bolt.attack.as_ref().unwrap().damage, 0.);
    Ok(())
}

/// 112 组原 6C15B0 位模式验证单精度写回、零误差、饱和速度、比例与控制门。
#[test]
fn noirpera_steam_original_velocity() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    for row in evidence()?["steam_velocity"].as_array().unwrap() {
        let mut d = ObjectDefinition::load(&pvf, 30514)?;
        d.document.int_data[1] = row["percentage"].as_i64().unwrap() as i32;
        let delta = row["delta"].as_i64().unwrap() as i32;
        let victim = target(
            11,
            [321 + delta, 230 + delta, delta - 80],
            Kind::Character(0),
        );
        let controls = row["controls"].as_bool().unwrap();
        let mut w = world(Arc::new(d), !controls, vec![victim])?;
        let o = &mut w.instances[0];
        if controls {
            o.steam_velocity(victim);
        }
        let expected = row["velocities"].as_array().unwrap();
        if expected.is_empty() {
            assert_eq!(o.motion.velocity, [0.; 3]);
        }
        for value in expected {
            assert_eq!(
                o.motion.velocity[value[0].as_u64().unwrap() as usize].to_bits(),
                value[1].as_u64().unwrap() as u32,
                "{row}"
            );
        }
    }
    Ok(())
}

/// 原 6C3CA0 优先角色且严格按最大距离取首项；首个零距离角色不擅自清掉已选怪物。
#[test]
fn noirpera_steam_original_targets() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let d = Arc::new(ObjectDefinition::load(&pvf, 30514)?);
    for row in evidence()?["steam_targets"].as_array().unwrap() {
        let targets = row["targets"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let kind = match t[0].as_i64().unwrap() {
                    0 => Kind::Monster(1),
                    1 => Kind::Character(i as u8),
                    _ => Kind::Passive(1),
                };
                let mut c = target(
                    11 + i as u16,
                    [321 + t[1].as_i64().unwrap() as i32, 230, 0],
                    kind,
                );
                c.candidate.team = Some(if t[2] == 0 { 100 } else { 0 });
                c
            })
            .collect::<Vec<_>>();
        let w = world(
            d.clone(),
            !row["controls"].as_bool().unwrap(),
            targets.clone(),
        )?;
        assert_eq!(
            w.instances[0].steam_target(),
            row["selected"]
                .as_u64()
                .map(|i| targets[i as usize].candidate.key),
            "{row}"
        );
    }
    Ok(())
}

/// 15 的控制席、04 独立基准、观察者只积分以及两个追踪发射器均在实际对象世界回放。
#[test]
fn noirpera_steam_motion_peer() -> Result<()> {
    use dnf_protocol::peer::{ObjectMessage, SET_PARTICLE};
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let d = Arc::new(ObjectDefinition::load(&pvf, 30514)?);
    let targets = vec![target(11, [600, 300, 0], Kind::Character(0))];
    let mut local = world(d.clone(), false, targets.clone())?;
    let mut peer = world(d, true, targets)?;
    let original = evidence()?["physics_defaults"]["current"].clone();
    let mut scene = crate::particle_scene::ParticleScene::default();
    for now in (0..=1000).step_by(20) {
        local.advance(now, [321, 230, 0], true)?;
        peer.advance(now, [321, 230, 0], true)?;
        let mut out = Vec::new();
        local.collect_native_motion([0x111, 11], [0, 0], 0, now, &mut out);
        for message in out {
            assert_ne!(message.opcode, SET_PARTICLE);
            let event =
                ObjectMessage::decode(&message, [0, 0], [0x111, 11], |id| peer.native_motion(id))?
                    .context("missing decoded native motion")?;
            let ObjectMessage::Motion(packet) = event else {
                anyhow::bail!("unexpected native message")
            };
            for axis in 0..3 {
                assert_eq!(
                    packet.acceleration[axis],
                    original["acceleration"][axis].as_i64().unwrap() as i32
                );
                assert_eq!(
                    packet.remaining[axis],
                    original["remaining"][axis].as_i64().unwrap() as i32
                );
            }
            assert_eq!(peer.receive_native_motion(22, 1, &packet)?, Some(false));
            assert_eq!(peer.receive_native_motion(11, 0, &packet)?, Some(true));
        }
        // 04 增量在位置十分之一单位未变时沿用上次基准，原格式允许小于一单位的显示误差。
        for (a, b) in local.instances[0]
            .motion
            .position
            .into_iter()
            .zip(peer.instances[0].motion.position)
        {
            assert!((a - b).abs() < 0.1, "{now}: {a} {b}");
        }
        assert_eq!(
            local.instances[0].motion.velocity, peer.instances[0].motion.velocity,
            "{now}"
        );
        local.instances[0].native_particles(&mut scene, now)?;
    }
    assert!(scene.particles.len() > 2);
    assert_eq!(local.instances[0].steam.as_ref().unwrap().emitters.len(), 2);
    local.instances[0].destroy()?;
    local.advance(1020, [321, 230, 0], true)?;
    assert!(local.instances.is_empty());
    assert!(
        local
            .outputs
            .iter()
            .any(|(_, _, _, c)| matches!(c, Command::MotionSound(10000, None)))
    );
    Ok(())
}

/// 15 后立即到达 05 时尚未有下一帧快照；仍按真实创建席、原状态声明和后续捕获引用验收。
#[test]
fn noirpera_bubble_state_before_first_update() -> Result<()> {
    use dnf_protocol::peer::SetStatePacket;
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let d = Arc::new(ObjectDefinition::load(&pvf, 30513)?);
    let mut remote = world(d.clone(), true, Vec::new())?;
    let mut local = world(d, false, Vec::new())?;
    let held = SetStatePacket {
        network_id: 0x111,
        object_id: 11,
        state: 9,
        arguments: Vec::new(),
    };
    assert!(remote.native_targets.is_empty());
    assert!(remote.permits_native_state(0, &held));
    assert!(!remote.permits_native_state(1, &held));
    assert!(!local.permits_native_state(0, &held));
    let mut release = held.clone();
    release.state = 4;
    release.arguments = vec![4, 2, 1, 0, 0];
    assert!(remote.permits_native_state(0, &release));
    release.arguments.pop();
    assert!(!remote.permits_native_state(0, &release));
    let victim = target(11, [425, 275, 10], Kind::Character(0));
    remote.instances[0].native_contact_target(victim, true, 0)?;
    assert!(remote.permits_native_state(0, &held));
    let mut other = held.clone();
    other.object_id = 12;
    assert!(!remote.permits_native_state(0, &other));
    local.instances[0].destroy()?;
    assert!(!local.permits_native_state(0, &held));
    Ok(())
}

/// 公开 4FA3A0 按实际场景取创建者类型，玩家既有路径及未知来源回退仍使用角色域。
#[test]
fn noirpera_stationary_real_creator_kind() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let definition = Arc::new(ObjectDefinition::load(&pvf, 30513)?);
    let monster = target(SOURCE[1], [321, 230, 0], Kind::Monster(1051)).candidate;
    let character = target(11, [321, 230, 0], Kind::Character(0)).candidate;
    for (owner, scene, expected, team) in [
        (SOURCE, vec![monster], monster.key, monster.team),
        ([0x111, 11], vec![character], character.key, character.team),
        ([0x111, 99], Vec::new(), Key::Character([0x111, 99]), None),
    ] {
        let mut world = ObjectWorld::default();
        world.install_scene(owner, false, scene.into());
        world.create_stationary(
            definition.clone(),
            [321, 230, 0],
            true,
            0,
            0,
            (OBJECT[0], Some(OBJECT[1])),
        )?;
        let object = world.instances[0].candidate();
        assert_eq!(object.master, Some(expected));
        assert_eq!(object.team, team);
    }
    Ok(())
}

/// 原两种 +32C 防御门与实例耐久：物理不能打破泡泡，火/冰之外不能打破蒸汽。
#[test]
fn noirpera_vapor_original_defense() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let bubble = Arc::new(ObjectDefinition::load(&pvf, 30513)?);
    let steam = Arc::new(ObjectDefinition::load(&pvf, 30514)?);
    for row in evidence()?["defenses"].as_array().unwrap() {
        let d = if row["class_name"] == "CNBubbleBullet" {
            bubble.clone()
        } else {
            steam.clone()
        };
        let mut w = world(
            d,
            false,
            vec![target(11, [425, 275, 0], Kind::Character(0))],
        )?;
        let o = &mut w.instances[0];
        assert_eq!(o.hp, Some(1000));
        assert_eq!(o.max_durability(), Some(1000));
        assert!(o.controls_damage());
        let attack = AttackInfo {
            attack_type: row["attack_type"].as_i64().unwrap() as i32,
            elemental_properties: (0..4)
                .filter(|i| row["elements"].as_u64().unwrap() & (1 << i) != 0)
                .collect(),
            ..Default::default()
        };
        let response = o.native_defense_response(&attack);
        assert_eq!(
            (response.kind, response.damage_percent),
            (
                row["kind"].as_i64().unwrap() as i32,
                row["percent"].as_i64().unwrap() as i32
            )
        );
    }
    for d in [bubble, steam] {
        let mut local = world(d.clone(), false, Vec::new())?;
        let mut peer = world(d, true, Vec::new())?;
        local.instances[0].damage(1001, true, 10)?;
        let state = local
            .take_messages()
            .into_iter()
            .find_map(|m| dnf_protocol::peer::SetStatePacket::decode_body(&m.body).ok())
            .context("missing durability state")?;
        assert!(local.instances[0].dead);
        peer.receive_object_state(&state, 10)?;
        assert_eq!(peer.instances[0].hp, Some(-1));
        assert!(!peer.instances[0].dead);
    }
    Ok(())
}
