// 乱射、枪舞的按键、控制席与观察席实录共用回放，仅读取测试输入。
use super::*;
use crate::{character::equipment::EquipmentRules, random::SeededRandom, world::CNRDMap};
use dnf_protocol::{
    nudp::PeerMessage,
    peer::{
        APC_NETWORK, CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, ObjectMessage, SET_STATE, USE_SKILL,
    },
};
use dnf_pvf::equipment::Catalog;
use serde_json::{Value, json};
use std::{cell::Cell, collections::BTreeMap};

// phase6/fixtures/party.json 两个职业均为技能 9 一级、默认武器且无连打。保留原实录的发数基线。
const CAPTURED_SHOTS: i32 = 12;

struct Case {
    label: String,
    owner: [u16; 2],
    seat: u8,
    role: Value,
    first: Value,
    frames: Vec<(i32, bool, Value)>,
    wire: Vec<(i32, usize, PeerMessage)>,
    map: CNRDMap,
}

/// 保留本席可靠消息顺序与采集时刻。地图、角色、装备均取自该场初始帧。
fn load_case(a: &Archive, name: &str, seat: u8, data: &Value) -> Result<Case> {
    let roles: Value = serde_json::from_slice(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/skill_architecture/phase6/fixtures/party.json"
    )))?;
    let role = roles["objects"][seat as usize].clone();
    let initial = &data["frames"][0][1];
    let first = initial[seat as usize].clone();
    let actor: u16 =
        serde_json::from_value(initial[1 - seat as usize]["others"][0]["actor"].clone())?;
    let owner = [APC_NETWORK, actor];
    let path = first["map_path"].as_str().unwrap();
    let map = CNRDMap::load(a, path, &dnf_pvf::town::Map::parse(&a.read(path)?)?)?;
    let mut wire = vec![];
    for (idx, row) in data["packets"].as_array().unwrap().iter().enumerate() {
        if row[1] != seat || row[0].as_i64().unwrap() < 0 {
            continue;
        }
        let opcode = serde_json::from_value(row[4].clone())?;
        if !matches!(
            opcode,
            SET_STATE | USE_SKILL | CREATE_PASSIVE_OBJECT | DESTROY_OBJECT
        ) {
            continue;
        }
        assert_eq!(row[3], actor);
        // 驱动已按 NUDP 可靠序号标注重传。同一份原始数据只解码、投递一次。
        if row[7] == true {
            ensure!(
                data["packets"].as_array().unwrap()[..idx]
                    .iter()
                    .any(|first| {
                        first[7] == false
                            && first[1] == row[1]
                            && first[2] == row[2]
                            && first[3] == row[3]
                            && first[4] == row[4]
                            && first[5] == row[5]
                    }),
                "重传无对应原包"
            );
            continue;
        }
        assert_eq!(row[7], false);
        let text = row[5].as_str().unwrap();
        let body = (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16))
            .collect::<Result<Vec<_>, _>>()?;
        let m = PeerMessage {
            kind: 2,
            opcode,
            body,
        };
        let msg = ObjectMessage::decode(&m, [0; 2], owner, |_| None)?.unwrap();
        if msg.identity() != owner && msg.identity()[0] != passive_network(seat) {
            continue;
        }
        wire.push((serde_json::from_value(row[0].clone())?, idx, m));
    }
    let mut frames = vec![];
    let mut inputs = data["inputs"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r[1] == seat);
    for sample in data["frames"].as_array().unwrap().iter().skip(1) {
        let input = inputs.next().unwrap();
        assert_eq!(input[0], sample[0]);
        let down = input[2]["KeyQ"].as_bool().unwrap();
        assert_eq!(input[2], json!({"KeyQ":down}));
        frames.push((
            serde_json::from_value(input[0].clone())?,
            down,
            sample[1][seat as usize].clone(),
        ));
    }
    assert!(inputs.next().is_none());
    Ok(Case {
        label: format!("{name}/{seat}"),
        owner,
        seat,
        role,
        first,
        frames,
        wire,
        map,
    })
}

/// 沿用实录的等级、转职、武器子类、身份与起点。装备为空槽时按装备规则取默认武器。
fn player(a: &Archive, catalog: &Catalog, c: &Case, peer: bool) -> Result<PlayerCharacter> {
    let job = serde_json::from_value(c.role["job"].clone())?;
    let point: [i32; 3] = serde_json::from_value(c.first["position"].clone())?;
    let weapon = serde_json::from_value(c.first["worn"]["weapon"].clone())?;
    let mut p = PlayerCharacter::load_job(
        a,
        job,
        point.map(|n| n as f32),
        weapon,
        0,
        serde_json::from_value(c.first["level"].clone())?,
        serde_json::from_value(c.role["growth"].clone())?,
    )?;
    let skills: Vec<[u8; 2]> = serde_json::from_value(c.role["skills"].clone())?;
    let mut gear = EquipmentRules::load(a)?.collect(a, catalog, job, &[])?;
    assert_eq!(gear.weapon_index()?, weapon);
    assert!(
        c.first["appearance"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["slot"] == 9 && v["item"] == gear.weapon_id)
    );
    gear.install_modifiers(&mut p.skill_environment.modifier);
    p.install_skills_with_equipment(a, &skills, &gear.common.skills)?;
    EquipmentRules::install_worn_weapon_data(catalog, &[], &mut p)?;
    gear.install_motion_layers(a, catalog, &mut p.runtime.resources)?;
    gear.refresh_mastery(&mut p)?;
    gear.install_attacks(&mut p.runtime.resources);
    gear.apply(&mut p.runtime.attributes)?;
    p.on_attributes_changed(false, false)?;
    p.usage.mp = crate::combat::mp::MpState::initialized(p.runtime.attributes.integer("[mp max]")?);
    p.runtime.network_identity = Some(c.owner);
    p.skill_environment.network_identity = Some(c.owner);
    p.runtime.controlling = !peer;
    p.runtime.physics.locally_controlled = !peer;
    p.skill_environment.controlling = !peer;
    p.objects.install_scene(c.owner, peer, [].into());
    if !peer {
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 74,
                id: 3037,
                additional: 30,
                ..Default::default()
            });
    }
    p.runtime.damage.clock = || 0;
    p.particles.set_effect_rate(2);
    p.update(0, &Default::default(), Some(&c.map))?;
    Ok(p)
}

/// 读取完整动作位置和实际作用框，未启动的角色也要记录。
fn snapshot(p: &PlayerCharacter) -> Value {
    let r = &p.runtime;
    let d = p.gunner_actions.random_shoot.as_ref().unwrap();
    json!([
        r.action.state.native_code(),
        d.pose,
        d.offset,
        r.movement.animation_rate,
        r.resources.motions.motion_snapshot().map(|s| s.frame),
        r.resources.motions.current_attack_boxes(),
        d.timer
            .as_ref()
            .map(|timer| [timer.count(), timer.getEventMaxCount()]),
        d.received.len(),
        p.objects.received_removals,
        p.usage.mp.value,
        p.objects
            .instances
            .iter()
            .map(|o| (o.network_identity(), o.dead))
            .collect::<Vec<_>>()
    ])
}

/// 收尾必须经过站立确认，独立枪口和附层也须正常退场。
fn finished(p: &PlayerCharacter) {
    let d = p.gunner_actions.random_shoot.as_ref().unwrap();
    assert_eq!(p.runtime.action.state, CharacterState::Standing);
    assert!(d.pose.is_none() && d.timer.is_none() && d.received.is_empty());
    assert!(
        p.effects.animations[d.slots.clone()]
            .iter()
            .all(|l| !l.attached)
    );
    assert!(p.objects.instances.is_empty() && p.objects.effects.is_empty());
    assert!(p.runtime.pending_request().is_none());
}

/// 按实录顺序执行正式解码与接收，核对攻击框、所有注销和观察席无回发。
fn observe(a: &Archive, catalog: &Catalog, c: &Case) -> Result<()> {
    let seat = c.seat;
    let mut p = player(a, catalog, c, true)?;
    let mut incoming = c.wire.iter().peekable();
    let mut active = BTreeSet::new();
    let mut counts = [0; 5];
    for (t, _, _) in &c.frames {
        p.update(*t, &Default::default(), Some(&c.map))?;
        while let Some((ms, idx, m)) = incoming.next_if(|v| v.0 == *t) {
            let decode =
                || ObjectMessage::decode(m, [0; 2], c.owner, |_| None)?.context("缺少实录消息");
            let msg = decode()?;
            let was_alive = p
                .objects
                .instances
                .iter()
                .any(|o| o.network_identity() == Some(msg.identity()) && !o.dead);
            let accepted = p.receive_object(decode()?, seat, &c.map, &mut None)?;
            let mut detail = Value::Null;
            match msg {
                ObjectMessage::UseSkill(v) => {
                    assert!(accepted && v.skill as i32 == ID && v.level == 1);
                    assert_eq!(p.usage.mp.value, v.remaining_mp);
                    counts[0] += 1;
                }
                ObjectMessage::State(v) => {
                    assert!(accepted);
                    let d = p.gunner_actions.random_shoot.as_ref().unwrap();
                    assert_eq!(p.runtime.action.state.native_code(), i32::from(v.state));
                    if v.arguments.is_empty() {
                        assert!(d.pose.is_none() && d.timer.is_none());
                        assert_eq!(p.runtime.action.state, CharacterState::Standing);
                    } else {
                        assert_eq!(v.arguments.len(), 3);
                        assert_eq!(d.timer.as_ref().unwrap().getEventMaxCount(), CAPTURED_SHOTS);
                        assert_eq!(d.pose, Some(v.arguments[0] as usize));
                        assert_eq!(d.offset, v.arguments[1]);
                        assert_eq!(
                            p.runtime.resources.motions.motion_snapshot().unwrap().frame,
                            d.motion.first[d.pose.unwrap()]
                        );
                    }
                    detail = json!([v.arguments, p.runtime.resources.motions.attack]);
                    counts[1] += 1;
                }
                ObjectMessage::Create(v) => {
                    assert!(accepted && active.insert(v.identity));
                    assert_eq!(v.owner, c.owner);
                    assert_eq!(v.identity[0], passive_network(seat));
                    let d = p.gunner_actions.random_shoot.as_ref().unwrap();
                    assert!(d.received.contains(&v.identity));
                    let object = p
                        .objects
                        .instances
                        .iter()
                        .find(|o| o.network_identity() == Some(v.identity))
                        .unwrap();
                    assert!(!object.isMyControlObject());
                    assert_eq!(object.position(), v.motion.position);
                    assert_eq!(object.definition.index, u32::from(v.index));
                    assert_eq!(object.attack_boxes().len(), 1);
                    detail = json!([
                        v.owner,
                        v.identity,
                        v.index,
                        object.animation_path(),
                        object.position(),
                        object.motion.velocity,
                        object.attack_boxes(),
                        object.attack.as_ref().unwrap()
                    ]);
                    counts[2] += 1;
                }
                ObjectMessage::Destroy(id) => {
                    assert!(active.remove(&id));
                    assert_eq!(accepted, was_alive);
                    assert!(
                        !p.objects
                            .instances
                            .iter()
                            .any(|o| o.network_identity() == Some(id) && !o.dead)
                    );
                    counts[3] += 1;
                    counts[4] += usize::from(accepted);
                }
                _ => unreachable!(),
            }
            println!(
                "PROBE wire {} {ms} {idx} {:02x} {accepted} {:?} {} {}",
                c.label,
                m.opcode,
                m.body,
                detail,
                snapshot(&p)
            );
        }
        let mut out = vec![];
        p.apply_notifications(Some(&mut out))?;
        p.objects.publish_creations(seat, &mut out)?;
        p.objects.publish_removals(&mut out)?;
        assert!(out.is_empty());
        println!("PROBE peer {} {t} {}", c.label, snapshot(&p));
    }
    assert!(active.is_empty() && incoming.next().is_none());
    finished(&p);
    let limit = CAPTURED_SHOTS as usize;
    assert_eq!([counts[0], counts[2], counts[3]], [1, limit, limit]);
    assert_eq!(counts[4], p.objects.received_removals);
    assert_eq!(counts[4], counts[3]);
    println!("PROBE peer-end {} {:?}", c.label, counts);
    Ok(())
}

thread_local! {
    // 每次测试更新之前取实际种子副本。只通过 DamageRuntime 的测试时钟接口提供毫秒数。
    static CLOCK: Cell<(u32,u32)> = const { Cell::new((0,0)) };
}

/// 仅在实录换姿帧固定姿势抽样。相同帧的其他抽样也受控，不用于反推实跑子弹落点。
fn pose_clock() -> u32 {
    CLOCK.with(|cell| {
        let (seed, target) = cell.get();
        let mut next = SeededRandom { seed: target };
        next.next_value();
        cell.set((next.seed, target));
        target.wrapping_sub(seed)
    })
}

/// 逐帧预置测试时钟。小整数为 SeededRandom 的确定性输入，逐次验证原取四和跳过原姿势的取三。
fn schedule(p: &mut PlayerCharacter, pose: Option<usize>) {
    let Some(next) = pose else {
        p.runtime.damage.clock = || 0;
        return;
    };
    let current = p.gunner_actions.random_shoot.as_ref().unwrap().pose;
    let (target, modulus, draw) = if let Some(last) = current {
        assert_ne!(last, next);
        let index = next - usize::from(next > last);
        ([1, 6, 0][index], 3, index)
    } else {
        ([0, 1, 6, 2][next], 4, next)
    };
    assert_eq!(
        (SeededRandom { seed: target }.next_value() % modulus) as usize,
        draw
    );
    CLOCK.with(|cell| cell.set((p.runtime.damage.random.borrow().seed, target)));
    p.runtime.damage.clock = pose_clock;
}

/// 以职业状态枚举匹配客户端的调试快照。
fn shooting_state() -> String {
    format!("{:?}", CharacterState::for_job(GunnerState::RandomShoot))
}

/// 从实录主动画首帧变化提取姿势。使用本地角色的帧时刻，转发器采集时间只用于观察席。
fn poses(c: &Case, p: &PlayerCharacter) -> BTreeMap<i32, usize> {
    let d = p.gunner_actions.random_shoot.as_ref().unwrap();
    let shooting = shooting_state();
    let mut changes = BTreeMap::new();
    let mut previous = None;
    for (t, _, row) in &c.frames {
        if row["state"] != shooting {
            continue;
        }
        let frame = row["frame"].as_i64().unwrap() as i32;
        let i = d
            .motion
            .first
            .iter()
            .rposition(|first| frame >= *first)
            .unwrap();
        if previous != Some(i) {
            assert_eq!(frame, d.motion.first[i]);
            changes.insert(*t, i);
            previous = Some(i);
        }
    }
    changes
}

struct Replay {
    states: usize,
    final_pose_at_limit: Option<i32>,
    messages: Vec<(i32, PeerMessage)>,
}

/// 输入真实按键和时刻。记录末帧前的时钟、发射上限与确认后的全量 05，创建和注销走同一发布入口。
fn control(a: &Archive, catalog: &Catalog, c: &Case, fixed: Option<u32>) -> Result<Replay> {
    let mut p = player(a, catalog, c, false)?;
    let mut keys = BindingInputContext::default();
    let key = crate::input::keyboard_index("KeyQ").unwrap();
    let slot = p
        .skill_environment
        .bindings
        .shortcuts
        .iter()
        .position(|k| *k == key)
        .unwrap();
    let index = usize::from(dnf_protocol::skill::QUICK_SLOTS[slot]);
    let entries = &mut p.runtime.skill_input.entries;
    entries.resize(dnf_protocol::skill::SKILL_SLOT_COUNT, None);
    entries.fill(None);
    entries[index] = Some(ID);
    let shooting = shooting_state();
    let mut changes = poses(c, &p);
    let mut sent = vec![];
    let mut messages = vec![];
    let mut active = BTreeSet::new();
    let mut created = 0;
    let mut uses = 0;
    let mut left = None;
    let mut delayed = None;
    let seed = fixed.unwrap_or(crate::random::INITIAL_GLOBAL_RANDOM_SEED);
    p.runtime.damage.random.borrow_mut().seed = seed;
    let tag = format!("{}/{seed}", c.label);
    for (t, down, row) in &c.frames {
        if fixed.is_none() {
            schedule(&mut p, changes.remove(t));
        }
        keys.primary.set_key(key, *down);
        let held = p
            .skill_environment
            .bindings
            .sample(&mut keys, &mut p.runtime, true);
        p.update(*t, &held, Some(&c.map))?;
        let d = p.gunner_actions.random_shoot.as_ref().unwrap();
        let state = p.runtime.pending_request();
        if let Some(pose) = d.pose {
            let timer = d.timer.as_ref().unwrap();
            let frame = p.runtime.resources.motions.motion_snapshot().unwrap().frame;
            let last = d.motion.last[pose];
            assert_eq!(timer.getEventMaxCount(), CAPTURED_SHOTS);
            assert_eq!(timer.isEnd(), timer.count() == timer.getEventMaxCount());
            if let Some(tail) = delayed {
                // 到达上限又遇到末帧时，上一帧的同优先级换姿获准。下一帧不得再发弹或再次换姿。
                assert_eq!(*t, tail + (c.frames[1].0 - c.frames[0].0));
                assert!(timer.isEnd() && frame < last);
            }
            if frame >= last {
                // process 先入队站立，再入队换姿，addSetStatePacket 允许同优先级后项覆盖前项。
                if timer.isEnd() {
                    assert_eq!(timer.count(), timer.getEventMaxCount());
                    assert!(delayed.replace(*t).is_none());
                }
                let req = state.unwrap();
                assert_eq!(req.priority, 0);
                assert!(d.handles(req.state));
                assert_ne!(req.arguments[0], pose as i32);
                assert_eq!(
                    req.arguments[1],
                    d.age(&p.runtime.resources, p.runtime.movement.animation_rate)
                );
            } else if timer.isEnd() {
                assert_eq!(state.unwrap().state, CharacterState::Standing);
                assert!(state.unwrap().arguments.is_empty());
                assert_eq!(timer.count(), timer.getEventMaxCount());
                assert!(left.replace(*t).is_none());
            } else {
                assert!(state.is_none());
            }
            if state.is_some() {
                println!(
                    "PROBE boundary {tag} {t} pose={pose} frame={frame} last={last} count={} max={} end={} next={:?}",
                    timer.count(),
                    timer.getEventMaxCount(),
                    timer.isEnd(),
                    state.unwrap().arguments
                );
            }
        }
        let mut out = vec![];
        p.apply_notifications(Some(&mut out))?;
        p.objects.publish_creations(c.seat, &mut out)?;
        out.extend(p.objects.take_messages());
        p.objects.publish_removals(&mut out)?;
        for m in out {
            println!("PROBE host-msg {tag} {t} {:02x} {:?}", m.opcode, m.body);
            if matches!(
                m.opcode,
                USE_SKILL | SET_STATE | CREATE_PASSIVE_OBJECT | DESTROY_OBJECT
            ) {
                messages.push((*t, m.clone()));
            }
            match ObjectMessage::decode(&m, [0; 2], c.owner, |_| None)? {
                Some(ObjectMessage::UseSkill(v)) => {
                    assert_eq!(i32::from(v.skill), ID);
                    assert_eq!(
                        m.body,
                        c.wire
                            .iter()
                            .find(|(_, _, packet)| packet.opcode == USE_SKILL)
                            .unwrap()
                            .2
                            .body
                    );
                    uses += 1;
                }
                Some(ObjectMessage::State(v)) => {
                    assert_eq!([v.network_id, v.object_id], c.owner);
                    sent.push(m.body);
                }
                Some(ObjectMessage::Create(v)) => {
                    assert_eq!(v.owner, c.owner);
                    assert!(active.insert(v.identity));
                    created += 1;
                }
                Some(ObjectMessage::Destroy(id)) => assert!(active.remove(&id)),
                _ => {}
            }
        }
        if fixed.is_none() {
            let active = row["state"] == shooting;
            let d = p.gunner_actions.random_shoot.as_ref().unwrap();
            assert_eq!(d.active(), active, "{tag} {t}");
            if active {
                assert_eq!(
                    json!(p.runtime.resources.motions.current_path()),
                    row["motion"]
                );
                assert_eq!(json!(p.runtime.position()), row["position"]);
                assert_eq!(
                    p.runtime.resources.motions.motion_snapshot().unwrap().frame,
                    row["frame"].as_i64().unwrap() as i32,
                    "{tag} {t}"
                );
                assert_eq!(
                    json!(p.runtime.resources.motions.current_attack_boxes()),
                    row["attack_boxes"],
                    "{tag} {t}"
                );
            }
        }
        println!("PROBE host {tag} {t} {}", snapshot(&p));
    }
    finished(&p);
    assert_eq!((uses, created, active.len()), (1, CAPTURED_SHOTS, 0));
    if fixed.is_none() {
        assert!(changes.is_empty());
        let expected = c
            .wire
            .iter()
            .filter(|(_, _, m)| m.opcode == SET_STATE)
            .map(|(_, _, m)| m.body.clone())
            .collect::<Vec<_>>();
        assert_eq!(sent, expected, "{tag}");
    }
    println!(
        "PROBE host-end {tag} states={} created={created} tie={delayed:?} exit={} exact={}",
        sent.len(),
        left.unwrap(),
        fixed.is_none()
    );
    Ok(Replay {
        states: sent.len(),
        final_pose_at_limit: delayed,
        messages,
    })
}
