//! 上勾拳沿用职业初始攻击表。前冲由本次动作等待，重入不会复用旧状态的计时。
use crate::jobs::constants::fighter as skill_id;
use crate::{
    character::{
        StateRequestQueue, action_entry::ActionEntryRequest, movement::MovementDirection,
        movement_control::RateSource, runtime::CharacterRuntime, skill_control::PlayerSkillInput,
        state::CharacterState,
    },
    global::object::GetDirection,
    jobs::{
        basic::{self, Launch, LaunchPhase},
        fighter::FighterState,
        player::PlayerEffects,
    },
    skill::SkillModifierChain,
};
use anyhow::Result;

pub(in crate::jobs::fighter) use crate::jobs::constants::fighter::LIFT_UPPER as SKILL;

/// 6D8B80 的强制配对和 6F02CB 的 CHR 动作、ATK 与缓存层共同使用这份定义。
pub(in crate::jobs) fn launch() -> Launch {
    Launch {
        preload: 0..0,
        state: CharacterState::for_job(FighterState::LiftUpper),
        skill: SKILL,
        passive: skill_id::CANCEL_LIFT_UPPER,
        arguments: &[],
        motion: 2,
        attack: 1,
        effects: &["character/fighter/effect/animation/upper.ani"],
    }
}

/// 6E93D9…6E9413 在前踢之前匹配一次，允许位仍由普通强制技能与柔化共同决定。
#[allow(non_snake_case)]
pub(in crate::jobs::fighter) fn checkExecutableSkill_LiftUpper(
    input: &mut impl PlayerSkillInput,
    queue: &mut StateRequestQueue,
) -> Result<bool> {
    let z = launch();
    basic::request_skill(input, queue, z.skill, z.state, z.arguments)
}

/// 6F02CB…6F0406 按等级列装入伤害、浮空与攻速，保持面向和武器声槽。
#[allow(non_snake_case)]
pub(in crate::jobs) fn onSetState_LiftUpper(
    r: &mut CharacterRuntime,
    request: ActionEntryRequest,
    attack: u32,
    modifier: &mut SkillModifierChain,
    effects: &mut PlayerEffects,
) -> Result<LaunchPhase> {
    launch().begin(r, &request, attack, modifier, RateSource::Attack, |v, _| {
        (
            v.percent(1),
            v.damage(3),
            v.level(2),
            1. + v.level(0) as f32 * 0.01,
        )
    })?;
    basic::directions(r, [GetDirection(&r.resources), MovementDirection::Stopped])?;
    r.resources.play("FT_UPPER_READY");
    r.resources.weapon_attack(1, 3);
    basic::finish_motion(r, request)?;
    effects.attach(r, 1., 0)?;
    Ok(LaunchPhase::Fighter(LiftUpper))
}

/// 只在起手到出拳之间存在，已出拳或中断时由同一动作槽清除。
pub(in crate::jobs) struct LiftUpper;

impl LiftUpper {
    /// 6E833C…6E83B6 状态时钟达到 200 毫秒才前冲，停顿由角色时钟统一处理。
    #[allow(non_snake_case)]
    pub(in crate::jobs) fn onProc_LiftUpper(&mut self, r: &mut CharacterRuntime) -> Result<bool> {
        if r.resources.GetStateTimer() < 200 {
            return Ok(false);
        }
        basic::decelerate(r, 0, 800, -4000)?;
        r.resources.play("FT_UPPER_SWING");
        r.resources.play("SWING_UPPER");
        Ok(true)
    }
}
