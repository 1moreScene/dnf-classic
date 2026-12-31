//! 圣职者的构造参数、职业状态与初始技能。
use crate::jobs::constants::priest as skill_id;
pub(super) use crate::jobs::constants::priest::THROW_WEAPON_SKILL;
pub(super) use crate::jobs::constants::priest::HAMMER_OF_CONTRITION;

use super::{
    JumpFrames,
    basic::{ActionTable, initial_job},
};
use crate::character::state::{CharacterState, JobState};
use anyhow::Result;

super::basic::job_state! {
    pub enum PriestState {
        AntiairUpper = 20,
        Ducking = 21,
        Sway = 22,
        GiantSwing = 23,
        RepeatedSmash = 24,
        Smasher = 25,
        QuakeArea = 26,
        WillDriver = 27,
        DuckingAttack = 28,
        LuckyStraight = 29,
        SecondUpper = 30,
        HolyCounter = 31,
        GorgeousCombination = 32,
        ChoppingHammer = 33,
        HurricaneOfJudgement = 34,
        HomeRun = 35,
        BladeOfPureWhite = 36,
        HurricaneRoll = 37,
        ThrowWeapon = 38,
        DeflectWall = 39,
        SpearOfVictory = 40,
        HammerOfContrition = 41,
        HeavenlyCombination = 42,
        DivineCrush = 43,
        Sidewind = 44,
        MachineGunJab = 45,
        ThrowTalisman = 46,
        Apocalypse = 47,
        GaleSmash = 48,
        AtomicSmash = 49,
        BigBangPunch = 50,
        BlueDragon = 51,
        HealWind = 52,
        CuttingDarkness = 53,
    }
}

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
pub(crate) mod will_driver;
pub(super) mod monk;
pub(super) use crate::jobs::constants::priest::SMASHER;
initial_job!(
    CNPriest, PriestState,
    [skill_id::BLADE_OF_PURE_WHITE, skill_id::CANCEL_BLADE_OF_PURE_WHITE],
    [SMASHER, skill_id::CANCEL_SMASHER],
    [skill_id::STRAIGHT, skill_id::CANCEL_LUCKY_STRAIGHT],
    [skill_id::NIRVANA_KILL, skill_id::CANCEL_ENTERING_NIRVANA],
    [skill_id::HOME_RUN, skill_id::CANCEL_HOME_RUN],
    [skill_id::SMASH, skill_id::CANCEL_REPEATED_SMASH],
    [skill_id::GALE_SMASH, skill_id::CANCEL_GALE_SMASH],
    [skill_id::DUCKING, skill_id::CANCEL_DUCKING],
    [skill_id::SWAY, skill_id::CANCEL_SWAY],
    [skill_id::HURRICANE_ROLL, skill_id::CANCEL_HURRICANE_ROLL],
    [skill_id::GORGEOUS_COMBINATION, skill_id::CANCEL_GORGEOUS_COMBINATION],
    [skill_id::SIDEWIND, skill_id::CANCEL_SIDEWIND],
    [skill_id::MACHINE_GUN_JAB, skill_id::CANCEL_MACHINE_GUN_JAB],
    [skill_id::QUAKE, skill_id::CANCEL_QUAKE_AREA],
    [skill_id::AREA, skill_id::CANCEL_RISING_AREA],
    availability
);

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
        for id in [
            skill_id::ANTIAIR_UPPER,
            skill_id::QUAKE,
            skill_id::HOME_RUN,
            skill_id::GIANT_SWING,
            skill_id::SMASH,
            skill_id::THROW_WEAPON_SKILL,
            skill_id::GALE_SMASH,
            skill_id::ATOMIC,
            skill_id::BLUE,
        ] {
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
