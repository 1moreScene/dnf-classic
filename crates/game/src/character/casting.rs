//! 4E8AED、4ED45F 的普通施法状态。控制端推进阶段，接收端按状态参数选择动作。
use super::{
    action_entry::{ActionEntryEnvironment, ActionEntryRequest, ActionMotion, CommonActionState},
    movement::MovementDirection,
    runtime::CharacterRuntime,
    state::{CastingPhase, CharacterState, PauseKind},
};
use crate::{
    jobs::player::FollowingEffect, numeric::truncate_i32, passive_object::EffectClip,
    random::interpolate_range,
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::Archive;

/// 4BAD3A 的插值上限与 4C2948 的完成阈值。
pub const GAUGE_WIDTH: i32 = 50;
pub const GAUGE_HEIGHT_OFFSET: i32 = 10;

impl CharacterRuntime {
    /// 4BC220、7A6B30、4BAD20。普通施法的进度和准备动作一起开始、一起暂停。
    pub fn casting_gauge_width(&self) -> Option<i32> {
        let duration = match self.action.state {
            CharacterState::Casting => self.casting.as_ref()?.gauge_ms?,
            // 4BC249 对登记为速率换算的动作每次取当前播放倍率。
            CharacterState::Buff => self.common_skills.gauge_ms?.wrapping_mul(1000)
                .checked_div(self.movement.animation_rate)?,
            _ => return None,
        };
        let elapsed = self
            .resources
            .now_ms
            .wrapping_sub(self.resources.state_started_ms);
        Some(truncate_i32(interpolate_range(
            0.,
            GAUGE_WIDTH as f32,
            elapsed,
            duration,
        )))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Casting {
    pub skill: i32,
    /// +2CF8 区分普通施法、投掷和放置，后两者的 +2CFC 是物品编号。
    pub item_style: i32,
    fixed: [i32; 2],
    pub phase: CastingPhase,
    times: [i32; 2],
    rates: [i32; 2],
    gauge_ms: Option<i32>,
}
impl Casting {
    /// 普通施法和增益共用完成动画，增益不依赖投掷动作。
    pub(crate) fn load_gauge(archive: &Archive, r: &mut CharacterRuntime) -> Result<()> {
        if r.resources.end_of_casting.is_none() {
            r.resources.end_of_casting = Some(EffectClip::load(
                archive, "common/etc/animation/endofcasting.ani",
            )?);
        }
        Ok(())
    }
    /// 根据 CHR 的投掷动作编号装载准备和出手，两个动作各自保留装备图层。
    pub fn load(archive: &Archive, r: &mut CharacterRuntime) -> Result<()> {
        Self::load_gauge(archive, r)?;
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
                item_style: 0,
                fixed: [1000; 2],
                phase: CastingPhase::Preparing,
                times: [prepare, release],
                rates: [4, 4],
                gauge_ms: None,
            },
            // 58B66A…58B754 的十项状态向量。4E8BA4 和 4E8BC4 读取两段各自的速度。
            &[0, style @ (1 | 2), item, prepare, release, 0, 0, 0, a, b]
                if prepare >= 0 && release >= 0 && a > 0 && b > 0 =>
            {
                Self {
                    skill: item,
                    item_style: style,
                    phase: CastingPhase::Preparing,
                    times: [prepare, release],
                    rates: [0; 2],
                    fixed: [a, b],
                    gauge_ms: None,
                }
            }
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
        let action = if cast.item_style == 2 {
            ActionMotion::Waiting
        } else {
            [ActionMotion::ThrowPrepare, ActionMotion::ThrowRelease][index]
        };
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
            [cast.fixed[index]; 2],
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
        // 4E8C7C..4E8CC9 在瞬发动作补时之前登记进度，倍率已在上面应用一次。
        cast.gauge_ms = (index == 0 && cast.rates[0] == 4).then_some(cast.times[0]);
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
    /// 4C2948..4C2A33。两端各自消费一次完成效果，等待对端出手通知时也不能重复创建。
    pub(crate) fn update_gauge(
        r: &mut CharacterRuntime,
        following: &mut Vec<FollowingEffect>,
    ) -> Result<()> {
        if r.casting_gauge_width() == Some(GAUGE_WIDTH) {
            let clip = r
                .resources
                .end_of_casting
                .as_ref()
                .context("missing casting effect")?;
            following.push(FollowingEffect {
                variation: [0; 2],
                path: clip.path.into(),
                animation: clip.start(r.resources.now_ms)?,
                mirrored: false,
                offset: [0, 1, r.height + GAUGE_HEIGHT_OFFSET],
            });
            if r.action.state == CharacterState::Buff {
                r.common_skills.gauge_ms = None;
            } else if let Some(cast) = &mut r.casting {
                cast.gauge_ms = None;
            }
        }
        Ok(())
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
