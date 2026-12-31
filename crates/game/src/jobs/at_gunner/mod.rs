//! 女神枪手的构造参数、职业状态与初始技能。
use crate::jobs::constants::at_gunner as at_skill_id;
use crate::jobs::constants::gunner as skill_id;
#[path = "mechanic/g0/mod.rs"]
pub(crate) mod at_mechanic;
#[path = "mechanic/g_extension/mod.rs"]
pub(crate) mod at_mechanic_gseries;
#[path = "spitfire/emp/mod.rs"]
pub(super) mod at_spitfire;
#[path = "ranger/dual_blade/mod.rs"]
pub(in crate::jobs) mod at_ranger;
#[path = "ranger/veiled_cut/mod.rs"]
pub(in crate::jobs) mod at_ranger_cut;
#[path = "launcher/ancient_trigger/mod.rs"]
pub(in crate::jobs) mod at_launcher;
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
    combo: crate::jobs::basic::AttackCancelFrames(&[]),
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

/// 7029B3…702A4B 空投只查 82 的实际等级，再按本跳余次和各自库存开启。
fn enable(
    state: &crate::character::skill_availability::SkillAvailabilityState,
    access: &mut impl crate::character::skill_availability::SkillAvailabilityAccess,
) -> Result<()> {
    super::gunner::enable_common(state, access)?;
    super::gunner::ranger_hawk::enable(state, access)?;
    if state.state == at_mechanic::state() {
        access.set_basic_enabled(crate::character::skill_availability::BasicCommand::Jump, true)?;
    }
    if matches!(state.state, CharacterState::Standing | CharacterState::Running) {
        access.set_optional_skill_enabled(at_launcher::SKILL, true)?;
        access.set_optional_skill_enabled(at_skill_id::G0, true)?;
        access.set_optional_skill_enabled(at_spitfire::EMP, true)?;
    }
    if matches!(
        state.state,
        CharacterState::Jump | CharacterState::JumpAttack
    ) && state.jump_phase == crate::character::state::JumpPhase::Airborne
        && access.skill_level(skill_id::CHARGING_SUPPLY)? > 0
    {
        for (id, available) in super::gunner::ordnance::GRENADE_SKILLS.into_iter().zip(state.air_grenades) {
            access.set_optional_skill_enabled(id, available)?;
        }
    }
    access.set_optional_skill_enabled(at_skill_id::TWIN_GUN_BLADE, matches!(state.state, CharacterState::Standing | CharacterState::Running))?;
    Ok(())
}

/// 原职业入口的技能下标、参数与 CHR 资源索引。
pub(super) fn launch() -> Launch {
    Launch {
        effects: &["character/gunner/effect/animation/ataerialkneekick.ani"],
        ..super::gunner::launch()
    }
}

#[cfg(test)]
#[path = "spitfire/catalog_test.rs"]
mod at_spitfire_catalog;
