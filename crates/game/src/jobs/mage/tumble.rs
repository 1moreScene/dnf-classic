//! 魔法师冲刺攻击与失衡。
use super::MageState;
use crate::character::{
    action_entry::ActionEntryRequest,
    movement::{MovementAxisParameters, MovementDirection},
    movement_control::MovementAxisControl,
    runtime::CharacterRuntime,
    state::CharacterState,
};
use anyhow::{Context, Result};
/// 73B088、73EC24：未命中时冲刺攻击从第三帧摔倒，翻滚结束才请求起身。
pub fn update_mage(r: &mut CharacterRuntime, hit: bool) -> Result<()> {
    if super::battle_mage::teana::active(r) {return Ok(());}
    let Some(m) = r.resources.motions.motion_snapshot() else {
        return Ok(());
    };
    if r.action.state == CharacterState::DashAttack && m.frame == 3 {
        if hit {
            r.resources.motions.seek_frame(4, r.resources.now_ms)?;
        } else {
            r.queue.request(
                CharacterState::for_job(MageState::Tumble),
                vec![],
                2,
                r.controlling,
                false,
            );
        }
    } else if r.action.state.job::<MageState>() == Some(MageState::Tumble) && m.finished {
        r.queue.request(
            CharacterState::SittingMotion,
            vec![],
            0,
            r.controlling,
            false,
        );
    }
    Ok(())
}
/// 744846：翻滚使用独立的移动参数及主体，保留原方向。
pub fn tumble(r: &mut CharacterRuntime, request: ActionEntryRequest) -> Result<()> {
    let res = &mut r.resources;
    res.play("WZ_DASH_FALL");
    r.character.begin_common_entry(r.action.state, res);
    r.action.begin_common_entry(res);
    let body = res
        .motions
        .body_motion(crate::character::action_entry::ActionMotion::Extra, 0)
        .context("mage tumble missing")?;
    res.motions.select_body(Some(body))?;
    r.movement
        .set_rates([1, 1], [1000; 2], [1.; 2], &mut r.physics, res)?;
    for axis in 0..2 {
        let speed = if axis == 0 { 250 } else { 0 };
        r.movement.set_axis_parameters(
            axis,
            MovementAxisControl {
                parameters: MovementAxisParameters {
                    straight_speed: speed,
                    diagonal_speed: speed,
                    acceleration: if axis == 0 { -480 } else { 0 },
                },
                accept_direction_input: false,
                stop_at_zero_velocity: axis == 0,
            },
            &mut r.physics,
        )?;
    }
    r.movement.set_directions(
        [res.facing, MovementDirection::Stopped],
        false,
        &mut r.physics,
        res,
    )?;
    let state = request.state;
    r.action.finish_common_entry(request, res)?;
    r.character.finish_common_entry(&mut r.action, state, res)
}
