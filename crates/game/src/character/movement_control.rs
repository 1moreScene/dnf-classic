//! 原角色轴参数、方向输入和速度倍率控制，所有职业共用物理写入和动画速度消费者。
use crate::global::motion::SetVelocity;
use super::movement::{MovementAxisParameters, MovementDirection};
use crate::character::state::PauseKind;
use crate::{numeric::truncate_i32, physics::control::PhysicsControlState};
use anyhow::{Result, ensure};
#[cfg(feature = "probe")]
use serde::{Deserialize, Serialize};

/// 4C8F20 调用 +5AC 的属性来源，原始输入仍由 set_rates 保留，未知值不强行归类。
#[repr(i32)]
#[derive(Clone, Copy)]
pub(crate) enum RateSource {
    /// 4C8F20 直接采用该轴的固定倍率，不读取属性。
    Fixed = 0,
    Movement = 1,
    Attack = 2,
    JumpAttack = 3,
    Cast = 4,
}

/// 原 4C9170 在角色和怪物的当前动画上使用相同的千分比换算，先提升到双精度。
pub(crate) fn animation_speed_percent(rate: i32) -> f32 {
    (f64::from(rate) * f64::from(0.1_f32)) as f32
}

#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "probe", derive(Deserialize, Serialize))]
pub struct MovementAxisControl {
    pub parameters: MovementAxisParameters,
    /// 原 +1EBA/+1EBB，允许输入更新此轴方向；非零加速度会关闭此门。
    pub accept_direction_input: bool,
    /// 原 +1EB8/+1EB9，反向减速时求停止时间。
    pub stop_at_zero_velocity: bool,
}
#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "probe", derive(Deserialize, Serialize))]
pub struct MovementControlState {
    pub axes: [MovementAxisControl; 2],
    pub directions: [MovementDirection; 2],
    pub movement_rate: i32,
    pub animation_rate: i32,
    pub rate_sources: [i32; 2],
    pub rate_multipliers: [f32; 2],
    pub pause_kind: PauseKind,
    /// 原 +434(16) 的方向设置阻断结果；没有证据时不为其另造异常状态名称。
    pub direction_request_blocked: bool,
    /// 原 +1F2C 的 0/1/-1 与 +1F30；某轴无按键时继续保持临时指定的方向。
    pub preserved_axis: i32,
    pub preserved_direction: MovementDirection,
}
pub trait MovementEnvironment {
    /// 原 +5AC，按 1/2/3/4 读取步行、攻击、跳跃攻击或施放速度属性。
    fn rate_for_source(&mut self, source: i32) -> i32;
    /// 原 +5B4 把倍率换为百分比后更新主体、复合和标记为随动的附属 ANI。
    fn set_animation_speed(&mut self, percent: f32) -> Result<()>;
    /// 原 +668，按轴查询当前输入方向；由公共逻辑键历史和混乱方向消费者提供。
    fn input_direction(&mut self, axis: usize) -> MovementDirection;
}
impl MovementControlState {
    /// 原 4C8C80，强制分支直写物理记录，普通分支通过控制端写入门。
    #[allow(non_snake_case)]
    fn setAxisMoveDirection(
        &mut self,
        axis: usize,
        direction: MovementDirection,
        diagonal: bool,
        force: bool,
        physics: &mut PhysicsControlState,
    ) -> Result<()> {
        let setting = self
            .axes
            .get(axis)
            .ok_or_else(|| anyhow::anyhow!("movement axis outside native table"))?;
        let motion = setting
            .parameters
            .resolve(direction, diagonal, self.movement_rate);
        if force {
            physics.assign_motion(axis, motion.velocity, motion.acceleration)?;
        } else {
            SetVelocity(physics, axis, motion.velocity)?;
            physics.set_acceleration(axis, motion.acceleration)?;
        }
        if setting.stop_at_zero_velocity {
            physics.stop_acceleration_at_zero_velocity(axis)?;
        }
        self.directions[axis] = direction;
        Ok(())
    }
    /// 原 4C9040，参数写入会立即重新应用当前轴方向，和请求新方向的门分开。
    #[allow(non_snake_case)]
    pub fn SetStaticMoveInfo(
        &mut self,
        axis: usize,
        mut setting: MovementAxisControl,
        physics: &mut PhysicsControlState,
    ) -> Result<()> {
        if axis >= 2 {
            return Ok(());
        }
        if setting.parameters.acceleration != 0 {
            setting.accept_direction_input = false;
        }
        self.axes[axis] = setting;
        let diagonal = self
            .directions
            .iter()
            .all(|direction| *direction != MovementDirection::Stopped);
        self.setAxisMoveDirection(axis, self.directions[axis], diagonal, false, physics)
    }
    /// 原站立、移动射击与聚焦喷火器按 4C9040 逐轴安装步行参数。方向和速度来源由各状态随后设置。
    pub(crate) fn set_walking_axes(
        &mut self,
        modifiers: [f32; 2],
        physics: &mut PhysicsControlState,
    ) -> Result<()> {
        for (axis, parameters) in super::movement::walking_parameters(modifiers)?.into_iter().enumerate() {
            self.SetStaticMoveInfo(
                axis,
                MovementAxisControl {
                    parameters,
                    accept_direction_input: true,
                    stop_at_zero_velocity: false,
                },
                physics,
            )?;
        }
        Ok(())
    }
    /// 原 4C8DE0 的门和逐轴短路；同方向且加速度非零时不重启此轴的剩余减速时间。
    fn set_directions_base(
        &mut self,
        directions: [MovementDirection; 2],
        force: bool,
        physics: &mut PhysicsControlState,
    ) -> Result<()> {
        if (!physics.locally_controlled && !force)
            || self.pause_kind != PauseKind::None
            || self.direction_request_blocked
        {
            return Ok(());
        }
        let diagonal = directions
            .iter()
            .all(|direction| *direction != MovementDirection::Stopped);
        for (axis, direction) in directions.into_iter().enumerate() {
            if direction != self.directions[axis] || self.axes[axis].parameters.acceleration == 0 {
                self.setAxisMoveDirection(axis, direction, diagonal, force, physics)?;
            }
        }
        Ok(())
    }
    /// 原 7A7DD0 先执行显式方向门，再通过 +794 调用公共 4DAFB0；后者仍可能更新输入方向。
    pub fn set_directions(
        &mut self,
        directions: [MovementDirection; 2],
        force: bool,
        physics: &mut PhysicsControlState,
        environment: &mut impl MovementEnvironment,
    ) -> Result<()> {
        self.set_directions_base(directions, force, physics)?;
        self.update_input_from_environment(physics, environment)
    }
    /// 原 4C9100，更新物理倍率后以现有方向重新经过公共方向请求门。
    pub fn set_movement_rate(
        &mut self,
        rate: i32,
        physics: &mut PhysicsControlState,
        environment: &mut impl MovementEnvironment,
    ) -> Result<()> {
        self.movement_rate = rate;
        self.set_directions(self.directions, false, physics, environment)
    }
    /// 原 4C9170，整数先按 FILD 提升再乘单精度 0.1，不能先转 f32 丢失低位。
    pub fn set_animation_rate(
        &mut self,
        rate: i32,
        environment: &mut impl MovementEnvironment,
    ) -> Result<()> {
        self.animation_rate = rate;
        environment.set_animation_speed(animation_speed_percent(rate))
    }
    /// 原 4C8F20，源编号零保留传入固定倍率，其它编号通过公共属性接口与各自倍率计算。
    #[allow(non_snake_case)]
    pub fn SetStaticSpeedInfo(
        &mut self,
        sources: [i32; 2],
        fixed_rates: [i32; 2],
        multipliers: [f32; 2],
        physics: &mut PhysicsControlState,
        environment: &mut impl MovementEnvironment,
    ) -> Result<()> {
        ensure!(
            multipliers.iter().all(|value| value.is_finite()),
            "non-finite movement rate multiplier"
        );
        self.rate_sources = sources;
        self.rate_multipliers = multipliers;
        let mut rates = fixed_rates;
        for axis in 0..2 {
            if sources[axis] != RateSource::Fixed as i32 {
                rates[axis] = truncate_i32(
                    f64::from(environment.rate_for_source(sources[axis]))
                        * f64::from(multipliers[axis]),
                );
            }
        }
        self.set_movement_rate(rates[0], physics, environment)?;
        self.set_animation_rate(rates[1], environment)
    }
    /// 原 4CBD70 定期刷新属性倍率，变化才执行相应消费者；是否到刷新时刻由原定时消费者提供。
    pub fn refresh_rates(
        &mut self,
        physics: &mut PhysicsControlState,
        environment: &mut impl MovementEnvironment,
    ) -> Result<()> {
        for axis in 0..2 {
            if self.rate_sources[axis] == 0 {
                continue;
            }
            let value = truncate_i32(
                f64::from(environment.rate_for_source(self.rate_sources[axis]))
                    * f64::from(self.rate_multipliers[axis]),
            );
            if axis == 0 && value != self.movement_rate {
                self.set_movement_rate(value, physics, environment)?;
            }
            if axis == 1 && value != self.animation_rate {
                self.set_animation_rate(value, environment)?;
            }
        }
        Ok(())
    }
    /// 原 4DAFB0，输入更新仅有控制权和暂停门；与显式方向请求的异常状态门不能合并。
    pub fn update_input_directions(
        &mut self,
        mut directions: [MovementDirection; 2],
        physics: &mut PhysicsControlState,
    ) -> Result<()> {
        if !physics.locally_controlled
            || self.pause_kind != PauseKind::None
            || self.axes.iter().all(|axis| !axis.accept_direction_input)
        {
            return Ok(());
        }
        if self.axes.iter().all(|axis| axis.accept_direction_input)
            && let Ok(axis) = usize::try_from(self.preserved_axis)
            && axis < 2
        {
            if directions[axis] == MovementDirection::Stopped {
                directions[axis] = self.preserved_direction;
            } else {
                self.preserved_axis = -1;
            }
        }
        for (axis, direction) in directions.iter_mut().enumerate() {
            if !self.axes[axis].accept_direction_input {
                *direction = self.directions[axis];
            }
        }
        let diagonal = directions
            .iter()
            .all(|direction| *direction != MovementDirection::Stopped);
        for (axis, direction) in directions.into_iter().enumerate() {
            if direction != self.directions[axis] {
                self.setAxisMoveDirection(axis, direction, diagonal, false, physics)?;
            }
        }
        Ok(())
    }
    /// 原 4DAFB0 在控制权、暂停和轴开关允许后才读取两轴输入，不能把 +794 留作空通知。
    pub fn update_input_from_environment(
        &mut self,
        physics: &mut PhysicsControlState,
        environment: &mut impl MovementEnvironment,
    ) -> Result<()> {
        if !physics.locally_controlled
            || self.pause_kind != PauseKind::None
            || self.axes.iter().all(|axis| !axis.accept_direction_input)
        {
            return Ok(());
        }
        let directions = [
            environment.input_direction(0),
            environment.input_direction(1),
        ];
        self.update_input_directions(directions, physics)
    }
}
