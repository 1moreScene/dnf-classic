//! CNZepplin 的 +210、+4CC 和 18 下压共用 522B60、521A60 的停止时刻。
use super::{Monster, Result, State};
use crate::dungeon::battle::peer::hover_motion;
use crate::physics::{
    BASE_GRAVITY, GravityParameters,
    control::{FLOATING_ACCELERATION, advance_hover},
    round_coordinate,
};
use dnf_protocol::peer::MotionPacket;

/// 83733C 以显式加速度下压，不受房间重力修正。
const PRESS_ACCELERATION: i32 = 3000;

impl Monster {
    /// 836080 的 +210 使用 4C9260(1) 的固定重力。+214 的通行类型仍直接取实例 +1F0。
    pub(in crate::dungeon::battle) fn zepplin_floating_height(&self) -> i32 {
        let height = if self.zepplin_pressing() {
            self.zepplin_press_height()
        } else {
            self.data.floating_height
        };
        let gravity =
            GravityParameters::adjusted(BASE_GRAVITY, 0, Some(self.reaction.map_adjustment));
        if gravity >= BASE_GRAVITY {
            return height;
        }
        // 8360A7 将分子存为单精度，分母乘 E79730 后直接相除，最后才经 C5C294 取整。
        let divisor = f64::from(gravity) * f64::from(f32::from_bits(0xbaae_c33e));
        crate::numeric::truncate_i32(f64::from(height as f32) / divisor).max(0)
    }

    /// 8360E0 在状态零恢复悬浮。837316 在下压时直接采用 +3014，绕过 +210 的重力换算。
    pub(in crate::dungeon::battle) fn enter_zepplin_hover(&mut self) -> Result<()> {
        let current = round_coordinate(self.position[2]);
        let axis = if self.zepplin_pressing() {
            let target = self.zepplin_press_height();
            if current <= target {
                self.position[2] = target as f32;
                None
            } else {
                Some(
                    self.attack_physics()
                        .vertical_stop_axis(target - current, PRESS_ACCELERATION)?,
                )
            }
        } else if matches!(self.state, State::Waiting | State::Moving) {
            let distance = self.zepplin_floating_height() - current;
            (distance != 0)
                .then(|| self.attack_physics().floating_axis(distance))
                .transpose()?
        } else {
            None
        };
        if let Some(flight) = &mut self.zepplin {
            flight.vertical = axis;
        }
        Ok(())
    }

    /// 8366DC、836DFD 用 +A0 的整数高度检查触地，两种机体都经 +8C 对齐落点。
    pub(in crate::dungeon::battle) fn advance_zepplin_hover(&mut self, dt: i32) -> Result<()> {
        if self.zepplin.as_ref().is_none_or(|f| f.vertical.is_none()) {
            return Ok(());
        }
        let pressing = self.zepplin_pressing();
        let target = if pressing {
            self.zepplin_press_height()
        } else {
            self.zepplin_floating_height()
        };
        let dt = self
            .last
            .map_or(dt, |now| self.sync.motion_elapsed(now, dt));
        let axis = &mut self.zepplin.as_mut().unwrap().vertical;
        advance_hover(axis, &mut self.position[2], target, dt)?;
        if pressing && round_coordinate(self.position[2]) <= target {
            self.position[2] = target as f32;
            *axis = None;
        }
        Ok(())
    }

    /// 04 仅在状态零和 18 接管悬浮轴。状态 17 只同步准备时的静止位置。
    pub(in crate::dungeon::battle) fn zepplin_motion_height(&self, p: &MotionPacket) -> bool {
        if self.zepplin.is_none()
            || !matches!(
                self.state,
                State::Waiting | State::Moving | State::Custom(0 | 1)
            )
        {
            return false;
        }
        let z = p.position[2];
        let pressing = self.zepplin_pressing();
        let bottom = if pressing {
            self.zepplin_press_height()
        } else {
            0
        };
        if !(bottom as f32..=self.data.floating_height as f32).contains(&z) {
            return false;
        }
        if p.acceleration[2] == 0 {
            return p.velocity[2] == 0.
                && round_coordinate(z)
                    == if pressing {
                        bottom
                    } else {
                        self.zepplin_floating_height()
                    };
        }
        p.remaining[2] > 0
            && p.velocity[2] * (p.acceleration[2] as f32) < 0.
            && if pressing {
                p.acceleration[2] == PRESS_ACCELERATION
            } else {
                matches!(self.state, State::Waiting | State::Moving)
                    && p.acceleration[2].unsigned_abs() == FLOATING_ACCELERATION as u32
            }
    }

    /// 05 先切至对应状态，再恢复控制席的 04，受击和死亡仍由公共动作接管。
    pub(in crate::dungeon::battle) fn receive_zepplin_hover(&mut self, p: &MotionPacket) {
        if let Some(flight) = &mut self.zepplin {
            flight.vertical = hover_motion(p);
        }
    }
}
