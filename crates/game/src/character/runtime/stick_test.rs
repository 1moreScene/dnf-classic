use super::*;
use crate::{
    character::input::LogicalKey,
    jobs::player::PlayerCharacter,
    virtual_character::{CNRDVirtualCharacter, encode_direction},
};
use std::collections::BTreeSet;

/// 由独立的 32 份角度验算实际物理速度，覆盖两轴反向与正向。
fn check_heading([x, y]: [f32; 2], index: u8) {
    let angle = f32::from(index) * std::f32::consts::TAU / 32.;
    let speed = x.hypot(y);
    assert!(speed > 0.);
    assert!(
        (x / speed - angle.cos()).abs() < 0.00001,
        "x={x} y={y} index={index}"
    );
    assert!(
        (y / speed - angle.sin()).abs() < 0.00001,
        "x={x} y={y} index={index}"
    );
}

/// 城镇沿用 1 到 9 方向码，所有外圈方向都比内圈更快，键鼠接管会清除预测倍率。
#[test]
fn town_stick_projection() -> Result<()> {
    let mut user = CNRDVirtualCharacter::entered([0, 0], MovementDirection::Right)?;
    user.speed_multiplier = 1.25;
    for index in 0..32 {
        let mut walk_speed = 0.;
        for running in [false, true] {
            user.update_stick(StickDirection::new(index, running))?;
            let v = user.axes.map(|a| a.velocity);
            check_heading(v, index);
            let code = encode_direction(user.network_directions())?;
            assert!((1..=9).contains(&code) && code != 5);
            assert!(user.network_speed() > 0);
            if running {
                assert!(v[0].hypot(v[1]) > walk_speed);
            } else {
                walk_speed = v[0].hypot(v[1]);
            }
        }
    }
    user.move_to([0, 100])?;
    assert_eq!(user.network_speed(), 125);
    assert_eq!(user.network_directions(), user.directions);
    Ok(())
}

/// 模拟客户端把真实方向、按钮和摇杆档位交给同一角色指令历史。
fn held(stick: StickDirection) -> BTreeSet<i32> {
    stick
        .directions()
        .into_iter()
        .filter_map(|d| {
            Some(match d {
                MovementDirection::Right => LogicalKey::Right as i32,
                MovementDirection::Left => LogicalKey::Left as i32,
                MovementDirection::Down => LogicalKey::Down as i32,
                MovementDirection::Up => LogicalKey::Up as i32,
                MovementDirection::Stopped => return None,
            })
        })
        .collect()
}

/// 前一帧向右跑，本帧换向、收回内圈或松手的同时攻击，不能沿用上帧的滑铲条件。
#[test]
fn player_stick_attack_turn() -> Result<()> {
    use CharacterState::{DashAttack, NormalAttack, Running};
    let pvf = crate::test_archive()?;
    let right = StickDirection::new(0, true);
    let down = StickDirection::new(8, true);
    for (job, stick, expected) in [
        (2, Some(down), NormalAttack),
        (2, Some(StickDirection::new(7, true)), NormalAttack),
        (5, Some(StickDirection::new(9, true)), NormalAttack),
        (2, Some(StickDirection::new(6, true)), NormalAttack),
        (5, Some(StickDirection::new(10, true)), NormalAttack),
        (2, Some(StickDirection::new(5, true)), DashAttack),
        (5, Some(StickDirection::new(11, true)), DashAttack),
        (2, Some(StickDirection::new(23, true)), NormalAttack),
        (5, Some(StickDirection::new(25, true)), NormalAttack),
        (2, Some(StickDirection::new(22, true)), NormalAttack),
        (5, Some(StickDirection::new(26, true)), NormalAttack),
        (2, Some(StickDirection::new(21, true)), DashAttack),
        (5, Some(StickDirection::new(27, true)), DashAttack),
        (5, Some(StickDirection::new(0, false)), NormalAttack),
        (2, None, NormalAttack),
        (5, Some(StickDirection::new(4, true)), DashAttack),
        (0, Some(down), DashAttack),
    ] {
        let mut player = PlayerCharacter::load_job(&pvf, job, [180., 60., 0.], 0, 0, 1, 0)?;
        player.runtime.set_stick(Some(right));
        player.update(16, &held(right), None)?;
        player.apply_state_notification(None)?;
        assert_eq!(player.runtime.action.state, Running);
        player.runtime.set_stick(stick);
        let mut keys = stick.map(held).unwrap_or_default();
        keys.insert(LogicalKey::Attack as i32);
        player.update(32, &keys, None)?;
        player.apply_state_notification(None)?;
        assert_eq!(player.runtime.action.state, expected, "job={job} {stick:?}");
    }
    Ok(())
}

/// 六职业实装帧验证圆环切换、纵向跑、同象限细分、松手与键盘接管。
#[test]
fn player_stick_walk_run() -> Result<()> {
    let pvf = crate::test_archive()?;
    for job in 0..=5 {
        let mut player = PlayerCharacter::load_job(&pvf, job, [180., 60., 0.], 0, 0, 1, 0)?;
        let mut now = 0;
        for index in 0..32 {
            let mut walk_speed = 0.;
            for running in [false, true] {
                let stick = StickDirection::new(index, running);
                player.runtime.set_stick(Some(stick));
                now += 16;
                player.update(now, &held(stick), None)?;
                player.apply_state_notification(None)?;
                let r = &player.runtime;
                let [x, y, _] = r.physics.axes.map(|a| a.velocity);
                check_heading([x, y], index);
                if running {
                    assert_eq!(r.action.state, CharacterState::Running, "job {job}");
                    assert!(x.hypot(y) > walk_speed, "job {job} index {index}");
                } else {
                    assert_eq!(r.action.state, CharacterState::Standing, "job {job}");
                    walk_speed = x.hypot(y);
                }
            }
        }
        player.runtime.set_stick(None);
        player.update(now + 16, &BTreeSet::new(), None)?;
        player.apply_state_notification(None)?;
        assert_eq!(player.runtime.action.state, CharacterState::Standing);
        assert_eq!(player.runtime.physics.axes.map(|a| a.velocity), [0.; 3]);
        let stick = StickDirection::new(1, false);
        player.runtime.set_stick(Some(stick));
        player.update(now + 32, &held(stick), None)?;
        player.runtime.set_stick(None);
        player.update(now + 48, &held(stick), None)?;
        let r = &player.runtime;
        for axis in 0..2 {
            let expected = r.movement.axes[axis].parameters.resolve(
                r.movement.directions[axis],
                true,
                r.movement.movement_rate,
            );
            assert_eq!(r.physics.axes[axis].velocity, expected.velocity);
        }
    }
    Ok(())
}
