//! 格斗家的构造参数、职业状态与初始技能。
use super::{
    JumpFrames,
    basic::{ActionTable, Launch, initial_job},
};
use crate::character::state::{CharacterState, JobState};
use anyhow::Result;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FighterState {
    LiftUpper,
    SingleKick,
    DashPunch,
    WhirlwindKick,
}
super::basic::job_state!(FighterState, LiftUpper, 30, SingleKick, 48, DashPunch, 51, WhirlwindKick, 34);
pub(super) const TABLE: ActionTable = ActionTable {
    jump: JumpFrames {
        start: 1,
        fall: 7,
        landing: 13,
    },
    combo: &[1, 1, 4],
    dash: 2,
    death: "R_FT_DIE",
    // 6DCFE5 起的职业构造字段。
    sounds: crate::character::runtime_resources::CharacterSounds {
        attack: "",
        jump: "FT_JUMP",
        back_step: "FT_BACKSTEP",
        jump_attack: "R_FT_KICK_JUMP",
        dash_attack: "R_FT_PAM_BREAST",
        damage: "R_FT_DMG",
        no_mana: "FT_NOMANA",
        cool_time: "FT_NOMANA",
    },
    release: [600, -10000],
    forward: [1200, -10000],
};
pub(super) const SINGLE_KICK: i32 = 46;
// 6D8B80 的 DCEC58 表中，前踢对应强制技能 47。
initial_job!(CNFighter, FighterState, [SINGLE_KICK, 47], [80, 93], [58, 59], availability);
/// 6DC730 在站立、奔跑打开强拳和霸体；二者没有强制技能配对，不借普攻取消位开放。
fn availability(state:&crate::character::skill_availability::SkillAvailabilityState,
    access:&mut impl crate::character::skill_availability::SkillAvailabilityAccess)->Result<()> {
    if matches!(state.state,CharacterState::Standing|CharacterState::Running) {
        access.set_optional_skill_enabled(buff::STRONG_FIST,true)?;
        access.set_optional_skill_enabled(buff::SUPER_ARMOR,true)?;
    }
    // 6DC730 的状态六只在空中阶段打开旋风腿，状态三十四单独打开原跳跃指令。
    if state.state==CharacterState::Jump && state.jump_phase==crate::character::state::JumpPhase::Airborne {
        access.set_optional_skill_enabled(58,true)?;
    }
    if state.state.job::<FighterState>()==Some(FighterState::WhirlwindKick) {
        access.set_basic_enabled(crate::character::skill_availability::BasicCommand::Jump,true)?;
    }
    Ok(())
}
mod actions;
mod whirl;
#[cfg(test)]
mod ai_tests;
pub(super) mod buff;
pub(super) use actions::Fighter;

/// 原职业入口的技能下标、参数与 CHR 资源索引。
pub(super) fn launch() -> Launch {
    Launch {
        state: CharacterState::for_job(FighterState::LiftUpper),
        skill: 5,
        passive: 23,
        arguments: &[],
        motion: 2,
        attack: 1,
        effects: &["character/fighter/effect/animation/upper.ani"],
    }
}

use super::basic::{LaunchPhase, directions};
use crate::character::{movement::MovementDirection, runtime::CharacterRuntime};

/// 6F02CB..6F03F6 按等级列装入攻击力、浮空力与速度。
pub(super) fn parameters(v: &mut super::basic::LaunchValues<'_>) -> (i32, i32, i32, f32) {
    (v.percent(1), v.damage(3), v.level(2), 1. + v.level(0) as f32 * 0.01)
}
/// 6F0406 保留面向，蓄势阶段轴参数为零。
pub(super) fn start(r: &mut CharacterRuntime) -> Result<LaunchPhase> {
    directions(r, [r.resources.facing, MovementDirection::Stopped])?;
    r.resources.play("FT_UPPER_READY");
    r.resources.weapon_attack(1, 3);
    Ok(LaunchPhase::LiftUpper)
}
/// 6E833C..6E83B6 的状态时钟到达 200 毫秒才启动前冲，不能每帧重置速度。
pub(super) fn swing(r: &mut CharacterRuntime, elapsed: i32) -> Result<bool> {
    if elapsed < 200 {
        return Ok(false);
    }
    super::basic::decelerate(r, 0, 800, -4000)?;
    r.resources.play("FT_UPPER_SWING");
    r.resources.play("SWING_UPPER");
    Ok(true)
}

/// 6F5E3D..6F5F91、6F640D。跳攻在公共 +508 之后另有两次 +118 调用。
pub(super) fn attack_sounds(r: &mut CharacterRuntime) {
    let res = &mut r.resources;
    match r.action.state {
        CharacterState::NormalAttack => match r.action.attack_index {
            index @ 0..=2 => {
                res.play("R_FT_ATK");
                let slot = usize::from(index != 0);
                res.weapon_attack(slot, slot + 2);
            }
            3 => {
                res.play("R_FT_KICK_AX");
                res.play("KICK_AX");
            }
            _ => {}
        },
        CharacterState::JumpAttack => {
            res.play("JUMP_KICK");
            res.play("R_FT_KICK_JUMP");
        }
        _ => {}
    }
}
