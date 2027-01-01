//! 原 0x520B50 的逐轴积分与通行查询；所有职业、被击浮空和移动对象共用。
pub mod control;
use crate::numeric::truncate_i32;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

/// 5BBF00、5BBFD0 共用的风力步长。受阻也消费当前间隔，余下的小数不累加。
pub(crate) fn wind_step(speed: [f32; 2], last: &mut i32, now: i32) -> Option<[i32; 2]> {
    let dt = now.wrapping_sub(*last);
    if dt < 30 {
        return None;
    }
    *last = now;
    Some(speed.map(|v| truncate_i32(f64::from(v) * f64::from(dt) * f64::from(1.0_f32 / 30.))))
}

/// 原 4BDB60 在无地图覆盖时安装的初始重力。
pub const BASE_GRAVITY: i32 = -1500;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[repr(u8)]
pub enum AxisMotionState {
    Stopped = 0,
    Decelerating = 1,
    Uniform = 2,
    Accelerating = 3,
    Blocked = 4,
}
/// 原记录诊断/状态参数的数字转换边界；运行时仍使用同一个物理状态枚举。
#[cfg(feature = "probe")]
pub mod axis_motion_code {
    use super::AxisMotionState;
    use serde::{Deserialize, Deserializer, Serializer};
    /// 导出原物理记录状态编号，不能把它误作角色状态四。
    pub fn serialize<S: Serializer>(
        value: &AxisMotionState,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_u8(*value as u8)
    }
    /// 只有原五种逐轴物理结果有效，非法值明确诊断。
    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<AxisMotionState, D::Error> {
        match u8::deserialize(deserializer)? {
            0 => Ok(AxisMotionState::Stopped),
            1 => Ok(AxisMotionState::Decelerating),
            2 => Ok(AxisMotionState::Uniform),
            3 => Ok(AxisMotionState::Accelerating),
            4 => Ok(AxisMotionState::Blocked),
            _ => Err(serde::de::Error::custom("invalid native axis motion state")),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MotionAxis {
    pub position: f32,
    pub velocity: f32,
    pub acceleration: i32,
    /// -1 表示持续加速，其它非负数表示剩余毫秒；对应物理记录的轴字段 +40。
    pub acceleration_remaining_ms: i32,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct GravityParameters {
    pub base_gravity: i32,
    pub actor_adjustment: i32,
    /// None 表示没有有效场景/地图，此时原函数同时忽略对象附加调整。
    pub map_adjustment: Option<i32>,
    pub jump_speed: i32,
    pub jump_speed_multiplier: f32,
}
impl GravityParameters {
    /// 4C9260 先取基础重力，有效地图存在时再叠加对象和房间修正。固定模式和跳跃共用。
    pub(crate) fn adjusted(base: i32, actor: i32, map: Option<i32>) -> i32 {
        match map {
            Some(value) if base != 0 => base.wrapping_add(actor).wrapping_add(value),
            _ => base,
        }
    }

    /// 原 4C9260：固定模式以 -1500 为基础；普通模式再按跳跃速度百分比及修正计算。
    pub fn acceleration(self, fixed: bool) -> Result<i32> {
        ensure!(
            self.jump_speed_multiplier.is_finite(),
            "non-finite jump speed multiplier"
        );
        let gravity = Self::adjusted(
            if fixed { BASE_GRAVITY } else { self.base_gravity },
            self.actor_adjustment,
            self.map_adjustment,
        );
        Ok(if fixed {
            gravity
        } else {
            // 原 getter 先将整数写成 f32，再乘保护浮点倍率；最后的整数乘法保持原 32 位位模式。
            let jump_speed = truncate_i32(
                f64::from(self.jump_speed as f32) * f64::from(self.jump_speed_multiplier),
            );
            gravity.wrapping_mul(jump_speed) / 100
        })
    }
}

/// 521B70 在绑定时保存世界坐标差，运动粒子与定点对象共用。
pub(crate) struct RelativePosition([i32; 3]);

impl RelativePosition {
    /// 绑定采用当前三轴坐标，不随宿主转向镜像。
    pub(crate) fn bind(point: [i32; 3], origin: [i32; 3]) -> Self {
        Self(std::array::from_fn(|i| point[i].wrapping_sub(origin[i])))
    }

    /// 522D96 每帧以宿主的新位置还原原点，保留自身的局部运动时钟。
    pub(crate) fn resolve(&self, origin: [i32; 3]) -> [f32; 3] {
        std::array::from_fn(|i| origin[i].wrapping_add(self.0[i]) as f32)
    }
}

/// 原 0x449F70：正负数分别加减 0.5 后向零截断，半整数远离零。
pub fn round_coordinate(value: f32) -> i32 {
    truncate_i32(f64::from(value) + if value < 0.0 { -0.5 } else { 0.5 })
}

/// 原 0x4C8BB0：以浮空力、重量和跳跃速度参数求初始 Z 速度。
/// 普通跳跃 4CB3AB 通过 4C9590 读取 CHR [jump speed]；特定浮空入口改传 100。
/// 百分比计算沿用原整数乘除和截断，常量位值来自 0xD26244/0xD26248。
pub fn compute_lift_velocity(power: i32, weight: i32, jump_speed: i32) -> Result<f32> {
    ensure!(jump_speed != 0, "zero jump speed divisor");
    let ratio = weight
        .wrapping_mul(100)
        .checked_div(jump_speed)
        .ok_or_else(|| anyhow::anyhow!("weight division overflow"))?
        .wrapping_sub(10000);
    let denominator = f64::from(ratio) * f64::from(0.0121_f32) + 2100.0;
    let velocity = (f64::from(power.wrapping_mul(4000)) / denominator) as f32;
    ensure!(velocity.is_finite(), "non-finite lift velocity");
    Ok(velocity)
}

impl MotionAxis {
    /// 原 0x520B50：先积分速度，再以平均速度求位移；有限加速在本帧中分段积分。
    /// 通行开启时从原坐标逐整数步查询；阻挡保留最后一个可通行整数坐标，返回后由所有者处理碰撞事件。
    pub fn advance(
        &mut self,
        elapsed_ms: i32,
        mut passable: Option<&mut dyn FnMut(i32) -> bool>,
    ) -> Result<AxisMotionState> {
        ensure!(elapsed_ms >= 0, "negative physics elapsed time");
        ensure!(
            self.position.is_finite() && self.velocity.is_finite(),
            "non-finite physics state"
        );
        ensure!(
            self.acceleration_remaining_ms >= -1,
            "invalid acceleration duration"
        );
        if self.velocity == 0.0 && self.acceleration == 0 {
            return Ok(AxisMotionState::Stopped);
        }
        let old_velocity = self.velocity;
        // 原常量 0xD161C0 是单精度 0.001，提升后仍保留其单精度位值。
        let seconds_per_ms = f64::from(0.001_f32);
        let average_velocity = if self.acceleration == 0 {
            f64::from(old_velocity)
        } else {
            let remaining = self.acceleration_remaining_ms;
            let accelerating_ms = if remaining == -1 {
                elapsed_ms
            } else {
                elapsed_ms.min(remaining)
            };
            self.velocity = (f64::from(old_velocity)
                + f64::from(self.acceleration.wrapping_mul(accelerating_ms)) * seconds_per_ms)
                as f32;
            if remaining != -1 {
                self.acceleration_remaining_ms = (remaining - elapsed_ms).max(0);
                if self.acceleration_remaining_ms == 0 {
                    self.acceleration = 0;
                }
            }
            let average = (f64::from(old_velocity) + f64::from(self.velocity)) * 0.5;
            if accelerating_ms < elapsed_ms {
                // 原分段分支先把首段平均速度写回 f32，再合成全帧平均速度。
                (f64::from(accelerating_ms) * f64::from(average as f32)
                    + f64::from(elapsed_ms - accelerating_ms) * f64::from(self.velocity))
                    / f64::from(elapsed_ms)
            } else {
                average
            }
        };
        let distance = ((f64::from(elapsed_ms) * average_velocity * seconds_per_ms) as f32)
            .clamp(-2000.0, 2000.0);
        let target = (f64::from(self.position) + f64::from(distance)) as f32;
        ensure!(
            target.is_finite() && self.velocity.is_finite(),
            "physics integration overflow"
        );
        if let Some(check) = passable.as_mut() {
            let mut coordinate = round_coordinate(self.position);
            let end = round_coordinate(target);
            while coordinate != end {
                let previous = coordinate;
                coordinate += if coordinate < end { 1 } else { -1 };
                if !check(coordinate) {
                    self.position = previous as f32;
                    return Ok(AxisMotionState::Blocked);
                }
            }
        }
        self.position = target;
        Ok(if self.acceleration != 0 {
            if f64::from(self.velocity) * f64::from(self.acceleration) >= 0.0 {
                AxisMotionState::Accelerating
            } else {
                AxisMotionState::Decelerating
            }
        } else if self.velocity == 0.0 {
            AxisMotionState::Stopped
        } else {
            AxisMotionState::Uniform
        })
    }
}
