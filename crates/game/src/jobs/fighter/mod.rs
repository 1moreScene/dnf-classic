//! 格斗家的构造参数、职业状态与初始技能。
use crate::global::object::{GetDirection, GetState};
use super::{
    JumpFrames,
    basic::{ActionTable, Launch, initial_job},
};
use crate::character::state::{CharacterState, JobState};
use anyhow::Result;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FighterState {
    Crouch,
    CrouchAttack,
    DamageLowKick,
    TryGrab,
    JumpSuplex,
    JumpSuplexLariat,
    TryLegSuplex,
    LegSuplex,
    Typhoon,
    TyphoonFinish,
    ThrowEnemy,
    HoldUp,
    WildCannonSpike,
    SuplexCyclone,
    PunchAfterReturn,
    ShoulderTackle,
    Suplex,
    MountTry,
    Mount,
    GrabExplosion,
    Stomp,
    DashAfterDash,
    EarthBreak,
    LiftUpper,
    SingleKick,
    DashPunch,
    WhirlwindKick,
    BlockBuster,
    ThrowWeb,
    HiddenSting,
    NenFlower,
    LightningDragon,
    PoisonMist,
    PoisonMistExplosion,
    VenomMine,
    JunkSpin,
    ShoulderCharge,
    ClosePunch,
    LightningDance,
    RandomKick,
    RisingUpper,
    StrongestLowKick,
}
super::basic::job_state!(FighterState,
    PoisonMist, 40, PoisonMistExplosion, 41, VenomMine, 45, JunkSpin, 46,
    BlockBuster, 35, ThrowWeb, 43, HiddenSting, 44,
    Crouch, 19, CrouchAttack, 20, DamageLowKick, 21, TryGrab, 22, Suplex, 23,
    PunchAfterReturn, 52, ShoulderTackle, 33,
    JumpSuplex, 24, JumpSuplexLariat, 25, TryLegSuplex, 36, LegSuplex, 37,
    Typhoon, 38, TyphoonFinish, 39, ThrowEnemy, 50, HoldUp, 57, WildCannonSpike, 58, SuplexCyclone, 59,
    MountTry, 26, Mount, 27, GrabExplosion, 31,
    ClosePunch, 29, LightningDance, 42, ShoulderCharge, 47, RandomKick, 53,
    RisingUpper, 54, StrongestLowKick, 61,
    Stomp, 28, DashAfterDash, 55, EarthBreak, 56, LiftUpper, 30, SingleKick, 48, DashPunch, 51, WhirlwindKick, 34, NenFlower, 49, LightningDragon, 60);
pub(super) const TABLE: ActionTable = ActionTable {
    jump: JumpFrames {
        start: 1,
        fall: 7,
        landing: 13,
    },
    combo: crate::jobs::basic::AttackCancelFrames(&[1, 1, 4]),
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
mod common;
use common::single_kick::SKILL as SINGLE_KICK;
// 6D8B80 的 DCEC58 表中，前踢对应强制技能 47。
initial_job!(CNFighter, FighterState, [12, 21], [6, 24], [13, 25], [9, 27],
    [18, 28], [49, 53], [81, 95],
    [60, 61], [75, 96],
    [3, 48],
    [4, 24], [19, 26], [1, 94],
    [SINGLE_KICK, 47], [86, 92], [80, 93], [58, 59], availability);
/// 6DC730 在站立、奔跑打开强拳和霸体；二者没有强制技能配对，不借普攻取消位开放。
fn availability(state:&crate::character::skill_availability::SkillAvailabilityState,
    access:&mut impl crate::character::skill_availability::SkillAvailabilityAccess)->Result<()> {
    if matches!(state.state,CharacterState::Standing|CharacterState::Running) {
        access.set_optional_skill_enabled(crouch::SKILL, true)?;
        for id in [63,87,89] { access.set_optional_skill_enabled(id,true)?; }
        access.set_optional_skill_enabled(grappler::DEFINITE, true)?;
        access.set_optional_skill_enabled(grappler::strikes::TACKLE, true)?;
        access.set_optional_skill_enabled(brawler_strikes::WEB, true)?;
        access.set_optional_skill_enabled(brawler_venom::MINE, true)?;
        access.set_optional_skill_enabled(brawler_venom::JUNK, true)?;
        for id in brawler::BUFFS {
            access.set_optional_skill_enabled(id, true)?;
        }
        access.set_optional_skill_enabled(14, true)?;
        for id in [68, 71, 82, 83] {
            access.set_optional_skill_enabled(id, true)?;
        }
        // 6DC730 的地面分支，技能是否习得与成长类型仍由公共允许表判断。
        for id in [illusion::SKILL, 69, 15, 42, 36, 30, 31, 40, 16, 79, 67, 90] {
            access.set_optional_skill_enabled(id, true)?;
        }
        access.set_optional_skill_enabled(buff::STRONG_FIST,true)?;
        access.set_optional_skill_enabled(buff::SUPER_ARMOR,true)?;
        access.set_optional_skill_enabled(striker_status::AIM, true)?;
        access.set_optional_skill_enabled(striker_status::SHIFT, true)?;
    }
    if state.state.job::<FighterState>() == Some(FighterState::RandomKick) {
        access.set_optional_skill_enabled(82, true)?;
        access.set_basic_enabled(crate::character::skill_availability::BasicCommand::Skill, true)?;
        access.set_basic_enabled(crate::character::skill_availability::BasicCommand::Attack, true)?;
    }
    if state.state.job::<FighterState>() == Some(FighterState::JunkSpin) {
        access.set_optional_skill_enabled(brawler_venom::JUNK, true)?;
        access.set_basic_enabled(crate::character::skill_availability::BasicCommand::Attack, true)?;
    }
    if state.state.job::<FighterState>() == Some(FighterState::Crouch) {
        access.set_optional_skill_enabled(1, true)?;
        use crate::character::skill_availability::BasicCommand;
        access.set_basic_enabled(BasicCommand::Attack, true)?;
        access.set_basic_enabled(BasicCommand::Jump, true)?;
    }
    // 6DC730 的状态六只在空中阶段打开旋风腿，6DCD54 的三十四、六十均跳转到 6DCCD9 打开跳跃指令。
    if state.state==CharacterState::Jump && state.jump_phase==crate::character::state::JumpPhase::Airborne {
        for id in [62,88] { access.set_optional_skill_enabled(id,true)?; }
        access.set_optional_skill_enabled(58,true)?;
        access.set_optional_skill_enabled(brawler_venom::MIST, true)?;
    }
    if state.state.job::<FighterState>()==Some(FighterState::ThrowEnemy) {
        use crate::character::skill_availability::BasicCommand;
        access.set_optional_skill_enabled(49,true)?;
        access.set_basic_enabled(BasicCommand::Skill,true)?;
        access.set_basic_enabled(BasicCommand::Attack,true)?;
    }
    if matches!(state.state.job::<FighterState>(),Some(FighterState::WhirlwindKick | FighterState::LightningDragon)) {
        access.set_basic_enabled(crate::character::skill_availability::BasicCommand::Jump,true)?;
    }
    Ok(())
}
mod callbacks;
mod actions;
pub(crate) mod brawler_strikes;
pub(crate) mod brawler_venom;
pub(crate) mod brawler;
pub use brawler::DOUBLE_THROW;
pub(super) mod striker;
pub(super) mod striker_status;
pub(super) mod striker_combo;
pub(super) mod strongest;
mod crouch;
pub(crate) mod illusion;
pub(crate) mod nen_aura;
pub(crate) mod nen_flower;
pub(super) mod nen_attack;
pub(crate) mod nen_buff;
pub(super) mod projectiles;
pub(super) mod strikes;
pub(super) mod throw;
pub(crate) mod grappler;
mod whirl;
#[cfg(test)]
mod ai_tests;
#[cfg(test)]
mod common_tests;
#[cfg(test)]
mod weapon_tests;
#[cfg(test)]
mod nen_tests;
#[cfg(test)]
mod status_tests;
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
    directions(r, [GetDirection(&r.resources), MovementDirection::Stopped])?;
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
    match GetState(&r.action) {
        CharacterState::NormalAttack => match r.action.getAttackIndex() {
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

impl crate::jobs::player::PlayerCharacter {
    /// 1Ah 空附加区由当前职业解释，各技能继续检查自身状态。
    pub(in crate::jobs) fn receive_fighter_effect(&mut self, p: dnf_protocol::peer::SkillEffectPacket<0>) -> Result<bool> {
        match i32::from(p.skill) {
            nen_flower::SKILL => Ok(self.receive_nen_blast(p)),
            brawler_venom::MIST => self.receive_poison_mist(p),
            nen_attack::NEN_CANNON => self.receive_nen_effect(p),
            _ => Ok(false),
        }
    }

    /// 速度通知带 WORD。同号的其他职业空载荷不适用。
    pub(in crate::jobs) fn receive_fighter_speed(&mut self, p: dnf_protocol::peer::SkillEffectPacket<2>) -> Result<bool> {
        match i32::from(p.skill) {
            brawler_venom::JUNK => self.receive_junk_speed(p),
            strongest::SKILL => self.receive_strongest_speed(p),
            _ => Ok(false),
        }
    }
}
