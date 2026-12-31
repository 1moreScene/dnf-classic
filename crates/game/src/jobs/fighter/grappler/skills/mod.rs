//! CNFighter 共用抓取参数。对应 6D8E00、6D8EF0 与 5CBAC0，等级始终来自在场角色。
use crate::jobs::constants::fighter as skill_id;
use crate::global::attack::SetCustomDamageType;
use crate::global::motion::GetVelocity;
use crate::global::object::{GetDirection, IsMyControlObject};
use crate::global::skill::{GetIntData, GetLevelData, GetSkill};
use crate::{
    character::{
        movement::MovementAxisParameters, movement_control::MovementAxisControl,
        runtime::CharacterRuntime,
    },
    skill::SkillModifierChain,
};
use anyhow::Result;

pub(super) use crate::jobs::constants::fighter::DEFINITE;
#[path = "../strikes/mod.rs"]
pub(in crate::jobs) mod strikes;

/// 6D8E00 读取当前有效等级，显式区分未习得和脚本中为零的列。
pub(super) fn level(
    r: &CharacterRuntime,
    m: &mut SkillModifierChain,
    id: i32,
    column: i32,
) -> Option<i32> {
    let skill = GetSkill(&r.skills, id).filter(|s| s.level > 0)?;
    Some(GetLevelData(skill, column, skill.level, Some(m)))
}

/// 6D8E00 三个百分比先相加，整数乘除只截断一次。6E5EBB 的波与主体有不同的开关。
pub(super) fn power(
    r: &CharacterRuntime,
    m: &mut SkillModifierChain,
    value: i32,
    area: bool,
    definite: bool,
    back: bool,
) -> i32 {
    let mut percent = 100;
    if area {
        percent += level(r, m, skill_id::SUPLEX_SUB_POWER_UP, 1).unwrap_or(0);
    }
    if definite && r.common_skills.active(DEFINITE) {
        percent += level(r, m, DEFINITE, 1).unwrap_or(0);
    }
    if back {
        percent += level(r, m, skill_id::BACK_SUPLEX, 0).unwrap_or(0);
    }
    value.wrapping_mul(percent) / 100
}

/// 6E5A4B、6E8B51 共用 4BAB70(2) 移动粒子。取角色的状态时钟，受击冻结时不追补。
pub(super) fn trail(
    r: &CharacterRuntime,
    world: &mut crate::passive_object::ObjectWorld,
    last: &mut i32,
    min: f32,
    interval: i32,
    offset: i32,
) {
    let now = crate::character::charge::ChargeTime::elapsed(&r.resources);
    if GetVelocity(&r.physics, 0).abs() < min || now.saturating_sub(*last) < interval {
        return;
    }
    let mut pos = r.position();
    let right = GetDirection(&r.resources) == crate::character::movement::MovementDirection::Right;
    pos[0] += if right { -offset } else { offset };
    let path = r.resources.surface.movement_particle();
    world.outputs.push((
        0,
        pos,
        !right,
        crate::action::Command::Particle(path.into(), [0; 3]),
    ));
    *last = now;
}

/// 6EE347…6EE460 仅从奔跑进入时读取滑行；螺旋彗星落不延长试探。
pub(super) fn slide(
    r: &mut CharacterRuntime,
    m: &mut SkillModifierChain,
    skill: i32,
    duration: &mut i32,
) -> Result<()> {
    let Some(speed) = level(r, m, skill_id::SLIDE_GRAB, 0) else {
        return Ok(());
    };
    if skill != skill_id::SPIRE {
        *duration += GetIntData(&r.skills.skills[&crate::jobs::fighter::SLIDE_GRAB], 0, Some(m));
    }
    let vertical = level(r, m, skill_id::SLIDE_GRAB, 1).unwrap_or_default();
    for (axis, speed) in [speed, vertical].into_iter().enumerate() {
        r.movement.SetStaticMoveInfo(
            axis,
            MovementAxisControl {
                parameters: MovementAxisParameters {
                    straight_speed: speed,
                    diagonal_speed: speed,
                    acceleration: speed
                        .wrapping_mul(-500)
                        .checked_div(*duration)
                        .unwrap_or_default(),
                },
                accept_direction_input: false,
                stop_at_zero_velocity: true,
            },
            &mut r.physics,
        )?;
    }
    if IsMyControlObject(r) {
        crate::jobs::basic::directions(
            r,
            [GetDirection(&r.resources), r.resources.input_directions[1]],
        )?;
    }
    Ok(())
}

/// 6EE5DC 试探时保存暴力抓取有效位。5CBBD0 的 +338 减命中修正，+150 增加回避点数。
pub(super) fn begin_try(r: &mut CharacterRuntime, m: &mut SkillModifierChain) -> Result<bool> {
    let mut stuck = 0.;
    if let Some(accuracy) = level(r, m, skill_id::GRAB_MASTERY, 0) {
        stuck -= accuracy as f32 * 0.1;
        let evasion = level(r, m, skill_id::GRAB_MASTERY, 1).unwrap_or_default() as f32 * 0.1;
        r.skill_effects.grab_evasion = (evasion * 10.) as i32;
    }
    let armor = r.common_skills.active(DEFINITE);
    if armor {
        if let Some(s) = GetSkill(&r.skills, DEFINITE) {
            stuck += GetIntData(s, 0, Some(m)) as f32;
        }
        SetCustomDamageType(&mut r.resources.motions, Some(1), r.resources.now_ms)?;
    }
    r.resources.motions.attack.stuck += stuck;
    Ok(armor)
}

/// 6ED140 的撤销只处理本次试探安装的霸体，装备与持续类附加对象各自结算。
pub(super) fn end_try(r: &mut CharacterRuntime, armor: bool) -> Result<()> {
    r.skill_effects.grab_evasion = 0;
    if armor {
        SetCustomDamageType(&mut r.resources.motions, None, r.resources.now_ms)?;
    }
    Ok(())
}
