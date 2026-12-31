//! 魔法师的构造参数、职业状态与初始技能。
use crate::global::object::GetState;
use crate::character::runtime::CharacterRuntime;
use crate::global::skill::GetSkillLevel;
use super::{
    JumpFrames,
    basic::{ActionTable, initial_job},
};
use crate::character::state::{CharacterState, JobState};
use anyhow::Result;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MageState {
    UpperSwing,
    Tumble,
    Thrust,
    Swing,
    HandStrike,
    PokeThrow,
    RandomPierceStrike,
    ChasersExplosion,
    DragonSpear,
    CasillasSword,
    ChangeBellatrix,
    ReturnBellatrix,
    BellatrixUpper,
    BellatrixSwing,
    BlackMantle,
    TransformFlapper,
    BroomSpin,
    WarpOnDamage,
    AntiGravityStarter,
    MegaDrill,
    FluoreColliderCast,
    FluoreCollider,
    HeatingFurnaceCast,
    HeatingFurnace,
    FusionCraft,
}
impl JobState for MageState {
    /// 原 743170 分派的独立动作，同一状态内再按技能和阶段区分。
    fn from_native(value: i32) -> Option<Self> {
        match value {
            20 => Some(Self::Tumble),
            23 => Some(Self::UpperSwing),
            22 => Some(Self::Thrust),
            24 => Some(Self::Swing),
            25 => Some(Self::HandStrike),
            26 => Some(Self::PokeThrow),
            27 => Some(Self::RandomPierceStrike),
            28 => Some(Self::ChasersExplosion),
            29 => Some(Self::DragonSpear),
            30 => Some(Self::CasillasSword),
            31 => Some(Self::ChangeBellatrix),
            32 => Some(Self::ReturnBellatrix),
            33 => Some(Self::BellatrixUpper),
            34 => Some(Self::BellatrixSwing),
            35 => Some(Self::BlackMantle),
            36 => Some(Self::TransformFlapper),
            37 => Some(Self::BroomSpin),
            21 => Some(Self::WarpOnDamage),
            39 => Some(Self::AntiGravityStarter),
            40 => Some(Self::MegaDrill),
            41 => Some(Self::FluoreColliderCast),
            42 => Some(Self::FluoreCollider),
            43 => Some(Self::HeatingFurnaceCast),
            44 => Some(Self::HeatingFurnace),
            45 => Some(Self::FusionCraft),
            _ => None,
        }
    }
    /// 状态通知保留职业原始状态号。
    fn native_code(self) -> i32 {
        match self {
            Self::Tumble => 20,
            Self::UpperSwing => 23,
            Self::Thrust => 22,
            Self::Swing => 24,
            Self::HandStrike => 25,
            Self::PokeThrow => 26,
            Self::RandomPierceStrike => 27,
            Self::ChasersExplosion => 28,
            Self::DragonSpear => 29,
            Self::CasillasSword => 30,
            Self::ChangeBellatrix => 31,
            Self::ReturnBellatrix => 32,
            Self::BellatrixUpper => 33,
            Self::BellatrixSwing => 34,
            Self::BlackMantle => 35,
            Self::TransformFlapper => 36,
            Self::BroomSpin => 37,
            Self::WarpOnDamage => 21,
            Self::AntiGravityStarter => 39,
            Self::MegaDrill => 40,
            Self::FluoreColliderCast => 41,
            Self::FluoreCollider => 42,
            Self::HeatingFurnaceCast => 43,
            Self::HeatingFurnace => 44,
            Self::FusionCraft => 45,
        }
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
pub(super) const MAGIC_MISSILE: i32 = 11;

/// DDBDB8 以技能号索引，元素点燃和蓄力动画读取同一张表。原组 4 不点亮标记。
fn element_group(skill: i32) -> Option<usize> {
    match skill {
        6 | 15 | 21 | 27 | 42 | 43 | 51 | 57 | 61 | 93 | 101 | 106 => Some(0),
        7 | 16 | 22 | 28 | 52 | 56 | 59 | 62 | 89 | 99 | 104 => Some(1),
        8 | 18 | 23 | 26 | 53 | 58 | 63 | 90 | 92 | 95 | 103 => Some(2),
        9 | 11 | 17 | 24 | 31 | 41 | 54 | 55 | 64 | 98 | 100 | 105 => Some(3),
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
initial_job!(CNMage, MageState, [MAGIC_MISSILE, 32], [14, 33], [65, 70], [4, 71], [13, 72], [92, 94], [95, 96], native::availability);
#[path = "common/upper_swing/mod.rs"]
mod upper_swing;
pub(super) use upper_swing::{UpperSwing, launch, onSetState_UpperSwing, process_ground};
#[path = "common/tumble/mod.rs"]
mod tumble;

/// 原 +670 查询技能 1 的已学等级，普攻和冲刺攻击共用。初始 CHR 未学习。
pub(super) fn finish_attack_enabled(r: &CharacterRuntime) -> bool {
    GetSkillLevel(&r.skills, 1) > 0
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
        (Some(MageState::PokeThrow), &[1, key]) => {
            Some(crate::character::grab::Grab::target_identity(key))
        }
        _ => None,
    }
}

#[cfg(test)]
mod casting_test;
