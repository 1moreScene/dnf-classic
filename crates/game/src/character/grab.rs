//! 抓取关系只保存对等对象身份。场景每帧提供活的角色，避免对象离场后继续持有指针。
use super::{
    action_entry::{ActionEntryEnvironment, ActionEntryRequest, ActionMotion, CommonActionState},
    movement::MovementDirection,
    runtime::CharacterRuntime,
    state::CharacterState,
};
use anyhow::Result;

#[derive(Clone, Copy, Debug)]
pub struct Grab {
    pub target: u32,
    pub origin: [i32; 3],
}
impl Grab {
    /// 4BC280 普通存活角色的受击门。特殊防御和不可受击帧不进入抓取。
    pub fn eligible(target: &CharacterRuntime) -> bool {
        target.hit_enabled
            && !target.hp.dead
            && matches!(target.hit_damage_type(), 0 | 1)
            && !matches!(
                target.action.state,
                CharacterState::Dead | CharacterState::Down
            )
    }
    /// 4CB93A 普通角色以受击主体进入状态九，随抓取方更新坐标。
    pub fn enter(target: &mut CharacterRuntime, request: ActionEntryRequest) -> Result<()> {
        let res = &mut target.resources;
        target
            .character
            .begin_common_entry(target.action.state, res);
        target.action.begin_common_entry(res);
        CommonActionState::zero_axes(&mut target.movement, &mut target.physics)?;
        target
            .movement
            .set_rates([0; 2], [1000; 2], [1.; 2], &mut target.physics, res)?;
        target.movement.set_directions(
            [MovementDirection::Stopped; 2],
            false,
            &mut target.physics,
            res,
        )?;
        res.install_attack_info(None)?;
        let body = res.motions.body_motion(ActionMotion::Damage1, 0);
        res.motions.select_body(body)?;
        target.action.finish_common_entry(request, res)?;
        res.motions.set_paused(true, res.now_ms)?;
        target
            .character
            .finish_common_entry(&mut target.action, CharacterState::Down, res)
    }
    /// 5E2AC0 根据施放者当前朝向镜像水平偏移，受击者背向施放方向。
    pub fn follow(
        owner: &CharacterRuntime,
        target: &mut CharacterRuntime,
        offset: [i32; 3],
    ) -> Result<()> {
        let [x, y, z] = owner.position();
        let [dx, dy, dz] = offset;
        target.resources.facing = owner.resources.facing.opposite();
        for (axis, value) in target.physics.axes.iter_mut().zip([
            if owner.resources.facing == MovementDirection::Right {
                x + dx
            } else {
                x - dx
            },
            y + dy,
            z + dz,
        ]) {
            axis.position = value as f32;
            axis.velocity = 0.;
        }
        target
            .resources
            .motions
            .set_damage_type_override(Some(1), target.resources.now_ms)?;
        Ok(())
    }
    /// 75DC17 先发状态四的冲击参数，正常抛出再经独立命中通知结算。
    pub fn release(
        self,
        map: &crate::world::CNRDMap,
        owner: &CharacterRuntime,
        target: &mut CharacterRuntime,
        push: i32,
        lift: i32,
    ) -> Result<()> {
        target
            .resources
            .motions
            .set_damage_type_override(None, target.resources.now_ms)?;
        if target.action.state == CharacterState::Down && !target.hp.dead {
            let position = map.release_position(
                target.collision_footprint(),
                target.floating_height,
                self.origin,
                200,
            );
            for (axis, value) in target.physics.axes.iter_mut().zip(position) {
                axis.position = value as f32;
            }
            target.queue.request(
                CharacterState::Damage,
                vec![owner.resources.facing.opposite() as i32, 0, 1, push, lift],
                3,
                owner.controlling,
                false,
            );
        }
        Ok(())
    }
}
