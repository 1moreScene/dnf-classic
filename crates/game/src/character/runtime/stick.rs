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
#[path = "stick_test.rs"]
mod tests;
