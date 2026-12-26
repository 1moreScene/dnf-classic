//! 原 4BEBD0 → 46B550 → 463730 的装备攻击资料追加；与角色面板属性分开消费。
use crate::attack::AttackInfo;
use dnf_pvf::equipment::Ability;
use serde::{Deserialize, Serialize};

/// 原 D201EC 的 CNEnchantWeapon。装备分支使用模式 2，寿命和延迟都从挂接时起算。
#[derive(Debug, Clone, Copy)]
pub struct CNEnchantWeapon {
    /// 83A504 的法术来源允许驱散。46EA0A 的装备来源不参与。
    pub(crate) dispel_order: Option<u64>,
    element: i32,
    start: i32,
    duration: i32,
    delay: i32,
    category: i32,
    damage_bonus: i32,
}

impl CNEnchantWeapon {
    /// 4773C0 → 5B7CD8 的模式 0。等级和状态表上限都从一基转换到零基。
    pub(crate) fn spell(element: i32, level: i32, max_level: i32, now: i32, random: u32) -> Self {
        Self {
            element,
            dispel_order: Some(crate::character::appendage_order()),
            category: 0,
            start: now,
            duration: 10_000,
            delay: (random % 100) as i32,
            damage_bonus: crate::numeric::truncate_i32(crate::random::interpolate_range(
                2., 200., level - 1, max_level - 1,
            )),
        }
    }

    /// 578EA0 的到期检查也用于仍处在启动延迟中的对象。
    pub(crate) fn expired(&self, now: i32) -> bool {
        now.wrapping_sub(self.start) >= self.duration
    }

    /// 578EA0 在到达持续时间的那一帧撤销，5B84F0 仅在严格越过延迟后开放效果。
    pub fn active(&self, now: i32) -> bool {
        let elapsed = now.wrapping_sub(self.start);
        elapsed > self.delay && elapsed < self.duration
    }

    /// 4C5BD0 → 5B7D80 在所有常驻装备之后插入元素。模式 2 的 +84 加值为零。
    pub fn install(&self, attack: &mut AttackInfo, now: i32) {
        if attack.weapon_damage_apply && self.active(now) {
            attack.elemental_properties.insert(self.element);
            attack.damage_bonus = attack.damage_bonus.wrapping_add(self.damage_bonus);
        }
    }

    /// 5B78C0 按火、水、暗、光选择 AD7F30 的图形效果和单色值，透明度取对象时钟。
    pub fn color(&self, now: i32) -> Option<(i16, [u8; 4])> {
        if !self.active(now) {
            return None;
        }
        let phase = now.wrapping_sub(self.start) % 500;
        let alpha = crate::numeric::truncate_i32(crate::random::interpolate_range(
            100.,
            220.,
            phase.min(500 - phase),
            250,
        )) as u8;
        Some(match self.element {
            0 => (2, [255, 0, 0, alpha]),
            1 => (2, [0, 0, 255, alpha]),
            2 => (3, [255, 255, 255, alpha]),
            3 => (2, [255, 255, 255, alpha]),
            _ => return None,
        })
    }
}

impl super::runtime::CharacterRuntime {
    /// 46E979 → 4773C0 → 5B7BC0。每个有效效果独立调用 92B830(0)，不消耗房间概率序号。
    pub fn enchant_weapon(&mut self, element: i32, duration: i32, now: i32) {
        self.enchant_weapon_category(element, duration, now, 0);
    }

    /// 578F78 按 FD63D8 限制同类实例。类别 93 的上限是 1，类别 0 与装备效果独立共存。
    pub fn enchant_weapon_category(&mut self, element: i32, duration: i32, now: i32, category: i32) {
        if !(0..4).contains(&element) || duration <= 0 {
            return;
        }
        if category == 93 {
            self.resources.enchantments.retain(|effect| effect.category != category);
        }
        self.resources.enchantments.push(CNEnchantWeapon {
            dispel_order: None,
            category,
            damage_bonus: 0,
            element,
            start: now,
            duration,
            delay: (self.damage.random_value() % 100) as i32,
        });
    }
}

impl super::runtime_resources::CharacterResources {
    /// 过期对象不再参与后续 ATK 安装和装备层绘制，已安装的副本保持原值。
    pub fn advance_enchantments(&mut self, now: i32) {
        self.weapon_colors.retain(|e|e.active(now));
        self.enchantments
            .retain(|e| !e.expired(now));
    }
}

/// 保留部位及每次单精度相加边界；这是项目类型名，不声称恢复了原 C++ 符号。
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct EquipmentAttackAbility {
    pub slot: u8,
    #[serde(default)]
    pub push_aside: i32,
    #[serde(default)]
    pub lift_up: i32,
    /// 46A890 的实例 ATK 仅向当前攻击提供 +120、+128 这一对数值。
    pub weakness: Option<[f32; 2]>,
    pub elemental_property: Option<i32>,
    pub stuck: f32,
}

impl EquipmentAttackAbility {
    /// 从已通过作用域校验的本件或套装公共能力创建来源，不读取条件子段。
    pub fn from_ability(slot: u8, ability: &Ability) -> Self {
        Self {
            slot,
            push_aside: ability.push_aside,
            lift_up: ability.lift_up,
            weakness: None,
            elemental_property: ability.elemental_property,
            stuck: ability.floats.get("[stuck]").copied().unwrap_or_default(),
        }
    }

    /// 463736..4638DE 仅武器应用元素及缺省弱点。之后的三个增量不受部位或应用标志限制。
    pub fn install(&self, attack: &mut AttackInfo) {
        if self.slot == 9 && attack.weapon_damage_apply {
            if let Some(element) = self.elemental_property.filter(|&e| e != 4) {
                attack.elemental_properties.insert(element);
            }
            // 46388F 比较 |p| × FLT_EPSILON 与 |p|，有限值仅 ±0 允许覆盖。
            if attack.weakness[0] == 0.
                && let Some(pair) = self.weakness
            {
                attack.weakness = pair;
            }
        }
        attack.push_aside = attack.push_aside.wrapping_add(self.push_aside);
        attack.lift_up = attack.lift_up.wrapping_add(self.lift_up);
        attack.stuck += self.stuck;
    }
}
