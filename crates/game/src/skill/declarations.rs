//! 91D720 按模式安装的学习条件、说明和资源。此处不执行购买或预加载。
use dnf_pvf::{character::TextValue, skill::SkillProperty};
use serde::Serialize;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SkillLearning {
    pub purchase_cost: Vec<i32>,
    pub purchase_gsp: Vec<i32>,
    pub purchase_gold: Vec<i32>,
    pub required_level: Option<i32>,
    pub required_level_range: Option<i32>,
    pub required_guild_level: Option<i32>,
    pub required_guild_level_range: Option<i32>,
    pub pre_required_skill: Vec<[i32; 2]>,
    pub steel_learning_skill: Option<(bool, [i32; 3])>,
    pub growtype_fitness: Option<[i32; 5]>,
    pub growtype_maximum_level: Option<[i32; 5]>,
    pub second_growtype_fitness: Option<[[i32; 2]; 5]>,
    pub second_growtype_maximum_level: Option<[[i32; 2]; 5]>,
    pub skill_fitness_growtype: Vec<i32>,
    pub skill_fitness_second_growtype: Vec<i32>,
}

impl SkillLearning {
    /// 560A90 的有符号除法向零取整。4D001D 写回时只保底一级，不走玩家学习上限。
    pub(crate) fn level_for_apc(&self, character_level: i32) -> Option<i32> {
        let steps = character_level
            .wrapping_sub(self.required_level?)
            .checked_div(self.required_level_range?)?;
        Some(steps.wrapping_add(1).max(1))
    }

    /// 560AE0 先排除五列普通转职上限中有正值的技能，再查五组二次转职上限。
    pub(crate) fn second_type(&self) -> bool {
        !self.growtype_maximum_level.iter().flatten().any(|v| *v > 0)
            && self.second_growtype_maximum_level.iter().flatten().flatten().any(|v| *v > 0)
    }
}

/// 56450C 与 5647BD 复制两张上限表，适用性列不能替代上限。
#[test]
fn ai_second_type() {
    let mut l = SkillLearning { growtype_fitness: Some([1; 5]), ..Default::default() };
    assert!(!l.second_type());
    l.second_growtype_maximum_level = Some([[0,0],[0,0],[0,0],[0,0],[0,1]]);
    assert!(l.second_type());
    l.growtype_maximum_level = Some([-1,0,1,0,0]);
    assert!(!l.second_type());
}

/// 91EE75..91F279 按最后一项扩展短表，保留超出最大等级的原项。
pub(super) fn extend_levels(values: &mut Vec<i32>, maximum: i32) {
    if let Some(&last) = values.last() {
        values.resize(values.len().max(maximum as usize), last);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SkillDescription {
    pub name: Option<TextValue>,
    pub name2: Option<TextValue>,
    pub explain: Option<TextValue>,
    pub basic_explain: Option<TextValue>,
    pub command_key_explain: Option<TextValue>,
    pub basic_properties: Vec<SkillProperty>,
    pub level_properties: Vec<SkillProperty>,
}

impl SkillDescription {
    /// 91D967 与 91E95D 都先从 +278 删除相交的整条记录，再分别追加到 +288、+278。
    pub(super) fn install_property(&mut self, property: &SkillProperty, basic: bool) {
        let [first, last] = property.level_range;
        self.level_properties
            .retain(|old| old.level_range[1] < first || old.level_range[0] > last);
        if basic {
            self.basic_properties.push(property.clone());
        } else {
            self.level_properties.push(property.clone());
        }
    }

    /// 562990、562DC0 在安装后的各自列表中按顺序取首个包含当前等级的区间。
    pub fn property(&self, level: i32, basic: bool) -> Option<&SkillProperty> {
        let properties = if basic {
            &self.basic_properties
        } else {
            &self.level_properties
        };
        properties
            .iter()
            .find(|p| (p.level_range[0]..=p.level_range[1]).contains(&level))
    }
}
