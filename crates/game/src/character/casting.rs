//! 4E8AED、4ED45F 的普通施法状态。控制端推进阶段，接收端按状态参数选择动作。
use super::{
    action_entry::{ActionEntryEnvironment, ActionEntryRequest, ActionMotion, CommonActionState},
    movement::MovementDirection,
    runtime::CharacterRuntime,
    state::{CastingPhase, CharacterState, PauseKind},
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::Archive;

#[derive(Clone, Copy, Debug)]
pub struct Casting {
    pub skill: i32,
    pub phase: CastingPhase,
    times: [i32; 2],
    rates: [i32; 2],
}
impl Casting {
    /// 根据 CHR 的投掷动作编号装载准备和出手，两个动作各自保留装备图层。
    pub fn load(archive: &Archive, r: &mut CharacterRuntime) -> Result<()> {
        for (action, tag) in [
            (ActionMotion::ThrowPrepare, "[throw motion 1-1]"),
            (ActionMotion::ThrowRelease, "[throw motion 1-2]"),
        ] {
            r.resources
                .motions
                .load_declared(archive, action, 0, tag, None, r.resources.now_ms)?;
        }
        Ok(())
    }
    /// 4E8B1C 起的普通施法参数，时长不在发送端提前按速度换算。
    pub fn arguments(skill: i32, prepare: i32, release: i32, motion: i32) -> [i32; 8] {
        [0, 0, skill, prepare, release, motion, 4, 4]
    }
    /// 完整的首段参数跨阶段保存，后续状态通知只需阶段编号。
    pub fn enter(r: &mut CharacterRuntime, request: ActionEntryRequest) -> Result<Self> {
        let mut cast = match request.arguments.as_slice() {
            &[0, 0, skill, prepare, release, 0, 4, 4] if prepare >= 0 && release >= 0 => Self {
                skill,
                phase: CastingPhase::Preparing,
                times: [prepare, release],
                rates: [4, 4],
            },
            [1] if r.action.state == CharacterState::Casting => {
                let mut cast = r.casting.context("casting without preparation")?;
                ensure!(
                    cast.phase == CastingPhase::Preparing,
                    "duplicate cast release"
                );
                cast.phase = CastingPhase::Casting;
                cast
            }
            _ => anyhow::bail!("unsupported casting parameters"),
        };
        let index = cast.phase.native_code() as usize;
        let action = [ActionMotion::ThrowPrepare, ActionMotion::ThrowRelease][index];
        let res = &mut r.resources;
        let body = res
            .motions
            .body_motion(action, 0)
            .context("throw motion missing")?;
        r.character.begin_common_entry(r.action.state, res);
        r.action.begin_common_entry(res);
        res.install_attack_info(None)?;
        res.motions.select_body(Some(body))?;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        r.action.set_gravity(
            super::state::GravityMode::WeightAdjusted,
            0,
            &mut r.physics,
            res,
        )?;
        r.movement.set_rates(
            [cast.rates[index]; 2],
            [1000; 2],
            [1.; 2],
            &mut r.physics,
            res,
        )?;
        r.movement
            .set_directions([MovementDirection::Stopped; 2], false, &mut r.physics, res)?;
        cast.times[index] = cast.times[index]
            .wrapping_mul(1000)
            .checked_div(r.movement.animation_rate)
            .context("zero casting rate")?;
        r.action.finish_common_entry(request, res)?;
        if index == 0 && cast.times[0] == 0 {
            let (_, ani) = res.motions.current().context("empty casting motion")?;
            res.motions
                .seek_frame(ani.clip.frames.len() as i32 - 1, res.now_ms)?;
            cast.times[0] = 70;
        }
        r.character
            .finish_common_entry(&mut r.action, CharacterState::Casting, res)?;
        r.casting = Some(cast);
        Ok(cast)
    }
    /// 4EA690 只向公共状态队列请求下一段，不在输入端生成攻击对象。
    pub fn update(r: &mut CharacterRuntime) {
        let Some(cast) = r.casting else { return };
        if !r.controlling
            || r.movement.pause_kind == PauseKind::Full
            || r.action.state != CharacterState::Casting
        {
            return;
        }
        let elapsed = r
            .resources
            .now_ms
            .wrapping_sub(r.resources.state_started_ms);
        if elapsed >= cast.times[cast.phase.native_code() as usize] {
            let (state, args) = if cast.phase == CastingPhase::Preparing {
                (CharacterState::Casting, vec![1])
            } else {
                (CharacterState::Standing, vec![])
            };
            r.queue.request(state, args, 0, true, false);
        }
    }
}
