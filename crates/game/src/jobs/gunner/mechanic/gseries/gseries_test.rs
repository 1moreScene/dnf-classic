//! 用真实 SKL、SD、CHR、PTL、OBJ、ATK、ANI 和 05/13/15 回放两个职业。
use super::*;
use crate::{
    action::{Candidate, Kind},
    character::{StateRequest, character_entry::SkillLevelAdjustment},
    input::BindingInputContext,
    passive_object::HoldTarget,
};
use dnf_protocol::peer::{
    CHANGE_SKILL_EFFECT, CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, HitPacket,
    ObjectMessage, SET_STATE, SetStatePacket, SkillEffectPacket,
};

const OWNER: Identity = [0x111, 11];
const TARGET: Identity = [0x111, 12];

/// 直接打开项目使用的同一份脚本包。
fn archive() -> Result<Archive> {
    crate::test_archive()
}

/// 同屏放入一个可受击但不可抓取的角色。G3 的选择无需抓取权限。
fn player(a: &Archive, job: u8, remote: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, job, [300., 300., 0.], 0, 0, 60, 3)?;
    p.runtime.network_identity = Some(OWNER);
    p.skill_environment.network_identity = Some(OWNER);
    p.runtime.physics.locally_controlled = !remote;
    p.install_skills(a, &[[79, 7], [80, 5], [81, 1]])?;
    let scene = [OWNER, TARGET].map(|id| Candidate {
        key: Key::Character(id),
        network: Some(id),
        kind: Kind::Character(2),
        team: Some(i32::from(id[1])),
        position: [if id == OWNER { 300 } else { 430 }, 300, 0],
        right: true,
        level: 60,
        hp: Some(500),
        max: Some(500),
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
    p.runtime.controlling = !remote;
    p.runtime.skill_input.entries[..3].copy_from_slice(&[Some(79), Some(80), Some(81)]);
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 绑定输入与触屏快捷栏均查询同一允许表，再由 56B360 消费发动键。
fn frame(p: &mut PlayerCharacter, now: i32, slot: Option<usize>) -> Result<()> {
    let mut keys = BindingInputContext::default();
    if let Some(slot) = slot {
        keys.primary
            .set_key(p.skill_environment.bindings.shortcuts[slot], true);
    }
    let held = p
        .skill_environment
        .bindings
        .sample(&mut keys, &mut p.runtime, true);
    p.update(now, &held, None)?;
    p.apply_local_notifications()?;
    Ok(())
}

/// 对等角色使用实际状态接收入口，不直接写角色的施法字段。
fn state(p: &mut PlayerCharacter, state: CharacterState, arguments: Vec<i32>) -> Result<()> {
    p.receive_state(&StateRequest {
        state,
        arguments,
        priority: 1,
        sent: true,
    })
}

/// 准备和出手分开提交。使用真实时间列，动作完成后再退回站立。
fn cast(p: &mut PlayerCharacter, id: i32) -> Result<()> {
    let request = args(&p.runtime.skills.skills[&id], &mut p.skill_environment);
    state(p, CharacterState::Casting, request.to_vec())?;
    state(p, CharacterState::Casting, vec![1])?;
    state(p, CharacterState::Standing, vec![])
}

/// 单独推进物件时间以覆盖控制者与不同步的观察端帧率。
fn tick(p: &mut PlayerCharacter, now: i32) -> Result<()> {
    p.runtime.resources.now_ms = now;
    p.gunner_actions.gseries.as_mut().unwrap().advance(
        &mut p.runtime,
        &mut p.skill_environment.modifier,
        &mut p.objects,
    )?;
    p.objects.advance(now, p.runtime.position(), true)
}

/// 05 先到达，后续 15 必须与主对象和所有者一致。每次故意重复发送的创建均应被拒绝。
fn relay(
    owner: &mut PlayerCharacter,
    viewer: &mut PlayerCharacter,
    seat: u8,
    now: i32,
) -> Result<Vec<u16>> {
    let mut wire = Vec::new();
    owner.objects.publish_creations(seat, &mut wire)?;
    wire.extend(owner.objects.take_messages());
    owner.objects.publish_removals(&mut wire)?;
    let mut created = vec![];
    for msg in wire {
        match msg.opcode {
            SET_STATE => {
                let p = SetStatePacket::decode_body(&msg.body)?;
                let map = crate::world::CNRDMap {
                    original_gate_cells: Default::default(),
                    tiles: vec![vec![[0; 14]; 45]; 60],
                    extended_tiles: vec![],
                    virtual_movable_area: vec![],
                    passive_objects: vec![],
                };
                let mut invalid = p.clone();
                invalid.arguments.extend([0, 0]);
                assert!(!viewer.receive_object(
                    ObjectMessage::State(invalid),
                    seat,
                    &map,
                    &mut None
                )?);
                assert!(viewer.receive_object(ObjectMessage::State(p), seat, &map, &mut None)?);
            }
            CHANGE_SKILL_EFFECT => {
                let p = SkillEffectPacket::<0>::decode_body(&msg.body)?;
                assert!(!viewer.receive_gseries_charge(p.clone(), seat ^ 1, now)?);
                assert!(viewer.receive_gseries_charge(p.clone(), seat, now)?);
                assert!(!viewer.receive_gseries_charge(p, seat, now)?);
            }
            DESTROY_OBJECT => viewer
                .objects
                .receive_destroy(DestroyObjectPacket::decode_body(&msg.body)?.0)?,
            CREATE_PASSIVE_OBJECT => {
                if let Ok((p, data)) = Stationary::decode_stationary_data(&msg.body) {
                    assert!(!viewer.receive_gseries_stationary(&msg.body, seat ^ 1, now)?);
                    let mut wrong = msg.body.clone();
                    // 固定附加区之后还有两个保留字段。只篡改实际的状态字节或上级号。
                    wrong[msg.body.len() - data.len() - 3] ^= 0x80;
                    assert!(!viewer.receive_gseries_stationary(&wrong, seat, now)?);
                    assert!(
                        viewer.receive_gseries_stationary(&msg.body, seat, now)?,
                        "missing stationary {}",
                        p.index
                    );
                    assert!(!viewer.receive_gseries_stationary(&msg.body, seat, now)?);
                    created.push(p.index);
                } else {
                    let p = Bullet::decode_particle(&msg.body)?;
                    let mut wrong = p.clone();
                    wrong.parameter += 1;
                    assert!(!viewer.receive_gseries_moving(wrong, seat, now)?);
                    assert!(viewer.receive_gseries_moving(p.clone(), seat, now)?);
                    assert!(!viewer.receive_gseries_moving(p, seat, now)?);
                    created.push(22248);
                }
            }
            _ => {}
        }
    }
    Ok(created)
}

/// 实按控制端，改动静态与等级列后验证飞行弹、爆炸攻击与双向起点，准备中换房不再出手。
#[test]
fn gunner_mechanic_gseries_shortcut_and_bullet() -> Result<()> {
    let a = archive()?;
    for job in [2, 5] {
        for right in [false, true] {
            let mut p = player(&a, job, false)?;
            p.runtime.resources.facing = if right {
                MovementDirection::Right
            } else {
                MovementDirection::Left
            };
            assert!(matches!(p.skill_shortcut(80).0, SkillShortcut::Disabled));
            let cost = p.shortcut_status(79, 0).mp;
            assert!(cost > 0);
            let before = p.usage.mp.value;
            frame(&mut p, 1, Some(0))?;
            assert_eq!(before - p.usage.mp.value, cost);
            assert_eq!(p.runtime.action.state, CharacterState::Casting);
            let data = &mut p.runtime.skills.skills.get_mut(&79).unwrap().data;
            data.level_info[1][6] = 23456;
            data.level_info[2][6] = 123;
            data.static_data[6] = 0;
            data.static_data[7] = 137;
            for t in (11..=1601).step_by(10) {
                frame(&mut p, t, None)?;
                if p.objects
                    .instances
                    .iter()
                    .any(|o| o.definition.index == 22248)
                {
                    break;
                }
            }
            assert_eq!(p.gseries_gauge().unwrap().duration, 23456);
            let manager = p
                .objects
                .instances
                .iter()
                .find(|o| o.definition.index == 22247)
                .unwrap();
            let origin = manager.position();
            let now = p.runtime.resources.now_ms;
            let shot = p
                .objects
                .instances
                .iter_mut()
                .find(|o| o.definition.index == 22248)
                .context("missing G1 bullet")?;
            assert_eq!(
                shot.position(),
                [
                    origin[0] + if right { 30 } else { -30 },
                    origin[1],
                    origin[2] + 7
                ]
            );
            assert_eq!(
                shot.g_parameters()?,
                Parameters::Bullet {
                    hit: 123,
                    react: false,
                    size: 137
                }
            );
            assert!(
                shot.animation_path()
                    .to_ascii_lowercase()
                    .ends_with("bullet.ani")
            );
            // +268 包括 STUCK 只登记一次爆炸，不能清除本次飞行命中的历史。
            shot.history.objects.insert(1);
            shot.hit_result(now, true)?;
            shot.hit_result(now, false)?;
            assert_eq!(shot.received_state, Some(2));
            assert!(shot.history.objects.contains(&1));
            shot.update(now, origin, true)?;
            assert_eq!(shot.received_state, Some(3));
            assert!(shot.history.objects.is_empty());
            let attack = shot.attack.as_ref().unwrap();
            assert_eq!(attack.damage_bonus, shot.level);
            assert_eq!(attack.damage_reaction, 0);
            assert!((attack.hit_scale - 1.23).abs() < 0.0001);
            assert!((shot.body_scale() - 1.37).abs() < 0.0001);
            assert!(
                shot.animation_path()
                    .to_ascii_lowercase()
                    .ends_with("expair.ani")
            );
            p.leave_room_objects(now)?;
            assert!(p.gseries_gauge().is_none());
        }
    }
    // 79 另从技能面板的物理指令进入。在准备阶段切房，不可补发主物件。
    use crate::character::input::LogicalKey;
    let mut p = player(&a, 2, false)?;
    p.runtime.resources.facing = MovementDirection::Right;
    let mut keys = BindingInputContext::default();
    let mut time = 20;
    for key in [LogicalKey::Left, LogicalKey::Right, LogicalKey::Skill] {
        let scan = p.skill_environment.bindings.keys[&(key as i32)].key;
        for down in [true, false] {
            keys.primary.set_key(scan, down);
            let held = p
                .skill_environment
                .bindings
                .sample(&mut keys, &mut p.runtime, true);
            p.update(time, &held, None)?;
            p.apply_local_notifications()?;
            time += 20;
        }
    }
    assert_eq!(p.runtime.casting.map(|c| c.skill), Some(CORONA));
    p.leave_room_objects(time)?;
    assert_eq!(p.runtime.action.state, CharacterState::Standing);
    assert!(p.objects.instances.is_empty());
    Ok(())
}

/// 科罗纳连射时逐帧检查枪口独立图形。上一发播完后机体继续工作，飞行弹和爆炸另行回收。
#[test]
fn gunner_mechanic_gseries_muzzle_lifetime() -> Result<()> {
    let a = archive()?;
    for (job, right) in [(2, false), (5, true)] {
        let mut p = player(&a, job, false)?;
        p.runtime.resources.facing = if right {
            MovementDirection::Right
        } else {
            MovementDirection::Left
        };
        cast(&mut p, CORONA)?;
        let mut shots = 0;
        let mut last = None;
        let mut exploded = false;
        for now in (0..=4000).step_by(20) {
            tick(&mut p, now)?;
            let w = &p.objects;
            let manager = object(
                w,
                p.gunner_actions.gseries.as_ref().unwrap().active.as_ref().unwrap().manager,
            )
            .context("连射期间机体消失")?;
            let (phase, _, changed) = manager.g_phase();
            if phase == 3 && changed == now {
                shots += 1;
                let bullet = w
                    .instances
                    .iter()
                    .find(|o| o.definition.index == 22248 && o.motion.spawn.at == now)
                    .context("出手没有生成弹体")?;
                last = Some((now, bullet.position()));
            }
            exploded |= w
                .instances
                .iter()
                .any(|o| o.definition.index == 22248 && o.g_phase().0 == 3);
            let Some((at, position)) = last else { continue };
            let sparks = w
                .effects
                .iter()
                .chain(&manager.scene_effects)
                .filter(|e| e.path.ends_with("/g1/attack2.ani"))
                .collect::<Vec<_>>();
            let age = now - at;
            assert_eq!(sparks.len(), usize::from(age < 180), "job={job} t={now}");
            if let [spark] = sparks.as_slice() {
                assert_eq!(spark.animation.frame, Some((age / 60) as usize));
                assert_eq!((spark.position, spark.right), (position, right));
            }
        }
        assert!(shots > 1 && exploded);
        let f = p.gunner_actions.gseries.as_ref().unwrap().active.as_ref().unwrap();
        let end = f.started + f.duration;
        for now in [end, end + 1000] {
            tick(&mut p, now)?;
        }
        assert!(p.objects.instances.is_empty() && p.objects.effects.is_empty());
    }
    Ok(())
}

/// 捕食者改回旋雷者时，三台子件各播一份改装光。两席都要在原地播完，子件继续运转。
#[test]
fn gunner_mechanic_gseries_rotor_effects() -> Result<()> {
    let a = archive()?;
    for (job, seat) in [(2, 0), (5, 1)] {
        let mut owner = player(&a, job, false)?;
        let mut viewer = player(&a, job, true)?;
        let mut start = None;
        for now in (0..=11000).step_by(10) {
            for p in [&mut viewer, &mut owner] {
                tick(p, now)?;
                match now {
                    0 => cast(p, CORONA)?,
                    1500 => cast(p, RAPTOR)?,
                    10200 => cast(p, THUNDER)?,
                    _ => {}
                }
            }
            let created = relay(&mut owner, &mut viewer, seat, now)?;
            if created.contains(&22249) {
                assert_eq!(created, [22249, 22250, 22250, 22250]);
                start = Some(now);
            }
            let Some(at) = start else { continue };
            let age = now - at;
            for p in [&mut owner, &mut viewer] {
                p.objects.collect_outputs();
                let rotors = p
                    .objects
                    .instances
                    .iter()
                    .filter(|o| o.definition.index == 22250);
                assert_eq!(rotors.count(), 3);
                let effects = p
                    .objects
                    .effects
                    .iter()
                    .filter(|e| e.path.ends_with("/g2/transformeffect.ani"))
                    .collect::<Vec<_>>();
                assert_eq!(effects.len(), if age < 150 { 3 } else { 0 });
                for e in effects {
                    assert_eq!(e.animation.frame, Some((age / 50) as usize));
                }
            }
        }
        assert!(start.is_some_and(|at| at + 150 <= 11000));
    }
    Ok(())
}

/// 两方向控制席交替，实际重放同一份创建、切换和直接攻击通知。连续三周期各只接收一次 13。
#[test]
fn gunner_mechanic_gseries_peer_and_raptor() -> Result<()> {
    let a = archive()?;
    for (job, seat, batch) in [(2, 0, false), (5, 1, false), (2, 0, true), (5, 1, true)] {
        let mut owner = player(&a, job, false)?;
        let mut viewer = player(&a, job, true)?;
        for p in [&mut owner, &mut viewer] {
            let s = &mut p.runtime.skills.skills.get_mut(&81).unwrap().data;
            s.static_data[1] = 417;
            s.static_data[3] = 2221;
            s.level_info[1][0] = 98765;
            cast(p, 79)?;
        }
        assert_eq!(relay(&mut owner, &mut viewer, seat, 0)?, [22247]);
        for at in [300, 301] {
            tick(&mut viewer, at)?;
            tick(&mut owner, at)?;
            let created = relay(&mut owner, &mut viewer, seat, at)?;
            if at == 301 {
                assert_eq!(created, [22248]);
            }
        }
        for p in [&mut owner, &mut viewer] {
            cast(p, 81)?;
        }
        relay(&mut owner, &mut viewer, seat, 301)?;
        for at in [400, 401] {
            tick(&mut viewer, at)?;
            tick(&mut owner, at)?;
            let created = relay(&mut owner, &mut viewer, seat, at)?;
            if at == 401 {
                assert_eq!(created, [22251, 22252, 22252, 22252, 22252, 22252, 22252]);
                // 301 毫秒开火并改装，旧机体注销后枪口和解体光仍各自播放。
                for p in [&owner, &viewer] {
                    for (name, frame) in [("attack2.ani", 1), ("transformeffect.ani", 2)] {
                        let mut effects =
                            p.objects.effects.iter().filter(|e| e.path.ends_with(name));
                        assert_eq!(
                            effects.next().context("丢失独立图形")?.animation.frame,
                            Some(frame)
                        );
                        assert!(effects.next().is_none());
                    }
                }
            }
        }
        for p in [&mut owner, &mut viewer] {
            tick(p, 701)?;
            assert!(p.objects.effects.iter().all(|e| !e.path.contains("/g1/")));
        }
        let form = owner.gunner_actions.gseries.as_mut().unwrap().active.as_mut().unwrap();
        assert_eq!(form.skill, RAPTOR);
        form.toggle(
            &mut owner.objects,
            Some(OWNER),
            owner.runtime.position(),
            701,
        )?;
        relay(&mut owner, &mut viewer, seat, 701)?;
        for p in [&mut owner, &mut viewer] {
            tick(p, 1001)?;
        }
        for cycle in 0..3 {
            let at = 1618 + 417 * cycle;
            tick(&mut owner, at)?;
            // 观察席已到达目标，同一次收件处理余下两次直击，中间不经过本席计时器。
            if !batch || cycle == 0 {
                tick(&mut viewer, at)?;
            }
            let mut hits = 0;
            for o in owner
                .objects
                .instances
                .iter_mut()
                .filter(|o| o.definition.index == 22252)
            {
                assert_eq!(o.hp, Some(98765));
                let target = Key::Character(TARGET);
                let Some((bounds, flags)) = o.take_native_contact_for(target) else {
                    continue;
                };
                assert_eq!(bounds.origin, [430., 300., 60.]);
                assert_eq!(flags, [1, 1]);
                assert_eq!(
                    o.attack.as_ref().unwrap().damage_reaction,
                    i32::from(job == 5 && cycle == 1)
                );
                assert!(o.take_native_contact_for(target).is_none());
                let id = o.network_identity().unwrap();
                let peer = viewer
                    .objects
                    .instances
                    .iter_mut()
                    .find(|v| v.network_identity() == Some(id))
                    .unwrap();
                assert!(peer.take_native_contact_for(target).is_none());
                let packet = HitPacket {
                    attacker: id,
                    target: TARGET,
                    contact_x_bits: bounds.origin[0].to_bits(),
                    contact_remaining: [300, 60, 0, 0, 0],
                    stuck: false,
                    random_seed: cycle as u16,
                };
                let packet = HitPacket::decode_body(&packet.encode_body())?;
                assert!(!peer.accept_character_contact(&HitPacket {
                    target: OWNER,
                    ..packet.clone()
                }));
                assert!(
                    peer.accept_character_contact(&packet),
                    "job={job} batch={batch} missing cycle {cycle}"
                );
                assert!(!peer.accept_character_contact(&packet));
                assert_eq!(peer.attack.as_ref().unwrap().damage_reaction,
                    o.attack.as_ref().unwrap().damage_reaction);
                hits += 1;
            }
            assert_eq!(hits, 2);
        }
        let f = owner.gunner_actions.gseries.as_mut().unwrap().active.as_mut().unwrap();
        let id = f.children[0];
        f.toggle(
            &mut owner.objects,
            Some(OWNER),
            owner.runtime.position(),
            2500,
        )?;
        assert_eq!(object(&owner.objects, id).unwrap().g_phase().0, 2);
        object_mut(&mut owner.objects, id)
            .unwrap()
            .damage(98765, true, 2500)?;
        tick(&mut owner, 2500)?;
        assert!(!object(&owner.objects, id).unwrap().damage_box_enabled);
        tick(&mut owner, 4720)?;
        assert_eq!(object(&owner.objects, id).unwrap().hp, Some(0));
        tick(&mut owner, 4721)?;
        assert_eq!(object(&owner.objects, id).unwrap().hp, Some(98765));
    }
    Ok(())
}

/// 实际切换 G2、放电后按 S1 充电。技能表和装备刷新不应吞掉女枪 95 已登记的倍率。
#[test]
fn gunner_mechanic_gseries_transform_refresh_mp() -> Result<()> {
    let a = archive()?;
    for job in [2, 5] {
        let mut p = player(&a, job, false)?;
        let mut skills = vec![[79, 7], [80, 5], [81, 1]];
        if job == 5 {
            skills.push([95, 1]);
        }
        p.install_skills(&a, &skills)?;
        p.runtime
            .skills
            .skills
            .get_mut(&79)
            .unwrap()
            .data
            .static_data[3] = 1017;
        p.runtime
            .skills
            .skills
            .get_mut(&80)
            .unwrap()
            .data
            .static_data[1] = 765;
        cast(&mut p, 79)?;
        tick(&mut p, 300)?;
        tick(&mut p, 301)?;
        cast(&mut p, 80)?;
        tick(&mut p, 400)?;
        tick(&mut p, 401)?;
        tick(&mut p, 651)?;
        tick(&mut p, 652)?;
        let form = p.gunner_actions.gseries.as_ref().unwrap().active.as_ref().unwrap();
        assert_eq!(form.skill, THUNDER);
        assert_eq!(form.age, 0);
        assert!(form.ready(&p.objects));
        let id = form.manager;
        let child = form.children[0];
        let body = object(&p.objects, child).unwrap();
        let Parameters::Rotor { bonus, .. } = body.g_parameters()? else {
            unreachable!()
        };
        assert_eq!(body.attack.as_ref().unwrap().damage_bonus, bonus[0]);
        assert!(matches!(p.skill_shortcut(79).0, SkillShortcut::Disabled));
        object_mut(&mut p.objects, id)
            .unwrap()
            .g_command(3, vec![251], 652)?;
        tick(&mut p, 653)?;
        assert_eq!(
            object(&p.objects, child)
                .unwrap()
                .attack
                .as_ref()
                .unwrap()
                .damage_bonus,
            bonus[1]
        );
        tick(&mut p, 1300)?;
        tick(&mut p, 1301)?;
        assert!(!object(&p.objects, child).unwrap().g_charged());
        tick(&mut p, 1302)?;
        tick(&mut p, 2066)?;
        assert!(!object(&p.objects, child).unwrap().g_charged());
        tick(&mut p, 2067)?;
        assert!(object(&p.objects, child).unwrap().g_charged());
        let rate = p.runtime.skills.skills[&80].mp_cost_rate;
        if job == 5 {
            assert!(rate < 1.);
        } else {
            assert_eq!(rate, 1.);
        }
        p.install_skills(&a, &skills)?;
        p.install_skills_with_equipment(
            &a,
            &skills,
            &[SkillLevelAdjustment {
                job: i32::from(job),
                skill: 79,
                amount: 1,
            }],
        )?;
        for id in [80, 81] {
            assert_eq!(p.runtime.skills.skills[&id].mp_cost_rate, rate);
        }
        let s = p.runtime.skills.skills.get_mut(&79).unwrap();
        s.data.level_info[5][(s.level - 1) as usize] = 111;
        let cost = p.shortcut_status(79, 0).mp;
        assert_eq!(cost, if job == 5 { 110 } else { 111 });
        // tick 只走过物件时间，先补齐角色自然恢复。否则第一次按键会把整段恢复计入差一点 MP 的样本。
        frame(&mut p, 2079, None)?;
        p.runtime.regeneration.mp_fraction = 0.;
        p.usage.mp.value = cost - 1;
        assert_eq!(p.shortcut_status(79, 0).reason, Some("mp"));
        frame(&mut p, 2080, Some(0))?;
        assert_ne!(p.runtime.action.state, CharacterState::Casting);
        assert_eq!(p.usage.mp.value, cost - 1);
        frame(&mut p, 2100, None)?;
        p.usage.mp.value = cost;
        assert_eq!(p.shortcut_status(79, 0).reason, None);
        frame(&mut p, 2120, Some(0))?;
        assert_eq!(p.usage.mp.value, 0);
        assert_eq!(p.runtime.action.state, CharacterState::Casting);
        p.leave_room_objects(2120)?;
        for id in [80, 81] {
            assert_eq!(p.runtime.skills.skills[&id].mp_cost_rate, 1.);
        }
    }
    Ok(())
}

/// 真实决斗场表关闭预充，改动 S1 后三次 1A 逐台送达。观察端即使先走到期时间也不能自行充电。
fn arena_charged() -> Result<(PlayerCharacter, PlayerCharacter)> {
    let a = archive()?;
    let table = Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    let mut owner = player(&a, 2, false)?;
    let mut viewer = player(&a, 2, true)?;
    for p in [&mut owner, &mut viewer] {
        p.install_pvp_skills(&a, &table, &[])?;
        let data = &mut p.runtime.skills.skills.get_mut(&80).unwrap().data;
        assert_eq!(data.static_data[6], 0);
        data.static_data[1] = 379;
        cast(p, 79)?;
    }
    assert_eq!(relay(&mut owner, &mut viewer, 1, 0)?, [22247]);
    for at in [300, 301] {
        tick(&mut viewer, at)?;
        tick(&mut owner, at)?;
        relay(&mut owner, &mut viewer, 1, at)?;
    }
    for p in [&mut owner, &mut viewer] {
        cast(p, 80)?;
    }
    relay(&mut owner, &mut viewer, 1, 301)?;
    for at in [400, 401, 651, 652] {
        tick(&mut viewer, at)?;
        tick(&mut owner, at)?;
        let created = relay(&mut owner, &mut viewer, 1, at)?;
        if at == 401 {
            assert_eq!(created, [22249, 22250, 22250, 22250]);
        }
    }
    let charged =
        |p: &PlayerCharacter| p.objects.instances.iter().filter(|o| o.g_charged()).count();
    for n in 1..=3 {
        let at = 652 + 379 * n;
        tick(&mut owner, at - 1)?;
        assert_eq!(charged(&owner), n as usize - 1);
        tick(&mut viewer, at)?;
        assert_eq!(charged(&viewer), n as usize - 1);
        tick(&mut owner, at)?;
        assert_eq!(charged(&owner), n as usize);
        relay(&mut owner, &mut viewer, 1, at)?;
        assert_eq!(charged(&viewer), n as usize);
    }
    Ok((owner, viewer))
}

/// 决斗场 S2 为零时，寿命最后一毫秒开始改回科罗纳，解体结束仍要收下 15h 和随后一次 17h。
#[test]
fn gunner_mechanic_gseries_expired_transform() -> Result<()> {
    let (mut owner, mut viewer) = arena_charged()?;
    assert_eq!(owner.runtime.skills.skills[&CORONA].data.static_data[2], 0);
    let g = owner.gunner_actions.gseries.as_ref().unwrap();
    let f = g.active.as_ref().unwrap();
    let start = f.started + f.duration - f.age - 1;
    let end = start + g.geometry.thunder_move;
    for p in [&mut viewer, &mut owner] {
        tick(p, start)?;
        cast(p, CORONA)?;
    }
    relay(&mut owner, &mut viewer, 1, start)?;
    for p in [&mut viewer, &mut owner] {
        tick(p, start + 1)?;
        tick(p, end)?;
    }
    assert_eq!(relay(&mut owner, &mut viewer, 1, end)?, [22247]);
    for p in [&viewer, &owner] {
        let f = p.gunner_actions.gseries.as_ref().unwrap().active.as_ref().unwrap();
        assert_eq!(f.skill, CORONA);
        assert_eq!(f.age, f.duration + (end - start) - 1);
        assert!(object(&p.objects, f.manager).is_some());
    }
    tick(&mut owner, end + 1)?;
    assert!(relay(&mut owner, &mut viewer, 1, end + 1)?.is_empty());
    tick(&mut viewer, end + 2)?;
    for p in [&viewer, &owner] {
        assert!(p.gunner_actions.gseries.as_ref().unwrap().active.is_none());
    }
    Ok(())
}

/// 旋雷者改装捕食者时每两件共享一个出发点，双方的坐标均取控制者解体结束时的快照。
#[test]
fn gunner_mechanic_gseries_arena_relay() -> Result<()> {
    let (mut owner, mut viewer) = arena_charged()?;
    for p in [&mut owner, &mut viewer] {
        cast(p, 81)?;
    }
    relay(&mut owner, &mut viewer, 1, 1789)?;
    for at in [1790, 1890, 1891] {
        tick(&mut viewer, at)?;
        tick(&mut owner, at)?;
        relay(&mut owner, &mut viewer, 1, at)?;
    }
    for p in [&owner, &viewer] {
        let f = p.gunner_actions.gseries.as_ref().unwrap().active.as_ref().unwrap();
        assert_eq!(f.skill, RAPTOR);
        let Parameters::Raptor {
            from: Some(points), ..
        } = object(&p.objects, f.manager).unwrap().g_parameters()?
        else {
            unreachable!()
        };
        assert_ne!(points[0], points[1]);
        for (i, &id) in f.children.iter().enumerate() {
            assert_eq!(object(&p.objects, id).unwrap().position(), points[i / 2]);
        }
    }
    Ok(())
}
