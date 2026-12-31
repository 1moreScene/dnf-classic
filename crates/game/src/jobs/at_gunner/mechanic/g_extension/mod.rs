//! 女机械师 95 G系扩张。6FE040 的改装次数随角色保存，三个形态共用，攻击在实际创建时重取。
use crate::jobs::constants::at_gunner as skill_id;

use crate::global::skill::{GetIntData, GetLevelData, GetSkill};
use crate::{
    numeric::truncate_i32,
    skill::{SkillCollection, SkillValueModifier},
};

/// 704A31 初始化 +3B10。原计数不随 S0 饱和，只有每次读倍率时才限幅。
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct GExtension {
    changes: i32,
}

impl GExtension {
    /// 6FE040 从本职业技能实例读取有效等级。L3 预读下次费用，其它列使用已完成次数。
    fn rate(
        &self,
        skills: &SkillCollection,
        owner: &mut impl SkillValueModifier,
        column: i32,
    ) -> f64 {
        let Some(skill) = GetSkill(skills, skill_id::G_EXTENSION).filter(|s| s.level > 0) else {
            return 1.;
        };
        let changes = self.changes.wrapping_add(i32::from(column == 3));
        let count = changes.min(GetIntData(skill, 0, Some(owner)));
        if count == 0 {
            return 1.;
        }
        // D161C0 为单精度 0.001，6FE0E6、6FE110 加减前不将乘积写回单精度。
        let delta =
            f64::from(GetLevelData(skill, column, skill.level, Some(owner)).wrapping_mul(count))
                * f64::from(0.001_f32);
        if column < 2 { 1. + delta } else { 1. - delta }
    }

    /// 70B8C0、72B3F0 将 80/81 的下次 MP 倍率单精度入表，56328C 继续处理武器和指令。
    fn set_mp(skills: &mut SkillCollection, rate: f32) {
        use crate::jobs::gunner::mechanic::gseries::{RAPTOR, THUNDER};
        for id in [THUNDER, RAPTOR] {
            if let Some(skill) = skills.skills.get_mut(&id) {
                skill.mp_cost_rate = rate.max(0.);
            }
        }
    }

    /// 71890D、71895E、718A3E、718B1E 在施法完成后、控制席分流前调用。同形态再按键不经过此处。
    pub(crate) fn on_cast(
        &mut self,
        skills: &mut SkillCollection,
        owner: &mut impl SkillValueModifier,
        initial: bool,
    ) {
        self.changes = if initial {
            0
        } else {
            self.changes.wrapping_add(1)
        };
        let rate = self.rate(skills, owner, 3) as f32;
        Self::set_mp(skills, rate);
    }

    /// 71ABC5 在三种主对象均注销后调用；初次未改装的 0 不经过原版的正数清理分支。
    pub(crate) fn on_removed(&mut self, skills: &mut SkillCollection) {
        if self.changes > 0 {
            self.changes = -1;
            Self::set_mp(skills, 1.);
        }
    }

    /// 700053、7001D3、7007A2 修正目标形态 S2。由创建方从旧形态的累计时间扣除。
    pub(crate) fn duration(
        &self,
        skills: &SkillCollection,
        owner: &mut impl SkillValueModifier,
        extension_ms: i32,
    ) -> i32 {
        truncate_i32(f64::from(extension_ms) * self.rate(skills, owner, 0))
    }

    /// 6FFE80、7003B7、7009B7 在两个关联技能加成后修正含基础 100 的倍率，先于攻击列相乘。
    pub(crate) fn attack(
        &self,
        skills: &SkillCollection,
        owner: &mut impl SkillValueModifier,
        percent: i32,
    ) -> i32 {
        truncate_i32(f64::from(percent) * self.rate(skills, owner, 1))
    }

    /// 700C60 改装完成时才对 79 S3 生效，不改变初次召唤的技能冷却。
    pub(crate) fn cooldown(
        &self,
        skills: &SkillCollection,
        owner: &mut impl SkillValueModifier,
        interval_ms: i32,
    ) -> i32 {
        truncate_i32(f64::from(interval_ms) * self.rate(skills, owner, 2))
    }

    /// 725AF4 改回 G-1 时以 79 L5 单独扣 MP，此处不经过 80/81 的武器或指令倍率。
    pub(crate) fn return_mp(
        &self,
        skills: &SkillCollection,
        owner: &mut impl SkillValueModifier,
        amount: i32,
    ) -> i32 {
        truncate_i32(f64::from(amount) * self.rate(skills, owner, 3))
    }
}

#[cfg(test)]
#[path = "g_extension_test.rs"]
mod tests;
