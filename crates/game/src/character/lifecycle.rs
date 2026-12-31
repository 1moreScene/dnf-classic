//! 原 4CBD70 的跳跃、空中攻击及普通攻击完成链；职业提供帧编号，公共层负责状态请求。
use crate::global::animation::GetCurrentFrameIndex;
use crate::global::state::{AddSetStatePacketActiveObject, GetJumpDownStartFrame, GetJumpUpStartFrame};
use super::state::{CharacterState, JumpMode, JumpPhase};
use super::{StateRequestQueue, movement::MovementDirection};
#[cfg(feature = "probe")]
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "probe", derive(Deserialize, Serialize))]
pub struct MotionSnapshot {
    pub frame: i32,
    pub finished: bool,
    pub is_jump_motion: bool,
}

#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "probe", derive(Deserialize, Serialize))]
pub struct CommonActionLifecycle {
    pub state: CharacterState,
    pub controlling: bool,
    pub animation: Option<MotionSnapshot>,
    pub compound_animation: bool,
    pub jump_phase: JumpPhase,
    pub jump_mode: JumpMode,
    pub jump_end_ms: i32,
    pub now_ms: i32,
    pub jump_start_frame: i32,
    pub jump_fall_frame: i32,
    pub jump_power: i32,
    pub vertical_velocity: f32,
    #[cfg_attr(feature = "probe", serde(with = "crate::physics::axis_motion_code"))]
    pub vertical_motion_state: crate::physics::AxisMotionState,
    pub desired_horizontal: MovementDirection,
    pub facing: MovementDirection,
    pub jump_attack_count: i32,
    /// 原 +20B8 的零值允许空中转向；其完整来源由状态入口持有。
    pub air_turn_lock: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "probe", derive(Deserialize, Serialize))]
pub enum LifecycleEffect {
    SetFacing(MovementDirection),
    SetMotionFacing(MovementDirection),
    SeekBodyFrame(i32),
    SeekCompoundFrame(i32),
}

impl CommonActionLifecycle {
    /// 在公共完成链接入职业阶段帧；其它职业通过同一接口提供自己的帧，不在公共层判断职业编号。
    pub fn use_job_frames(&mut self, job: &impl crate::jobs::CharacterJob) {
        let frames = job.jump_frames();
        self.jump_start_frame = GetJumpUpStartFrame(frames);
        self.jump_fall_frame = GetJumpDownStartFrame(frames);
    }
    /// 原 4CCC8B..4CD007；落地与攻击结束请求均为优先级零，不能在此直接应用或清除待发送状态。
    pub fn process_completion(&self, queue: &mut StateRequestQueue) -> Vec<LifecycleEffect> {
        let mut effects = Vec::new();
        let mut request = |state, arguments| {
            AddSetStatePacketActiveObject(queue, state, arguments, 0, self.controlling);
        };
        match self.state {
            CharacterState::SittingMotion | CharacterState::PickUp
                if self.animation.is_some_and(|animation| animation.finished) =>
            {
                request(CharacterState::Standing, Vec::new());
            }
            CharacterState::Jump => match self.jump_phase {
                JumpPhase::Preparing => {
                    if self
                        .animation
                        .is_some_and(|animation| GetCurrentFrameIndex(&animation) >= self.jump_start_frame)
                    {
                        request(
                            CharacterState::Jump,
                            JumpPhase::Airborne.arguments(JumpMode::Normal, self.jump_power),
                        );
                    }
                }
                JumpPhase::Airborne => {
                    if self.jump_mode == JumpMode::Normal
                        && self.desired_horizontal != MovementDirection::Stopped
                        && self.desired_horizontal != self.facing
                        && self.jump_attack_count == 0
                        && self.air_turn_lock == 0
                    {
                        effects.push(LifecycleEffect::SetFacing(self.desired_horizontal));
                        effects.push(LifecycleEffect::SetMotionFacing(self.desired_horizontal));
                    }
                    if self.animation.is_some_and(|animation| {
                        animation.is_jump_motion
                            && self.vertical_velocity <= 0.0
                            && GetCurrentFrameIndex(&animation) < self.jump_fall_frame
                    }) {
                        effects.push(if self.compound_animation {
                            LifecycleEffect::SeekCompoundFrame(self.jump_fall_frame)
                        } else {
                            LifecycleEffect::SeekBodyFrame(self.jump_fall_frame)
                        });
                        // 原简单 ANI 分支会重复调用 4C9620；复合分支先定位复合实例，再定位主体。
                        effects.push(LifecycleEffect::SeekBodyFrame(self.jump_fall_frame));
                    }
                    if self.vertical_velocity < 0.0
                        && self.vertical_motion_state == crate::physics::AxisMotionState::Blocked
                    {
                        request(
                            CharacterState::Jump,
                            JumpPhase::Landing.arguments(
                                JumpMode::from_flag(self.jump_mode != JumpMode::Normal),
                                0,
                            ),
                        );
                    }
                }
                JumpPhase::Landing
                    if (self.jump_mode != JumpMode::Normal && self.jump_end_ms <= self.now_ms)
                        || (self.jump_mode == JumpMode::Normal
                            && self.animation.is_some_and(|animation| animation.finished)) =>
                {
                    request(CharacterState::Standing, Vec::new());
                }
                _ => {}
            },
            CharacterState::JumpAttack => {
                if self.animation.is_some_and(|animation| animation.finished) {
                    request(
                        CharacterState::Jump,
                        JumpPhase::Airborne
                            .arguments(JumpMode::from_flag(self.jump_mode != JumpMode::Normal), 0),
                    );
                } else if self.vertical_motion_state == crate::physics::AxisMotionState::Blocked {
                    request(
                        CharacterState::Jump,
                        JumpPhase::Landing
                            .arguments(JumpMode::from_flag(self.jump_mode != JumpMode::Normal), 0),
                    );
                }
            }
            CharacterState::NormalAttack
                if self.animation.is_some_and(|animation| animation.finished) =>
            {
                request(CharacterState::Standing, Vec::new())
            }
            _ => {}
        }
        effects
    }
}
