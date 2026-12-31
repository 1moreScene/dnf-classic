//! 71A878 的七个技能同时供 705590 攻击和 705660 技能磨损使用。
use crate::jobs::constants::job;
use crate::jobs::constants::gunner as skill_id;
use crate::global::object::{IsMyControlObject, getJob};
use crate::global::skill::{GetLevelData, GetSkill, GetSkillLevel};
use crate::{
    character::runtime::CharacterRuntime, jobs::player::PlayerCharacter, skill::SkillModifierChain,
};
use dnf_protocol::peer::SkillEffectPacket;

pub(in crate::jobs) use crate::jobs::constants::at_gunner::OVERHEAT;
/// 超温重火器同时修正攻击和武器磨损的七个技能。
const TARGETS: [i32; 7] = [
    skill_id::LASER_RIFLE,
    skill_id::GATLING,
    skill_id::FLAME_THROWER,
    skill_id::FLAME_THROWER_BOOST,
    skill_id::BBQ,
    skill_id::STEYR,
    skill_id::STINGER,
];

/// 4974D0 查 DD4D54 后由 +670 取有效等级，562690 直接取场景等级列，保留装备及附加修正。
fn column(
    r: &CharacterRuntime,
    modifier: &mut SkillModifierChain,
    skill: i32,
    index: i32,
) -> Option<i32> {
    if modifier.job != job::AT_GUNNER || !TARGETS.contains(&skill) {
        return None;
    }
    let passive = GetSkill(&r.skills, OVERHEAT)?;
    // 7055FC、7056A7 两席均取角色 +3D18，技能面板的 +338 只在 71AB36 比较。
    (passive.level > 0 && !r.skill_effects.overheat_sealed)
        .then(|| GetLevelData(passive, index, passive.level, Some(modifier)))
}

/// 70563A…705640 对潜能爆发的单精度结果执行加法，调用者决定何时截断或写回单精度。
pub(super) fn attack_bonus(
    r: &CharacterRuntime,
    modifier: &mut SkillModifierChain,
    skill: i32,
) -> f64 {
    column(r, modifier, skill, 1).map_or(0., |v| f64::from(v) * f64::from(0.01_f32))
}

/// 705660 仅修正使用技能时的武器磨损概率，普通攻击和命中回调不查询这一列。
pub(in crate::jobs) fn wear_percent(
    r: &CharacterRuntime,
    modifier: &mut SkillModifierChain,
    skill: i32,
) -> Option<i32> {
    if !IsMyControlObject(r) || r.hp.dead {
        return None;
    }
    column(r, modifier, skill, 0)
}

impl PlayerCharacter {
    /// 71AB36…71ABC0 仅发变化的绝对封印位。与格林机枪的 1A 分开发送，同帧互不覆盖。
    pub(crate) fn take_overheat_effect(&mut self) -> Option<SkillEffectPacket<1>> {
        let r = &mut self.runtime;
        if !IsMyControlObject(r) || getJob(&self.skill_environment) != job::AT_GUNNER {
            return None;
        }
        let passive = GetSkill(&r.skills, OVERHEAT)?;
        if passive.level <= 0 || passive.sealed == r.skill_effects.overheat_sealed {
            return None;
        }
        // 角色通知与 19、05 共用本机回放顺序，独立场景没有对等身份时也更新角色位。
        r.skill_effects.overheat_sealed = passive.sealed;
        let identity = r.network_identity?;
        Some(SkillEffectPacket {
            identity,
            skill: OVERHEAT as u8,
            data: [u8::from(passive.sealed)],
        })
    }
}

/// 708C71 只更新接收角色的 +3D18，绝不改写本机保存的角色技能指令或再发 1A。
pub(super) fn receive_overheat_effect(
    r: &mut CharacterRuntime,
    packet: SkillEffectPacket<1>,
) -> bool {
    if IsMyControlObject(r)
        || Some(packet.identity) != r.network_identity
        || packet.data[0] > 1
        || GetSkillLevel(&r.skills, OVERHEAT) <= 0
    {
        return false;
    }
    r.skill_effects.overheat_sealed = packet.data[0] != 0;
    true
}

#[cfg(test)]
#[path = "overheat_test.rs"]
mod tests;
