//! 圣职者的构造参数、职业状态与初始技能。
use crate::global::animation::{GetCurrentAnimation, GetFrameStartTime};
use crate::global::object::GetState;
use super::{
    JumpFrames,
    basic::{ActionTable, Launch, initial_job},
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
pub(crate) mod exorcist_mastery;
pub(crate) mod exorcist;
pub(crate) mod exorcist_magic;
pub(crate) mod crusader;
pub(super) mod physical;
pub(crate) mod cast;
pub(crate) mod blessing;
pub(super) mod evil;
pub(crate) mod smasher;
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

/// 原职业入口的技能下标、参数与 CHR 资源索引。
pub(super) fn launch() -> Launch {
    Launch {
        state: CharacterState::for_job(PriestState::AntiairUpper),
        skill: 1,
        passive: 6,
        arguments: &[],
        motion: 1,
        attack: 2,
        effects: &[
            "character/priest/effect/animation/antiairupper/front.ani",
            "character/priest/effect/animation/antiairupper/back.ani",
        ],
    }
}

use super::basic::{LaunchPhase, directions};
use crate::character::{movement::MovementDirection, runtime::CharacterRuntime};

/// 76C87C..76C935 空斩打使用原攻击速度。
pub(super) fn parameters(v: &mut super::basic::LaunchValues<'_>) -> (i32, i32, i32, f32) {
    (v.percent(0), v.damage(2), v.level(1), 1.)
}
/// 76C858..76CA50 入口停止移动，只预备两条缓存动画。
pub(super) fn start(r: &mut CharacterRuntime) -> Result<LaunchPhase> {
    directions(r, [MovementDirection::Stopped; 2])?;
    r.resources.motions.attack.hit_wav = r.resources.weapon_sound(1);
    r.resources.play("PR_ANTIAIR");
    r.resources.sound_at_frame(5, "AUPPER_CRASH");
    Ok(LaunchPhase::AntiairUpper)
}
/// 7621A1..76225D 以主体第 3 帧的累计时间定位两条特效，补偿跨帧时间。
pub(super) fn swing(
    r: &CharacterRuntime,
    effects: &mut super::player::PlayerEffects,
    weapon: crate::character::weapon::PriestWeapon,
    frame: i32,
) -> Result<bool> {
    use anyhow::Context;
    if frame < 3 {
        return Ok(false);
    }
    let scale = [0.84, 0.74, 0.85, 0.89, 0.86][weapon.index()];
    let (_, body) = GetCurrentAnimation(&r.resources.motions).context("missing antiair upper")?;
    let elapsed = body
        .frame_start_ms
        .wrapping_add(body.frame_elapsed_ms())
        .wrapping_sub(GetFrameStartTime(body, 3));
    effects.attach(r, scale, elapsed.max(0))?;
    Ok(true)
}

/// 774D48..774EED 的初始 +3350=0 分支。末击首帧的 PR_4ATK0 由主体 ANI 提交。
pub(super) fn attack_sounds(r: &mut CharacterRuntime) {
    let res = &mut r.resources;
    match GetState(&r.action) {
        CharacterState::NormalAttack => match r.action.getAttackIndex() {
            0 => {
                res.play("R_PR_ATK_01");
                res.play("R_PUNCH12");
            }
            1 => {
                res.play("R_PR_ATK_02");
                res.play("PUNCH3");
            }
            2 => {
                res.play("PR_3ATK");
                res.play("DUPPER");
            }
            3 => {
                res.motions.attack.hit_wav = res.weapon_sound(1);
                res.sound_at_frame(3, res.weapon_sound(0));
                res.sound_at_frame(4, "AUPPER_CRASH");
            }
            _ => {}
        },
        CharacterState::JumpAttack => {
            res.play("PR_JATK_01");
            res.motions.attack.hit_wav = res.weapon_sound(1);
            res.sound_at_frame(3, res.weapon_sound(0));
        }
        CharacterState::DashAttack => res.sound_at_frame(5, "SUPPER_01"),
        _ => {}
    }
}
