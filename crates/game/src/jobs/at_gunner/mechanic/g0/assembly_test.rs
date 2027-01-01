//! 两名女机械师各自的 G 系对象可有相同本地号，联机按控制席与完整所有者分派。
use super::*;
use crate::{
    character::{StateRequest, input::LogicalKey},
    input::BindingInputContext,
    jobs::at_gunner::at_mechanic::{self, g0_destination},
    world::CNRDMap,
};
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, ObjectMessage, SET_STATE,
    SetStatePacket,
};

/// 职业、技能和角色各按选人后的原入口安装。接收席不持有输入和物件的控制权。
fn actor(a: &Archive, id: u16, rank: u8, right: bool, remote: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 5, [300., 210., 0.], 0, 0, 60, 3)?;
    let owner = [0x111, id];
    p.runtime.network_identity = Some(owner);
    p.runtime.controlling = !remote;
    p.runtime.physics.locally_controlled = !remote;
    p.objects.install_scene(owner, remote, [].into());
    p.install_skills(a, &[[79, 1], [80, 1], [81, 1], [95, rank], [96, 1]])?;
    p.runtime.resources.facing = if right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    p.runtime.skill_input.entries[0] = Some(79);
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 实际快捷栏和指令均走输入采样，不直接写“匹配成功”。
fn input_frame(
    p: &mut PlayerCharacter,
    keys: &mut BindingInputContext,
    time: i32,
    key: Option<i32>,
) -> Result<()> {
    let b = &mut p.skill_environment.bindings;
    for k in b.keys.values().map(|v| v.key).chain([b.shortcuts[0]]) {
        keys.primary.set_key(k, key == Some(k));
    }
    let held = b.sample(keys, &mut p.runtime, true);
    p.update(time, &held, None)?;
    p.apply_local_notifications()?;
    p.objects.advance(time, p.runtime.position(), true)
}

/// 真实的快捷栏/技能环状态读取。只在角色已装配机体后开放 G-0。
#[test]
fn at_mechanic_gseries_input_and_leave() -> Result<()> {
    let archive = crate::test_archive()?;
    for command in [false, true] {
        let mut player = actor(&archive, 11, 10, true, false)?;
        let mut keys = BindingInputContext::default();
        assert!(matches!(player.skill_shortcut(96).0, SkillShortcut::Disabled));
        assert!(matches!(player.skill_shortcut(80).0, SkillShortcut::Disabled));
        let b = &player.skill_environment.bindings;
        let sequence = if command {
            [LogicalKey::Left, LogicalKey::Right, LogicalKey::Skill]
                .map(|k| b.keys[&(k as i32)].key)
                .to_vec()
        } else {
            vec![b.shortcuts[0]]
        };
        let mut time = 20;
        for key in sequence {
            input_frame(&mut player, &mut keys, time, Some(key))?;
            input_frame(&mut player, &mut keys, time + 20, None)?;
            time += 40;
        }
        assert_eq!(player.runtime.casting.map(|c| c.skill), Some(CORONA));
        assert!(!player.gunner_actions.can_start_g0(&player.runtime, &player.objects));
        for t in (time..=1700).step_by(20) {
            input_frame(&mut player, &mut keys, t, None)?;
        }
        assert!(player.gunner_actions.can_start_g0(&player.runtime, &player.objects));
        assert_eq!(player.runtime.skills.skills[&80].mp_cost_rate, 0.976);
        assert!(matches!(player.skill_shortcut(79).0, SkillShortcut::InputOnly));
        assert_eq!(player.shortcut_status(79, 0).reason, None);
        assert!(!matches!(player.skill_shortcut(96).0, SkillShortcut::Disabled));
        player.leave_room_objects(1701)?;
        assert!(!player.gunner_actions.can_start_g0(&player.runtime, &player.objects));
        // 550997 先注销 G 管理者，550C45 安装下一房间时才清理旧场景的物件容器。
        player.place_in_scene(1, 1702, [410, 275])?;
        assert!(player.objects.instances.is_empty());
        assert!(!player.gunner_actions.can_start_g0(&player.runtime, &player.objects));
    }
    Ok(())
}

/// 用公共 05 角色入口切换施法准备和出手，查验控制席与接收席都更新 MP 倍率。
fn cast(p: &mut PlayerCharacter, skill: i32) -> Result<()> {
    let arguments = args(&p.runtime.skills.skills[&skill], &mut p.skill_environment).to_vec();
    for arguments in [arguments, vec![1]] {
        p.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments,
            priority: 1,
            sent: true,
        })?;
    }
    Ok(())
}

/// 旧形态的时钟从 15000 开始交给 6FFF10、700110、7006D0。观察席等待真实 15。
fn install(p: &mut PlayerCharacter, skill: i32) -> Result<()> {
    cast(p, CORONA)?;
    if skill != CORONA {
        let g = p.gunner_actions.gseries.as_mut().unwrap();
        let duration = p.runtime.skills.skills[&CORONA].level_data(
            1,
            1,
            Some(&mut p.skill_environment.modifier),
        );
        if p.runtime.controlling {
            let old = g.active.take().unwrap();
            object_mut(&mut p.objects, old.manager).unwrap().destroy()?;
            p.objects.instances.retain(|o| !o.dead);
        }
        g.extension.on_cast(
            &mut p.runtime.skills,
            &mut p.skill_environment.modifier,
            false,
        );
        if p.runtime.controlling {
            g.create(
                &mut p.runtime,
                &mut p.skill_environment.modifier,
                &mut p.objects,
                skill,
                duration,
                Some(CORONA),
                15000,
                None,
            )?;
        } else {
            g.expected = Some((skill, duration, Some(CORONA)));
        }
    }
    Ok(())
}

/// 控制席单发 05。两端按同一管理节点跟随，等到截止才允许 17 逐件注销。
fn advance(p: &mut PlayerCharacter, time: i32) -> Result<()> {
    p.runtime.resources.now_ms = time;
    p.gunner_actions.gseries.as_mut().unwrap().advance(
        &mut p.runtime,
        &mut p.skill_environment.modifier,
        &mut p.objects,
    )
}

/// 真实场景 05、15、17。另一玩家的相同模板不受影响，子件不广播第二份 05。
#[test]
fn at_mechanic_gseries_assembly_peer() -> Result<()> {
    let a = crate::test_archive()?;
    let map = CNRDMap {
        original_gate_cells: Default::default(),
        tiles: vec![vec![[0; 14]; 45]; 60],
        extended_tiles: vec![],
        virtual_movable_area: vec![],
        passive_objects: vec![],
    };
    for (seat, skill, right, main, state, count) in [
        (0, 79, true, 22247, 9, 1),
        (1, 80, false, 22249, 8, 4),
        (3, 81, true, 22251, 8, 7),
    ] {
        let mut p = actor(&a, 11, 10, right, false)?;
        let mut q = actor(&a, 11, 10, right, true)?;
        let mut teammate = actor(&a, 22, 1, !right, true)?;
        for actor in [&mut p, &mut q, &mut teammate] {
            install(actor, skill)?;
        }
        let mut out = vec![];
        p.objects.publish_creations(seat, &mut out)?;
        assert_eq!(out.len(), count);
        for packet in out {
            assert_eq!(packet.opcode, CREATE_PASSIVE_OBJECT);
            assert!(!teammate.receive_gseries_stationary(&packet.body, seat, 0)?);
            assert!(!q.receive_gseries_stationary(&packet.body, seat ^ 1, 0)?);
            assert!(q.receive_gseries_stationary(&packet.body, seat, 0)?);
            assert!(!q.receive_gseries_stationary(&packet.body, seat, 0)?);
        }
        assert!(!teammate.gunner_actions.can_start_g0(&teammate.runtime, &teammate.objects));
        for actor in [&mut p, &mut q] {
            let f = actor.gunner_actions.gseries.as_ref().unwrap().active.as_ref().unwrap();
            assert_eq!(
                object(&actor.objects, f.manager).unwrap().definition.index,
                main
            );
            if skill != 79 {
                assert_eq!(f.age, 4640);
                assert_eq!(actor.runtime.skills.skills[&80].mp_cost_rate, 0.952);
                let (reason, mp) = actor.shortcut_reason(79, SkillShortcut::InputOnly);
                assert_eq!((reason, mp), (None, 38));
                let old = actor.usage.mp.value;
                actor.usage.mp.value = 37;
                assert_eq!(
                    actor.shortcut_reason(79, SkillShortcut::InputOnly),
                    (Some("mp"), 38)
                );
                actor.usage.mp.value = old;
            }
            actor
                .runtime
                .skills
                .skills
                .get_mut(&CORONA)
                .unwrap()
                .set_cool_time(40000, 0);
            for phase in [0, 1] {
                actor.receive_state(&StateRequest {
                    state: at_mechanic::state(),
                    arguments: vec![phase],
                    priority: 1,
                    sent: true,
                })?;
            }
            assert_eq!(
                actor.runtime.skills.skills[&CORONA].isInCoolTime(0),
                !actor.runtime.controlling
            );
        }
        let state_out = p.objects.take_messages();
        assert_eq!(state_out.len(), 1);
        assert_eq!(state_out[0].opcode, SET_STATE);
        let packet = SetStatePacket::decode_body(&state_out[0].body)?;
        assert_eq!(packet.state, state);
        assert!(packet.arguments.is_empty());
        assert!(!teammate.receive_object(
            ObjectMessage::State(packet.clone()),
            seat,
            &map,
            &mut None
        )?);
        assert!(q.receive_object(ObjectMessage::State(packet), seat, &map, &mut None)?);
        for time in [0, 75, 149] {
            for actor in [&mut p, &mut q] {
                advance(actor, time)?;
                let visible = actor
                    .objects
                    .instances
                    .iter()
                    .filter(|o| matches!(o.definition.index, 22247 | 22250 | 22252));
                for obj in visible {
                    assert_eq!(obj.received_state, Some(state));
                    if time == 75 {
                        assert_eq!(
                            obj.g0_assembly_overlay(time),
                            Some((2, [255, 255, 255, 127]))
                        );
                    }
                }
                assert!(actor.gunner_actions.can_start_g0(&actor.runtime, &actor.objects));
            }
        }
        advance(&mut p, 150)?;
        advance(&mut q, 150)?;
        assert!(!p.gunner_actions.can_start_g0(&p.runtime, &p.objects));
        let target = g0_destination(q.runtime.position(), right);
        for obj in q
            .objects
            .instances
            .iter()
            .filter(|o| matches!(o.definition.index, 22247 | 22250 | 22252))
        {
            assert_eq!(obj.position(), target);
        }
        let mut end = vec![];
        p.objects.publish_removals(&mut end)?;
        assert_eq!(end.len(), count);
        for packet in end {
            assert_eq!(packet.opcode, DESTROY_OBJECT);
            let id = DestroyObjectPacket::decode_body(&packet.body)?.0;
            assert!(q.receive_object(ObjectMessage::Destroy(id), seat, &map, &mut None)?);
            assert!(!q.receive_object(ObjectMessage::Destroy(id), seat, &map, &mut None)?);
        }
        advance(&mut q, 151)?;
        assert!(!q.gunner_actions.can_start_g0(&q.runtime, &q.objects));
        assert!(q.objects.take_messages().is_empty());
        if skill != 79 {
            assert_eq!(q.runtime.skills.skills[&80].mp_cost_rate, 1.);
        }
    }
    Ok(())
}

/// 四名女机械师在同一时钟召唤、两两改装，四份观察实例都接收同批消息。切房后迟到的旧包不得复活机体。
#[test]
fn at_mechanic_gseries_team() -> Result<()> {
    use dnf_protocol::peer::{
        CHANGE_SKILL_EFFECT, ParticleMovement, PassiveObjectPacket, SET_MP, SkillEffectPacket,
        StationaryObjectPacket, USE_SKILL, passive_network,
    };
    let a = crate::test_archive()?;
    let map = CNRDMap {
        original_gate_cells: Default::default(),
        tiles: vec![vec![[0; 14]; 45]; 60],
        extended_tiles: vec![],
        virtual_movable_area: vec![],
        passive_objects: vec![],
    };
    let mut local = vec![];
    let mut remote = vec![];
    let mut inputs = vec![];
    let mut late = vec![];
    let mut shots = [0; 4];
    let mut counts = [0usize; 4];
    for (seat, rank) in [1, 3, 6, 10].into_iter().enumerate() {
        let id = 11 * (seat as u16 + 1);
        local.push(actor(&a, id, rank, seat < 2, false)?);
        remote.push(actor(&a, id, rank, seat < 2, true)?);
        inputs.push(BindingInputContext::default());
        for p in [&mut local[seat], &mut remote[seat]] {
            p.runtime.skill_input.entries.fill(None);
            p.runtime.skill_input.entries[..3].copy_from_slice(&[Some(79), Some(80), Some(81)]);
        }
    }
    for t in (20..=4000).step_by(20) {
        for p in &mut remote {
            p.update(t, &Default::default(), Some(&map))?;
            p.objects.advance(t, p.runtime.position(), true)?;
        }
        for (i, p) in local.iter_mut().enumerate() {
            let seat = i as u8;
            let key = match t {
                20 => Some(0),
                1700 => Some(1 + i % 2),
                _ => None,
            };
            let b = &mut p.skill_environment.bindings;
            for (slot, k) in b.shortcuts[..3].iter().enumerate() {
                inputs[i].primary.set_key(*k, key == Some(slot));
            }
            let held = b.sample(&mut inputs[i], &mut p.runtime, true);
            p.update(t, &held, Some(&map))?;
            let mut out = vec![];
            p.apply_notifications(Some(&mut out))?;
            p.objects.advance(t, p.runtime.position(), true)?;
            p.objects.publish_creations(seat, &mut out)?;
            p.objects.publish_removals(&mut out)?;
            for msg in out {
                match msg.opcode {
                    CREATE_PASSIVE_OBJECT => {
                        if let Ok(packet) =
                            PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)
                        {
                            assert_eq!(packet.index, 22248);
                            for (j, q) in remote.iter_mut().enumerate() {
                                assert_eq!(
                                    q.receive_gseries_moving(packet.clone(), seat, t)?,
                                    i == j
                                );
                            }
                            shots[i] += 1;
                            continue;
                        }
                        let (packet, _) =
                            StationaryObjectPacket::<0>::decode_stationary_data(&msg.body)?;
                        assert_eq!(packet.owner, p.runtime.network_identity);
                        assert_eq!(packet.identity[0], passive_network(seat));
                        for (j, q) in remote.iter_mut().enumerate() {
                            assert_eq!(q.receive_gseries_stationary(&msg.body, seat, t)?, i == j);
                        }
                        counts[i] += 1;
                        late.push((i, msg.body));
                    }
                    SET_STATE | DESTROY_OBJECT | SET_MP | USE_SKILL => {
                        for (j, q) in remote.iter_mut().enumerate() {
                            let packet = ObjectMessage::decode(
                                &msg,
                                [0, 0],
                                p.runtime.network_identity.unwrap(),
                                |_| None,
                            )?
                            .unwrap();
                            assert_eq!(
                                q.receive_object(packet, seat, &map, &mut None)?,
                                i == j,
                                "t={t} {i} {j}"
                            );
                            if i == j && matches!(msg.opcode, USE_SKILL | SET_MP) {
                                // 控制席自然回复会先于下一份 0D，MP 只在实际同步时比对。
                                assert_eq!(q.usage.mp.value, p.usage.mp.value, "t={t} {seat}");
                            }
                        }
                    }
                    CHANGE_SKILL_EFFECT => {
                        let packet = SkillEffectPacket::<0>::decode_body(&msg.body)?;
                        for (j, q) in remote.iter_mut().enumerate() {
                            assert_eq!(q.receive_gseries_charge(packet.clone(), seat, t)?, i == j);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    assert_eq!(counts, [5, 8, 5, 8]);
    eprintln!("四席 15h 机体 {counts:?} 子弹 {shots:?}");
    assert!(shots.iter().all(|x| *x > 0));
    for (i, pair) in local.iter_mut().zip(remote.iter_mut()).enumerate() {
        for (id, slot) in [(79, 0), (80, 1), (81, 2)] {
            assert_eq!(
                pair.0.shortcut_status(id, slot).mp,
                pair.1.shortcut_status(id, slot).mp
            );
        }
        for p in [pair.0, pair.1] {
            let live = p
                .objects
                .instances
                .iter()
                .filter(|o| !o.dead && o.definition.index != 22248)
                .map(|o| o.definition.index)
                .collect::<Vec<_>>();
            assert_eq!(
                live,
                if i % 2 == 0 {
                    vec![22249, 22250, 22250, 22250]
                } else {
                    vec![22251, 22252, 22252, 22252, 22252, 22252, 22252]
                }
            );
            p.leave_room_objects(4001)?;
            p.place_in_scene(1, 4002, [410, 275])?;
            assert!(p.objects.instances.is_empty());
        }
    }
    for (i, body) in late {
        assert!(!remote[i].receive_gseries_stationary(&body, i as u8, 4003)?);
    }
    Ok(())
}
