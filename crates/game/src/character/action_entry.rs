//! 原公共动作状态入口；物理、移动、攻击信息与动画接口分开，职业入口在公共入口前后接入。
use crate::character::active_status::ActiveStatus;
use crate::global::motion::{GetOppositeDirection, GetVelocity, SetZVelocity, SetZVelocityByHeight};
use crate::global::object::GetState;
use crate::global::state::{GetJumpDownStartFrame, GetJumpLandStartFrame, GetJumpUpStartFrame};
use super::state::{CharacterState, DamagePhase, GravityMode, JumpArguments, JumpMode, JumpPhase};
use super::{
    movement::MovementDirection,
    movement_control::{MovementAxisControl, MovementControlState, MovementEnvironment},
};
use crate::{
    jobs::JumpFrames,
    numeric::truncate_i32,
    physics::{compute_lift_velocity, control::PhysicsControlState},
};
use anyhow::{Result, ensure};
#[cfg(feature = "probe")]
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "probe", derive(Deserialize, Serialize))]
pub enum ActionMotion {
    Waiting,
    Moving,
    Sitting,
    GetItem,
    Jump,
    JumpAttack,
    NormalAttack,
    Dash,
    DashAttack,
    Damage1,
    Damage2,
    DamageDown,
    Overturn,
    Buff,
    ThrowPrepare,
    ThrowRelease,
    Extra,
    Rest,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "probe", derive(Deserialize, Serialize))]
pub enum ActionSound {
    JumpStart,
    CharacterJumpStart,
    SpecialJumpStart,
    JumpEnd,
    CharacterJumpEnd,
    JumpAttack,
}
#[derive(Clone, Debug)]
#[cfg_attr(feature = "probe", derive(Deserialize, Serialize))]
pub struct ActionEntryRequest {
    pub state: CharacterState,
    pub arguments: Vec<i32>,
    pub reset_state_timer: bool,
    pub reset_body_motion: bool,
}
impl From<&super::StateRequest> for ActionEntryRequest {
    /// 05 完整重入动作，保留职业原参数。续段和保留时钟的入口仍自行指定。
    fn from(request: &super::StateRequest) -> Self {
        Self {
            state: request.state,
            arguments: request.arguments.clone(),
            reset_state_timer: true,
            reset_body_motion: true,
        }
    }
}

#[derive(Clone, Debug)]
#[cfg_attr(feature = "probe", derive(Deserialize, Serialize))]
pub struct CommonActionState {
    pub state: CharacterState,
    /// 05 真正提交时保存首参数。702AC2、702B38 据此区分相同状态的当前技能或阶段。
    #[cfg_attr(feature = "probe", serde(skip))]
    pub first_state_argument: Option<i32>,
    pub waiting: bool,
    pub jump_phase: JumpPhase,
    pub jump_mode: JumpMode,
    pub jump_attack_count: i32,
    pub jump_attack_limit: i32,
    pub air_turn_lock: i32,
    /// 原 +201C/+2024/+202C/+2034，准备跳跃时保存未应用轴修正的基础值。
    pub jump_base_speeds: [[i32; 2]; 2],
    pub attack_index: i32,
    pub current_attack_skill: i32,
    pub attack_sound: String,
    pub gravity_mode: GravityMode,
    /// 原 +1F0C/+1F10，伤害引起的重力调整累计值。
    pub gravity_damage_tracking: bool,
    pub gravity_damage_total: i32,
    /// 90cn 站立保护是按房间模式开启的扩展，不属于 60 版动作字段或报文。
    #[cfg_attr(feature = "probe", serde(skip))]
    pub(super) standing_protection: Option<super::damage::StandingProtection>,
    /// 原 +1F19/+1F1A/+1F1C/+1F20，首次进入恢复阶段后独立累计受伤量。
    pub damage_state_tracking: bool,
    pub damage_state_marked: bool,
    #[cfg_attr(feature = "probe", serde(rename = "damage_state_elapsed_ms"))]
    pub down_damage_total: i32,
    pub damage_state_started_ms: i32,
    pub damage_phase: DamagePhase,
    pub damage_recovery_effect_enabled: bool,
    pub object_flags: u32,
}
pub trait ActionEntryEnvironment: MovementEnvironment {
    /// 原 +434；公共入口读十六，离开受击状态另读三。
    fn has_status(&mut self, status: ActiveStatus) -> bool;
    /// 原 +11C，离开静止时停止第一组声音。
    fn stop_sound_group(&mut self, group: i32);
    /// 原各主体 ANI 虚接口，编号为本动作表内编号，不是技能编号。
    fn body_motion(&mut self, motion: ActionMotion, index: i32) -> Option<u32>;
    /// 原复合 ANI 虚接口，与主体资源同时查询但按原分支分别安装。
    fn compound_motion(&mut self, motion: ActionMotion, index: i32) -> Option<u32>;
    /// 原 +FC，实际消费者更新主体、绘制层与碰撞所读的同一个动画实例。
    fn install_body_motion(&mut self, motion: Option<u32>) -> Result<()>;
    /// 原 +10C，空值也要清理既有复合实例。
    fn install_compound_motion(&mut self, motion: Option<u32>) -> Result<()>;
    /// 原 +100 与 +110 的当前实例查询。
    fn has_body_motion(&self) -> bool;
    /// 原 +110，查询当前复合实例是否存在。
    fn has_compound_motion(&self) -> bool;
    /// 原 +488 或 +48C。
    fn attack_info(&mut self, motion: ActionMotion, index: i32) -> Option<u32>;
    /// 原 +1A4，实际消费者复制攻击信息并无条件清空两份命中历史。
    fn install_attack_info(&mut self, attack: Option<u32>) -> Result<()>;
    /// 原 +450，逐轴附加倍率；计算时先按原函数写回 f32。
    fn axis_modifier(&mut self, axis: usize) -> f32;
    /// 原三个职业跳跃阶段帧。
    fn jump_frames(&mut self) -> JumpFrames;
    /// 原 +CC 当前水平朝向。
    fn facing(&mut self) -> MovementDirection;
    /// 原 4C9590 与 4CD380 的已求值属性。
    fn jump_speed(&mut self) -> i32;
    /// 原 4CD380，返回实际属性重量与倍率求值后的整数。
    fn weight(&mut self) -> i32;
    /// 原 4C9260，复用公共重力消费者；固定模式和普通模式分开。
    fn gravity_acceleration(&mut self, fixed: bool) -> Result<i32>;
    /// 原 4C9620，经公共 ANI 时间定位而非直接改帧。
    fn seek_body_frame(&mut self, frame: i32) -> Result<()>;
    /// 原 AE45E0，复合实例的时间定位。
    fn seek_compound_frame(&mut self, frame: i32) -> Result<()>;
    /// 原 ADAF80 与 AE3CE0 是暂停/恢复，不是 ANI 的循环开关。
    fn pause_body_motion(&mut self, paused: bool) -> Result<()>;
    /// 原 AE3CE0，暂停或恢复复合实例。
    fn pause_compound_motion(&mut self, paused: bool) -> Result<()>;
    /// 原 AD9BC0(1) 后 AD5C10，重建并开始主体动画。
    fn restart_body_motion(&mut self) -> Result<()>;
    /// 原 +118 通用声音及职业声音接口。
    fn play_action_sound(&mut self, sound: ActionSound);
    /// 原 +118，以当前攻击声音资源执行播放。
    fn play_attack_sound(&mut self, sound: &str);
    /// 原 +214/+210，站立高度约束和目标，正约束才读取目标。
    fn standing_height_constraint(&mut self) -> i32;
    /// 原 +210，读取受约束时的站立目标高度。
    fn standing_height_target(&mut self) -> i32;
    /// 原场景指针；有场景才创建落地效果对象。
    fn has_scene(&self) -> bool;
    /// 原 +4F8 选择效果后通过地图 520160 创建落地对象。
    fn emit_landing_effect(&mut self) -> Result<()>;
    /// 原旧受击状态的声音/效果恢复通知。
    fn notify_damage_recovery(&mut self);
    /// 原 +1E28 计时器 BC3C70 后 BC3BF0(0,0)。
    #[allow(non_snake_case)]
    fn ResetStateTimer(&mut self);
    /// 原 23 槽位 +E4；状态先写入再通知，回调可以影响后续对象状态。
    fn state_entered(&mut self, slot: usize, state: CharacterState, actor: &mut CommonActionState);
}
impl CommonActionState {
    /// A139、A142 7A6DF0 只读已进入的活动状态。排队、待确认和上次状态分别保存。
    #[allow(non_snake_case)]
    pub fn getState(&self) -> CharacterState {
        self.state
    }

    /// A148 7A6E10 读取当前普攻段号，技能子状态和动画帧号均不参与。
    #[allow(non_snake_case)]
    pub fn getAttackIndex(&self) -> i32 {
        self.attack_index
    }

    /// A163 4E9DCB、4BBCA0 记录最近一次有效的当前攻击技能。与施法中技能和普攻段号分开。
    #[allow(non_snake_case)]
    pub fn getCurrentSkillIndex(&self) -> i32 {
        self.current_attack_skill
    }

    /// A166 4CC25C 先核对状态零，再判断等待位，行走同属状态零。
    #[allow(non_snake_case)]
    pub fn isStay(&self) -> bool {
        self.getState() == CharacterState::Standing && self.waiting
    }

    /// A157 7A6FA0 返回受击阶段，与外层 Damage 状态号分开。
    #[allow(non_snake_case)]
    pub fn getDownState(&self) -> DamagePhase {
        self.damage_phase
    }


    /// 4CA0D0 普通起跳与 712CF0 空中衔接在套用轴修正前写入同一组跳跃基值。
    pub(crate) fn prepare_normal_jump(&mut self) {
        self.jump_base_speeds = [[143, 119], [114, 95]];
        self.air_turn_lock = 0;
    }
    /// 原零轴参数，各开关也清零，不复用上一动作的输入或减速设置。
    pub(crate) fn zero_axes(
        movement: &mut MovementControlState,
        physics: &mut PhysicsControlState,
    ) -> Result<()> {
        for axis in 0..2 {
            movement.SetStaticMoveInfo(
                axis,
                MovementAxisControl {
                    parameters: super::movement::MovementAxisParameters {
                        straight_speed: 0,
                        diagonal_speed: 0,
                        acceleration: 0,
                    },
                    accept_direction_input: false,
                    stop_at_zero_velocity: false,
                },
                physics,
            )?;
        }
        Ok(())
    }
    /// A631 4E9202 依次清除水平两轴、复位速率和方向。其间有纵轴操作的状态仍保留原顺序。
    #[allow(non_snake_case)]
    pub(crate) fn StopMove(
        movement: &mut MovementControlState,
        physics: &mut PhysicsControlState,
        environment: &mut impl ActionEntryEnvironment,
    ) -> Result<()> {
        Self::zero_axes(movement, physics)?;
        movement.SetStaticSpeedInfo([0, 0], [1000, 1000], [1.0, 1.0], physics, environment)?;
        movement.set_directions([MovementDirection::Stopped; 2], false, physics, environment)
    }

    /// A632 空中停身先安装显式零重力，再走控制端的纵轴速度入口，不触碰水平参数。
    #[allow(non_snake_case)]
    pub(crate) fn ZStop(
        &mut self,
        physics: &mut PhysicsControlState,
        environment: &mut impl ActionEntryEnvironment,
    ) -> Result<()> {
        self.SetZAccel(GravityMode::Explicit, 0, physics, environment)?;
        SetZVelocity(physics, 0.)?;
        Ok(())
    }

    /// 原 4C9380：保存模式，控制端写加速度，随后无条件请求剩余时间 -1。
    #[allow(non_snake_case)]
    pub(crate) fn SetZAccel(
        &mut self,
        mode: GravityMode,
        explicit: i32,
        physics: &mut PhysicsControlState,
        environment: &mut impl ActionEntryEnvironment,
    ) -> Result<()> {
        self.gravity_mode = mode;
        let acceleration = if mode == GravityMode::Fixed {
            environment.gravity_acceleration(true)?
        } else if mode == GravityMode::WeightAdjusted {
            environment.gravity_acceleration(false)?
        } else {
            explicit
        };
        physics.set_acceleration(2, acceleration)?;
        physics.set_acceleration_remaining(2, -1)?;
        Ok(())
    }
    /// 原跳跃路径按当前是否有复合实例选择定位消费者，不能两处各维护一份帧。
    fn seek_jump_frame(environment: &mut impl ActionEntryEnvironment, frame: i32) -> Result<()> {
        if environment.has_compound_motion() {
            environment.seek_compound_frame(frame)
        } else if environment.has_body_motion() {
            environment.seek_body_frame(frame)
        } else {
            Ok(())
        }
    }
    /// 原跳跃路径暂停/恢复当前实例，再按同一路径定位目标帧。
    fn pause_and_seek_jump(
        environment: &mut impl ActionEntryEnvironment,
        paused: bool,
        frame: i32,
    ) -> Result<()> {
        if environment.has_compound_motion() {
            environment.pause_compound_motion(paused)?;
        } else if environment.has_body_motion() {
            environment.pause_body_motion(paused)?;
        }
        Self::seek_jump_frame(environment, frame)
    }
    /// 原静止/移动路径的共同收尾，仅旧受击状态且原标记开启才通知效果恢复。
    fn finish_ground_entry(
        &mut self,
        old_state: CharacterState,
        environment: &mut impl ActionEntryEnvironment,
    ) {
        if old_state == CharacterState::Damage && self.damage_recovery_effect_enabled {
            environment.notify_damage_recovery();
        }
        self.current_attack_skill = crate::skill::NO_ATTACK_SKILL;
    }
    /// 完整执行所需公共动作的 4CA0D0 路径；其它状态必须由其各自已调查的入口处理。
    pub fn enter_action(
        &mut self,
        mut request: ActionEntryRequest,
        movement: &mut MovementControlState,
        physics: &mut PhysicsControlState,
        environment: &mut impl ActionEntryEnvironment,
    ) -> Result<bool> {
        ensure!(
            matches!(
                request.state,
                CharacterState::Standing
                    | CharacterState::SittingMotion
                    | CharacterState::PickUp
                    | CharacterState::Jump
                    | CharacterState::JumpAttack
                    | CharacterState::NormalAttack
                    | CharacterState::Running
                    | CharacterState::DashAttack
            ),
            "state outside implemented common action entry"
        );
        let jump_arguments = if request.state == CharacterState::Jump {
            Some(JumpArguments::from_native(&request.arguments)?)
        } else {
            None
        };
        if request.state == CharacterState::NormalAttack {
            ensure!(!request.arguments.is_empty(), "native attack index missing");
        }
        let old_state = GetState(self);
        if environment.has_status(ActiveStatus::Hold)
            && request.state == CharacterState::Jump
            && jump_arguments.is_some_and(|arguments| arguments.phase == JumpPhase::Preparing)
        {
            return Ok(false);
        }
        self.begin_common_entry(environment);
        match request.state {
            CharacterState::Standing => {
                self.waiting = true;
                let compound = environment.compound_motion(ActionMotion::Waiting, 0);
                environment.install_compound_motion(compound)?;
                let body = if environment.has_compound_motion() {
                    None
                } else {
                    environment.body_motion(ActionMotion::Waiting, 0)
                };
                environment.install_body_motion(body)?;
                let modifiers = [environment.axis_modifier(0), environment.axis_modifier(1)];
                movement.set_walking_axes(modifiers, physics)?;
                movement.SetStaticSpeedInfo([1, 0], [1000, 1000], [1.0, 1.0], physics, environment)?;
                movement.set_directions(
                    [MovementDirection::Stopped; 2],
                    false,
                    physics,
                    environment,
                )?;
                let offset = if environment.standing_height_constraint() > 0 {
                    environment
                        .standing_height_target()
                        .wrapping_sub(crate::physics::round_coordinate(physics.axes[2].position))
                } else {
                    0
                };
                if offset == 0 {
                    SetZVelocity(physics, 0.0)?;
                    self.SetZAccel(GravityMode::WeightAdjusted, 0, physics, environment)?;
                } else {
                    self.SetZAccel(
                        GravityMode::Explicit,
                        if offset > 0 { -1000 } else { 1000 },
                        physics,
                        environment,
                    )?;
                    SetZVelocityByHeight(physics, offset)?;
                    physics.stop_acceleration_at_zero_velocity(2)?;
                }
                self.finish_ground_entry(old_state, environment);
            }
            CharacterState::PickUp => {
                // 4E91ED 通过 +614 安装拾取动作，清除两轴速度和移动方向。
                let body = environment.body_motion(ActionMotion::GetItem, 0);
                ensure!(body.is_some(), "missing [getitem motion]");
                environment.install_body_motion(body)?;
                Self::StopMove(movement, physics, environment)?;
                self.SetZAccel(GravityMode::WeightAdjusted, 0, physics, environment)?;
            }
            CharacterState::SittingMotion => {
                let body = environment.body_motion(ActionMotion::Sitting, 0);
                environment.install_body_motion(body)?;
                let compound = environment.compound_motion(ActionMotion::Sitting, 0);
                environment.install_compound_motion(compound)?;
                Self::zero_axes(movement, physics)?;
                movement.SetStaticSpeedInfo([0, 0], [1000, 1000], [1.0, 1.0], physics, environment)?;
                SetZVelocity(physics, 0.0)?;
                movement.set_directions(
                    [MovementDirection::Stopped; 2],
                    false,
                    physics,
                    environment,
                )?;
                self.SetZAccel(GravityMode::WeightAdjusted, 0, physics, environment)?;
                self.finish_ground_entry(old_state, environment);
            }
            CharacterState::Jump => {
                if old_state != CharacterState::Jump && self.gravity_damage_tracking {
                    self.gravity_damage_total = 0;
                }
                let arguments = jump_arguments.expect("validated jump arguments");
                self.jump_phase = arguments.phase;
                self.jump_mode = arguments.mode;
                let body = environment.body_motion(ActionMotion::Jump, 0);
                environment.install_body_motion(body)?;
                let compound = environment.compound_motion(ActionMotion::Jump, 0);
                environment.install_compound_motion(compound)?;
                if self.jump_phase == JumpPhase::Preparing
                    && let Some(frame) = arguments.starting_frame
                {
                    environment.pause_body_motion(false)?;
                    environment.seek_body_frame(frame)?;
                    request.reset_body_motion = false;
                }
                match self.jump_phase {
                    JumpPhase::Preparing => {
                        self.prepare_normal_jump();
                        Self::zero_axes(movement, physics)?;
                        movement.SetStaticSpeedInfo(
                            [1, 0],
                            [1000, 1000],
                            [1.0, 1.0],
                            physics,
                            environment,
                        )?;
                        movement.set_directions(
                            [MovementDirection::Stopped; 2],
                            false,
                            physics,
                            environment,
                        )?;
                        self.SetZAccel(GravityMode::WeightAdjusted, 0, physics, environment)?;
                    }
                    JumpPhase::Airborne => {
                        let power = arguments.power.expect("validated airborne power");
                        if self.jump_mode == JumpMode::Normal {
                            let modifiers =
                                [environment.axis_modifier(0), environment.axis_modifier(1)];
                            for (axis, modifier) in modifiers.into_iter().enumerate() {
                                let basis = self.jump_base_speeds[axis]
                                    .map(|value| if axis == 1 { value / 2 } else { value });
                                let parameters = super::movement::MovementAxisParameters {
                                    straight_speed: truncate_i32(
                                        f64::from(basis[0]) * f64::from(modifier),
                                    ),
                                    diagonal_speed: truncate_i32(
                                        f64::from(basis[1]) * f64::from(modifier),
                                    ),
                                    acceleration: 0,
                                };
                                movement.SetStaticMoveInfo(
                                    axis,
                                    MovementAxisControl {
                                        parameters,
                                        accept_direction_input: true,
                                        stop_at_zero_velocity: false,
                                    },
                                    physics,
                                )?;
                            }
                            movement.SetStaticSpeedInfo(
                                [1, 0],
                                [1000, 1000],
                                [1.0, 1.0],
                                physics,
                                environment,
                            )?;
                            if power == 0 {
                                if environment.has_body_motion() {
                                    environment.pause_body_motion(false)?;
                                }
                                let frames = environment.jump_frames();
                                let frame = if GetVelocity(physics, 2) <= 0.0 {
                                    GetJumpDownStartFrame(frames)
                                        .max(GetJumpLandStartFrame(frames).wrapping_sub(1))
                                } else {
                                    GetJumpUpStartFrame(frames)
                                        .max(GetJumpDownStartFrame(frames).wrapping_sub(1))
                                };
                                Self::seek_jump_frame(environment, frame)?;
                            } else {
                                environment.play_action_sound(ActionSound::JumpStart);
                                environment.play_action_sound(ActionSound::CharacterJumpStart);
                                let speed = environment.jump_speed();
                                let weight = environment.weight();
                                SetZVelocity(
                                    physics,
                                    compute_lift_velocity(power, weight, speed)?,
                                )?;
                                let frame = GetJumpUpStartFrame(environment.jump_frames());
                                Self::pause_and_seek_jump(environment, false, frame)?;
                            }
                            request.reset_state_timer = false;
                        } else {
                            environment.play_action_sound(ActionSound::JumpStart);
                            environment.play_action_sound(ActionSound::SpecialJumpStart);
                            let weight = environment.weight();
                            SetZVelocity(physics, compute_lift_velocity(power, weight, 100)?)?;
                            for axis in 0..2 {
                                movement.SetStaticMoveInfo(
                                    axis,
                                    MovementAxisControl {
                                        parameters: super::movement::MovementAxisParameters {
                                            straight_speed: if axis == 0 { 286 } else { 0 },
                                            diagonal_speed: if axis == 0 { 286 } else { 0 },
                                            acceleration: 0,
                                        },
                                        accept_direction_input: false,
                                        stop_at_zero_velocity: false,
                                    },
                                    physics,
                                )?;
                            }
                            movement.SetStaticSpeedInfo(
                                [1, 0],
                                [1000, 1000],
                                [1.0, 1.0],
                                physics,
                                environment,
                            )?;
                            let facing = environment.facing();
                            movement.set_directions(
                                [GetOppositeDirection(facing), MovementDirection::Stopped],
                                false,
                                physics,
                                environment,
                            )?;
                            let body = environment.body_motion(ActionMotion::Jump, 0);
                            environment.install_body_motion(body)?;
                            let compound = environment.compound_motion(ActionMotion::Jump, 0);
                            environment.install_compound_motion(compound)?;
                            let frames = environment.jump_frames();
                            Self::pause_and_seek_jump(
                                environment,
                                true,
                                GetJumpDownStartFrame(frames)
                                    .max(GetJumpLandStartFrame(frames).wrapping_sub(1)),
                            )?;
                        }
                        request.reset_body_motion = false;
                        self.SetZAccel(
                            if self.jump_mode == JumpMode::Normal {
                                GravityMode::WeightAdjusted
                            } else {
                                GravityMode::Fixed
                            },
                            0,
                            physics,
                            environment,
                        )?;
                        if power >= 1
                            || old_state == CharacterState::Standing
                            || (self.object_flags & 0x111 == 0x111
                                && old_state == CharacterState::Running)
                        {
                            self.jump_attack_count = 0;
                            self.jump_attack_limit = 1;
                        }
                    }
                    JumpPhase::Landing => {
                        environment.play_action_sound(ActionSound::JumpEnd);
                        environment.play_action_sound(ActionSound::CharacterJumpEnd);
                        if environment.has_scene() {
                            environment.emit_landing_effect()?;
                        }
                        Self::zero_axes(movement, physics)?;
                        movement.SetStaticSpeedInfo(
                            [0, 0],
                            [1000, 1000],
                            [1.0, 1.0],
                            physics,
                            environment,
                        )?;
                        movement.set_directions(
                            [MovementDirection::Stopped; 2],
                            false,
                            physics,
                            environment,
                        )?;
                        self.SetZAccel(GravityMode::WeightAdjusted, 0, physics, environment)?;
                        let frame = GetJumpLandStartFrame(environment.jump_frames());
                        Self::pause_and_seek_jump(environment, false, frame)?;
                        request.reset_body_motion = false;
                        request.reset_state_timer = false;
                    }
                    _ => {}
                }
                self.current_attack_skill = crate::skill::NO_ATTACK_SKILL;
            }
            CharacterState::JumpAttack => {
                environment.play_action_sound(ActionSound::JumpAttack);
                let body = environment.body_motion(ActionMotion::JumpAttack, 0);
                environment.install_body_motion(body)?;
                let compound = environment.compound_motion(ActionMotion::JumpAttack, 0);
                environment.install_compound_motion(compound)?;
                let attack = environment.attack_info(ActionMotion::JumpAttack, 0);
                environment.install_attack_info(attack)?;
                movement.SetStaticSpeedInfo([1, 3], [1000, 1000], [1.0, 1.0], physics, environment)?;
                self.jump_attack_count = self.jump_attack_count.wrapping_add(1);
                self.current_attack_skill = crate::skill::NO_ATTACK_SKILL;
                request.reset_state_timer = false;
            }
            CharacterState::NormalAttack => {
                environment.play_attack_sound(&self.attack_sound);
                self.attack_index = request.arguments[0];
                let attack = environment.attack_info(ActionMotion::NormalAttack, self.getAttackIndex());
                if attack.is_some() {
                    environment.install_attack_info(attack)?;
                }
                Self::zero_axes(movement, physics)?;
                movement.SetStaticSpeedInfo([2, 2], [1000, 1000], [1.0, 1.0], physics, environment)?;
                SetZVelocity(physics, 0.0)?;
                movement.set_directions(
                    [MovementDirection::Stopped; 2],
                    false,
                    physics,
                    environment,
                )?;
                self.SetZAccel(GravityMode::WeightAdjusted, 0, physics, environment)?;
                let compound =
                    environment.compound_motion(ActionMotion::NormalAttack, self.getAttackIndex());
                let body = environment.body_motion(ActionMotion::NormalAttack, self.getAttackIndex());
                if compound.is_some() {
                    environment.install_body_motion(None)?;
                    environment.install_compound_motion(compound)?;
                } else if body.is_some() {
                    environment.install_compound_motion(None)?;
                    environment.install_body_motion(body)?;
                }
            }
            CharacterState::Running | CharacterState::DashAttack => {}
            _ => unreachable!("validated common state"),
        }
        self.finish_common_entry(request, environment)?;
        Ok(true)
    }
    /// 原公共入口的旧状态处理，普通动作和受击动作共用同一声音与异常查询顺序。
    pub(crate) fn begin_common_entry(&mut self, environment: &mut impl ActionEntryEnvironment) {
        if GetState(self) == CharacterState::Standing {
            environment.stop_sound_group(1);
        } else if GetState(self) == CharacterState::Damage {
            environment.has_status(ActiveStatus::Stun);
        }
    }
    /// 原 4CBC26 后的状态写入、二十三槽事件及倒地标记，所有公共入口共用。
    pub(crate) fn finish_common_entry(
        &mut self,
        request: ActionEntryRequest,
        environment: &mut impl ActionEntryEnvironment,
    ) -> Result<()> {
        if request.reset_state_timer {
            environment.ResetStateTimer();
        }
        if request.reset_body_motion && environment.has_body_motion() {
            environment.restart_body_motion()?;
        }
        self.state = request.state;
        self.first_state_argument = request.arguments.first().copied();
        // 硬直到期只在 05h 真正提交时断连，同帧尚可被新命中覆盖的起身请求不能提前清空。
        if GetState(self) != CharacterState::Knockback {
            self.clear_standing_protection();
        }
        for slot in 0..23 {
            environment.state_entered(slot, request.state, self);
        }
        if self.damage_state_tracking {
            if GetState(self) == CharacterState::Damage
                && self.damage_phase == DamagePhase::Recovery
                && !self.damage_state_marked
            {
                self.down_damage_total = 0;
                self.damage_state_started_ms = -1;
                self.damage_state_marked = true;
            }
            if !matches!(
                GetState(self),
                CharacterState::Damage | CharacterState::Down
            ) && self.damage_state_marked
            {
                self.down_damage_total = 0;
                self.damage_state_started_ms = -1;
                self.damage_state_marked = false;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "collision_state_test.rs"]
mod collision_state_test;

#[cfg(test)]
#[path = "state_timer_test.rs"]
mod state_timer_test;
