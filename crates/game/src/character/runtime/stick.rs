//! 移动端摇杆沿用角色公共输入和状态，只有可由玩家自由控制的两轴需要插值。
use crate::global::motion::SetVelocity;
use crate::global::object::{GetState, IsMyControlObject};
use super::{CharacterRuntime, CharacterState, JumpMode, JumpPhase, PauseKind, StickDirection};
use crate::character::{active_status::ActiveStatus, movement::MovementDirection};
use anyhow::Result;

impl CharacterRuntime {
    /// 每帧与逻辑按键一起提交。方向键仍交给公共指令历史，摇杆补充角度和走跑意图。
    pub fn set_stick(&mut self, stick: Option<StickDirection>) {
        self.stick = stick;
    }

    /// 先核对公共方向仲裁的结果，防止异常状态、设备禁用或相反方向输入被模拟量绕过。
    pub(super) fn movement_stick(&self) -> Option<StickDirection> {
        let stick = self.stick?;
        let statuses = &self.resources.statuses;
        if !IsMyControlObject(self)
            || !self.physics.locally_controlled
            || self.hp.dead
            || self.force_position
            || crate::global::state::GetPauseType(&self.movement) != PauseKind::None
            || self.movement.direction_request_blocked
            || !crate::global::motion::IsEnableMove(statuses)
        {
            return None;
        }
        let mut expected = stick.directions();
        if statuses.has(ActiveStatus::Confuse) {
            expected = expected.map(MovementDirection::opposite);
        }
        (expected == self.resources.input_directions && expected == self.movement.directions)
            .then_some(stick)
    }

    /// 同一象限内换档也须重算速度。用现有轴参数和属性倍率计算，避免重复乘上帧速度。
    pub(super) fn apply_stick_velocity(&mut self) -> Result<()> {
        if self.stick.is_none() && !self.stick_applied {
            return Ok(());
        }
        if !IsMyControlObject(self)
            || !self.physics.locally_controlled
            || self.force_position
            || self.hp.dead
            || crate::global::state::GetPauseType(&self.movement) != PauseKind::None
            || self.movement.direction_request_blocked
        {
            return Ok(());
        }
        let free = match GetState(&self.action) {
            CharacterState::Standing | CharacterState::Running => true,
            CharacterState::Jump | CharacterState::JumpAttack => {
                self.action.jump_phase == JumpPhase::Airborne
                    && self.action.jump_mode == JumpMode::Normal
            }
            _ => false,
        };
        if !free || self.movement.axes.iter().any(|a| !a.accept_direction_input) {
            self.stick_applied = false;
            return Ok(());
        }
        let stick = self.movement_stick();
        if !self.stick_applied && stick.is_none() {
            return Ok(());
        }
        let dirs = self.movement.directions;
        let speeds = |diagonal| {
            std::array::from_fn(|axis| {
                self.movement.axes[axis]
                    .parameters
                    .resolve(dirs[axis], diagonal, self.movement.movement_rate)
                    .velocity
            })
        };
        let velocity = match stick {
            Some(stick) => stick.velocity(speeds(false), speeds(true)),
            // 同方向键盘接管时，原方向没有变化，也要撤回上帧摇杆插值。
            None => speeds(!dirs.contains(&MovementDirection::Stopped)),
        };
        for (axis, speed) in velocity.into_iter().enumerate() {
            SetVelocity(&mut self.physics, axis, speed)?;
        }
        self.stick_applied = stick.is_some();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        character::input::LogicalKey,
        jobs::player::PlayerCharacter,
        virtual_character::{CNRDVirtualCharacter, encode_direction},
    };
    use dnf_pvf::Archive;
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
        let pvf = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &dnf_pvf::KeyMaterial::default(),
        )?;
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
        let pvf = Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &dnf_pvf::KeyMaterial::default(),
        )?;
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
}
