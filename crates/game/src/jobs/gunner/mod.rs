//! 男神枪手的构造参数、职业状态与初始技能。
use super::{
    JumpFrames,
    basic::{ActionTable, Launch, initial_job},
};
use crate::character::state::{CharacterState, JobState};
use anyhow::Result;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GunnerState {
    AerialKnee,
    NormalAttackSkill,
    FastKnee,
    Windmill,
    TryTread,
    TreadShoot,
    SubWeapon,
    Robot,
    ReloadGrenade,
    GrenadeAir,
}
super::basic::job_state!(GunnerState, Windmill, 19, AerialKnee, 20, TryTread, 21, TreadShoot, 22,
    FastKnee, 23, SubWeapon, 26, NormalAttackSkill, 28, Robot, 29, ReloadGrenade, 32, GrenadeAir, 42);
pub(super) const LIFT_SHOT: i32 = 47;
pub(super) const HEAD_SHOT: i32 = 5;
pub(super) const FAST_KNEE: i32 = 7;
pub(super) const TABLE: ActionTable = ActionTable {
    jump: JumpFrames {
        start: 1,
        fall: 7,
        landing: 13,
    },
    combo: &[],
    dash: 8,
    death: "R_GN_DIE",
    // 707E9D 起的职业构造字段。
    sounds: crate::character::runtime_resources::CharacterSounds {
        attack: "",
        jump: "GN_JUMP",
        back_step: "GN_BACK_STEP",
        jump_attack: "",
        dash_attack: "R_GN_SLIDING",
        damage: "R_GN_DMG",
        no_mana: "R_GN_NOMANA",
        cool_time: "R_GN_NOMANA",
    },
    release: [0, 0],
    forward: [0, 0],
};
// 6FD550 两个职业共用同一组取消关系。每次向本职业的技能管理器查询实际等级。
macro_rules! gunner_job {
    ($name:ident, $enable:path) => {
        initial_job!(
            $name, GunnerState,
            [super::gunner::LIFT_SHOT, 85],
            [3, 86], [7, 18], [6, 19], [12, 16], [13, 17], [14, 25], [56, 87],
            $enable
        );
    };
}
pub(super) use gunner_job;
gunner_job!(CNGunner, super::gunner::enable_common);
/// 原职业入口的技能下标、参数与 CHR 资源索引。
pub(super) fn launch() -> Launch {
    Launch {
        state: CharacterState::for_job(GunnerState::AerialKnee),
        skill: 4,
        passive: 84,
        arguments: &[4],
        motion: 11,
        attack: 1,
        effects: &["character/gunner/effect/animation/aerialkneekick.ani"],
    }
}
pub(in crate::jobs) mod ammo;
pub(in crate::jobs) mod heavy;
pub(crate) mod ordnance;
pub(in crate::jobs) mod punisher;
mod shooting;
mod slide;
pub(in crate::jobs) mod windmill;
pub(super) use shooting::Gunner;

use super::basic::{LaunchPhase, directions};
use crate::character::{movement::MovementDirection, runtime::CharacterRuntime};

/// 70D975..70DA75 两种性别共用等级列与动作倍率。
pub(super) fn parameters(v: &mut super::basic::LaunchValues<'_>) -> (i32, i32, i32, f32) {
    (v.percent(0), v.damage(3), v.level(2), 1. + v.level(1) as f32 * 0.01)
}
/// 70DB95..70DBD1 只在入口采样一次前方向。
pub(super) fn start(r: &mut CharacterRuntime, female: bool) -> Result<LaunchPhase> {
    // 70DA8A 和 71EB01..71EB3C，播放门先于前移标志检查。
    r.resources.play(if female {
        "R_FG_MROSE"
    } else {
        "R_GN_JACKSPIKE"
    });
    r.resources.sound_at_frame(1, "JACKSPIKE_SWING");
    let forward = r.controlling && r.resources.input_directions[0] == r.resources.facing;
    directions(r, [r.resources.facing, MovementDirection::Stopped])?;
    Ok(if forward {
        LaunchPhase::AerialKnee
    } else {
        LaunchPhase::Complete
    })
}
/// 71EAFB..71EB61 首个攻击帧才执行前移。
pub(super) fn kick(r: &mut CharacterRuntime, frame: i32) -> Result<bool> {
    if frame < 1 {
        return Ok(false);
    }
    super::basic::decelerate(r, 0, 600, -8000)?;
    Ok(true)
}

/// 6FD550 的强制关系由 initial_job 同时更新普通攻击开关和站立允许表。
pub(super) fn enable_common(
    state: &crate::character::skill_availability::SkillAvailabilityState,
    access: &mut impl crate::character::skill_availability::SkillAvailabilityAccess,
) -> Result<()> {
    enable_shooting(state, access)?;
    access.set_optional_skill_enabled(27, matches!(state.state, CharacterState::Standing | CharacterState::Running))?;
    ammo::enable(state, access)
}

/// 72130E..721394 在跳射次数未用完时仍查询攻击键，时间门和实际请求由射击阶段处理。
pub(super) fn enable_shooting(
    state: &crate::character::skill_availability::SkillAvailabilityState,
    access: &mut impl crate::character::skill_availability::SkillAvailabilityAccess,
) -> Result<()> {
    // 7218xx/721942 查询技能七；6FD550 用强制技能十八开放普通攻击取消。
    let enabled = matches!(state.state, CharacterState::Standing | CharacterState::Running)
        || (state.state == CharacterState::NormalAttack
            && state.cancel_requested && access.skill_level(18)? > 0)
        // 702420 的状态十九只查询三重控制等级，不再附加帧数或普通攻击取消门。
        || (state.state.job::<GunnerState>() == Some(GunnerState::Windmill)
            && access.skill_level(32)? > 0);
    access.set_optional_skill_enabled(FAST_KNEE, enabled)?;
    // 721E05 与 6FD550：爆头的普通攻击取消由强制爆头二十四开放。
    let headshot=matches!(state.state,CharacterState::Standing|CharacterState::Running)
        || state.state==CharacterState::NormalAttack && state.cancel_requested && access.skill_level(24)?>0;
    access.set_optional_skill_enabled(HEAD_SHOT,headshot)?;
    let windmill=matches!(state.state,CharacterState::Standing|CharacterState::Running)
        || state.state==CharacterState::NormalAttack && state.cancel_requested && access.skill_level(86)?>0;
    access.set_optional_skill_enabled(3,windmill)?;
    if state.state == CharacterState::JumpAttack
        && state.jump_attack_count < state.jump_attack_limit
    {
        access.set_basic_enabled(
            crate::character::skill_availability::BasicCommand::Attack,
            true,
        )?;
    }
    Ok(())
}
