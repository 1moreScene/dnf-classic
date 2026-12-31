//! 空斩打。潜龙先在驱魔输入处采样，普通分支沿用本职业末端的虎袭顺序。
use crate::jobs::constants::priest as skill_id;
use super::{PriestState, SMASHER, smasher};
use crate::{
    character::{
        StateRequestQueue, action_entry::ActionEntryRequest, actions::CommonActionControl,
        movement::MovementDirection, movement_control::RateSource, runtime::CharacterRuntime,
        skill_control::PlayerSkillInput, state::CharacterState, weapon::WeaponSubType,
    },
    global::animation::{GetCurrentAnimation, GetFrameStartTime},
    jobs::{
        basic::{self, Launch, LaunchPhase},
        player::PlayerEffects,
    },
    skill::SkillModifierChain,
};
use anyhow::{Context, Result};

pub(in crate::jobs) struct AntiairUpper;

/// 原职业入口的技能下标、参数与 CHR 资源索引。
pub(in crate::jobs) fn launch() -> Launch {
    Launch {
        preload: 0..0,
        state: CharacterState::for_job(PriestState::AntiairUpper),
        skill: skill_id::ANTIAIR_UPPER,
        passive: skill_id::CANCEL_ANTIAIR_UPPER,
        arguments: &[],
        motion: 1,
        attack: 2,
        effects: &[
            "character/priest/effect/animation/antiairupper/front.ani",
            "character/priest/effect/animation/antiairupper/back.ani",
        ],
    }
}

/// 只在原地面命令门通过后尝试本组技能。虎袭的零段保留一个显式参数。
pub(in crate::jobs) fn process_ground(
    control: &CommonActionControl,
    input: &mut impl PlayerSkillInput,
    queue: &mut StateRequestQueue,
) -> Result<bool> {
    if !basic::ground_skill_allowed(control) {
        return Ok(false);
    }
    let z = launch();
    Ok(
        basic::request_skill(input, queue, z.skill, z.state, z.arguments)?
            || basic::request_skill(input, queue, SMASHER, smasher::state(), &[0])?,
    )
}

/// B134 76C858..76CA50。停止两个移动方向，使用未附加技能倍率的攻击速度，预备两条缓存动画。
#[allow(non_snake_case)]
pub(in crate::jobs) fn onSetState_AntiairUpper(
    r: &mut CharacterRuntime,
    request: ActionEntryRequest,
    attack: u32,
    modifier: &mut SkillModifierChain,
) -> Result<LaunchPhase> {
    launch().begin(r, &request, attack, modifier, RateSource::Attack, |v, _| {
        (v.percent(0), v.damage(2), v.level(1), 1.)
    })?;
    basic::directions(r, [MovementDirection::Stopped; 2])?;
    r.resources.motions.attack.hit_wav = r.resources.weapon_sound(1);
    r.resources.play("PR_ANTIAIR");
    r.resources.sound_at_frame(5, "AUPPER_CRASH");
    basic::finish_motion(r, request)?;
    Ok(LaunchPhase::Priest(AntiairUpper))
}

impl AntiairUpper {
    /// B130 7621A1..76225D。以主体第 3 帧的累计时间补偿跨帧时间，缩放取此时的武器。
    #[allow(non_snake_case)]
    pub(in crate::jobs) fn onProc_AntiairUpper(
        &mut self,
        r: &CharacterRuntime,
        effects: &mut PlayerEffects,
        weapon: WeaponSubType,
        frame: i32,
    ) -> Result<bool> {
        let WeaponSubType::Priest(kind) = weapon else {
            anyhow::bail!("invalid antiair upper weapon");
        };
        if frame < 3 {
            return Ok(false);
        }
        let scale = [0.84, 0.74, 0.85, 0.89, 0.86][kind.index()];
        let (_, body) =
            GetCurrentAnimation(&r.resources.motions).context("missing antiair upper")?;
        let elapsed = body
            .frame_start_ms
            .wrapping_add(body.frame_elapsed_ms())
            .wrapping_sub(GetFrameStartTime(body, 3));
        effects.attach(r, scale, elapsed.max(0))?;
        Ok(true)
    }
}
