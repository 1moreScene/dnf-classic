//! 圣职者的构造参数、职业状态与初始技能。
use super::{
    JumpFrames,
    basic::{ActionTable, initial_job},
};
use crate::character::state::{CharacterState, JobState};
use anyhow::Result;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PriestState {
    BladeOfPureWhite,
    DeflectWall,
    SpearOfVictory,
    HammerOfContrition,
    HealWind,
    GiantSwing,
    RepeatedSmash,
    HomeRun,
    ThrowWeapon,
    ThrowTalisman,
    GaleSmash,
    AtomicSmash,
    BlueDragon,
    CuttingDarkness,
    AntiairUpper,
    Smasher,
    QuakeArea,
    LuckyStraight,
    SecondUpper,
    WillDriver,
    Apocalypse,
    Ducking,
    Sway,
    DuckingAttack,
    HolyCounter,
    GorgeousCombination,
    ChoppingHammer,
    HurricaneOfJudgement,
    HurricaneRoll,
    HeavenlyCombination,
    DivineCrush,
    Sidewind,
    MachineGunJab,
    BigBangPunch,
}
super::basic::job_state!(PriestState,
    BladeOfPureWhite, 36, DeflectWall, 39, SpearOfVictory, 40, HammerOfContrition, 41, HealWind, 52,
    GiantSwing, 23, RepeatedSmash, 24, HomeRun, 35, ThrowWeapon, 38, ThrowTalisman, 46, GaleSmash, 48, AtomicSmash, 49, BlueDragon, 51, CuttingDarkness, 53,
     AntiairUpper, 20, Smasher, 25, QuakeArea, 26, WillDriver, 27, Apocalypse, 47, LuckyStraight, 29, SecondUpper, 30,
    Ducking, 21, Sway, 22, DuckingAttack, 28, HolyCounter, 31, GorgeousCombination, 32, ChoppingHammer, 33, HurricaneOfJudgement, 34, HurricaneRoll, 37, HeavenlyCombination, 42, DivineCrush, 43, Sidewind, 44, MachineGunJab, 45, BigBangPunch, 50);
pub(super) const TABLE: ActionTable = ActionTable {
    jump: JumpFrames {
        start: 1,
        fall: 3,
        landing: 9,
    },
    combo: crate::jobs::basic::AttackCancelFrames(&[1, 3, 6]),
    dash: 6,
    death: "PR_DIE",
    // 75D8B6 起的职业构造字段。
    sounds: crate::character::runtime_resources::CharacterSounds {
        attack: "",
        jump: "PR_JUMP",
        back_step: "PR_BSTEP",
        jump_attack: "",
        dash_attack: "PR_DATK",
        damage: "R_PR_DMG",
        no_mana: "PR_NOMANA",
        cool_time: "PR_COOLTIME",
    },
    // 76C7C7..76C7EC 初始职业的普通攻击续段，首段和反向输入仍由公共入口判定。
    release: [100, -300],
    forward: [200, -300],
};
#[path = "exorcist/mastery/mod.rs"]
pub(crate) mod exorcist_mastery;
pub(crate) mod exorcist;
#[path = "exorcist/magic/mod.rs"]
pub(crate) mod exorcist_magic;
pub(crate) mod crusader;
#[path = "common/physical/mod.rs"]
pub(super) mod physical;
#[path = "common/cast/mod.rs"]
pub(crate) mod cast;
#[path = "crusader/blessing/mod.rs"]
pub(crate) mod blessing;
#[path = "common/evil/mod.rs"]
pub(super) mod evil;
#[path = "common/smasher/mod.rs"]
pub(crate) mod smasher;
#[path = "monk/will_driver/mod.rs"]
pub(super) mod will_driver;
pub(super) mod monk;
pub(super) const SMASHER: i32 = 8;
initial_job!(CNPriest, PriestState, [43, 44], [SMASHER, 9], [61, 62], [38, 94], [41, 72], [49, 71], [85, 95], [2, 59], [3, 60], [4, 46], [31, 32], [77, 79], [78, 80], [11, 12], [99, 102], availability);

/// 公共允许位和强制表更新后，各分支只补充自己负责的技能。
pub(crate) fn availability(
    s: &crate::character::skill_availability::SkillAvailabilityState,
    access: &mut impl crate::character::skill_availability::SkillAvailabilityAccess,
) -> Result<()> {
    cast::availability(s, access)?;
    will_driver::availability(s, access)?;
    crusader::attacks::availability(s, access)?;
    crusader::awakening::availability(s, access)?;
    crusader::availability(s, access)?;
    exorcist::availability(s, access)?;
    monk::availability(s, access)?;
    // 75C3BE 的 +333C 已切至空手。强制被动也不能把依赖手持武器的动作重新打开。
    if s.priest_13 {
        for id in [1, 11, 41, 5, 49, 50, 85, 88, 93] {
            access.set_optional_skill_enabled(id, false)?;
        }
    }
    Ok(())
}

#[path = "common/antiair_upper/mod.rs"]
mod antiair_upper;
pub(super) use antiair_upper::{AntiairUpper, launch, onSetState_AntiairUpper, process_ground};
#[path = "common/attack/mod.rs"]
mod attack;
pub(super) use attack::normal_attack;
mod callbacks;
pub(crate) use callbacks::Actions;
pub(super) use callbacks::{InputFrame, refresh_passive};
