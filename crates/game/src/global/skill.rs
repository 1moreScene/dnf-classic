//! 技能表由角色持有。调用方先按编号选实例，再把实际所有者的修正链接到读取操作。
//! 已固定技能的动作和被动对象可以直接借用该实例，避免再次查表。
use crate::skill::{CNRDSkill, SkillCollection, SkillValueModifier};

/// A1096 按技能编号查找角色已有的技能实例。找不到时返回 `None`，不会创建或学习技能。
pub fn GetSkill(skills: &SkillCollection, id: i32) -> Option<&CNRDSkill> {
    skills.skills.get(&id)
}

/// A1049 返回指定技能的当前生效等级，包含装备等来源的等级加成。没有该技能实例时返回 0。
pub fn GetSkillLevel(skills: &SkillCollection, id: i32) -> i32 {
    GetSkill(skills, id).map_or(0, |skill| skill.level)
}

/// A1047 读取技能在指定等级下的参数，可传入角色的属性修正。列号从 0 开始，等级从 1 开始，越界返回 0。
pub fn GetLevelData(
    skill: &CNRDSkill,
    column: i32,
    level: i32,
    owner: Option<&mut dyn SkillValueModifier>,
) -> i32 {
    skill.level_data(column, level, owner)
}

/// A1048 读取技能的静态整数参数。缺列时直接返回 0，列值为 0 时仍可由所有者修正。
pub fn GetIntData(
    skill: &CNRDSkill,
    column: i32,
    owner: Option<&mut dyn SkillValueModifier>,
) -> i32 {
    skill.static_data(column, owner)
}

/// A1201 返回当前技能等级下经角色修正的施法准备时间（毫秒），不含释放动作的时长。
pub fn GetCastTime(skill: &CNRDSkill, owner: &mut impl SkillValueModifier) -> i32 {
    skill.casting_time(owner)
}

/// A1094 返回指定技能参数列对应的固定攻击力，决斗场中包含等级换算。
pub fn GetPower(skill: &CNRDSkill, column: i32, owner: Option<&mut dyn SkillValueModifier>) -> i32 {
    skill.fixed_damage(column, owner)
}

/// A1095 返回指定技能参数列对应的攻击力百分比，不计入固定攻击力专用的等级倍率。
pub fn GetAttackBonusRate(
    skill: &CNRDSkill,
    column: i32,
    owner: Option<&mut dyn SkillValueModifier>,
) -> i32 {
    skill.attack_percent(column, owner)
}

/// A1247 从指定时刻开始计算已学技能的开场冷却。只启动时长大于零的冷却，也会影响关联技能。
pub fn SetStartCoolTime(skills: &mut SkillCollection, now_ms: i32) -> anyhow::Result<()> {
    use crate::skill::CoolTimeRequest;
    for index in skills.skills.keys().copied().collect::<Vec<_>>() {
        let skill = &skills.skills[&index];
        let duration = skill.start_cool_time_ms(-1);
        if skill.level > 0 && duration > 0 {
            skills.start_cool_time(
                index,
                CoolTimeRequest {
                    level: -1,
                    multiplier: 1.,
                    duration_override_ms: Some(duration),
                    now_ms,
                },
                None,
            )?;
        }
    }
    Ok(())
}

/// A1185 返回被动增幅生效后的攻击力百分比加成。传入和返回的加成均不含基础的 100%。
pub fn GetBonusRateWithPassive(bonus: i32, passive: Option<i32>) -> i32 {
    let Some(rate) = passive else { return bonus };
    (rate.wrapping_add(100).wrapping_mul(bonus.wrapping_add(100)) / 100).wrapping_sub(100)
}

/// A1186 返回被动增幅生效后的固定攻击力。未指定增幅时返回原值。
pub fn GetPowerWithPassive(fixed: i32, passive: Option<i32>) -> i32 {
    let Some(rate) = passive else { return fixed };
    fixed.wrapping_add(crate::numeric::truncate_i32(
        f64::from(rate) * f64::from(fixed) * f64::from(0.01_f32),
    ))
}

/// A1333 返回技能在当前模式下的静态整数参数列数。
pub fn GetCustomIntDataSize(skill: &CNRDSkill) -> usize {
    skill.data.static_data.len()
}
