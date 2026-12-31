//! 魔法师的构造参数、职业状态与初始技能。
use crate::jobs::constants::mage::{self as skill_id, ENABLE_FINISH_ATTACK};

use crate::global::object::GetState;
use crate::character::runtime::CharacterRuntime;
use crate::global::skill::GetSkillLevel;
use super::{
    JumpFrames,
    basic::{ActionTable, initial_job},
};
use crate::character::state::{CharacterState, JobState};
use anyhow::Result;

// 743170 仅给已确认的动作分配原始状态号，38 仍为空位。
super::basic::job_state! {
    pub enum MageState {
        Tumble = 20,
        WarpOnDamage = 21,
        Thrust = 22,
        UpperSwing = 23,
        Swing = 24,
        HandStrike = 25,
        PokeThrow = 26,
        RandomPierceStrike = 27,
        ChasersExplosion = 28,
        DragonSpear = 29,
        CasillasSword = 30,
        ChangeBellatrix = 31,
        ReturnBellatrix = 32,
        BellatrixUpper = 33,
        BellatrixSwing = 34,
        BlackMantle = 35,
        TransformFlapper = 36,
        BroomSpin = 37,
        AntiGravityStarter = 39,
        MegaDrill = 40,
        FluoreColliderCast = 41,
        FluoreCollider = 42,
        HeatingFurnaceCast = 43,
        HeatingFurnace = 44,
        FusionCraft = 45,
    }
}

pub(super) const TABLE: ActionTable = ActionTable {
    jump: JumpFrames {
        start: 1,
        fall: 8,
        landing: 14,
    },
    combo: crate::jobs::basic::AttackCancelFrames(&[3, 4]),
    dash: 3,
    death: "WZ_DIE",
    // 735DA3 起的职业构造字段。
    sounds: crate::character::runtime_resources::CharacterSounds {
        attack: "",
        jump: "WZ_JUMP",
        back_step: "WZ_BACKSTEP",
        jump_attack: "WZ_JUMP_ATK",
        dash_attack: "WZ_DASH_ATK",
        damage: "R_WZ_DMG",
        no_mana: "WZ_NOMANA",
        cool_time: "WZ_NOMANA",
    },
    // 7495FD..749622 初始职业的普通攻击续段，首段和反向输入仍由公共入口判定。
    release: [100, -300],
    forward: [200, -300],
};
/// 基础允许表生效后再按当前变身状态覆盖炫纹与变身技能。
pub(super) fn refresh_availability(r: &mut CharacterRuntime) -> Result<()> {
    r.refresh_availability(&CNMage)?;
    battle_mage::teana::refresh_skills(r)
}

mod callbacks;
#[path = "common/missile/mod.rs"]
pub(super) mod missile;
#[path = "elementalist/dark/mod.rs"]
pub(crate) mod dark;
#[path = "elementalist/storm/mod.rs"]
pub(crate) mod storm;
#[path = "elementalist/awakening/mod.rs"]
pub(crate) mod awakening;
#[path = "elementalist/skills/mod.rs"]
pub(in crate::jobs) mod elementalist;
#[cfg(test)]
#[path = "elementalist/elementalist_test.rs"]
mod elementalist_tests;
#[path = "common/buffs/mod.rs"]
pub(crate) mod buffs;
#[path = "summoner/support/mod.rs"]
pub(crate) mod summoner_support;
pub use summoner_support::MarkContact;
#[path = "summoner/skills/mod.rs"]
pub(crate) mod summoner;
#[path = "common/summon/mod.rs"]
mod summon;
#[path = "common/melee/mod.rs"]
pub(crate) mod melee;
pub(crate) mod battle_mage;
pub(crate) mod witch;
#[path = "common/caster/mod.rs"]
pub(super) mod caster;
#[path = "witch/powder/mod.rs"]
pub(super) mod powder;
#[path = "common/native/mod.rs"]
pub(super) mod native;
#[path = "common/spells/mod.rs"]
pub(super) mod spells;
#[path = "battle_mage/pierce/mod.rs"]
pub(super) mod pierce;
#[path = "common/warp/mod.rs"]
pub(super) mod warp;
#[cfg(test)]
#[path = "mage_test.rs"]
mod tests;
pub(super) use crate::jobs::constants::mage::MAGIC_MISSILE;

/// DDBDB8 以技能号索引，元素点燃和蓄力动画读取同一张表。原组 4 不点亮标记。
fn element_group(skill: i32) -> Option<usize> {
    match skill {
        skill_id::CHASER_FIRE
        | skill_id::LAUNCH_JOL
        | skill_id::SUMMON_SPIRIT_FIRE
        | skill_id::HALLOWEEN_BUSTER
        | skill_id::LAUNCH_JOL_ON_JUMP
        | skill_id::PROVOCATION_DOLL
        | skill_id::SACRIFICE_SPIRIT_ATTACK_FIRE
        | skill_id::FLAME_STRIKE
        | skill_id::FIRE_MASTERY
        | skill_id::IMPROVED_SHURURU
        | skill_id::LAVA_POTION
        | skill_id::HEATING_FURNACE => Some(0),
        skill_id::CHASER_WATER
        | skill_id::LAUNCH_FROST_HEAD_SKILL
        | skill_id::SUMMON_SPIRIT_WATER
        | skill_id::DISPEL
        | skill_id::SACRIFICE_SPIRIT_ATTACK_WATER
        | skill_id::WALL_OF_ICE
        | skill_id::ICE_FIELD
        | skill_id::WATER_MASTERY
        | skill_id::CHILLING_POWDER
        | skill_id::ACID_CLOUD_SKILL
        | skill_id::MEGA_DRILL => Some(1),
        skill_id::CHASER_DARK
        | skill_id::LAUNCH_BLACK_CAT_SKILL
        | skill_id::SUMMON_SPIRIT_DARK
        | skill_id::VOID_SKILL
        | skill_id::SACRIFICE_SPIRIT_ATTACK_DARK
        | skill_id::BLACK_HOLE
        | skill_id::DARK_MASTERY
        | skill_id::DEATH_POWDER
        | skill_id::BLACK_MANTLE
        | skill_id::TRANSFORM_FLAPPER
        | skill_id::ANTI_GRAVITY_STARTER => Some(2),
        skill_id::CHASER_LIGHT
        | skill_id::MAGIC_MISSILE
        | skill_id::LAUNCH_FLUORESCENT
        | skill_id::SUMMON_SPIRIT_LIGHT
        | skill_id::SUN_BURST
        | skill_id::MP_REGEN_RATE_UP
        | skill_id::SACRIFICE_SPIRIT_ATTACK_LIGHT
        | skill_id::THUNDER_STRIKE
        | skill_id::LIGHT_MASTERY
        | skill_id::BROOM_SPIN
        | skill_id::ENHANCED_MAGIC_MISSILE
        | skill_id::FLUORE_COLLIDER => Some(3),
        _ => None,
    }
}

/// 4FA610 的魔法师运动物件由同一职业入口复核轨迹和附加参数，角色与 APC 共用。
pub fn moving_spell_object(index: u16) -> bool {
    matches!(
        index,
        spells::LAUNCH_JOL
            | spells::LAUNCH_FROST_HEAD
            | spells::LAUNCH_FLUORESCENT
            | dark::VOID
            | spells::HALLOWEEN_BUSTER
            | spells::PROVOCATION_DOLL_CREATER
            | summoner_support::TARGET_IT_BALL
            | witch::devices::FROST_SPIN
            | summoner_support::NAIAS_WAVE
    ) || awakening::ELEMENTAL_SHOWER.contains(&index)
}
// 72CDA0 按技能逐项查询取消被动，龙牙命中后另有独立的三项开放。
initial_job!(CNMage, MageState,
    [MAGIC_MISSILE, skill_id::CANCEL_MAGIC_MISSILE],
    [skill_id::HAND_STRIKE, skill_id::CANCEL_HAND_STRIKE],
    [skill_id::POKE_THROW, skill_id::CANCEL_POKE_THROW],
    [skill_id::THRUST_SKILL, skill_id::CANCEL_THRUST],
    [skill_id::SWING, skill_id::CANCEL_SWING],
    [skill_id::BLACK_MANTLE, skill_id::CANCEL_BLACK_MANTLE],
    [skill_id::TRANSFORM_FLAPPER, skill_id::CANCEL_TRANSFORM_FLAPPER],
    native::availability
);
#[path = "common/upper_swing/mod.rs"]
mod upper_swing;
pub(super) use upper_swing::{UpperSwing, launch, onSetState_UpperSwing, process_ground};
#[path = "common/tumble/mod.rs"]
mod tumble;

/// 原 +670 查询技能 1 的已学等级，普攻和冲刺攻击共用。初始 CHR 未学习。
pub(super) fn finish_attack_enabled(r: &CharacterRuntime) -> bool {
    GetSkillLevel(&r.skills, ENABLE_FINISH_ATTACK) > 0
}

/// 7495A8..749622、731547..731585，普通形态按本次状态参数重选位移，避免沿用第二击的参数。
pub(super) fn normal_attack(r: &CharacterRuntime, index: i32) -> ActionTable {
    let mut table = TABLE;
    if battle_mage::teana::active(r) {
        table.combo = crate::jobs::basic::AttackCancelFrames(&[4, 4]);
        return table;
    }
    if finish_attack_enabled(r) {
        table.combo = crate::jobs::basic::AttackCancelFrames(&[3, 8]);
        if index == 1 {
            table.release = [400, -1000];
            table.forward = [500, -1000];
        }
    }
    table
}

/// 74D3A1 的语音在入口播放。73AFC2、73B00D 的两张表分别用于已学和未学技能 1。
pub(super) fn attack_sounds(r: &mut CharacterRuntime) {
    if battle_mage::teana::active(r) {return;}
    let learned = finish_attack_enabled(r);
    let res = &mut r.resources;
    let frame = match GetState(&r.action) {
        CharacterState::NormalAttack => {
            let index = r.action.getAttackIndex();
            res.play(if index < 2 {
                "R_WZ_ATK"
            } else {
                "R_WZ_LAST_ATK"
            });
            if learned && index == 1 {
                return;
            }
            let frames = if learned { [4, -1, 3] } else { [2, 2, 3] };
            let Some(&frame) = frames.get(index as usize) else {
                return;
            };
            frame
        }
        CharacterState::JumpAttack | CharacterState::DashAttack => 2,
        _ => return,
    };
    res.motions.attack.hit_wav = res.weapon_sound(1);
    res.sound_at_frame(frame, res.weapon_sound(0));
}

#[cfg(test)]
#[path = "common/warp/warp_test.rs"]
mod warp_tests;

mod objects;
pub(crate) use spells::ICE_WALL;
pub use objects::{stationary_spell_object, can_have_object_parent};
pub(crate) use objects::apc_parent_only;

/// 圆舞棍只有已确认的第二段携带被抓取者组合身份，不借用其它职业同号状态的参数。
pub(super) fn peer_grab_request(action: CharacterState, args: &[i32]) -> Option<[u16; 2]> {
    match (action.job::<MageState>(), args) {
        (Some(MageState::PokeThrow), &[battle_mage::poke::CONFIRM_GRAB, key]) => {
            Some(crate::character::grab::Grab::target_identity(key))
        }
        _ => None,
    }
}

#[cfg(test)]
mod casting_test;
