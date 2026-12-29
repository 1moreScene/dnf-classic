//! 真实 05、15 和 17 消息驱动两席。对照 DNF.exe 的发射字节、两组交错重力和散射轨迹。
use super::*;
use crate::{character::input::LogicalKey, passive_object::moving, physics::round_coordinate};
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, ParticleMovement, SET_STATE,
    SetStatePacket, WarningChild,
};
use serde::Deserialize;
use std::collections::BTreeMap;

type Shot = PassiveObjectPacket<ParticleMovement>;

#[derive(Deserialize)]
struct Launch {
    job: u8,
    mode: String,
    rank: u8,
    right: bool,
    index: u16,
    parameter: i32,
    position: [i32; 3],
    data: Vec<u8>,
    layers: [[i32; 3]; 2],
}
#[derive(Deserialize)]
struct Child {
    index: u16,
    order: i32,
    data: Vec<u8>,
    speed: i32,
    gravity: i16,
    rotation: [i16; 3],
    at_200: [i32; 3],
}
#[derive(Deserialize)]
struct Uranium {
    job: u8,
    mode: String,
    right: bool,
    rank: u8,
    data: Vec<u8>,
    cursor: [i32; 5],
    warning: [i32; 11],
    voice: String,
}
#[derive(Deserialize)]
struct Evidence {
    uranium: Vec<Uranium>,
    shots: Vec<Launch>,
    sub: BTreeMap<String, Vec<Child>>,
}

/// 逐项读取原始指令执行记录。测试不写生产技能配置。
fn source() -> Result<(Archive, Evidence)> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let data = serde_json::from_slice(&std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/at_launcher_grenade.json"
    ))?)?;
    Ok((a, data))
}

/// 由职业、技能栏、材料和实际等级完成预热，决斗场走独立 SKL 加载入口。
fn actor(a: &Archive, s: &Launch, skill: u8, seat: u8, observer: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, s.job, [300., 300., 0.], 0, 0, 60, 2)?;
    p.install_skills(a, &[[skill, s.rank]])?;
    if s.mode == "pvp" {
        let table = Arc::new(
            dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
                .pvp_equalization()?,
        );
        p.install_pvp_skills(a, &table, &[])?;
    }
    p.runtime.resources.facing = if s.right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    let owner = [0x111, 10000 + u16::from(seat)];
    p.runtime.network_identity = Some(owner);
    p.skill_environment.network_identity = Some(owner);
    p.objects.install_scene(owner, observer, [].into());
    p.runtime.controlling = !observer;
    if !observer {
        p.runtime.skill_input.entries[0] = Some(i32::from(skill));
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 169,
                id: 3037,
                additional: 10,
                ..Default::default()
            });
    }
    p.update(0, &Default::default(), None)?;
    p.particles.quality = 2;
    Ok(p)
}

/// 706365 的武器分层和 70FA27 的炮口位置要同时正确。
fn layers(p: &PlayerCharacter, s: &Launch) -> Result<()> {
    for ([order, x, y], ani) in s
        .layers
        .into_iter()
        .zip(["/shoot2dodge.ani", "/shoot2normal.ani"])
    {
        let layer = p
            .effects
            .animations
            .iter()
            .find(|e| e.attached && e.path.ends_with(ani))
            .context("missing Shoot2 layer")?;
        assert_eq!(
            [layer.layer, layer.offset[0], layer.offset[1]],
            [order, x, y]
        );
    }
    for (name, order) in if s.job == 5 {
        [("atuponce2a.ani", 3000), ("atuponce2b.ani", -1)]
    } else {
        [("uponce2a.ani", 0x867), ("uponce2b.ani", 0x28b)]
    } {
        assert!(
            p.effects
                .animations
                .iter()
                .any(|e| e.attached && e.path.ends_with(name) && e.layer == order)
        );
    }
    Ok(())
}

/// 角色技能入口和发射时读取的等级与职业必须匹配，既不复用男枪百分比也不复用副本固定值。
#[test]
fn launch_from_skill() -> Result<()> {
    let (a, table) = source()?;
    assert_eq!(table.shots.len(), 24);
    for s in &table.shots {
        let mut p = actor(&a, s, 75, 0, false)?;
        let mut found = false;
        for t in (1..701).step_by(10) {
            frame(&mut p, t, true)?;
            let mut out = vec![];
            p.objects.publish_creations(0, &mut out)?;
            if let Some(m) = out.first() {
                let packet = Shot::decode_particle(&m.body)?;
                assert_eq!(
                    (packet.index, packet.parameter),
                    (s.index, s.parameter),
                    "{} {} {}",
                    s.job,
                    s.rank,
                    s.mode
                );
                assert_eq!(packet.data, s.data);
                assert_eq!(packet.motion.position, s.position);
                assert_eq!(packet.motion.right, s.right);
                layers(&p, s)?;
                found = true;
                break;
            }
        }
        assert!(found, "{} {} {}", s.job, s.rank, s.mode);
    }
    Ok(())
}

/// 逐枚核对控制端发出的 PTL，另将同一运动积分器放在 EXE 探针的原点，核对 200 ms 的真实轨迹。
fn child_packet(o: &PassiveObject, p: &Shot, expected: &Child) -> Result<()> {
    assert_eq!((p.index, p.parameter), (expected.index, expected.order));
    assert_eq!(p.data, expected.data);
    assert_eq!(p.motion.first[0][0], expected.speed);
    assert_eq!(p.motion.gravity, expected.gravity);
    assert_eq!(p.motion.rotation, expected.rotation);
    let mut m = p.motion.clone();
    m.position = [500, 300, 200];
    let mut sample = moving::initial_motion(&m, 0);
    sample.advance(o.particle.as_ref().context("no sub PTL")?, 200)?;
    assert_eq!(sample.position.map(round_coordinate), expected.at_200);
    assert!(!o.attack_enabled);
    Ok(())
}

/// 真实绑定覆盖指令末键及快捷栏，操作者与接收者互换原席位。
#[test]
fn stinger_peer() -> Result<()> {
    use dnf_protocol::peer::{MotionPacket, ObjectMessage};
    let (a, table) = source()?;
    let path = "map/lorien/s2.map";
    let map = crate::world::CNRDMap::load(&a, path, &dnf_pvf::town::Map::parse(&a.read(path)?)?)?;
    for s in table
        .shots
        .iter()
        .filter(|s| s.mode == "dungeon" && s.rank == 1)
    {
        for seat in 0..=1 {
            let command = seat == 1;
            let mut host = actor(&a, s, 75, seat, false)?;
            let mut peer = actor(&a, s, 75, seat, true)?;
            let expected = &table.sub[&format!("{}_{}", s.job, u8::from(s.right))];
            let [left, down, right, skill] = [
                LogicalKey::Left,
                LogicalKey::Down,
                LogicalKey::Right,
                LogicalKey::Skill,
            ]
            .map(|key| host.skill_environment.bindings.keys[&(key as i32)].key);
            let mut dev = BindingInputContext::default();
            let key = if command {
                skill
            } else {
                host.skill_environment.bindings.shortcuts[0]
            };
            let (first, last) = if s.right {
                (left, right)
            } else {
                (right, left)
            };
            let mut launch = None;
            let mut split = None;
            let mut children = 0;
            let mut exploded = 0;
            let mut retired = 0;
            let mut motion = None;
            for t in (10..=4000).step_by(10) {
                dev.primary.set_key(first, command && t == 10);
                dev.primary.set_key(down, command && t == 30);
                dev.primary.set_key(last, command && t == 50);
                dev.primary.set_key(key, t >= 70 && (command || t < 300));
                let held =
                    host.skill_environment
                        .bindings
                        .sample(&mut dev, &mut host.runtime, true);
                host.update(t, &held, None)?;
                peer.update(t, &Default::default(), None)?;
                // 指令的后、下、前会实际移动角色。在接收施放状态之前传递人物运动基准，炮口仍由两席分别算出。
                if command && t <= 70 {
                    let axes = host.runtime.physics.axes;
                    let owner = host.runtime.network_identity.unwrap();
                    let pos = MotionPacket {
                        object: owner,
                        owner,
                        room: [0; 2],
                        position: axes.map(|v| v.position),
                        velocity: axes.map(|v| v.velocity),
                        acceleration: axes.map(|v| v.acceleration),
                        remaining: axes.map(|v| v.acceleration_remaining_ms),
                        direction: host.runtime.resources.facing as u8,
                    };
                    let decoded = MotionPacket::decode_body(&pos.encode_body())?;
                    assert!(peer.receive_object(
                        ObjectMessage::Motion(decoded),
                        seat,
                        &map,
                        &mut motion
                    )?);
                }
                female::relay(&mut host, &mut peer)?;
                let mut out = vec![];
                host.objects.publish_creations(seat, &mut out)?;
                out.extend(host.objects.take_messages());
                host.objects.publish_removals(&mut out)?;
                for m in out {
                    match m.opcode {
                        CREATE_PASSIVE_OBJECT => {
                            let pkt = Shot::decode_particle(&m.body)?;
                            assert_eq!(pkt.identity[0], passive_network(seat));
                            assert_eq!(pkt.motion.right, s.right);
                            assert!(!peer.receive_launcher_bomb(&m.body, 1 - seat)?);
                            let mut bad = pkt.clone();
                            bad.data[0] ^= 1;
                            assert!(!peer.receive_launcher_bomb(&bad.encode_particle()?, seat)?);
                            let mut bad = pkt.clone();
                            bad.index = if s.job == 5 {
                                pkt.index - 20
                            } else {
                                pkt.index + 20
                            };
                            assert!(!peer.receive_launcher_bomb(&bad.encode_particle()?, seat)?);
                            if pkt.index == s.index {
                                assert!(launch.replace(t).is_none());
                                assert_eq!(pkt.data, s.data);
                                layers(&host, s)?;
                                layers(&peer, s)?;
                            } else {
                                let o = host
                                    .objects
                                    .instances
                                    .iter()
                                    .find(|o| o.network_identity() == Some(pkt.identity))
                                    .context("missing child")?;
                                child_packet(o, &pkt, &expected[children])?;
                                children += 1;
                            }
                            assert!(
                                peer.receive_launcher_bomb(&m.body, seat)?,
                                "job={} seat={seat} t={t} packet={} host={:?} peer={:?} launch={launch:?} split={split:?}",
                                s.job,
                                pkt.index,
                                host.runtime.position(),
                                peer.runtime.position()
                            );
                            assert!(!peer.receive_launcher_bomb(&m.body, seat)?);
                        }
                        SET_STATE => {
                            let st = SetStatePacket::decode_body(&m.body)?;
                            assert_eq!((st.network_id, st.state), (passive_network(seat), 3));
                            peer.objects.receive_object_state(&st, t)?;
                            let o = peer
                                .objects
                                .instances
                                .iter()
                                .find(|o| {
                                    o.network_identity() == Some([st.network_id, st.object_id])
                                })
                                .context("stinger state")?;
                            if o.definition.index == u32::from(s.index) {
                                assert!(split.replace(t).is_none());
                            } else {
                                assert!(o.attack_enabled && o.particle.is_none());
                                let atk = o.attack.as_ref().context("no stinger ATK")?;
                                assert_eq!(atk.damage, s.parameter as f32);
                                assert_eq!(o.attached.len(), 3);
                                exploded += 1;
                            }
                        }
                        DESTROY_OBJECT => {
                            peer.objects
                                .receive_destroy(DestroyObjectPacket::decode_body(&m.body)?.0)?;
                            retired += 1;
                        }
                        _ => {}
                    }
                }
                for o in host.objects.instances.iter().filter(|v| !v.dead) {
                    let p = peer
                        .objects
                        .instances
                        .iter()
                        .find(|v| v.network_identity() == o.network_identity())
                        .context("missing peer flight")?;
                    assert_eq!(
                        o.position(),
                        p.position(),
                        "t={t} index={}",
                        o.definition.index
                    );
                }
                assert!(peer.objects.take_messages().is_empty());
            }
            let draw = launch.context("no launch")?;
            assert_eq!(
                split.context("no split")? - draw,
                if command { 600 } else { 100 }
            );
            assert_eq!(
                (children, exploded, retired),
                (expected.len(), expected.len(), expected.len() + 1)
            );
            assert!(host.objects.instances.is_empty() && peer.objects.instances.is_empty());
        }
    }
    Ok(())
}

/// 量子爆弹的 48012 预警只创建一份 22206，接收方由追加数据安装弹体与后继爆炸。
#[test]
fn uranium_peer() -> Result<()> {
    let (a, table) = source()?;
    for s in table.shots.iter().filter(|s| s.job == 5 && s.rank <= 5) {
        let expected = table
            .uranium
            .iter()
            .find(|u| u.job == s.job && u.mode == s.mode && u.rank == s.rank && u.right == s.right)
            .context("no 45 reference")?;
        let seat = u8::from(s.right);
        let mut host = actor(&a, s, 45, seat, false)?;
        let mut peer = actor(&a, s, 45, seat, true)?;
        let (mut warning, mut bomb, mut explosion, mut retired) = (false, false, false, 0);
        for t in (1..4001).step_by(10) {
            directed_update(&mut host, t, t == 1, false)?;
            peer.update(t, &Default::default(), None)?;
            female::relay(&mut host, &mut peer)?;
            if t == 1 {
                assert_eq!(
                    host.runtime.cursor_position(),
                    Some([expected.cursor[0], expected.cursor[1]])
                );
                assert!(peer.runtime.cursor_position().is_none());
                assert!(
                    host.runtime.resources.outputs.iter().any(
                        |e| matches!(e,ActionOutput::SoundResource(tag) if *tag==expected.voice)
                    )
                );
            }
            let mut out = vec![];
            host.objects.publish_creations(seat, &mut out)?;
            out.extend(host.objects.take_messages());
            host.objects.publish_removals(&mut out)?;
            for m in out {
                match m.opcode {
                    CREATE_PASSIVE_OBJECT => {
                        if let Ok(p) = StationaryObjectPacket::<31>::decode_body(&m.body) {
                            assert_eq!((p.index, p.parameter), (48012, expected.warning[10]));
                            assert_eq!(&p.data[24..], &expected.data);
                            assert_eq!(u16::from_le_bytes([p.data[0], p.data[1]]), 22206);
                            assert_eq!(
                                i16::from_le_bytes([p.data[10], p.data[11]]),
                                expected.warning[2] as i16
                            );
                            assert!(!warning);
                            assert!(!peer.receive_launcher_bomb(&m.body, 1 - seat)?);
                            assert!(peer.receive_launcher_bomb(&m.body, seat)?);
                            assert!(!peer.receive_launcher_bomb(&m.body, seat)?);
                            warning = true;
                        } else {
                            let child = WarningChild::decode(&m.body)?;
                            assert!(warning && !bomb);
                            assert!(peer.receive_source_warning_child(&child, t)?);
                            assert!(!peer.receive_source_warning_child(&child, t)?);
                            bomb = true;
                        }
                    }
                    SET_STATE => peer
                        .objects
                        .receive_object_state(&SetStatePacket::decode_body(&m.body)?, t)?,
                    DESTROY_OBJECT => {
                        peer.objects
                            .receive_destroy(DestroyObjectPacket::decode_body(&m.body)?.0)?;
                        retired += 1;
                    }
                    _ => {}
                }
            }
            for actor in [&host, &peer] {
                if let Some(o) = actor
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.definition.index == 22206)
                {
                    let attack = o.attack.as_ref().context("no uranium attack")?;
                    if attack.active_status[0].status == 6 {
                        let skill = &actor.runtime.skills.skills[&45];
                        assert_eq!(
                            attack.active_status[0].level,
                            skill.level_data(2, skill.level, None)
                        );
                        assert_eq!(
                            attack.active_status[0].duration,
                            skill.level_data(3, skill.level, None)
                        );
                        assert_eq!(attack.damage, skill.fixed_damage(0, None) as f32);
                        assert_eq!(
                            o.body_scale(),
                            skill.level_data(5, skill.level, None) as f32 * 0.0025
                        );
                        assert_eq!(
                            attack.active_status[0].parameters,
                            [skill.level_data(4, skill.level, None)]
                        );
                        explosion = true;
                    }
                }
            }
            assert!(peer.objects.take_messages().is_empty());
        }
        assert!(warning && bomb && explosion && retired == 2);
        assert!(host.objects.instances.is_empty() && peer.objects.instances.is_empty());
    }
    Ok(())
}

/// 更换 S2、S3、S4 与 L0…2，残留物按首次读取的飞行参数执行，受击时不再依赖按压状态。
#[test]
fn stinger_snapshot_and_interrupt() -> Result<()> {
    let (a, table) = source()?;
    let s = table
        .shots
        .iter()
        .find(|s| s.job == 5 && s.mode == "dungeon" && s.rank == 1 && s.right)
        .context("no AT launch")?;
    for interrupt in [false, true] {
        let mut p = actor(&a, s, 75, 1, false)?;
        let skl = p.runtime.skills.skills.get_mut(&75).unwrap();
        skl.data.static_data[2..=4].copy_from_slice(&[130, 270, 6]);
        for (i, value) in [101, 870, 222].into_iter().enumerate() {
            skl.data.level_info[i][0] = value;
        }
        let mut launch = None;
        let mut split = None;
        let mut children = 0;
        for t in (1..2800).step_by(10) {
            frame(&mut p, t, true)?;
            if let Some(o) = p
                .objects
                .instances
                .iter()
                .find(|o| o.definition.index == 22260)
            {
                if o.received_state == Some(3) {
                    split.get_or_insert(t);
                }
                if launch.is_none() {
                    launch = Some(t);
                    let skl = p.runtime.skills.skills.get_mut(&75).unwrap();
                    skl.data.static_data[2..=4].copy_from_slice(&[310, 440, 8]);
                    skl.data.level_info[0][0] = 300;
                    if interrupt {
                        p.receive_state(&StateRequest {
                            state: CharacterState::Damage,
                            arguments: vec![4, 2, 0, 0, 0],
                            priority: 1,
                            sent: true,
                        })?;
                    }
                }
            }
            let mut out = vec![];
            p.objects.publish_creations(1, &mut out)?;
            for m in out {
                if m.opcode != CREATE_PASSIVE_OBJECT {
                    continue;
                }
                let packet = Shot::decode_particle(&m.body)?;
                if packet.index == 22261 {
                    assert_eq!(
                        i32::from_le_bytes(packet.data[..4].try_into()?),
                        87000 / 101
                    );
                    assert_eq!(i16::from_le_bytes(packet.data[4..6].try_into()?), 1);
                    assert_eq!(i16::from_le_bytes(packet.data[6..8].try_into()?), 222);
                    assert_eq!(packet.motion.rotation[0], 110 + 60 * children);
                    children += 1;
                }
            }
        }
        assert_eq!(
            split.context("no mutated split")? - launch.context("no mutated launch")?,
            if interrupt { 130 } else { 270 }
        );
        assert_eq!(children, 6);
        assert!(p.objects.instances.is_empty());
    }
    Ok(())
}

/// 量子爆弹完整指令触发一次，换房与受击入口均能撤销准备中的准星，不留下预警资格。
#[test]
fn uranium_command_abort() -> Result<()> {
    let (a, table) = source()?;
    let s = table
        .shots
        .iter()
        .find(|s| s.job == 5 && s.mode == "dungeon" && s.rank == 1)
        .context("no AT launch")?;
    for room in [false, true] {
        let mut p = actor(&a, s, 45, 1, false)?;
        let mut keys = BindingInputContext::default();
        let [up, down, skill] = [LogicalKey::Up, LogicalKey::Down, LogicalKey::Skill]
            .map(|key| p.skill_environment.bindings.keys[&(key as i32)].key);
        for t in (10..=1800).step_by(10) {
            keys.primary.set_key(up, t == 10);
            keys.primary.set_key(down, t == 30);
            keys.primary.set_key(skill, t == 50);
            let held = p
                .skill_environment
                .bindings
                .sample(&mut keys, &mut p.runtime, true);
            p.update(t, &held, None)?;
            p.apply_local_notifications()?;
            if t == 100 {
                assert!(p.runtime.cursor_position().is_some());
                if room {
                    p.leave_room_objects(t)?;
                } else {
                    p.receive_state(&StateRequest {
                        state: CharacterState::Damage,
                        arguments: vec![4, 2, 0, 0, 0],
                        priority: 1,
                        sent: true,
                    })?;
                }
            }
            if t >= 100 {
                assert!(p.runtime.cursor_position().is_none());
            }
            assert!(p.objects.instances.is_empty());
        }
    }
    Ok(())
}

/// 人物受击停顿时，触屏应按物件的分离时钟维持真实进度，不能因角色动画暂停而退回。
#[test]
fn stinger_hud_clock() -> Result<()> {
    let (a, table) = source()?;
    let s = table
        .shots
        .iter()
        .find(|s| s.job == 5 && s.mode == "dungeon" && s.rank == 1)
        .context("no AT launch")?;
    let mut p = actor(&a, s, 75, 0, false)?;
    let limit = p.runtime.skills.skills[&75].static_data(3, None);
    let mut launch = None;
    let mut paused = false;
    let mut done = false;
    for t in (1..1700).step_by(10) {
        frame(&mut p, t, true)?;
        if p.objects
            .instances
            .iter()
            .any(|o| o.definition.index == 22260)
        {
            let age = t - *launch.get_or_insert(t);
            if age == 90 {
                p.runtime.pause_for_hit(100)?;
                paused = true;
            }
            let hold = p.skill_hold(75).context("missing hold")?;
            if age < limit {
                assert!(hold.active);
                assert_eq!(hold.progress, age as f32 / limit as f32);
            } else {
                assert!(!hold.active);
                done = true;
                break;
            }
        }
    }
    assert!(paused && done);
    Ok(())
}
