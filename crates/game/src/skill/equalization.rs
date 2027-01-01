//! CNRDSkill 562760。只在原调用方选择伤害参数时换算，普通等级列仍走 562690。
use crate::global::skill::GetLevelData;
use super::{CNRDSkill, SkillValueModifier};
use crate::numeric::truncate_i32;

impl CNRDSkill {
    /// 房间登记与角色升级共用同一份 ETC 和实际角色等级，退出场景时随技能实例释放。
    pub fn register_pvp(
        &mut self,
        level: i32,
        table: &std::sync::Arc<dnf_pvf::parameter::PvpEqualization>,
    ) {
        self.pvp = Some((level, table.clone()));
    }

    /// 44ACB0 的实参为队友时，在释放快照中改用该受体的登记等级，不改施法者实例。
    pub(crate) fn set_receiver_level(&mut self, level: i32) {
        if let Some((registered, _)) = &mut self.pvp { *registered = level; }
    }

    /// 44ABC0、451B60 从该技能持有者的场景登记等级取倍率。未在决斗场时由调用方选择场景值。
    pub(crate) fn registered_rate(&self, category: usize) -> Option<f32> {
        self.pvp.as_ref().map(|(level, table)| table.row(*level)[category])
    }

    /// 5D5BF0、562716…56274D。所有者修正后按实际与登记等级的同一列换算，除法前存一次单精度。
    pub(crate) fn scaled_level_data(
        &self,
        column: i32,
        actual_level: i32,
        category: usize,
        owner: Option<&mut dyn SkillValueModifier>,
    ) -> i32 {
        let value = GetLevelData(self, column, self.level, owner);
        let Some((registered, table)) = &self.pvp else { return value };
        if category == 13 || actual_level == *registered {
            return value;
        }
        Self::scale_between(value, table.row(actual_level)[category], table.row(*registered)[category])
    }

    /// 562731…56274D 两端倍率可属于不同角色。先保存单精度分子，再除以登记倍率。
    pub(crate) fn scale_between(value: i32, actual: f32, registered: f32) -> i32 {
        let scaled = (f64::from(value) * f64::from(actual)) as f32;
        truncate_i32(f64::from(scaled) / f64::from(registered))
    }

    /// 4D9B00 的末参 13，百分比不执行攻击等级倍率之比。
    pub fn attack_percent(&self, column: i32, owner: Option<&mut dyn SkillValueModifier>) -> i32 {
        self.damage_data(column, self.level, false, owner)
    }

    /// 4D9B00 的末参 0，固定伤害先换算至技能成长上限所需等级。
    pub fn fixed_damage(&self, column: i32, owner: Option<&mut dyn SkillValueModifier>) -> i32 {
        self.damage_data(column, self.level, true, owner)
    }

    /// 56450C…56499E 在五组转职上限和五对二次转职上限中取最大值写入 +178。
    fn growth_limit(&self) -> i32 {
        let l = &self.data.learning;
        l.growtype_maximum_level
            .iter()
            .flatten()
            .chain(l.second_growtype_maximum_level.iter().flatten().flatten())
            .copied()
            .max()
            .unwrap_or_default()
    }

    /// 5627B1…562980 以最高可学等级作基准，斜率取未经装备修正的原列，保留两次 449F70。
    pub(crate) fn damage_data(
        &self,
        column: i32,
        rank: i32,
        fixed: bool,
        owner: Option<&mut dyn SkillValueModifier>,
    ) -> i32 {
        let Some((level, table)) = &self.pvp else {
            return GetLevelData(self, column, rank, owner);
        };
        let step = self.data.learning.required_level_range.unwrap_or_default();
        if table.dungeon_revision || self.data.maximum_level <= 1 || step == 0 || *level == -1 {
            return GetLevelData(self, column, rank, owner);
        }
        let start = self.data.learning.required_level.unwrap_or_default();
        let cap = self.growth_limit();
        let reachable = (1 + (level - start) / step).min(cap);
        let top = GetLevelData(self, column, cap, owner) as f32;
        let span = if cap == 1 { 2 } else { cap };
        let delta = GetLevelData(self, column, span, None)
            .wrapping_sub(GetLevelData(self, column, 1, None));
        let slope = f64::from(delta as f32) / f64::from(span - 1);
        let adjusted = (f64::from(top) - f64::from(reachable - rank) * slope) as f32;
        let mut damage = adjusted.round();
        let required = start + (cap - 1) * step;
        if fixed && *level < required {
            damage *= table.row(required)[0];
            damage /= table.row(*level)[0];
        }
        truncate_i32(f64::from((damage * table.skill_damage_rate).round()))
    }
}
