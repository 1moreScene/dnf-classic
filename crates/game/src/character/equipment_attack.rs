//! 原 4BEBD0 → 46B550 → 463730 的装备攻击资料追加；与角色面板属性分开消费。
use crate::attack::AttackInfo;
use dnf_pvf::equipment::Ability;
use serde::{Deserialize, Serialize};

/// 保留部位及每次单精度相加边界；这是项目类型名，不声称恢复了原 C++ 符号。
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct EquipmentAttackAbility {
    pub slot: u8,
    pub elemental_property: Option<i32>,
    pub stuck: f32,
}

impl EquipmentAttackAbility {
    /// 从已通过作用域校验的本件或套装公共能力创建来源，不读取条件子段。
    pub fn from_ability(slot: u8, ability: &Ability) -> Self {
        Self {
            slot,
            elemental_property: ability.elemental_property,
            stuck: ability.floats.get("[stuck]").copied().unwrap_or_default(),
        }
    }

    /// 463736..463772 仅武器应用元素；463902 的命中修正不受武器部位或应用标志限制。
    pub fn install(&self, attack: &mut AttackInfo) {
        if self.slot == 9
            && attack.weapon_damage_apply
            && let Some(element) = self.elemental_property
            && element != 4
        {
            attack.elemental_properties.insert(element);
        }
        attack.stuck += self.stuck;
    }
}
