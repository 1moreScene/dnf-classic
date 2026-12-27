//! 女神枪手的构造参数、职业状态与初始技能。
use super::gunner::GunnerState;
use super::{
    JumpFrames,
    basic::{ActionTable, Launch, initial_job},
};
use crate::character::state::CharacterState;
use anyhow::Result;
pub(super) const TABLE: ActionTable = ActionTable {
    jump: JumpFrames {
        start: 1,
        fall: 7,
        landing: 13,
    },
    combo: &[],
    dash: 8,
    death: "R_FG_DIE",
    // 707E9D 起的职业构造字段。
    sounds: crate::character::runtime_resources::CharacterSounds {
        attack: "",
        jump: "FG_JUMP",
        back_step: "FG_BSTEP",
        jump_attack: "",
        dash_attack: "R_FG_SLIDING",
        damage: "R_FG_DMG",
        no_mana: "R_FG_NOMANA",
        cool_time: "R_FG_COOLTIME",
    },
    release: [0, 0],
    forward: [0, 0],
};
super::gunner::gunner_job!(CNAtGunner, super::at_gunner::enable);

/// 7029B3…702A01 空中投掷的允许表还要检查技能 82。剩余次数及库存由投掷入口核对。
fn enable(
    state: &crate::character::skill_availability::SkillAvailabilityState,
    access: &mut impl crate::character::skill_availability::SkillAvailabilityAccess,
) -> Result<()> {
    super::gunner::enable_common(state, access)?;
    if matches!(
        state.state,
        CharacterState::Jump | CharacterState::JumpAttack
    ) && state.jump_phase == crate::character::state::JumpPhase::Airborne
        && access.skill_level(82)? > 0
    {
        access.set_optional_skill_enabled(56, true)?;
    }
    Ok(())
}

/// 原职业入口的技能下标、参数与 CHR 资源索引。
pub(super) fn launch() -> Launch {
    Launch {
        effects: &["character/gunner/effect/animation/ataerialkneekick.ani"],
        ..super::gunner::launch()
    }
}
