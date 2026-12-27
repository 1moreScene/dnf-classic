//! 魔法师的构造参数、职业状态与初始技能。
use super::{
    JumpFrames,
    basic::{ActionTable, Launch, initial_job},
};
use crate::character::state::{CharacterState, JobState};
use anyhow::Result;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MageState {
    UpperSwing,
    Tumble,
    Thrust,
    RandomPierceStrike,
    BroomSpin,
    WarpOnDamage,
}
impl JobState for MageState {
    /// 原 743170 的两个独立动作。
    fn from_native(value: i32) -> Option<Self> {
        match value {
            20 => Some(Self::Tumble),
            23 => Some(Self::UpperSwing),
            22 => Some(Self::Thrust),
            27 => Some(Self::RandomPierceStrike),
            37 => Some(Self::BroomSpin),
            21 => Some(Self::WarpOnDamage),
            _ => None,
        }
    }
    /// 失衡和天击各自保留原状态号。
    fn native_code(self) -> i32 {
        match self {
            Self::Tumble => 20,
            Self::UpperSwing => 23,
            Self::Thrust => 22,
            Self::RandomPierceStrike => 27,
            Self::BroomSpin => 37,
            Self::WarpOnDamage => 21,
        }
    }
}
pub(super) const TABLE: ActionTable = ActionTable {
    jump: JumpFrames {
        start: 1,
        fall: 8,
        landing: 14,
    },
    combo: &[3, 4],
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
pub(super) mod missile;
pub(super) mod caster;
pub(super) mod powder;
pub(super) mod native;
pub(super) mod spells;
pub(super) mod pierce;
pub(super) mod warp;
#[cfg(test)]
mod tests;
pub(super) const MAGIC_MISSILE: i32 = 11;

/// 4FA610 的魔法师运动物件由同一职业入口复核轨迹和附加参数，角色与 APC 共用。
pub fn moving_spell_object(index: u16) -> bool {
    matches!(index, 23008 | 23010 | 23013 | 23017)
}
initial_job!(CNMage, MageState, [MAGIC_MISSILE, 32], native::availability);
/// 原职业入口的技能下标、参数与 CHR 资源索引。
pub(super) fn launch() -> Launch {
    Launch {
        state: CharacterState::for_job(MageState::UpperSwing),
        skill: 12,
        passive: 34,
        arguments: &[12],
        motion: 2,
        attack: 1,
        effects: &["character/mage/effect/animation/upperswing.ani"],
    }
}
mod tumble;
pub(super) use tumble::{tumble, update_mage};

use super::basic::{LaunchPhase, directions};
use crate::character::{movement::MovementDirection, runtime::CharacterRuntime};

/// 74740C..747556 独立写回击退力，速度列使用千分比。
pub(super) fn parameters(
    v: &mut super::basic::LaunchValues<'_>,
    info: &mut crate::attack::AttackInfo,
) -> (i32, i32, i32, f32) {
    let percent = v.percent(0);
    let fixed = v.damage(4);
    let lift = v.level(2);
    info.push_aside = v.level(3);
    (percent, fixed, lift, 1. + v.level(1) as f32 * 0.001)
}
/// 74755E..7475D1 保存纵轴输入，横轴始终沿角色面向。
pub(super) fn start(r: &mut CharacterRuntime) -> Result<LaunchPhase> {
    r.resources.play("WZ_PRE_HEAVENHIT");
    r.resources.play("HEAVEN_HIT_MOVE");
    r.resources.motions.attack.hit_wav = r.resources.weapon_sound(1);
    if !r.controlling {
        return Ok(LaunchPhase::Complete);
    }
    let vertical = r.resources.input_directions[1];
    super::basic::decelerate(r, 0, 360, -1800)?;
    super::basic::decelerate(r, 1, 300, -1500)?;
    directions(r, [r.resources.facing, vertical])?;
    Ok(LaunchPhase::UpperSwing(vertical))
}
/// 73C534..73C5F1 天击第 1 帧重新设置横向速度并反转初始纵向。
pub(super) fn swing(
    r: &mut CharacterRuntime,
    vertical: MovementDirection,
    frame: i32,
) -> Result<bool> {
    if frame < 1 {
        return Ok(false);
    }
    if r.controlling {
        super::basic::decelerate(r, 0, 500, -1500)?;
        directions(r, [r.resources.facing, vertical.opposite()])?;
    }
    // 72C2B0 初始武器没有粉末附加状态。
    r.resources.play("HEAVEN_HIT");
    r.resources.play("WZ_HEAVEN_HIT");
    Ok(true)
}

/// 原 +670 查询技能 1 的已学等级，普攻和冲刺攻击共用。初始 CHR 未学习。
pub(super) fn finish_attack_enabled(r: &CharacterRuntime) -> bool {
    r.skills.skills.get(&1).is_some_and(|skill| skill.level > 0)
}

/// 7495A8..749622、731547..731585，普通形态按本次状态参数重选位移，避免沿用第二击的参数。
pub(super) fn normal_attack(r: &CharacterRuntime, index: i32) -> ActionTable {
    let mut table = TABLE;
    if finish_attack_enabled(r) {
        table.combo = &[3, 8];
        if index == 1 {
            table.release = [400, -1000];
            table.forward = [500, -1000];
        }
    }
    table
}

/// 74D3A1 的语音在入口播放。73AFC2、73B00D 的两张表分别用于已学和未学技能 1。
pub(super) fn attack_sounds(r: &mut CharacterRuntime) {
    let learned = finish_attack_enabled(r);
    let res = &mut r.resources;
    let frame = match r.action.state {
        CharacterState::NormalAttack => {
            let index = r.action.attack_index;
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
mod warp_tests;
