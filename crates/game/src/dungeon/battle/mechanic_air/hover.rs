//! 7D0875 → 50F83C → 4CA263。普通待机和沿地面移动同属状态零，悬浮使用独立 Z 轴。
use super::{Body, Monster, Phase, Result, State};
use crate::physics::MotionAxis;
use dnf_protocol::peer::MotionPacket;

impl Monster {
    /// 4CA289 按模板高度与当前整数高度之差给出初速。状态八在 4CB8A8 清零，恢复待机时重新计算。
    pub(in crate::dungeon::battle) fn enter_tempester_hover(
        &mut self,
        previous: Option<State>,
    ) -> Result<()> {
        let Some(Body::Tempester { rush, .. }) = self.air_machine.as_ref().map(|m| &m.body) else {
            return Ok(());
        };
        let standing =
            matches!(self.state, State::Waiting | State::Moving) && rush.phase == Phase::Active;
        if standing && matches!(previous, Some(State::Waiting | State::Moving)) {
            return Ok(());
        }
        let height = self.data.floating_height;
        // 4084A0 → 4A5D60 → 521AE0 → 449F70。+A0 按最近整数读 Z，受击框的截断坐标另算。
        let distance = height - crate::physics::round_coordinate(self.position[2]);
        let next = if standing && height > 0 && distance != 0 {
            Some(self.attack_physics().floating_axis(distance)?)
        } else {
            None
        };
        if let Body::Tempester { vertical, .. } = &mut self.air_machine.as_mut().unwrap().body {
            *vertical = next;
        }
        Ok(())
    }

    /// 520B50 只推进 Z 轴。521A60 在整毫秒截止时结束悬浮，不累计截断余速，也不改变平面通行。
    pub(in crate::dungeon::battle) fn advance_tempester_hover(&mut self, dt: i32) -> Result<()> {
        let Some(machine) = self.air_machine.as_mut() else {
            return Ok(());
        };
        let Body::Tempester {
            vertical: axis,
            rush,
            ..
        } = &mut machine.body
        else {
            return Ok(());
        };
        if machine.child.is_some()
            || rush.phase != Phase::Active
            || !matches!(self.state, State::Waiting | State::Moving)
        {
            *axis = None;
            return Ok(());
        }
        if let Some(z) = axis {
            z.advance(dt, None)?;
            if z.acceleration_remaining_ms == 0 {
                self.position[2] = self.data.floating_height as f32;
                *axis = None;
            } else {
                self.position[2] = z.position;
            }
        }
        Ok(())
    }

    /// 04 只覆写悬浮中的 Z 轴。17 停止推进，18 直接用三轴冲刺位置。
    pub(in crate::dungeon::battle) fn tempester_hover(&self) -> Option<MotionAxis> {
        let m = self.air_machine.as_ref()?;
        let Body::Tempester { vertical, rush, .. } = &m.body else {
            return None;
        };
        if m.child.is_none()
            && rush.phase == Phase::Active
            && matches!(self.state, State::Waiting | State::Moving)
        {
            *vertical
        } else {
            None
        }
    }

    /// 04 恢复发包时的剩余加速时长，防止换主或延迟校正时再从零起飞。
    pub(in crate::dungeon::battle) fn receive_tempester_hover(&mut self, p: &MotionPacket) {
        if matches!(self.state, State::Waiting | State::Moving)
            && let Some(Body::Tempester { vertical, rush, .. }) =
                self.air_machine.as_mut().map(|m| &mut m.body)
            && rush.phase == Phase::Active
        {
            *vertical = (p.acceleration[2] != 0 && p.remaining[2] > 0).then_some(MotionAxis {
                position: p.position[2],
                velocity: p.velocity[2],
                acceleration: p.acceleration[2],
                acceleration_remaining_ms: p.remaining[2],
            });
        }
    }
}
