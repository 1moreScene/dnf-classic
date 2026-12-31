//! 魔法师冲刺攻击与失衡。
use crate::character::movement_control::RateSource;
use super::{MageState, native::Mage};
use crate::character::{
    action_entry::ActionEntryRequest,
    movement::{MovementAxisParameters, MovementDirection},
    movement_control::MovementAxisControl,
    runtime::CharacterRuntime,
    state::CharacterState,
};
use crate::global::animation::{GetCurrentFrameIndex, GetCustomAni};
use crate::global::object::{GetDirection, GetState};
use crate::global::state::AddSetStatePacketActiveObject;
use anyhow::{Context, Result};
#[allow(non_snake_case)]
impl Mage {
    /// B105 只在攻击方中段消费本次 STUCK，命中声音与跳过失衡均归本次前冲攻击。
    pub(in crate::jobs) fn onAttack_DashAttack(&mut self, r: &mut CharacterRuntime, stuck: bool) {
        if !stuck && GetState(&r.action) == CharacterState::DashAttack {
            r.resources.play("WZ_DASH_HIT");
            self.dash_hit = true;
        }
    }

    /// B130 73B088、73EC24：未命中时冲刺攻击从第三帧摔倒，翻滚结束才请求起身。
    pub(in crate::jobs) fn onProc_DashAttack(&self, r: &mut CharacterRuntime) -> Result<()> {
        if super::battle_mage::teana::active(r) {
            return Ok(());
        }
        let Some(m) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        if GetState(&r.action) == CharacterState::DashAttack && GetCurrentFrameIndex(&m) == 3 {
            if self.dash_hit {
                r.resources.motions.seek_frame(4, r.resources.now_ms)?;
            } else {
                AddSetStatePacketActiveObject(
                    &mut r.queue,
                    CharacterState::for_job(MageState::Tumble),
                    vec![],
                    2,
                    r.controlling,
                );
            }
        } else if GetState(&r.action).job::<MageState>() == Some(MageState::Tumble) && m.finished {
            AddSetStatePacketActiveObject(
                &mut r.queue,
                CharacterState::SittingMotion,
                vec![],
                0,
                r.controlling,
            );
        }
        Ok(())
    }
}

/// 744846：翻滚使用独立的移动参数及主体，保留原方向。
pub(super) fn tumble(r: &mut CharacterRuntime, request: ActionEntryRequest) -> Result<()> {
    let res = &mut r.resources;
    res.play("WZ_DASH_FALL");
    r.character.begin_common_entry(GetState(&r.action), res);
    r.action.begin_common_entry(res);
    let body = GetCustomAni(&res.motions, 0).context("mage tumble missing")?;
    res.motions.setCurrentAnimation(Some(body))?;
    r.movement
        .SetStaticSpeedInfo([RateSource::Movement as i32, RateSource::Movement as i32], [1000; 2], [1.; 2], &mut r.physics, res)?;
    for axis in 0..2 {
        let speed = if axis == 0 { 250 } else { 0 };
        r.movement.SetStaticMoveInfo(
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
        [GetDirection(res), MovementDirection::Stopped],
        false,
        &mut r.physics,
        res,
    )?;
    let state = request.state;
    r.action.finish_common_entry(request, res)?;
    r.character.finish_common_entry(&mut r.action, state, res)
}
