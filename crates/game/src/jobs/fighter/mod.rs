//! 格斗家的构造参数、职业状态与初始技能。
use crate::jobs::constants::fighter as skill_id;
pub(super) use crate::jobs::constants::fighter::BACK_SUPLEX;
pub(super) use crate::jobs::constants::fighter::SLIDE_GRAB;
pub(super) use crate::jobs::constants::fighter::GRAB_CANNON;

use super::{
    JumpFrames,
    basic::{ActionTable, initial_job},
};
use crate::character::state::{CharacterState, JobState};
use anyhow::Result;

super::basic::job_state! {
    pub enum FighterState {
        Crouch = 19,
        CrouchAttack = 20,
        DamageLowKick = 21,
        TryGrab = 22,
        Suplex = 23,
        JumpSuplex = 24,
        JumpSuplexLariat = 25,
        MountTry = 26,
        Mount = 27,
        Stomp = 28,
        ClosePunch = 29,
        LiftUpper = 30,
        GrabExplosion = 31,
        ShoulderTackle = 33,
        WhirlwindKick = 34,
        BlockBuster = 35,
        TryLegSuplex = 36,
        LegSuplex = 37,
        Typhoon = 38,
        TyphoonFinish = 39,
        PoisonMist = 40,
        PoisonMistExplosion = 41,
        LightningDance = 42,
        ThrowWeb = 43,
        HiddenSting = 44,
        VenomMine = 45,
        JunkSpin = 46,
        ShoulderCharge = 47,
        SingleKick = 48,
        NenFlower = 49,
        ThrowEnemy = 50,
        DashPunch = 51,
        PunchAfterReturn = 52,
        RandomKick = 53,
        RisingUpper = 54,
        DashAfterDash = 55,
        EarthBreak = 56,
        HoldUp = 57,
        WildCannonSpike = 58,
        SuplexCyclone = 59,
        LightningDragon = 60,
        StrongestLowKick = 61,
    }
}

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
initial_job!(
    CNFighter, FighterState,
    [skill_id::ENERGY_BALL_SKILL, skill_id::CANCEL_ENERGY_BALL],
    [skill_id::LOW, skill_id::CANCEL_LOW_KICK],
    [skill_id::THROW_SAND_SKILL, skill_id::CANCEL_THROW_SAND],
    [skill_id::SUPLEX, skill_id::CANCEL_SUPLEX],
    [skill_id::SPIRE, skill_id::CANCEL_JUMP_SUPLEX],
    [skill_id::THROW, skill_id::CANCEL_THROW_ENEMY],
    [grappler::strikes::NECK, skill_id::CANCEL_PUNCH_AFTER_RETURN],
    [skill_id::BLOCK, skill_id::CANCEL_BLOCK_BUSTER],
    [skill_id::STING, skill_id::CANCEL_HIDDEN_STING],
    [skill_id::GRIP, skill_id::CANCEL_GRAB_EXPLOSION],
    [skill_id::CRASH, skill_id::CANCEL_LOW_KICK],
    [striker::CLOSE, skill_id::CANCEL_CLOSE_PUNCH],
    [skill_id::SHOULDER, skill_id::CANCEL_SHOULDER_CHARGE],
    [SINGLE_KICK, skill_id::CANCEL_SINGLE_KICK],
    [skill_id::EARTH, skill_id::CANCEL_EARTH_BREAK],
    [dash_punch::SKILL, skill_id::CANCEL_DASH_PUNCH],
    [skill_id::WHIRLWIND_KICK, skill_id::CANCEL_WHIRLWIND_KICK],
    availability
);
/// 6DC730 在站立、奔跑打开强拳和霸体；二者没有强制技能配对，不借普攻取消位开放。
fn availability(state:&crate::character::skill_availability::SkillAvailabilityState,
    access:&mut impl crate::character::skill_availability::SkillAvailabilityAccess)->Result<()> {
    if matches!(state.state,CharacterState::Standing|CharacterState::Running) {
        access.set_optional_skill_enabled(crouch::SKILL, true)?;
        for id in [skill_id::TYPHOON,skill_id::ELBOW,skill_id::CYCLONE] { access.set_optional_skill_enabled(id,true)?; }
        access.set_optional_skill_enabled(grappler::DEFINITE, true)?;
        access.set_optional_skill_enabled(grappler::strikes::TACKLE, true)?;
        access.set_optional_skill_enabled(brawler_strikes::WEB, true)?;
        access.set_optional_skill_enabled(brawler_venom::MINE, true)?;
        access.set_optional_skill_enabled(brawler_venom::JUNK, true)?;
        for id in brawler::BUFFS {
            access.set_optional_skill_enabled(id, true)?;
        }
        access.set_optional_skill_enabled(skill_id::RIDE, true)?;
        for id in [skill_id::DANCE, skill_id::STRONGEST_LOW_KICK, skill_id::BEAT, skill_id::RISING] {
            access.set_optional_skill_enabled(id, true)?;
        }
        // 6DC730 的地面分支，技能是否习得与成长类型仍由公共允许表判断。
        for id in [
            illusion::SKILL,
            skill_id::EXPLOSION,
            skill_id::SAJAHU,
            skill_id::GUARD,
            skill_id::LIGHT_TOLERANCE_UP,
            skill_id::LIGHT_ENCHANT_WEAPON,
            skill_id::ATTACK_SPEED_UP,
            skill_id::SPIRAL,
            skill_id::KIKOUKEN,
            skill_id::WHITE_TIGER,
            skill_id::NEN_FLOWER,
            skill_id::LIGHTNING_DRAGON,
        ] {
            access.set_optional_skill_enabled(id, true)?;
        }
        access.set_optional_skill_enabled(buff::STRONG_FIST,true)?;
        access.set_optional_skill_enabled(buff::SUPER_ARMOR,true)?;
        access.set_optional_skill_enabled(striker_status::AIM, true)?;
        access.set_optional_skill_enabled(striker_status::SHIFT, true)?;
    }
    if state.state.job::<FighterState>() == Some(FighterState::RandomKick) {
        access.set_optional_skill_enabled(skill_id::BEAT, true)?;
        access.set_basic_enabled(crate::character::skill_availability::BasicCommand::Skill, true)?;
        access.set_basic_enabled(crate::character::skill_availability::BasicCommand::Attack, true)?;
    }
    if state.state.job::<FighterState>() == Some(FighterState::JunkSpin) {
        access.set_optional_skill_enabled(brawler_venom::JUNK, true)?;
        access.set_basic_enabled(crate::character::skill_availability::BasicCommand::Attack, true)?;
    }
    if state.state.job::<FighterState>() == Some(FighterState::Crouch) {
        access.set_optional_skill_enabled(skill_id::SHOULDER, true)?;
        use crate::character::skill_availability::BasicCommand;
        access.set_basic_enabled(BasicCommand::Attack, true)?;
        access.set_basic_enabled(BasicCommand::Jump, true)?;
    }
    // 6DC730 的状态六只在空中阶段打开旋风腿，6DCD54 的三十四、六十均跳转到 6DCCD9 打开跳跃指令。
    if state.state==CharacterState::Jump && state.jump_phase==crate::character::state::JumpPhase::Airborne {
        for id in [skill_id::LEG,skill_id::SPIKE] { access.set_optional_skill_enabled(id,true)?; }
        access.set_optional_skill_enabled(skill_id::WHIRLWIND_KICK,true)?;
        access.set_optional_skill_enabled(brawler_venom::MIST, true)?;
    }
    if state.state.job::<FighterState>()==Some(FighterState::ThrowEnemy) {
        use crate::character::skill_availability::BasicCommand;
        access.set_optional_skill_enabled(skill_id::THROW,true)?;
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
