//! 技能表由角色持有。调用方先按编号选实例，再把实际所有者的修正链接到读取操作。
//! 已固定技能的动作和被动对象可以直接借用该实例，避免再次查表。
use crate::skill::{CNRDSkill, SkillCollection, SkillValueModifier};

/// A1096 只读查询不触发学习、指令登记或冷却初始化。
pub fn GetSkill(skills: &SkillCollection, id: i32) -> Option<&CNRDSkill> {
    skills.skills.get(&id)
}

/// A1049 4DE8E0 空槽为零。学习等级仍由学习、洗点和面板分别读取。
pub fn GetSkillLevel(skills: &SkillCollection, id: i32) -> i32 {
    GetSkill(skills, id).map_or(0, |skill| skill.level)
}

/// A1047 562690 显式等级从一开始，保留原列号、越界处理与修正次序。
pub fn GetLevelData(
    skill: &CNRDSkill,
    column: i32,
    level: i32,
    owner: Option<&mut dyn SkillValueModifier>,
) -> i32 {
    skill.level_data(column, level, owner)
}

/// A1048 562570 缺列不调用修正器，已有零值列仍需调用。
pub fn GetIntData(
    skill: &CNRDSkill,
    column: i32,
    owner: Option<&mut dyn SkillValueModifier>,
) -> i32 {
    skill.static_data(column, owner)
}

/// A1201 562520 只取准备时间，动作速率和释放时间由施法入口另算。
pub fn GetCastTime(skill: &CNRDSkill, owner: &mut impl SkillValueModifier) -> i32 {
    skill.casting_time(owner)
}

/// A1094 562760 固定攻击力沿用登记等级、可学等级和决斗场换算。
pub fn GetPower(skill: &CNRDSkill, column: i32, owner: Option<&mut dyn SkillValueModifier>) -> i32 {
    skill.fixed_damage(column, owner)
}

/// A1095 百分比走 4D9B00 分类 13，不套用固定攻击力的等级倍率。
pub fn GetAttackBonusRate(
    skill: &CNRDSkill,
    column: i32,
    owner: Option<&mut dyn SkillValueModifier>,
) -> i32 {
    skill.attack_percent(column, owner)
}

/// A1247 4E0950 对角色的已学技能启动正值开场冷却，按原编号序保留关联技能覆盖。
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

/// A1185 72DA60 已算出相对倍率和被动增幅后再合成，保留原乘法回绕与整数除法。
pub fn GetBonusRateWithPassive(bonus: i32, passive: Option<i32>) -> i32 {
    let Some(rate) = passive else { return bonus };
    (rate.wrapping_add(100).wrapping_mul(bonus.wrapping_add(100)) / 100).wrapping_sub(100)
}

/// A1186 72D990 固伤只对增量作截断，精度沿用 D15FF4 的单精度常数。
pub fn GetPowerWithPassive(fixed: i32, passive: Option<i32>) -> i32 {
    let Some(rate) = passive else { return fixed };
    fixed.wrapping_add(crate::numeric::truncate_i32(
        f64::from(rate) * f64::from(fixed) * f64::from(0.01_f32),
    ))
}

/// A1333 这里只取 60 实例中已按模式解析的静态整数列数，不执行列值修正。
pub fn GetCustomIntDataSize(skill: &CNRDSkill) -> usize {
    skill.data.static_data.len()
}
