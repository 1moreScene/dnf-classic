//! 公共活动角色执行器；输入、状态请求、物理和主体实例在同一所有者内组合，职业入口另行接入。
use super::{
    StateRequest, StateRequestQueue,
    action_entry::{ActionEntryRequest, ActionMotion, CommonActionState},
    actions::{CommonActionControl, CommonCommandMatches},
    character_entry::CharacterActionState,
    input::CharacterCommandBindings,
    lifecycle::{CommonActionLifecycle, LifecycleEffect},
    movement::{MovementDirection, movement_directions},
    movement_control::{MovementAxisControl, MovementControlState},
    runtime_resources::{CharacterResources, RuntimeAttributes},
    skill_availability::{SkillAvailabilityContext, SkillAvailabilityState},
    state::{
        CastingPhase, CastingStyle, CharacterState, DamagePhase, GravityMode, JumpMode, JumpPhase,
        PauseKind,
    },
};
use crate::{
    command::CNCommandChecker,
    jobs::{CharacterJob, JumpFrames},
    physics::{AxisMotionState, MotionAxis, control::PhysicsControlState, round_coordinate},
    skill::{SkillCollection, input::SkillInputCollection},
    world::{CNRDMap, CollisionFootprint},
};
use anyhow::{Result, ensure};
use dnf_pvf::Archive;
use std::collections::BTreeSet;

pub struct CharacterRuntime {
    pub damage: super::damage::DamageRuntime,
    pub hit_pause: Option<super::damage::HitPause>,
    pub action: CommonActionState,
    pub character: CharacterActionState,
    pub resources: CharacterResources,
    pub movement: MovementControlState,
    pub physics: PhysicsControlState,
    pub queue: StateRequestQueue,
    pub checker: CNCommandChecker,
    pub bindings: CharacterCommandBindings,
    pub skills: SkillCollection,
    pub skill_input: SkillInputCollection,
    pub footprint: [i32; 2],
    pub attack_buffer: i32,
    pub next_attack_override: i32,
    pub vertical_motion: AxisMotionState,
    pub controlling: bool,
}
/// 所属职业/对象构造器提供的初始资料，公共执行器不内置某职业的参数。
pub struct RuntimeDefinition<'a> {
    pub damage_frames: super::damage::DamageFrames,
    pub character_path: &'a str,
    pub attributes: RuntimeAttributes,
    pub jump_frames: JumpFrames,
    pub character_action: CharacterActionState,
    pub dash_attack_deceleration_frame: i32,
    pub footprint: [i32; 2],
    pub object_flags: u32,
}
impl CharacterRuntime {
    /// 原 4C0570 的公共零值、等待标记一及负一覆盖编号，随后真正执行状态零入口。
    pub fn load(
        archive: &Archive,
        definition: RuntimeDefinition<'_>,
        position: [f32; 3],
        now_ms: i32,
    ) -> Result<Self> {
        let resources = CharacterResources::load(
            archive,
            definition.character_path,
            definition.attributes,
            definition.jump_frames,
            now_ms,
            definition.dash_attack_deceleration_frame,
        )?;
        let mut checker =
            CNCommandChecker::from_key_index(&archive.read("skill/rdarkeyindex.dat")?)?;
        let bindings = CharacterCommandBindings::register(&mut checker);
        let mut result = Self {
            damage: super::damage::DamageRuntime::load(
                archive,
                definition.character_path,
                definition.damage_frames,
            )?,
            hit_pause: None,
            action: CommonActionState {
                state: CharacterState::Standing,
                waiting: true,
                jump_phase: JumpPhase::Preparing,
                jump_mode: JumpMode::Normal,
                jump_attack_count: 0,
                jump_attack_limit: 0,
                air_turn_lock: 0,
                jump_base_speeds: [[0; 2]; 2],
                attack_index: 0,
                current_attack_skill: -1,
                attack_sound: String::new(),
                gravity_mode: GravityMode::Explicit,
                gravity_damage_tracking: false,
                gravity_damage_total: 0,
                damage_state_tracking: false,
                damage_state_marked: false,
                damage_state_elapsed_ms: 0,
                damage_state_started_ms: -1,
                damage_phase: DamagePhase::Impact,
                damage_recovery_effect_enabled: false,
                object_flags: definition.object_flags,
            },
            character: definition.character_action,
            resources,
            movement: MovementControlState {
                axes: [MovementAxisControl {
                    parameters: super::movement::MovementAxisParameters {
                        straight_speed: 0,
                        diagonal_speed: 0,
                        acceleration: 0,
                    },
                    accept_direction_input: false,
                    stop_at_zero_velocity: false,
                }; 2],
                directions: [MovementDirection::Stopped; 2],
                movement_rate: 0,
                animation_rate: 0,
                rate_sources: [0; 2],
                rate_multipliers: [1.; 2],
                pause_kind: PauseKind::None,
                direction_request_blocked: false,
                preserved_axis: -1,
                preserved_direction: MovementDirection::Stopped,
            },
            physics: PhysicsControlState {
                axes: position.map(|position| MotionAxis {
                    position,
                    velocity: 0.,
                    acceleration: 0,
                    acceleration_remaining_ms: -1,
                }),
                owner_attached: true,
                locally_controlled: true,
                synchronization_needed: 0,
            },
            queue: StateRequestQueue::new(definition.object_flags),
            checker,
            bindings,
            skills: SkillCollection::default(),
            skill_input: SkillInputCollection::default(),
            footprint: definition.footprint,
            attack_buffer: 0,
            next_attack_override: -1,
            vertical_motion: AxisMotionState::Stopped,
            controlling: true,
        };
        result.enter_common_action(ActionEntryRequest {
            state: CharacterState::Standing,
            arguments: Vec::new(),
            reset_state_timer: true,
            reset_body_motion: true,
        })?;
        Ok(result)
    }
    /// 返回同一物理实例的整数世界坐标，绘制与地图通行使用相同舍入。
    pub fn position(&self) -> [i32; 3] {
        self.physics
            .axes
            .map(|axis| round_coordinate(axis.position))
    }
    /// 所属职业/收包入口调用；此处不因发送了请求就提前改变状态。
    pub fn enter_common_action(&mut self, request: ActionEntryRequest) -> Result<bool> {
        if matches!(
            request.state,
            CharacterState::Knockback | CharacterState::Damage
        ) {
            return self.enter_damage(request);
        }
        self.character.enter_action(
            &mut self.action,
            request,
            &mut self.movement,
            &mut self.physics,
            &mut self.resources,
        )
    }
    /// 完整刷新同一套技能实例与按键记录，不创建仅用于绘制的状态副本。
    pub fn refresh_availability(&mut self, job: &impl CharacterJob) -> Result<()> {
        let mut availability = self.availability_state();
        availability.refresh(
            job,
            &mut SkillAvailabilityContext {
                skills: &mut self.skills,
                entries: &self.skill_input.entries,
                checker: &mut self.checker,
                bindings: &mut self.bindings,
                modifier: None,
            },
        )?;
        self.resources.availability_changed = false;
        Ok(())
    }
    /// 公共刷新和职业入口后置取消门共用当前真实状态快照。
    pub fn availability_state(&self) -> SkillAvailabilityState {
        SkillAvailabilityState {
            controlling: self.controlling,
            skill_input_allowed: true,
            state: self.action.state,
            damage_phase: self.action.damage_phase,
            jump_phase: self.action.jump_phase,
            jump_attack_count: self.action.jump_attack_count,
            jump_attack_limit: self.action.jump_attack_limit,
            jump_mode: self.action.jump_mode,
            casting_phase: CastingPhase::Preparing,
            casting_style: CastingStyle::Normal,
            casting_skill: -1,
            cancel_requested: false,
        }
    }
    /// 原物理先积分，再进入角色更新；逐轴通行仍调用同一个 CNRDMap。
    pub fn advance_physics(&mut self, elapsed_ms: i32, map: Option<&CNRDMap>) -> Result<()> {
        ensure!(elapsed_ms >= 0, "negative character runtime elapsed");
        for axis in 0..3 {
            let mut footprint = CollisionFootprint {
                position: self.position(),
                width: self.footprint[0],
                depth: self.footprint[1],
                team: 0,
                bounded_by_map: true,
            };
            let mut passable = |coordinate: i32| {
                footprint.position[axis] = coordinate;
                if axis == 2 && coordinate < 0 {
                    return false;
                }
                map.is_none_or(|map| map.can_place(&footprint))
            };
            let state = self.physics.axes[axis].advance(elapsed_ms, Some(&mut passable))?;
            if axis == 2 {
                self.vertical_motion = state;
            }
        }
        if self.vertical_motion == AxisMotionState::Blocked
            && !matches!(
                self.action.state,
                CharacterState::Jump | CharacterState::JumpAttack | CharacterState::Damage
            )
        {
            self.physics.set_velocity(2, 0.)?;
        }
        Ok(())
    }
    /// 公共指令、步行方向及动画完成链使用同一对象时钟；职业技能在本分派之后仲裁。
    pub fn update_common(
        &mut self,
        now_ms: i32,
        held: &BTreeSet<i32>,
        combo_accept_frame: Option<i32>,
    ) -> Result<CommonActionControl> {
        ensure!(
            now_ms.wrapping_sub(self.resources.now_ms) >= 0,
            "character runtime clock moved backwards"
        );
        self.resources.now_ms = now_ms;
        self.resources.motions.advance(now_ms)?;
        self.update_damage()?;
        self.checker.update(now_ms, held)?;
        self.resources.input_directions = movement_directions(&self.checker, false);
        self.movement
            .update_input_from_environment(&mut self.physics, &mut self.resources)?;
        self.movement
            .refresh_rates(&mut self.physics, &mut self.resources)?;
        self.action.update_ground_motion(
            &mut self.movement,
            &mut self.physics,
            &mut self.resources,
        )?;
        if self.action.state == CharacterState::Standing
            && self.controlling
            && self.resources.input_directions[0] != MovementDirection::Stopped
        {
            self.resources.facing = self.resources.input_directions[0];
        }
        if self.action.state == CharacterState::Running {
            let [horizontal, vertical] = self.resources.input_directions;
            if (horizontal == MovementDirection::Stopped && vertical == MovementDirection::Stopped)
                || (horizontal != MovementDirection::Stopped && horizontal != self.resources.facing)
            {
                self.queue.request(
                    CharacterState::Standing,
                    Vec::new(),
                    0,
                    self.controlling,
                    false,
                );
            }
        }
        if self.action.state == CharacterState::DashAttack
            && self
                .resources
                .motions
                .motion_snapshot()
                .is_some_and(|motion| motion.finished)
        {
            self.queue.request(
                CharacterState::Standing,
                Vec::new(),
                0,
                self.controlling,
                false,
            );
        }
        let lifecycle = CommonActionLifecycle {
            state: self.action.state,
            controlling: self.controlling,
            animation: self.resources.motions.motion_snapshot(),
            compound_animation: false,
            jump_phase: self.action.jump_phase,
            jump_mode: self.action.jump_mode,
            jump_end_ms: 0,
            now_ms,
            jump_start_frame: self.resources.jump_frames.start,
            jump_fall_frame: self.resources.jump_frames.fall,
            jump_power: self.resources.attributes.jump_power,
            vertical_velocity: self.physics.axes[2].velocity,
            vertical_motion_state: self.vertical_motion,
            desired_horizontal: self.resources.input_directions[0],
            facing: self.resources.facing,
            jump_attack_count: self.action.jump_attack_count,
            air_turn_lock: self.action.air_turn_lock,
        };
        for effect in lifecycle.process_completion(&mut self.queue) {
            match effect {
                LifecycleEffect::SetFacing(direction)
                | LifecycleEffect::SetMotionFacing(direction) => self.resources.facing = direction,
                LifecycleEffect::SeekBodyFrame(frame) => {
                    self.resources.motions.seek_frame(frame, now_ms)?;
                }
                LifecycleEffect::SeekCompoundFrame(_) => {
                    anyhow::bail!("compound runtime animation missing")
                }
            }
        }
        let mut control = self.command_context(combo_accept_frame);
        control.process_commands(
            CommonCommandMatches::from_checker(&self.checker, &self.bindings),
            &mut self.queue,
        );
        self.attack_buffer = control.attack_buffer;
        Ok(control)
    }
    /// 职业连段窗口由所属模块提供；其它上下文来自当前真实公共对象。
    pub fn command_context(&self, combo_accept_frame: Option<i32>) -> CommonActionControl {
        CommonActionControl {
            controlling: self.controlling,
            pause_kind: self.movement.pause_kind,
            state: self.action.state,
            dash_motion_available: self
                .resources
                .motion_handle(ActionMotion::Dash, 0)
                .is_some(),
            attack_motion_available: self
                .resources
                .motion_handle(ActionMotion::NormalAttack, 0)
                .is_some(),
            pick_up_instead_of_attack: false,
            jump_phase: self.action.jump_phase,
            jump_attack_limit: self.action.jump_attack_limit,
            jump_attack_count: self.action.jump_attack_count,
            attack_index: self.action.attack_index,
            animation_frame: self
                .resources
                .motions
                .motion_snapshot()
                .map_or(-1, |motion| motion.frame),
            combo_accept_frame,
            attack_buffer: self.attack_buffer,
            next_attack_override: self.next_attack_override,
        }
    }
    /// 本地验证或真实传输层均先取得未发送请求，完成提交后再设置发送标记。
    pub fn pending_request(&self) -> Option<&StateRequest> {
        self.queue.unsent()
    }
}
