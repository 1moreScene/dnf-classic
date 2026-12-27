//! 转职前角色的实际状态入口、指令、附加属性与强制技能门。
use super::*;
use crate::{
    character::{StateRequest, input::LogicalKey},
    jobs::player::PlayerCharacter,
};
use dnf_pvf::Archive;

/// 与原指令测试使用同一份归档。
fn source() -> Result<Archive> {
    Archive::open(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )
}

/// 在未转职角色上驱动真实键位与动作队列。退出保护独立于反击动作的时钟。
#[test]
fn fighter_crouch_input_and_timeout() -> Result<()> {
    let pvf = source()?;
    for key in [Some(LogicalKey::Attack), Some(LogicalKey::Jump), None] {
        let mut p = PlayerCharacter::load_job(&pvf, 1, [300., 200., 0.], 0, 0, 60, 0)?;
        p.install_skills(&pvf, &[[2, 1]])?;
        // 先经过 60 秒，避免状态计时误用角色从创建以来的时长。
        let start = 60_000;
        p.update(start, &Default::default(), None)?;
        p.apply_local_notifications()?;
        let crouch = CharacterState::for_job(FighterState::Crouch);
        p.receive_state(&StateRequest {
            state: crouch,
            arguments: vec![],
            priority: 1,
            sent: false,
        })?;
        p.update(start, &Default::default(), None)?;
        if let Some(k) = key {
            let mut keys = crate::input::BindingInputContext::default();
            let code = p.skill_environment.bindings.keys[&(k as i32)].key;
            keys.primary.set_key(code, true);
            let held = p
                .skill_environment
                .bindings
                .sample(&mut keys, &mut p.runtime, true);
            p.update(start + 10, &held, None)?;
        } else {
            p.update(start + 1999, &Default::default(), None)?;
            p.apply_local_notifications()?;
            assert_eq!(p.runtime.action.state, crouch);
            p.update(start + 2000, &Default::default(), None)?;
        }
        p.apply_local_notifications()?;
        let r = &mut p.runtime;
        if matches!(key, Some(LogicalKey::Attack)) {
            assert_eq!(
                r.action.state,
                CharacterState::for_job(FighterState::CrouchAttack)
            );
            assert_eq!(r.resources.motions.attack.damage_bonus, 100);
        } else {
            assert_eq!(r.action.state, CharacterState::Standing);
        }
        assert!(!r.damage_box_active());
        r.resources.now_ms += 499;
        r.advance_defense_events(false)?;
        assert!(!r.damage_box_active());
        r.resources.now_ms += 1;
        r.advance_defense_events(false)?;
        assert!(r.damage_box_active());
    }
    Ok(())
}

/// 逐行对照原 6EDC3A，正负速度均先取绝对值且只有控制端因超时退出。
#[test]
fn fighter_crouch_movement_and_control() -> Result<()> {
    let pvf = source()?;
    let data: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../docs/pvf-script/evidence/fighter-common.json"
    ))?;
    for row in data["crouch"].as_array().unwrap() {
        let mut p = PlayerCharacter::load_job(&pvf, 1, [300., 200., 0.], 0, 0, 60, 0)?;
        p.install_skills(&pvf, &[[2, row["level"].as_u64().unwrap() as u8]])?;
        p.runtime.controlling = row["controls"] == true;
        p.runtime.physics.locally_controlled = p.runtime.controlling;
        // 原样本读取的是 +4BC 刷新后的即时速度。减速中的同向轴不会被方向刷新改写。
        let speed = row["speed"].as_f64().unwrap() as f32;
        crate::jobs::basic::decelerate(&mut p.runtime, 0, speed.abs() as i32, -500)?;
        use crate::character::movement::MovementDirection;
        p.runtime.movement.directions[0] = match row["speed"].as_f64().unwrap() {
            v if v < 0. => MovementDirection::Left,
            v if v > 0. => MovementDirection::Right,
            _ => MovementDirection::Stopped,
        };
        p.runtime.physics.axes[0].velocity = speed;
        p.receive_state(&StateRequest {
            state: CharacterState::for_job(FighterState::Crouch),
            arguments: vec![],
            priority: 1,
            sent: false,
        })?;
        let h = p.runtime.movement.axes[0];
        let params = h.parameters;
        assert_eq!(
            row["horizontal"],
            serde_json::json!([
                0,
                params.straight_speed,
                params.diagonal_speed,
                h.accept_direction_input as i32,
                params.acceleration,
                h.stop_at_zero_velocity as i32
            ])
        );
        let duration = row["duration"].as_i64().unwrap() as i32;
        if duration > 0 {
            p.update(duration - 1, &Default::default(), None)?;
            assert!(p.runtime.queue.pending.is_none());
        }
        p.update(
            if duration > 0 { duration } else { 3000 },
            &Default::default(),
            None,
        )?;
        assert_eq!(
            p.runtime.queue.pending.as_ref().map(|s| s.state),
            p.runtime.controlling.then_some(CharacterState::Standing)
        );
    }
    Ok(())
}

/// 逐行比较原 CNChangeStatus，装备变化与洗点不能累加旧属性。
#[test]
fn fighter_steel_bones_levels() -> Result<()> {
    let pvf = source()?;
    let original: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../docs/pvf-script/evidence/fighter-common.json"
    ))?;
    let mut p = PlayerCharacter::load_job(&pvf, 1, [300., 200., 0.], 0, 0, 60, 0)?;
    for level in 1..=10u8 {
        p.install_skills(&pvf, &[[7, level]])?;
        let changes = &p.runtime.common_skills.passive;
        let row = &original["passive"][usize::from(level - 1)];
        assert_eq!(changes.len(), 2);
        for (i, change) in changes.iter().enumerate() {
            assert_eq!(
                row[i],
                serde_json::json!([change.kind, change.percent as i32, change.value as i32])
            );
        }
    }
    p.install_skills(&pvf, &[[7, 1]])?;
    p.equipment_skill_level("fighter", 7, 1);
    assert_eq!(p.runtime.common_skills.passive[0].value, 400.);
    p.runtime.character.temporary_skill_levels.clear();
    p.install_skills(&pvf, &[])?;
    assert!(p.runtime.common_skills.passive.is_empty());
    Ok(())
}

/// 强制技能只打开其对应的普攻中断位。
#[test]
fn fighter_cancel_pairs() -> Result<()> {
    let pvf = source()?;
    let mut p = PlayerCharacter::load_job(&pvf, 1, [300., 200., 0.], 0, 0, 60, 0)?;
    for passive in [None, Some(23), Some(27), Some(47)] {
        let mut learned = vec![[5, 1], [9, 1], [46, 1]];
        if let Some(n) = passive {
            learned.push([n, 1]);
        }
        p.install_skills(&pvf, &learned)?;
        p.receive_state(&StateRequest {
            state: CharacterState::NormalAttack,
            arguments: vec![0],
            priority: 1,
            sent: false,
        })?;
        for (id, cancel) in [(5, 23), (9, 27), (46, 47)] {
            assert_eq!(
                p.runtime.skills.skills[&id].enabled_for_state,
                passive == Some(cancel),
                "{id} {passive:?}"
            );
        }
        p.receive_state(&StateRequest {
            state: CharacterState::Standing,
            arguments: vec![],
            priority: 0,
            sent: false,
        })?;
    }
    Ok(())
}
