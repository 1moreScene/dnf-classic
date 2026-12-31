use super::*;
/// 66B91D…66BA48 左向帧的图边随面向交换，纵向只投影一次离地高度。
#[test]
fn at_mechanic_cursor_projection() {
    let mut t = Target {
        id: [2, 3],
        position: [100, 160, 10],
        bounds: FrameBounds {
            left: 5,
            right: 20,
            top: 70,
            bottom: 0,
        },
        right: true,
        special: false,
        priority: 1,
    };
    assert!(t.intersects([120, 80, 0], [0, 0]));
    t.right = false;
    assert!(!t.intersects([120, 80, 0], [0, 0]));
    assert!(t.intersects([80, 80, 0], [0, 0]));
    assert!(!t.intersects([80, 79, 0], [0, 0]));
}
use crate::{
    action::{Candidate, Key, Kind},
    character::StateRequest,
    input::BindingInputContext,
    passive_object::HoldTarget,
};
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, SET_STATE, SetStatePacket,
};

const OWNER: Id = [0x111, 17];
const TARGET: Id = [0x111, 21];
/// 用实际安装目录的女枪表初始化，模型和音效走职业真实装载入口。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )
}
/// 机器人和觉醒使用同一角色、场景和物品背包。
fn actor(
    a: &Archive,
    job: u8,
    remote: bool,
    right: bool,
    skills: &[[u8; 2]],
) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, job, [500., 300., 0.], 0, 0, 60, 3)?;
    p.runtime.network_identity = Some(OWNER);
    p.runtime.controlling = !remote;
    p.runtime.physics.locally_controlled = !remote;
    p.runtime.resources.facing = if right {
        Direction::Right
    } else {
        Direction::Left
    };
    p.install_skills(a, skills)?;
    let scene = [OWNER, TARGET].map(|id| Candidate {
        key: Key::Character(id),
        network: Some(id),
        kind: Kind::Character(job),
        team: Some(i32::from(id[1])),
        position: [
            if id == OWNER {
                500
            } else if right {
                650
            } else {
                350
            },
            300,
            0,
        ],
        right: true,
        level: 60,
        hp: Some(900),
        max: Some(900),
        mp: Some(500),
        alive: true,
        confused: false,
        master: None,
        ai_target: None,
        attack: None,
        velocity: None,
    });
    p.objects.install_scene(OWNER, remote, scene.into());
    p.objects.hold_targets = [HoldTarget {
        key: Key::Character(TARGET),
        height: 120,
        hittable: true,
        grabbable: false,
        grabbable_without_flag: false,
    }]
    .into();
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 30,
            ..Default::default()
        });
    p.update(0, &Default::default(), None)?;
    Ok(p)
}
/// 真实快捷栏、方向与基本键都由同一输入环境采样。
fn frame(
    p: &mut PlayerCharacter,
    keys: &mut BindingInputContext,
    t: i32,
    key: Option<i32>,
) -> Result<()> {
    let b = &mut p.skill_environment.bindings;
    for k in b.keys.values().map(|v| v.key).chain([b.shortcuts[0]]) {
        keys.primary.set_key(k, key == Some(k));
    }
    let held = b.sample(keys, &mut p.runtime, true);
    p.update(t, &held, None)?;
    p.apply_local_notifications()
}
/// 同技能号必须保留各自的 MOB。待交付快照使用女枪实际技能列，Ez-8 不允许提前出手。
#[test]
fn at_mechanic_robots_and_voices() -> Result<()> {
    use crate::{
        character::runtime_resources::ActionOutput, jobs::gunner::mechanic::robots::Model,
    };
    let a = archive()?;
    for (job, id, index, voice) in [
        (5, 28, 60003, "R_FG_CDOWN"),
        (5, 29, 60004, "FG_VIPER"),
        (5, 63, 60041, "FG_GFORCE"),
        (2, 63, 60018, "GN_TRMPESTER"),
    ] {
        let mut p = actor(&a, job, false, true, &[[id, 1]])?;
        let k = p.skill_environment.bindings.shortcuts[0];
        p.runtime.skill_input.entries[0] = Some(id.into());
        let mut keys = BindingInputContext::default();
        let mut seen = false;
        for t in (20..=3400).step_by(20) {
            frame(
                &mut p,
                &mut keys,
                t,
                (t == 20 || id == 28 && t <= 1600).then_some(k),
            )?;
            seen |= p
                .runtime
                .resources
                .outputs
                .iter()
                .any(|e| matches!(e,ActionOutput::SoundResource(s) if s==voice));
            if let Some(robot) = p.gunner_actions.ordnance.as_ref().unwrap().pending.get() {
                assert!(id != 28 || t > 1600);
                assert_eq!(robot.model.template(), index);
                if let Model::Tempester(s) = robot.model {
                    let skill = &p.runtime.skills.skills[&63];
                    assert_eq!([s.gun,s.missile,s.blast,s.self_destruct],[1,2,3,4].map(|i|skill.fixed_damage(i,Some(&mut p.skill_environment.modifier))));
                }
                break;
            }
        }
        assert!(seen, "job {job} skill {id} voice {voice}");
        assert!(
            p.gunner_actions.ordnance.as_ref().unwrap().pending.get().is_some(),
            "{job}/{id}"
        );
        p.leave_room_objects(3500)?;
        assert!(p.gunner_actions.ordnance.as_ref().unwrap().pending.get().is_none());
    }
    Ok(())
}
/// 4F1C99 登记人型护甲。角色和两类 APC 选 S3，普通目标用 S2，总余量仍受 S1 约束。
#[test]
fn at_mechanic_g0_character_limits() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 5, false, true, &[[96, 1]])?;
    let mut enemy = actor(&a, 5, true, false, &[])?;
    let r = &mut enemy.runtime;
    r.network_identity = Some(TARGET);
    r.resources
        .motions
        .install_current_bounds(Some(FrameBounds {
            left: 5,
            right: 5,
            top: 70,
            bottom: 0,
        }));
    assert!(!Target::special(TargetKind::Champion, &[0]));
    assert!(Target::special(TargetKind::Champion, &[0, 18]));
    for [total, ordinary, special] in [[12, 2, 8], [9, 3, 5], [4, 1, 7]] {
        let data = &mut p.runtime.skills.skills.get_mut(&96).unwrap().data;
        data.static_data[1..4].copy_from_slice(&[total, ordinary, special]);
        for apc_type in [None, Some(5), Some(8)] {
            let t = Target::character(r, apc_type).expect("角色当前帧可供锁定");
            assert!(t.special);
            for (special_target, limit) in [(t.special, special), (false, ordinary)] {
                let mut cursor =
                    Cursor::new(&p.runtime, &mut p.skill_environment.modifier, None, 0)?;
                let mut locks = Vec::new();
                let target = Target {
                    special: special_target,
                    ..t
                };
                let (_, count, cap) = cursor
                    .select(0, true, t.position, [0, 0], &[target], &mut locks)
                    .expect("首次锁定");
                assert_eq!((count, cap), (total.min(limit) as u8, limit as u8));
                assert_eq!(locks, vec![TARGET; usize::from(count)]);
            }
        }
    }
    r.hp.dead = true;
    assert!(Target::character(r, Some(8)).is_none());
    Ok(())
}

/// 79 先实际释放。改动 S0、S10 与机枪次数，在 96 指令和快捷栏两条路径比较实际物件与收尾时钟。
#[test]
fn at_mechanic_g0_input_and_lifecycle() -> Result<()> {
    let a = archive()?;
    for command in [false, true] {
        let mut p = actor(
            &a,
            5,
            false,
            !command,
            &[[79, 7], [81, 7], [95, 1], [96, 1]],
        )?;
        let mut keys = BindingInputContext::default();
        let k = p.skill_environment.bindings.shortcuts[0];
        p.runtime.skill_input.entries[0] = Some(96);
        // 与 DungeonScene 相同，先消费 UI 消息，后调用会清空输出的 apply_notifications。
        keys.primary.set_key(k, true);
        let held = p
            .skill_environment
            .bindings
            .sample(&mut keys, &mut p.runtime, true);
        p.update(20, &held, None)?;
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        assert!(!p.runtime.skills.skills[&96].isInCoolTime(20));
        assert!(p.skill_environment.outputs.iter().any(|o| matches!(
            o,
            crate::character::player_skill_environment::PlayerSkillOutput::SummonNotice(0x2b03)
        )));
        assert!(p.skill_environment.inventory.take_request().is_none());
        p.apply_local_notifications()?;
        frame(&mut p, &mut keys, 40, None)?;
        p.runtime.skill_input.entries[0] = Some(79);
        for t in (60..=1800).step_by(20) {
            frame(&mut p, &mut keys, t, (t == 60).then_some(k))?;
        }
        assert!(crate::jobs::gunner::mechanic::gseries::can_start_g0(&p));
        let d = &mut p.runtime.skills.skills.get_mut(&96).unwrap().data;
        d.static_data[0] = if command { 2600 } else { 460 };
        d.static_data[10] = 260;
        d.static_data[11] = 7;
        d.level_info[0][0] = 1345;
        p.runtime.skill_input.entries[0] = Some(96);
        let b = &mut p.skill_environment.bindings;
        let sequence = if command {
            [
                LogicalKey::Up,
                LogicalKey::Up,
                LogicalKey::Down,
                LogicalKey::Down,
                LogicalKey::Skill,
            ]
            .map(|s| b.keys[&(s as i32)].key)
            .to_vec()
        } else {
            vec![k]
        };
        let jump = b.keys[&(LogicalKey::Jump as i32)].key;
        let mut t = 1820;
        for key in sequence {
            frame(&mut p, &mut keys, t, Some(key))?;
            frame(&mut p, &mut keys, t + 20, None)?;
            t += 40;
        }
        assert_eq!(p.runtime.action.state, state());
        let (mut lock, mut spawn, mut end) = (None, None, None);
        for now in (t..=t + 6000).step_by(20) {
            let aiming = p.gunner_actions.at_mechanic.as_ref().unwrap().camera().is_some();
            if aiming {
                lock.get_or_insert(now);
            }
            frame(
                &mut p,
                &mut keys,
                now,
                (command && lock == Some(now)).then_some(jump),
            )?;
            if let Some(o) = p
                .objects
                .instances
                .iter()
                .find(|o| o.definition.index == 22269)
            {
                spawn.get_or_insert(now);
                assert_eq!(o.attack.as_ref().unwrap().damage, 1345.);
            }
            if p.runtime.action.state == CharacterState::Standing {
                end = Some(now);
                break;
            }
        }
        let elapsed = spawn.unwrap() - lock.unwrap();
        if command {
            assert!(elapsed <= 260, "jump {elapsed}");
        } else {
            assert!((600..=680).contains(&elapsed), "timeout {elapsed}");
        }
        assert_eq!(end.unwrap() - spawn.unwrap(), 260);
        assert!(p.runtime.skills.skills[&96].isInCoolTime(end.unwrap()));
        assert!(p.gunner_actions.at_mechanic.as_ref().unwrap().camera().is_none());
        p.leave_room_objects(t + 6200)?;
        // 客户端过门的第二步由 place_in_room 调至此处，随行物件此时才完成移交。
        p.place_in_scene(17, t + 6200, [380, 260])?;
        assert!(p.objects.instances.is_empty());
        assert!(p.objects.take_messages().is_empty());
    }
    Ok(())
}
/// 以两个不同控制席互换方向，沿 15、05、17 发布和接收全部子件，命中消费后再确认周边攻击值。
#[test]
fn at_mechanic_g0_projectiles_peer() -> Result<()> {
    let a = archive()?;
    let map = CNRDMap {
        tiles: vec![vec![[0; 14]; 45]; 60],
        extended_tiles: vec![],
        virtual_movable_area: vec![],
        passive_objects: vec![],
    };
    for seat in [0, 2] {
        let mut p = actor(&a, 5, false, seat == 0, &[[96, 1]])?;
        let mut q = actor(&a, 5, true, seat == 0, &[[96, 1]])?;
        for actor in [&mut p, &mut q] {
            let d = &mut actor.runtime.skills.skills.get_mut(&96).unwrap().data;
            d.static_data[11] = 5;
            for (col, num) in d.level_info.iter_mut().zip([321, 751, 798, 1073, 1012]) {
                col[0] = num;
            }
        }
        let x = p.gunner_actions.at_mechanic.as_mut().unwrap();
        let data = Payload::read(&p.runtime, &mut p.skill_environment.modifier)?;
        x.weapon
            .spawn(&p.runtime, &mut p.objects, data, &[TARGET, TARGET], None, 0)?;
        let mut created = vec![];
        let mut contacts = [0, 0];
        let mut gatling = 0;
        let mut area = [0, 0];
        for now in (0..=14500).step_by(25) {
            for actor in [&mut p, &mut q] {
                actor.objects.advance(now, actor.runtime.position(), true)?;
            }
            for o in p.objects.instances.iter_mut().filter(|o| !o.dead) {
                if o.definition.index == 22269 {
                    if o.attack_enabled
                        && o.history
                            .objects
                            .insert(crate::combat::hit_history::HitHistory::party_target(TARGET))
                    {
                        gatling += 1;
                    }
                    continue;
                }
                let i = usize::from(o.definition.index == 22272);
                if o.pending_single_contact(TARGET) {
                    assert_eq!(o.attack.as_ref().unwrap().damage, [751., 1073.][i]);
                    let (point, flags) = o.take_single_contact(TARGET).unwrap();
                    assert_eq!(point.origin[2], 60.);
                    assert_eq!(flags, [1, 1]);
                    assert!(o.take_single_contact(TARGET).is_none());
                    contacts[i] += 1;
                    o.finish_native_contact_attempt()?;
                }
                if o.received_state == Some(3) {
                    assert_eq!(o.attack.as_ref().unwrap().damage, [798., 1012.][i]);
                    if !o.attack_boxes().is_empty() {
                        area[i] += 1;
                    }
                }
            }
            let mut wire = vec![];
            p.objects.publish_creations(seat, &mut wire)?;
            wire.extend(p.objects.take_messages());
            p.objects.publish_removals(&mut wire)?;
            for msg in wire {
                match msg.opcode {
                    SET_STATE => {
                        use dnf_protocol::peer::ObjectMessage;
                        q.runtime.resources.now_ms = now;
                        let packet = SetStatePacket::decode_body(&msg.body)?;
                        let mut bad = packet.clone();
                        bad.arguments.push(8);
                        assert!(!q.receive_object(
                            ObjectMessage::State(bad),
                            seat,
                            &map,
                            &mut None
                        )?);
                        assert!(!q.receive_object(
                            ObjectMessage::State(packet.clone()),
                            seat ^ 1,
                            &map,
                            &mut None
                        )?);
                        assert!(q.receive_object(
                            ObjectMessage::State(packet.clone()),
                            seat,
                            &map,
                            &mut None
                        )?);
                        assert!(!q.receive_object(
                            ObjectMessage::State(packet),
                            seat,
                            &map,
                            &mut None
                        )?);
                    }
                    DESTROY_OBJECT => {
                        use dnf_protocol::peer::ObjectMessage;
                        let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
                        assert!(q.receive_object(
                            ObjectMessage::Destroy(id),
                            seat,
                            &map,
                            &mut None
                        )?);
                        assert!(!q.receive_object(
                            ObjectMessage::Destroy(id),
                            seat,
                            &map,
                            &mut None
                        )?);
                    }
                    CREATE_PASSIVE_OBJECT => {
                        let (header, bytes) =
                            StationaryObjectPacket::<0>::decode_stationary_data(&msg.body)?;
                        assert_eq!(header.owner, Some(OWNER));
                        created.push(header.index);
                        if header.index == 22269 {
                            assert_eq!(bytes[0], 5);
                            let data =
                                Payload::read(&q.runtime, &mut q.skill_environment.modifier)?;
                            let packet = StationaryObjectPacket::<17>::decode_body(&msg.body)?;
                            assert!(data.matches(&q.runtime, &packet));
                            q.gunner_actions.at_mechanic.as_mut().unwrap().weapon.spawn(
                                &q.runtime,
                                &mut q.objects,
                                data,
                                &[TARGET, TARGET],
                                Some(header.identity),
                                now,
                            )?;
                        } else {
                            macro_rules! check {
                                ($n:literal) => {{
                                    let packet =
                                        StationaryObjectPacket::<$n>::decode_body(&msg.body)?;
                                    assert!(!q.receive_skill_object(
                                        packet.clone(),
                                        seat ^ 1,
                                        now
                                    )?);
                                    let mut wrong = packet.clone();
                                    wrong.data[1] ^= 1;
                                    assert!(!q.receive_skill_object(wrong, seat, now)?);
                                    assert!(
                                        q.receive_skill_object(packet.clone(), seat, now)?,
                                        "{now} {packet:?}"
                                    );
                                    assert!(!q.receive_skill_object(packet, seat, now)?);
                                }};
                            }
                            if bytes.len() == 5 {
                                check!(5);
                            } else {
                                check!(9);
                            }
                        }
                    }
                    _ => {}
                }
            }
            assert!(q.objects.take_messages().is_empty());
            assert!(
                q.objects
                    .instances
                    .iter()
                    .all(|o| !o.pending_single_contact(TARGET))
            );
        }
        assert_eq!(gatling, 5);
        assert_eq!(created.iter().filter(|&&i| i == 22271).count(), 24);
        assert_eq!(created.iter().filter(|&&i| i == 22272).count(), 12);
        assert_eq!(contacts, [4, 2]);
        assert!(area.iter().all(|&n| n > 0));
        assert!(p.objects.instances.iter().all(|o| o.dead));
        assert!(q.objects.instances.iter().all(|o| o.dead));
    }
    Ok(())
}
/// 重复角色状态不能跳过前置形态检查，也不能消费新的攻击资格。
#[test]
fn at_mechanic_g0_rejects_missing_form() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 5, true, true, &[[96, 1]])?;
    for phase in [0, 1] {
        assert!(
            p.receive_state(&StateRequest {
                state: state(),
                arguments: vec![phase],
                priority: 0,
                sent: true
            })
            .is_err()
        );
    }
    assert!(p.objects.instances.is_empty());
    Ok(())
}

/// 复用男枪收发回放的包分发器，女枪有自己的百分比、半径与等级表，观察席没有二次扣费。
#[test]
fn at_mechanic_controls_peer() -> Result<()> {
    use crate::jobs::gunner::mechanic::tests::replay;
    use dnf_protocol::peer::SkillTargetPacket;
    let a = archive()?;
    for (id, hold, right) in [
        (28, 1, true),
        (28, 1401, false),
        (29, 1, true),
        (43, 1, true),
        (46, 1, false),
        (50, 1, true),
        (50, 1001, false),
        (63, 1, false),
    ] {
        let skills = [[27, 5], [id, 1]];
        let mut local = actor(&a, 5, false, right, &skills)?;
        let mut peer = actor(&a, 5, true, right, &skills)?;
        for p in [&mut local, &mut peer] {
            p.skill_environment.network_identity = Some(OWNER);
            p.runtime.skill_input.entries[0] = Some(i32::from(id));
            let data = &mut p
                .runtime
                .skills
                .skills
                .get_mut(&i32::from(id))
                .unwrap()
                .data;
            match id {
                28 => {
                    data.static_data[0] = 387;
                    data.level_info[5][0] = 4311;
                }
                29 => {
                    data.level_info[3][0] = 7453;
                }
                43 => {
                    data.level_info[0][0] = 8317;
                }
                46 => {
                    for (c, n) in data.level_info.iter_mut().zip([7111, 17, 30, 41, 59]) {
                        c[0] = n;
                    }
                }
                _ => {}
            }
        }
        let payloads = replay(&mut local, &mut peer, id.into(), hold)?;
        for p in [&local, &peer] {
            match id {
                28 | 29 | 63 => {
                    let robot = p.gunner_actions.ordnance.as_ref().unwrap().pending.get().unwrap();
                    assert_eq!(robot.right, right);
                    match id {
                        28 => {
                            // 主体终帧可能落在相邻采样点之间，直接对照 1A 实际携带的毫秒和变更后的 S0、L5。
                            assert_eq!(payloads.len(), 1);
                            let packet = dnf_protocol::peer::SkillEffectPacket::<2>::decode_body(
                                &payloads[0],
                            )?;
                            let elapsed = i32::from(u16::from_le_bytes(packet.data));
                            let d = &p.runtime.skills.skills[&28].data;
                            if hold > 1 {
                                assert_eq!(elapsed, d.static_data[0]);
                            } else {
                                assert!((0..20).contains(&elapsed));
                            }
                            let [base, low, high] = [2, 4, 5].map(|i| d.level_info[i][0]);
                            assert_eq!(
                                robot.lifetime,
                                base + low + elapsed * (high - low) / d.static_data[0]
                            );
                        }
                        29 => assert_eq!(robot.lifetime, 7453),
                        _ => assert_eq!(robot.model.template(), 60041),
                    }
                }
                43 => assert!(
                    p.runtime
                        .common_skills
                        .camouflage_until
                        .is_some_and(|t| t > 8317)
                ),
                46 => {
                    assert_eq!(p.robotics(3201), Some([17, 30, 41, 59]));
                    assert!(p.robotics(10000).is_none());
                }
                50 => {
                    assert_eq!(payloads.len(), 1);
                    let (_, point) = SkillTargetPacket::decode_detonation(&payloads[0])?;
                    assert_eq!(point, if hold == 1 { [65535; 2] } else { [370, 300] });
                    assert!(p.runtime.cursor_position().is_none());
                }
                _ => unreachable!(),
            }
        }
        assert!(peer.skill_environment.inventory.take_request().is_none());
    }
    Ok(())
}
/// 女枪 42 的受击百分比与主动 27 的千分比分开；变更测试表检验实际反击快照。
#[test]
fn at_mechanic_crisis_hit() -> Result<()> {
    use crate::attack::AttackInfo;
    let a = archive()?;
    let mut p = actor(&a, 5, false, true, &[[27, 5], [42, 1]])?;
    let skill = p.runtime.skills.skills.get_mut(&42).unwrap();
    skill.data.level_info[0][0] = 100;
    p.crisis_hit(&AttackInfo::default())?;
    assert!(p.gunner_actions.ordnance.as_ref().unwrap().mechanic.crisis.get().is_none());
    let mut attack = AttackInfo::default();
    attack.damage = 101.;
    p.crisis_hit(&attack)?;
    let bot = p.gunner_actions.ordnance.as_ref().unwrap().mechanic.crisis.take().unwrap();
    assert_eq!(bot.model.template(), 60002);
    // 19h 经本机回调后才启动 42 自己的冷却，16h 的来源和动作另行接收。
    p.apply_local_notifications()?;
    assert!(p.runtime.skills.skills[&42].isInCoolTime(0));
    assert!(!bot.double);
    assert!(crate::jobs::gunner::mechanic::robots::valid_launch(
        &bot.launch.unwrap().1
    ));
    p.crisis_hit(&attack)?;
    assert!(p.gunner_actions.ordnance.as_ref().unwrap().mechanic.crisis.get().is_none());
    Ok(())
}
