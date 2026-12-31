//! 原 4CC235..4CC4C2 的等待/步行切换；步行不创建额外角色状态。
use crate::global::motion::GetVelocity;
use crate::global::object::GetState;
use super::{
    action_entry::{ActionMotion, CommonActionState},
    character_entry::{CharacterEntryEnvironment, MovementSurface, ShadowType},
    movement::MovementDirection,
    movement_control::MovementControlState,
    state::{CharacterState, PauseKind},
};
use crate::physics::control::PhysicsControlState;
use anyhow::Result;

pub trait GroundMotionEnvironment: CharacterEntryEnvironment {
    /// 原对象 +11C 当前复合实例，比较资源身份时不能只判断是否非空。
    fn current_compound_motion(&self) -> Option<u32>;
    /// 原 AE4D40，重新定位当前复合实例；不是销毁/重建所有装备层。
    fn reset_compound_motion(&mut self) -> Result<()>;
    /// 原特殊地板全局与场景地形/区域；来源读取仍由当前场景持有。
    fn walking_surface(&mut self) -> Result<MovementSurface>;
    /// 原 +118 的步行声音使用组一，停止和进入不能每帧重复触发。
    fn play_walking_loop(&mut self, resource: &str);
}
/// 4CC1A9/4CC1B6 经 +E8/+EC 调用 4A69C0 和 4A6A10。阈值出自 D23814、D23818。
/// 步行取实际物理速度，未在本机按键的对等对象也走相同的等待与移动分支。
pub fn ground_directions(physics: &PhysicsControlState) -> [MovementDirection; 2] {
    ground_velocity_directions([GetVelocity(physics, 0), GetVelocity(physics, 1)])
}

/// 角色、怪物控制端与 04 接收端使用同一组平面速度阈值，方向不依赖两次绘制之间的位移。
pub(crate) fn ground_velocity_directions([x, y]: [f32; 2]) -> [MovementDirection; 2] {
    use MovementDirection::*;
    let direction = |v: f32, negative, positive| {
        if v > 5.0 {
            positive
        } else if v < -5.0 {
            negative
        } else {
            Stopped
        }
    };
    [
        direction(x, Left, Right),
        direction(y, Up, Down),
    ]
}

impl CommonActionState {
    /// 原完整等待/步行资源分派，与先前采样的两轴方向保持同一帧语义。
    pub fn update_ground_motion(
        &mut self,
        directions: [MovementDirection; 2],
        movement: &mut MovementControlState,
        physics: &mut PhysicsControlState,
        environment: &mut impl GroundMotionEnvironment,
    ) -> Result<()> {
        if GetState(self) != CharacterState::Standing || movement.pause_kind != PauseKind::None {
            return Ok(());
        }
        let stopped = directions == [MovementDirection::Stopped; 2];
        if stopped {
            if !self.waiting {
                self.waiting = true;
                movement.SetStaticSpeedInfo([1, 0], [1000, 1000], [1., 1.], physics, environment)?;
                let compound = environment.compound_motion(ActionMotion::Waiting, 0);
                environment.install_compound_motion(compound)?;
                if environment.has_compound_motion() {
                    environment.reset_compound_motion()?;
                } else if environment.body_motion(ActionMotion::Waiting, 0).is_some() {
                    let body = environment.body_motion(ActionMotion::Waiting, 0);
                    environment.install_body_motion(body)?;
                    environment.reset_body_motion()?;
                }
                environment.stop_sound_group(1);
            }
            return Ok(());
        }
        if !self.waiting {
            return Ok(());
        }
        self.waiting = false;
        movement.SetStaticSpeedInfo([1, 1], [1000, 1000], [1., 1.], physics, environment)?;
        let compound = environment.compound_motion(ActionMotion::Moving, 0);
        if environment.current_compound_motion() != compound
            && (environment
                .compound_motion(ActionMotion::Moving, 0)
                .is_some()
                || environment.body_motion(ActionMotion::Moving, 0).is_some())
        {
            let compound = environment.compound_motion(ActionMotion::Moving, 0);
            environment.install_compound_motion(compound)?;
        }
        if environment.has_compound_motion() {
            environment.reset_compound_motion()?;
            environment.install_body_motion(None)?;
        } else if environment.body_motion(ActionMotion::Moving, 0).is_some()
            && environment.body_motion(ActionMotion::Waiting, 0).is_some()
        {
            let waiting = environment.body_motion(ActionMotion::Waiting, 0);
            if environment.body_motion(ActionMotion::Moving, 0) != waiting {
                let body = environment.body_motion(ActionMotion::Moving, 0);
                environment.install_body_motion(body)?;
                environment.reset_body_motion()?;
            }
        }
        if self.object_flags & 0x111 == 0x111 {
            let surface = environment.walking_surface()?;
            let resource = if surface.shadow_type == ShadowType::Mirror {
                "G_WALK_FLOOR_LOOP"
            } else if surface.map_index == 50019 || matches!(surface.dungeon_index, 40 | 41) {
                "R_WALK_SNOW_LOOP"
            } else if matches!(surface.dungeon_index, 11..=26 | 31..=35 | 50 | 51) {
                "WALK_STONE_LOOP"
            } else {
                "WALK_SOIL_LOOP"
            };
            environment.play_walking_loop(resource);
        }
        Ok(())
    }
}
