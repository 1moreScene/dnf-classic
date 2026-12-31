//! 格斗家的构造参数、职业状态与初始技能。
use super::{
    JumpFrames,
    basic::{ActionTable, initial_job},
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
#[path = "nen_master/aura/character/mod.rs"]
mod aura_character;
#[path = "common/contact/mod.rs"]
mod body_contact;
#[path = "common/dash_punch/mod.rs"]
mod dash_punch;
pub(super) mod objects;
pub(super) use common::lift_upper::{LiftUpper, launch, onSetState_LiftUpper};
pub(super) use nen_aura::normal_attack;
use common::single_kick::SKILL as SINGLE_KICK;
// 6D8B80 的 DCEC58 表中，前踢对应强制技能 47。
initial_job!(CNFighter, FighterState, [12, 21], [6, 24], [13, 25], [9, 27],
    [18, 28], [49, 53], [grappler::strikes::NECK, 95],
    [60, 61], [75, 96],
    [3, 48],
    [4, 24], [striker::CLOSE, 26], [1, 94],
    [SINGLE_KICK, 47], [86, 92], [dash_punch::SKILL, 93], [58, 59], availability);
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
#[path = "common/actions/mod.rs"]
mod actions;
#[path = "brawler/strikes/mod.rs"]
pub(crate) mod brawler_strikes;
#[path = "brawler/venom/mod.rs"]
pub(crate) mod brawler_venom;
#[path = "brawler/skills/mod.rs"]
pub(crate) mod brawler;
pub use brawler::DOUBLE_THROW;
#[path = "striker/close_combat/mod.rs"]
pub(super) mod striker;
#[path = "striker/status/mod.rs"]
pub(super) mod striker_status;
#[path = "striker/combo/mod.rs"]
pub(super) mod striker_combo;
#[path = "striker/strongest/mod.rs"]
pub(super) mod strongest;
#[path = "common/crouch/mod.rs"]
mod crouch;
#[path = "nen_master/illusion/mod.rs"]
pub(crate) mod illusion;
#[path = "nen_master/aura/mod.rs"]
pub(crate) mod nen_aura;
#[path = "nen_master/flower/mod.rs"]
pub(crate) mod nen_flower;
#[path = "nen_master/attack/mod.rs"]
pub(super) mod nen_attack;
pub use nen_attack::nen_object;
pub(crate) use nen_attack::dragon_child;
#[path = "nen_master/buff/mod.rs"]
pub(crate) mod nen_buff;
#[path = "common/projectiles/mod.rs"]
pub(super) mod projectiles;
#[path = "common/strikes/mod.rs"]
pub(super) mod strikes;
#[path = "common/throw/mod.rs"]
pub(super) mod throw;
pub use throw::holds::BODY_OBJECT;
#[path = "grappler/skills/mod.rs"]
pub(crate) mod grappler;
#[path = "common/whirl/mod.rs"]
mod whirl;
#[cfg(test)]
#[path = "ai_test.rs"]
mod ai_tests;
#[cfg(test)]
#[path = "common_test.rs"]
mod common_tests;
#[cfg(test)]
#[path = "weapon_test.rs"]
mod weapon_tests;
#[cfg(test)]
#[path = "nen_master/nen_test.rs"]
mod nen_tests;
#[cfg(test)]
#[path = "status_test.rs"]
mod status_tests;
#[path = "common/buff/mod.rs"]
pub(super) mod buff;
pub(super) use actions::Fighter;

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
