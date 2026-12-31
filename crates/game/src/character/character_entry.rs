//! 原 4E88D0 的角色层动作入口；通用碰撞对象入口之前和之后的处理不可省略。
use crate::global::motion::GetVelocity;
use crate::global::object::GetState;
use super::state::{CharacterState, GravityMode, JumpPhase};
use super::{
    action_entry::{ActionEntryEnvironment, ActionEntryRequest, ActionMotion, CommonActionState},
    movement::{MovementAxisParameters, MovementDirection, running_parameters},
    movement_control::{MovementAxisControl, MovementControlState},
};
use crate::numeric::truncate_i32;
use crate::physics::control::PhysicsControlState;
use anyhow::{Result, ensure};
#[cfg(feature = "probe")]
use serde::{Deserialize, Serialize};

/// 原二十字节技能等级调整记录；装备、徽章及动作临时加级共用。
#[derive(Clone, Debug)]
#[cfg_attr(feature = "probe", derive(Deserialize, Serialize))]
pub struct SkillLevelAdjustment {
    pub job: i32,
    pub skill: i32,
    pub amount: i32,
}

impl SkillLevelAdjustment {
    /// 4E2FA0 的公共职业编号，不随可选职业数量改变。
    pub const COMMON_JOB: i32 = crate::jobs::constants::job::COMMON;
}
#[derive(Clone, Debug)]
#[cfg_attr(feature = "probe", derive(Deserialize, Serialize))]
pub struct CharacterActionState {
    pub running_loop_enabled: bool,
    /// 原 +2D80/+2D84：没有水平输入时继续普通攻击的速度和加速度。
    pub attack_release_motion: [i32; 2],
    /// 原 +2D88/+2D8C：水平输入与朝向一致时继续普通攻击的速度和加速度。
    pub attack_forward_motion: [i32; 2],
    pub temporary_skill_levels: Vec<SkillLevelAdjustment>,
}

/// 8EE374 读取 MAP 的 [shadow type]，491379 将其安装到 CNRDMap +210。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "probe", derive(Deserialize, Serialize))]
pub enum ShadowType {
    #[default]
    Normal,
    Mirror,
    MoreDarker,
}

impl ShadowType {
    /// 54A070 在当前场景内替换地图时直接使用 CNRDMap +210。
    pub fn from_map(map: &dnf_pvf::town::Map) -> Self {
        match map.shadow_type.as_deref() {
            Some("[mirror]") => Self::Mirror,
            Some("[more darker]") => Self::MoreDarker,
            _ => Self::Normal,
        }
    }

    /// 93F950 切入场景时仅在画质二保留倒影，另一种阴影不受此开关影响。
    pub fn activate(self, grade: usize) -> Self {
        if self == Self::Mirror && grade != 2 { Self::Normal } else { self }
    }
}

/// 4CC440、4E8F9C 分别读取当前地下城和地图的编号，城镇虚拟角色另走 4B2A10。
#[derive(Clone, Copy, Debug, Default)]
#[cfg_attr(feature = "probe", derive(Deserialize, Serialize))]
pub struct MovementSurface {
    pub dungeon_index: i32,
    pub map_index: i32,
    pub shadow_type: ShadowType,
}

impl MovementSurface {
    /// 4BAB70(2) 按当前地下城选取 108C3F8 表中的移动粒子 13、39、46。
    pub(crate) fn movement_particle(self) -> &'static str {
        let dungeon = u16::try_from(self.dungeon_index).ok();
        if crate::dungeon::water_bubbles(dungeon) {
            "common/commoneffect/particle/waterbubblemove.ptl"
        } else if dungeon == Some(40) {
            "common/commoneffect/particle/snowmove.ptl"
        } else {
            "common/commoneffect/particle/dustmove.ptl"
        }
    }

    /// 4BA8D0 按副本编号写入地形，4BAB70(0/1) 选择落地的大、小粒子。地形值并非副本编号。
    pub(crate) fn landing_particle(self, large: bool) -> &'static str {
        let dungeon = u16::try_from(self.dungeon_index).ok();
        if crate::dungeon::water_bubbles(dungeon) {
            if large {
                "common/commoneffect/particle/waterbubblelarge.ptl"
            } else {
                "common/commoneffect/particle/waterbubblesmall.ptl"
            }
        } else if dungeon == Some(40) {
            if large {
                "common/commoneffect/particle/snowdownlarge.ptl"
            } else {
                "common/commoneffect/particle/snowdownsmall.ptl"
            }
        } else if large {
            "common/commoneffect/particle/dustdownlarge.ptl"
        } else {
            "common/commoneffect/particle/dustdownsmall.ptl"
        }
    }
}

pub trait CharacterEntryEnvironment: ActionEntryEnvironment {
    /// 原全局本地角色比较，不能用控制端标志替代。
    fn is_local_actor(&self) -> bool;
    /// 原 A761A0(0x21,0,1) 后 A76200(500)，由公共界面消费者处理。
    fn notify_running_ended(&mut self);
    /// 读取原当前场景地形和区域；仅启用奔跑循环音时查询。
    fn running_surface(&mut self) -> Result<MovementSurface>;
    /// 原 +118，奔跑循环声音使用组 16、循环和延时参数零。
    fn play_running_loop(&mut self, resource: &str);
    /// 原 +684，播放角色自身声明的冲刺攻击声音。
    fn play_dash_attack_sound(&mut self);
    /// 原 +7A4 的帧编号经当前主体 AD6F00 换算；必须使用当前实际动画速度。
    fn dash_attack_deceleration_time(&mut self) -> Result<i32>;
    /// 原 +600 的场景内静止主体，区别于普通 Waiting 资源查询。
    fn scene_waiting_body_motion(&mut self) -> Option<u32>;
    /// 原场景 +12C 的保护整数；这里只验证一保留普通等待主体，其它值使用场景等待主体。
    fn scene_kind(&mut self) -> i32;
    /// 只执行原 AD9BC0(1)，此分支不调用 AD5C10。
    fn reset_body_motion(&mut self) -> Result<()>;
    /// 原 +680，在角色后处理之后刷新，可能通过所有者回调改变当前状态。
    fn refresh_skill_availability(&mut self, actor: &mut CommonActionState) -> Result<()>;
    /// 原前十九槽 +1D0(8,0,0,0,0,0)，与公共二十三槽状态进入事件不同。
    fn character_state_event(&mut self, slot: usize, actor: &mut CommonActionState);
    /// 原 +678，在清除临时等级调整后重算现有等级与职业修正。
    fn recalculate_skill_levels(&mut self) -> Result<()>;
}
impl CharacterActionState {
    /// 4E88D0、6EDD4E 共用冲刺攻击的声音、攻击资料、主体与按实际帧时长减速的运动。
    pub(crate) fn install_dash_attack(
        movement: &mut MovementControlState,
        physics: &mut PhysicsControlState,
        environment: &mut impl CharacterEntryEnvironment,
    ) -> Result<()> {
        environment.play_dash_attack_sound();
        let attack = environment.attack_info(ActionMotion::DashAttack, 0);
        environment.install_attack_info(attack)?;
        let body = environment.body_motion(ActionMotion::DashAttack, 0);
        environment.install_body_motion(body)?;
        movement.SetStaticSpeedInfo([1, 2], [1000, 1000], [1., 1.], physics, environment)?;
        ensure!(
            environment.has_body_motion(),
            "native dash attack body missing"
        );
        let duration = environment.dash_attack_deceleration_time()?;
        // 原先对物理速度取绝对值再截断，负方向不能产生负的基础速度。
        let speed = truncate_i32(f64::from(GetVelocity(physics, 0)).abs());
        let acceleration = speed
            .wrapping_mul(-1000)
            .checked_div(duration)
            .ok_or_else(|| anyhow::anyhow!("native dash attack division fault"))?;
        movement.SetStaticMoveInfo(
            0,
            MovementAxisControl {
                parameters: MovementAxisParameters {
                    straight_speed: speed,
                    diagonal_speed: speed,
                    acceleration,
                },
                accept_direction_input: false,
                stop_at_zero_velocity: true,
            },
            physics,
        )?;
        movement.SetStaticMoveInfo(
            1,
            MovementAxisControl {
                parameters: MovementAxisParameters {
                    straight_speed: 0,
                    diagonal_speed: 0,
                    acceleration: 0,
                },
                accept_direction_input: false,
                stop_at_zero_velocity: false,
            },
            physics,
        )?;
        let facing = environment.facing();
        movement.set_directions(
            [facing, MovementDirection::Stopped],
            false,
            physics,
            environment,
        )?;
        Ok(())
    }

    /// 原 4E88D0 在公共入口之前停止旧奔跑声音；受击等公共状态也必须经过此处。
    pub(crate) fn begin_common_entry(
        &mut self,
        old_state: CharacterState,
        environment: &mut impl CharacterEntryEnvironment,
    ) {
        if old_state == CharacterState::Running {
            environment.stop_sound_group(16);
            if environment.is_local_actor() {
                environment.notify_running_ended();
            }
        }
    }
    /// 原角色入口的共同收尾：刷新允许状态、发送十九槽事件并清理临时技能等级。
    pub(crate) fn finish_common_entry(
        &mut self,
        actor: &mut CommonActionState,
        requested: CharacterState,
        environment: &mut impl CharacterEntryEnvironment,
    ) -> Result<()> {
        environment.refresh_skill_availability(actor)?;
        if GetState(actor) == requested {
            for slot in 0..19 {
                environment.character_state_event(slot, actor);
            }
        }
        if matches!(
            requested,
            CharacterState::Standing | CharacterState::Damage | CharacterState::Jump
        ) && !self.temporary_skill_levels.is_empty()
        {
            self.temporary_skill_levels = Vec::new();
            environment.recalculate_skill_levels()?;
        }
        Ok(())
    }
    /// 原角色层已接入的动作路径及坐下；步行属于静止状态内切换，不以状态一代替。
    pub fn enter_action(
        &mut self,
        actor: &mut CommonActionState,
        request: ActionEntryRequest,
        movement: &mut MovementControlState,
        physics: &mut PhysicsControlState,
        environment: &mut impl CharacterEntryEnvironment,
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
            ) && matches!(
                actor.state,
                CharacterState::Standing
                    | CharacterState::JobSpecific(_)
                    | CharacterState::Buff
                    | CharacterState::QuickStanding
                    | CharacterState::Casting
                    | CharacterState::Down
                    | CharacterState::Knockback
                    | CharacterState::SittingMotion
                    | CharacterState::PickUp
                    | CharacterState::Damage
                    | CharacterState::Jump
                    | CharacterState::JumpAttack
                    | CharacterState::NormalAttack
                    | CharacterState::Running
                    | CharacterState::DashAttack
            ) || (actor.state == CharacterState::Dead && request.state == CharacterState::Standing),
            "state outside implemented character action entry"
        );
        let old_state = GetState(actor);
        let requested = request.state;
        self.begin_common_entry(old_state, environment);
        if requested == CharacterState::Running {
            if self.running_loop_enabled {
                let surface = environment.running_surface()?;
                let resource = if surface.dungeon_index == 40 || surface.map_index == 50019 {
                    "R_RUN_SNOW_LOOP"
                } else {
                    let weight = environment.weight();
                    if surface.shadow_type != ShadowType::Normal {
                        "G_RUN_FLOOR_LOOP"
                    } else if weight < 60000 {
                        "RUN_STONE_LOOP"
                    } else if weight < 100000 {
                        "RUN_SOIL_LOOP"
                    } else {
                        "RUN_GRASS_LOOP"
                    }
                };
                environment.play_running_loop(resource);
            }
            let modifiers = [environment.axis_modifier(0), environment.axis_modifier(1)];
            let body = environment.body_motion(ActionMotion::Dash, 0);
            environment.install_body_motion(body)?;
            for (axis, parameters) in running_parameters(modifiers)?.into_iter().enumerate() {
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
            movement.SetStaticSpeedInfo([1, 1], [1000, 1000], [1., 1.], physics, environment)?;
            actor.SetZAccel(GravityMode::WeightAdjusted, 0, physics, environment)?;
        }
        if requested == CharacterState::DashAttack {
            Self::install_dash_attack(movement, physics, environment)?;
        }
        let accepted = actor.enter_action(request, movement, physics, environment)?;
        match requested {
            CharacterState::Standing
                if environment.has_scene() && environment.scene_kind() != 1 =>
            {
                let body = environment.scene_waiting_body_motion();
                environment.install_body_motion(body)?;
                environment.reset_body_motion()?;
            }
            CharacterState::Jump
                if actor.jump_phase == JumpPhase::Preparing
                    && old_state == CharacterState::Running =>
            {
                actor.jump_base_speeds = [[286, 238], [136, 114]]
            }
            CharacterState::NormalAttack
                if actor.attack_index >= 1 || old_state == CharacterState::NormalAttack =>
            {
                let [speed, acceleration] = if physics.locally_controlled {
                    let input = environment.input_direction(0);
                    if input == MovementDirection::Stopped {
                        self.attack_release_motion
                    } else if input == environment.facing() {
                        self.attack_forward_motion
                    } else {
                        [0, 0]
                    }
                } else {
                    [0, 0]
                };
                movement.SetStaticMoveInfo(
                    0,
                    MovementAxisControl {
                        parameters: MovementAxisParameters {
                            straight_speed: speed,
                            diagonal_speed: speed,
                            acceleration,
                        },
                        accept_direction_input: false,
                        stop_at_zero_velocity: true,
                    },
                    physics,
                )?;
                movement.SetStaticMoveInfo(
                    1,
                    MovementAxisControl {
                        parameters: MovementAxisParameters {
                            straight_speed: 0,
                            diagonal_speed: 0,
                            acceleration: 0,
                        },
                        accept_direction_input: false,
                        stop_at_zero_velocity: false,
                    },
                    physics,
                )?;
                movement.SetStaticSpeedInfo([2, 2], [1000, 1000], [1., 1.], physics, environment)?;
                let facing = environment.facing();
                movement.set_directions(
                    [facing, MovementDirection::Stopped],
                    false,
                    physics,
                    environment,
                )?;
            }
            _ => {}
        }
        self.finish_common_entry(actor, requested, environment)?;
        Ok(accepted)
    }
}
