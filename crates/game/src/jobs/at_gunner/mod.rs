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
initial_job!(
    CNAtGunner,
    GunnerState,
    [super::gunner::LIFT_SHOT, 85],
    super::gunner::enable_shooting
);
/// 原职业入口的技能下标、参数与 CHR 资源索引。
pub(super) fn launch() -> Launch {
    Launch {
        effects: &["character/gunner/effect/animation/ataerialkneekick.ani"],
        ..super::gunner::launch()
    }
}
