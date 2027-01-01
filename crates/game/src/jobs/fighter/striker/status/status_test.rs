//! 以同版 PVF 和原指令 JSON 校验双端收发、技能开放、次数、冷却与步伐。
use super::*;
use crate::{
    character::{StateRequest, equipment_effects::StatusProjection},
    jobs::player::PlayerCharacter,
};
use dnf_protocol::peer::ObjectMessage;
use serde_json::Value;

const ID: [u16; 2] = [0x111, 11];

/// 载入生产技能与同映像的独立执行结果。
fn resources() -> Result<(Archive, Value)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    Ok((
        crate::test_archive()?,
        serde_json::from_slice(&std::fs::read(
            root.join("docs/pvf-script/evidence/striker-status.json"),
        )?)?,
    ))
}

/// 两端使用真实散打职业与当前动作、附层和指令表。
fn fighter(a: &Archive, remote: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 1, [400., 230., 0.], 0, 0, 60, 2)?;
    let mut skills = vec![[39, 10], [91, 1], [70, 1], [84, 1], [47, 1]];
    skills.extend(TARGETS.map(|(i, _)| [i as u8, 1]));
    p.install_skills(a, &skills)?;
    p.runtime.network_identity = Some(ID);
    p.runtime.controlling = !remote;
    p.runtime.physics.locally_controlled = !remote;
    p.runtime.resources.facing = MovementDirection::Right;
    p.objects.install_scene(ID, remote, [].into());
    Ok(p)
}

/// 通过正式 05 接收入口切换动作。
fn enter(p: &mut PlayerCharacter, state: CharacterState, arguments: &[i32]) -> Result<()> {
    p.receive_state(&StateRequest {
        state,
        arguments: arguments.to_vec(),
        priority: 1,
        sent: false,
    })?;
    Ok(())
}

/// 使用实际快捷键位，通知逐包解码后交给第二个场景对象。
fn step(
    p: &mut PlayerCharacter,
    remote: &mut PlayerCharacter,
    now: i32,
    press: Option<i32>,
) -> Result<()> {
    let mut keys = crate::input::BindingInputContext::default();
    if let Some(id) = press {
        let entries = &mut p.runtime.skill_input.entries;
        let idx = entries
            .iter()
            .position(|&s| s == Some(id))
            .context("未登记技能")?;
        entries.swap(idx, 0);
        keys.primary
            .set_key(p.skill_environment.bindings.shortcuts[0], true);
    }
    let buttons = p
        .skill_environment
        .bindings
        .sample(&mut keys, &mut p.runtime, true);
    p.update(now, &buttons, None)?;
    remote.update(now, &Default::default(), None)?;
    let mut messages = Vec::new();
    p.apply_notifications(Some(&mut messages))?;
    let map = crate::world::CNRDMap {
        original_gate_cells: Default::default(),
        tiles: vec![],
        extended_tiles: vec![],
        virtual_movable_area: vec![],
        passive_objects: vec![],
    };
    for msg in messages {
        let packet = ObjectMessage::decode(&msg, [0; 2], ID, |_| None)?.unwrap();
        assert!(remote.receive_object(packet, 0, &map, &mut None)?);
    }
    Ok(())
}

/// 起手只开动作和附层，施法成功才提交属性和次数。
fn cast(a: &Archive, id: i32) -> Result<(PlayerCharacter, PlayerCharacter)> {
    let (mut p, mut remote) = (fighter(a, false)?, fighter(a, true)?);
    let mp = p.usage.mp.value;
    step(&mut p, &mut remote, 10, Some(id))?;
    for q in [&p, &remote] {
        assert_eq!(q.runtime.action.state, CharacterState::Buff);
        assert!(!q.runtime.common_skills.active(id));
        let layers: Vec<_> = q.effects.animations.iter().filter(|e| e.attached).collect();
        if id == AIM {
            assert_eq!(
                layers
                    .iter()
                    .map(|l| l.animation.flip_type)
                    .collect::<Vec<_>>(),
                [None, None, Some(1)]
            );
        } else {
            assert_eq!(layers.len(), 1);
            assert_eq!(layers[0].animation.flip_type, Some(3));
            assert_eq!(layers[0].offset, [0, -60]);
            assert_eq!(q.effects.body.radial_dodge, Some((0, 120)));
        }
    }
    if id == SHIFT {
        assert_eq!(p.runtime.skills.skills[&SHIFT].cool_time_duration_ms, -1);
    }
    step(&mut p, &mut remote, 100, None)?;
    step(&mut p, &mut remote, 1510, None)?;
    for q in [&p, &remote] {
        assert_eq!(q.runtime.action.state, CharacterState::Standing);
        assert!(q.runtime.common_skills.active(id));
        assert!(!q.effects.animations.iter().any(|e| e.attached));
        assert_eq!(q.effects.body.radial_dodge, None);
    }
    assert!(p.usage.mp.value < mp);
    Ok((p, remote))
}

/// 暴击只改物理列，STUCK 负值到期撤销，跨房不重算。
#[test]
fn fighter_striker_status_aim() -> Result<()> {
    let (a, native) = resources()?;
    let (mut p, mut remote) = cast(&a, AIM)?;
    let row = &native["casts"][1];
    for q in [&mut p, &mut remote] {
        q.leave_room_objects(1520)?;
        let (id, remaining, changes) = q.runtime.common_skills.timed_statuses(1510).next().unwrap();
        assert_eq!(id, AIM);
        assert_eq!(remaining, row["duration"].as_i64().unwrap() as i32);
        assert_eq!(changes.len(), 2);
        for (change, expected) in changes.iter().zip(row["changes"].as_array().unwrap()) {
            assert_eq!(change.kind as i64, expected[0].as_i64().unwrap());
            assert_eq!(change.value.to_bits() as u64, expected[2].as_u64().unwrap());
        }
        let base = q.runtime.attributes.clone();
        let mut stats = base.clone();
        let mut projection = StatusProjection::default();
        projection.sync(
            &mut stats,
            q.runtime.common_skills.changes().cloned().collect(),
        )?;
        assert_eq!(
            stats.critical_hit,
            [base.critical_hit[0] + 40., base.critical_hit[1]]
        );
        assert_eq!(stats.stuck_on_attack, base.stuck_on_attack - 10.);
        q.update(31510, &Default::default(), None)?;
        assert!(!q.runtime.common_skills.active(AIM));
        projection.sync(
            &mut stats,
            q.runtime.common_skills.changes().cloned().collect(),
        )?;
        assert_eq!(stats.critical_hit, base.critical_hit);
        assert_eq!(stats.stuck_on_attack, base.stuck_on_attack);
    }
    Ok(())
}

/// 真实决斗场技能声明切换后读取另一组持续、暴击与命中列。
#[test]
fn fighter_striker_status_pvp() -> Result<()> {
    let (a, _) = resources()?;
    let mut p = fighter(&a, false)?;
    let table = std::sync::Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    p.install_pvp_skills(&a, &table, &[])?;
    enter(&mut p, CharacterState::Buff, &[AIM])?;
    enter(&mut p, CharacterState::Standing, &[])?;
    let (_, remaining, changes) = p.runtime.common_skills.timed_statuses(0).next().unwrap();
    assert_eq!(remaining, 20000);
    assert_eq!(
        changes.iter().map(|c| c.value).collect::<Vec<_>>(),
        [20., -5.5]
    );
    enter(&mut p, CharacterState::Buff, &[SHIFT])?;
    enter(&mut p, CharacterState::Standing, &[])?;
    let gauge = p.muscle_shift_gauge().unwrap();
    assert_eq!((gauge.stock, gauge.duration), (1, 5000));
    p.update(5000, &Default::default(), None)?;
    assert!(p.muscle_shift_gauge().is_none());
    assert_eq!(p.runtime.skills.skills[&SHIFT].cool_time_end_ms, 65000);
    Ok(())
}

/// 4D3CE0 在中途过门时取消本次施法，已成功的附加保留原期限，死亡不补发成功。
#[test]
fn fighter_striker_status_room() -> Result<()> {
    let (a, _) = resources()?;
    for id in [SHIFT, AIM] {
        for dead in [false, true] {
            let mut p = fighter(&a, false)?;
            enter(&mut p, CharacterState::Buff, &[id])?;
            p.runtime.hp.dead = dead;
            if !dead {
                p.leave_room_objects(0)?;
            }
            enter(&mut p, CharacterState::Standing, &[])?;
            assert!(!p.runtime.common_skills.active(id));
            assert!(p.muscle_shift_gauge().is_none());
            assert!(!p.effects.animations.iter().any(|e| e.attached));
            assert_eq!(p.effects.body.radial_dodge, None);
        }
    }
    let (mut p, _) = cast(&a, SHIFT)?;
    let prior = p.muscle_shift_gauge();
    p.leave_room_objects(1510)?;
    assert_eq!(p.muscle_shift_gauge(), prior);
    Ok(())
}

/// 从站立施放 6 不扣次数，经 46 中断后两端同步归零，控制端冷却只启动一次。
#[test]
fn fighter_striker_status_shift() -> Result<()> {
    let (a, native) = resources()?;
    let (mut p, mut remote) = cast(&a, SHIFT)?;
    let gauge = p.muscle_shift_gauge().unwrap();
    assert_eq!(
        (
            gauge.slot,
            gauge.icon,
            gauge.stock,
            gauge.elapsed,
            gauge.duration
        ),
        (0, 14, 1, 0, 10000)
    );
    assert!(remote.muscle_shift_gauge().is_none());
    assert_eq!(p.counted_gauges().collect::<Vec<_>>(), [gauge]);
    assert_eq!(
        (gauge.highlight_ms, gauge.fade, gauge.red),
        (10000, true, false)
    );
    assert_eq!(remote.counted_gauges().count(), 0);
    step(&mut p, &mut remote, 1600, Some(6))?;
    assert_eq!(p.muscle_shift_gauge().unwrap().elapsed, 90);
    for q in [&p, &remote] {
        assert_eq!(
            q.runtime.action.state.job::<FighterState>(),
            Some(FighterState::DamageLowKick)
        );
        assert_eq!(
            q.runtime.common_skills.remaining_stock(SHIFT, 1600) as i64,
            native["casts"][3]["stock"].as_i64().unwrap()
        );
    }
    assert!(!p.runtime.skills.skills[&6].enabled_for_state);
    assert!(p.runtime.skills.skills[&46].enabled_for_state);
    step(&mut p, &mut remote, 1610, None)?;
    let motion = p.runtime.resources.current_motion().unwrap().0;
    step(&mut p, &mut remote, 1620, Some(46))?;
    for q in [&mut p, &mut remote] {
        // 6DC31A 的柔化在两席都保留上一招主体，首帧仍使用原始透明度。
        q.advance_particles(&a)?;
        let cancel = q.effects.body.cancel_frame(1620).context("柔化未留下旧主体")?;
        assert_eq!((cancel.motion, cancel.alpha), (motion, 255));
        assert_ne!(
            q.runtime.action.state.job::<FighterState>(),
            Some(FighterState::DamageLowKick)
        );
        assert_eq!(q.runtime.common_skills.remaining_stock(SHIFT, 1620), 0);
        assert!(q.muscle_shift_gauge().is_none());
        assert_eq!(
            q.runtime
                .common_skills
                .timed_statuses(1620)
                .next()
                .unwrap()
                .1,
            1200
        );
    }
    let cooldown = p.runtime.skills.skills[&SHIFT].cool_time_end_ms;
    assert_eq!(cooldown, 31620);
    // 生效后仅 110 毫秒就耗尽。两席起始图标在 2510 结束，尚余 310 毫秒也不重播渐隐。
    for now in [2509, 2510, 2819] {
        step(&mut p, &mut remote, now, None)?;
        for q in [&p, &remote] {
            let c = &q.runtime.common_skills;
            assert!(c.active(SHIFT));
            assert_eq!(c.visuals().any(|v| v.icon == Some(49)), now < 2510);
        }
    }
    step(&mut p, &mut remote, 2820, None)?;
    assert!(!p.runtime.common_skills.active(SHIFT));
    assert_eq!(p.runtime.skills.skills[&SHIFT].cool_time_end_ms, cooldown);
    Ok(())
}

/// 覆盖未生效打断和无消费自然超时，均不得留下待定冷却。
#[test]
fn fighter_striker_status_interrupt() -> Result<()> {
    let (a, _) = resources()?;
    for next in [CharacterState::Running, CharacterState::Standing] {
        let mut p = fighter(&a, false)?;
        enter(&mut p, CharacterState::Buff, &[SHIFT])?;
        enter(&mut p, next, &[])?;
        let active = next == CharacterState::Standing;
        assert_eq!(p.runtime.common_skills.active(SHIFT), active);
        assert_eq!(p.effects.body.radial_dodge, None);
        assert!(!p.effects.animations.iter().any(|e| e.attached));
        if active {
            p.update(10000, &Default::default(), None)?;
        }
        assert!(!p.runtime.common_skills.active(SHIFT));
        assert_eq!(
            p.runtime.skills.skills[&SHIFT].cool_time_end_ms,
            if active { 40000 } else { 30000 }
        );
    }
    Ok(())
}

/// 原 6DC670 地空、来源和同技能过滤结果，包含 34 起跳记录与 54 阶段传给公共复核的布尔值。
#[test]
fn fighter_striker_status_gates() -> Result<()> {
    let (a, native) = resources()?;
    assert_eq!(serde_json::to_value(TARGETS)?, native["targets"]);
    for code in 0..=61 {
        assert_eq!(
            shift_state(CharacterState::from_native(code)),
            native["sources"]
                .as_array()
                .unwrap()
                .contains(&Value::from(code))
        );
    }
    let mut p = fighter(&a, false)?;
    for gate in native["gates"].as_array().unwrap() {
        let code = gate["state"].as_i64().unwrap() as i32;
        if code == 0 {
            continue;
        }
        p.runtime.action.state = CharacterState::from_native(code);
        p.runtime
            .common_skills
            .counted_effect(SHIFT, 1, [0; 2], 49, true, 0, 0)?;
        if gate["count"] == 0 {
            p.runtime.common_skills.consume(SHIFT, 0);
        }
        let status = &mut p.profession.fighter_mut().unwrap().status;
        status.last_skill = Some(gate["last"].as_i64().unwrap() as i32);
        status.prepare_shift(&mut p.runtime, gate["initial_ground"].as_bool().unwrap())?;
        let enabled: Vec<i32> = TARGETS
            .iter()
            .filter_map(|&(id, _)| p.runtime.skills.skills[&id].enabled_for_state.then_some(id))
            .collect();
        assert_eq!(serde_json::to_value(enabled)?, gate["enabled"]);
    }
    Ok(())
}

/// 技能使用通知的次数和收尾期限逐条与原 6DC26F 分支核对，包含 55 已学强制与漏学两种情况。
#[test]
fn fighter_striker_status_uses() -> Result<()> {
    let (a, native) = resources()?;
    for row in native["uses"].as_array().unwrap() {
        let num = |field: &str| row[field].as_i64().unwrap() as i32;
        let mut p = fighter(&a, false)?;
        enter(&mut p, CharacterState::Buff, &[SHIFT])?;
        enter(&mut p, CharacterState::Standing, &[])?;
        let r = &mut p.runtime;
        r.action.state = CharacterState::from_native(num("state"));
        r.resources.now_ms = num("elapsed");
        if num("count") > 1 {
            r.common_skills
                .counted_effect(SHIFT, num("count"), [0; 2], 49, true, 0, 0)?;
        }
        r.skills.skills.get_mut(&47).unwrap().level = num("learned");
        let status = &mut p.profession.fighter_mut().unwrap().status;
        status.used(
            r,
            &mut p.skill_environment,
            &mut p.effects,
            num("skill"),
            SkillType::Active,
        )?;
        assert_eq!(
            r.common_skills.remaining_stock(SHIFT, num("elapsed")),
            num("left")
        );
        assert_eq!(status.last_skill.unwrap_or(-1), num("last"));
        assert_eq!(i32::from(!status.waiting_cooldown), num("cooldowns"));
        if num("count") == 1 {
            assert_eq!(
                r.common_skills
                    .timed_statuses(num("elapsed"))
                    .next()
                    .unwrap()
                    .1,
                num("end") - num("elapsed")
            );
        }
    }
    Ok(())
}

/// 执行武神步原帧样本，检查横向折返、封顶、停步保留与再起步重置。
#[test]
fn fighter_striker_status_power() -> Result<()> {
    let (a, native) = resources()?;
    let mut p = fighter(&a, false)?;
    for sample in native["power"].as_array().unwrap() {
        let [now, state, x, expected]: [i32; 4] = serde_json::from_value(sample.clone())?;
        let state = CharacterState::from_native(state);
        p.runtime.resources.now_ms = now;
        p.runtime.physics.axes[0].position = x as f32;
        if state != p.runtime.action.state {
            enter(&mut p, state, &[])?;
        }
        let f = p.profession.fighter_mut().unwrap();
        f.status.advance(
            &mut p.runtime,
            &mut p.skill_environment,
            &mut p.effects,
            &mut p.particles,
            &mut p.objects,
        )?;
        assert_eq!(
            p.runtime
                .common_skills
                .movement_bonus
                .as_ref()
                .map_or(0, |c| c.value as i32),
            expected,
            "now={now}"
        );
        let layer = p.effects.melee_layer_mut(f.status.layers + 4).unwrap();
        assert_eq!(
            layer.attached,
            state != CharacterState::Running && expected > 0
        );
        if now == 400 {
            assert_eq!(layer.animation.image_rate, Some([1., 1.]));
        }
    }
    Ok(())
}

/// 各按一次方向并松开，最后输入 BUFF，验证真实 PVF 指令和水平翻转。
#[test]
fn fighter_striker_status_command() -> Result<()> {
    use crate::character::input::LogicalKey::{Buff, Down, Left, Right, Up};
    let (a, _) = resources()?;
    for (id, middle) in [(AIM, Right), (AIM, Left), (SHIFT, Down)] {
        let mut p = fighter(&a, false)?;
        let mut keys = crate::input::BindingInputContext::default();
        let mut now = 0;
        p.update(now, &Default::default(), None)?;
        p.apply_local_notifications()?;
        for key in [Up, middle, Buff] {
            let code = p.skill_environment.bindings.keys[&(key as i32)].key;
            for pressed in [true, false] {
                now += 30;
                keys.primary.set_key(code, pressed);
                let buttons = p
                    .skill_environment
                    .bindings
                    .sample(&mut keys, &mut p.runtime, true);
                p.update(now, &buttons, None)?;
                p.apply_local_notifications()?;
            }
        }
        assert_eq!(p.runtime.common_skills.preparing_skill(), Some(id));
        p.update(now + 1500, &Default::default(), None)?;
        p.apply_local_notifications()?;
        assert!(p.runtime.common_skills.active(id));
    }
    Ok(())
}

/// 帧组跨越只发一组前景和地面动画，同组内不重复。两端独立回收。
#[test]
fn fighter_striker_status_steps() -> Result<()> {
    let (a, _) = resources()?;
    for (direction, remote) in [
        (MovementDirection::Left, false),
        (MovementDirection::Right, true),
    ] {
        let mut p = fighter(&a, remote)?;
        p.runtime.resources.facing = direction;
        enter(&mut p, CharacterState::Running, &[])?;
        for (frame, count) in [(0, 0), (1, 1), (2, 1), (4, 1), (5, 2)] {
            let now = frame * 10;
            p.runtime.resources.now_ms = now;
            p.runtime.resources.motions.seek_frame(frame, now)?;
            // ADB2A0 在未暂停时只定位时钟，ADA970 消费本帧后才有当前帧号。
            p.runtime.resources.motions.advance(now)?;
            let f = p.profession.fighter_mut().unwrap();
            f.status.advance(
                &mut p.runtime,
                &mut p.skill_environment,
                &mut p.effects,
                &mut p.particles,
                &mut p.objects,
            )?;
            assert_eq!(p.objects.effects.len(), count);
            assert_eq!(p.particles.particles.len(), count);
        }
        let right = direction == MovementDirection::Right;
        let point = [if right { 435 } else { 365 }, 230, 0];
        for effect in &p.objects.effects {
            assert_eq!(effect.position, point);
            assert_eq!(effect.right, right);
            assert_eq!(effect.scale, 0.4);
        }
        for floor in &p.particles.particles {
            assert_eq!(floor.document.layer.as_deref(), Some("[bottom]"));
            assert_eq!(floor.motion.right, right);
            assert_eq!(floor.scale, 0.4);
        }
        p.particles.advance(&a, &mut p.objects, 5000)?;
        p.objects.advance(5000, p.runtime.position(), true)?;
        assert!(p.objects.effects.is_empty());
        assert!(p.particles.particles.is_empty());
    }
    Ok(())
}
