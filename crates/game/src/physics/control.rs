//! 原物理记录的控制端写入、同步标记与减速截止时间；积分本身复用公共 MotionAxis。
use crate::global::motion::{SetZVelocity, SetZVelocityByHeight};
use super::MotionAxis;
use crate::numeric::truncate_i32;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

/// 4CA2BA、836137 的悬浮减速量，方向由目标与当前高度之差决定。
pub(crate) const FLOATING_ACCELERATION: i32 = 1000;

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct PhysicsControlState {
    pub axes: [MotionAxis; 3],
    /// 原物理对象 +74，未附着所有者时控制端写入门关闭。
    pub owner_attached: bool,
    pub locally_controlled: bool,
    /// 原 +E8 保护整数；写入需要通知的物理数据时设为一。
    pub synchronization_needed: i32,
}
/// 522130 按原速度的单精度相对误差判定是否真正需要写入。
pub(crate) fn velocity_changed(old: f32, value: f32) -> bool {
    f64::from(old).abs() * f64::from(f32::EPSILON) < (f64::from(old) - f64::from(value)).abs()
}

/// 522BB0 在 Z 加速度为负且到达顶点的时长非负时才调用 522130。乘积先按整数截断。
pub(crate) fn vertical_time_velocity(gravity: i32, milliseconds: i32) -> Option<f32> {
    (gravity < 0 && milliseconds >= 0)
        .then(|| gravity.wrapping_mul(milliseconds).wrapping_neg() as f32 * 0.001)
}

/// 520B50 只推进竖直轴。521A60 采用整毫秒截止，抵达后清除截断余速。
pub(crate) fn advance_hover(axis: &mut Option<MotionAxis>, z: &mut f32, height: i32, dt: i32) -> Result<()> {
    if let Some(motion) = axis {
        motion.advance(dt, None)?;
        if motion.acceleration_remaining_ms == 0 {
            *z = height as f32;
            *axis = None;
        } else {
            *z = motion.position;
        }
    }
    Ok(())
}

impl PhysicsControlState {
    /// 按真实三轴范围检查边界，避免把原越界内存访问当成另一根轴。
    fn axis_mut(&mut self, axis: usize) -> Result<&mut MotionAxis> {
        self.axes
            .get_mut(axis)
            .ok_or_else(|| anyhow::anyhow!("physics axis outside native record"))
    }
    /// 原 522130 只在控制对象且相对差大于 FLT_EPSILON 时写入速度并标记同步。
    pub fn set_velocity(&mut self, axis: usize, value: f32) -> Result<bool> {
        ensure!(value.is_finite(), "non-finite velocity");
        if !self.owner_attached || !self.locally_controlled {
            return Ok(false);
        }
        let target = self.axis_mut(axis)?;
        let changed = velocity_changed(target.velocity, value);
        if changed {
            target.velocity = value;
            self.synchronization_needed = 1;
        }
        Ok(changed)
    }
    /// 原 5221C0；相同的剩余时间不标记同步，传入整数保持原位模式。
    pub fn set_acceleration_remaining(&mut self, axis: usize, value: i32) -> Result<bool> {
        if !self.owner_attached || !self.locally_controlled {
            return Ok(false);
        }
        let target = self.axis_mut(axis)?;
        if target.acceleration_remaining_ms == value {
            return Ok(false);
        }
        target.acceleration_remaining_ms = value;
        self.synchronization_needed = 1;
        Ok(true)
    }
    /// 原 522C00；仅实际改变加速度时把剩余时间改为 -1，不能每次调用都重启加速。
    pub fn set_acceleration(&mut self, axis: usize, value: i32) -> Result<bool> {
        if !self.owner_attached || !self.locally_controlled {
            return Ok(false);
        }
        let target = self.axis_mut(axis)?;
        if target.acceleration == value {
            return Ok(false);
        }
        target.acceleration = value;
        self.synchronization_needed = 1;
        self.set_acceleration_remaining(axis, -1)?;
        Ok(true)
    }
    /// 原 4C8C80 的强制物理分支直接写记录，不调用控制门，也不设置同步标记。
    pub fn assign_motion(&mut self, axis: usize, velocity: f32, acceleration: i32) -> Result<()> {
        ensure!(velocity.is_finite(), "non-finite velocity");
        let target = self.axis_mut(axis)?;
        target.velocity = velocity;
        target.acceleration = acceleration;
        target.acceleration_remaining_ms = -1;
        Ok(())
    }
    /// 原 521A60 在速度与加速度反向时直接设置恰好停止的时间；没有控制权或同步门。
    pub fn stop_acceleration_at_zero_velocity(&mut self, axis: usize) -> Result<bool> {
        let target = self.axis_mut(axis)?;
        if f64::from(target.acceleration) * f64::from(target.velocity) >= 0.0 {
            return Ok(false);
        }
        target.acceleration_remaining_ms =
            truncate_i32(f64::from(target.velocity) * -1000.0 / f64::from(target.acceleration));
        Ok(true)
    }
    /// 4CA289、808A34 和 83612D 从当前高度接近指定悬浮高度，正反向加速度取相反符号。
    pub(crate) fn floating_axis(&mut self, distance: i32) -> Result<MotionAxis> {
        self.vertical_stop_axis(distance, -distance.signum() * FLOATING_ACCELERATION)
    }
    /// 836144 和 837347 以不同加速度调用 522B60、521A60，分别用于悬浮和下压。
    pub(crate) fn vertical_stop_axis(&mut self, distance: i32, acceleration: i32) -> Result<MotionAxis> {
        self.set_acceleration(2, acceleration)?;
        SetZVelocityByHeight(self, distance)?;
        self.stop_acceleration_at_zero_velocity(2)?;
        Ok(self.axes[2])
    }
    /// 原 522B60，按当前 Z 加速度和整数高度差求到达目标所需速度，再经过控制端写入门。
    pub fn set_vertical_distance_velocity(&mut self, distance: i32) -> Result<bool> {
        let product = self.axes[2]
            .acceleration
            .wrapping_mul(distance)
            .wrapping_mul(-2);
        let magnitude = (crate::global::math::Abs(product) as f32).sqrt();
        SetZVelocity(self, if distance < 0 { -magnitude } else { magnitude })
    }
}
