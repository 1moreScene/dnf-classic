//! 普通角色的 4FD290 属性封送，读取含装备的当前值，异常和模式追加由各自机制提供。
use super::damage::{
    AttackerDamageProperties, DamageEvent, DefenderDamageProperties, IndependentDamageSource,
};
use crate::character::{attributes::CharacterAttributes, state::CharacterState};
use anyhow::Result;

impl AttackerDamageProperties {
    /// 基础攻击、无视追加和四维分别进入 9373F0，避免再次放大面板攻击。
    pub fn initial_character(
        attributes: &CharacterAttributes,
        flags: u32,
        level: i8,
    ) -> Result<Self> {
        let [strength, intelligence, _, _] = attributes.primary_stats()?;
        let mut result = Self::base(
            flags,
            level,
            [strength, intelligence],
            attributes
                .weapon_attack
                .map(|value| value.integer().max(-1500) as f32),
        );
        result.critical_hit = attributes.critical_hit;
        result.armor_ignore_attack = attributes.armor_ignore_attack;
        Ok(result)
    }
    /// 角色与怪物都先安装来源、等级、四维和装备攻击，再由各自资料补齐附加项。
    pub(crate) fn base(
        flags: u32,
        level: i8,
        [strength, intelligence]: [i32; 2],
        weapon_attack: [f32; 2],
    ) -> Self {
        Self {
            object_flags: flags,
            attribute_source_flags: flags,
            level,
            weapon_attack,
            attack_bonus_percent: [0.; 2],
            strength: strength as f32,
            intelligence: intelligence as f32,
            appendage_damage_addition: 0.,
            critical_hit: [0.; 2],
            back_critical_hit: [0.; 2],
            passive_critical_hit: 0.,
            armor_ignore_attack: [0; 2],
            damage_multiplier: 1.,
            critical_damage_multiplier: 1.,
            attribute_damage_multiplier: 1.,
            final_damage_multiplier: 1.,
            final_damage_bonus_percent: 0.,
            final_damage_addition: 0.,
        }
    }
}
impl DefenderDamageProperties {
    /// 4FD500..4FD5C6 在封送阶段以目标抗性减去攻击来源的强化，9373F0 再选有效属性。
    pub fn against_character(
        source: &CharacterAttributes,
        target: &CharacterAttributes,
        attack: &crate::attack::AttackInfo,
        flags: u32,
        level: i8,
    ) -> Result<Self> {
        let mut result = Self::character_with_attack(target, Some(attack), flags, level)?;
        for (resistance, reinforcement) in result
            .elemental_resistance
            .iter_mut()
            .zip(source.elemental_damage)
        {
            // 4FD548 的来源强化查询在元素门之外，保留原逐项回绕减法。
            *resistance = resistance.wrapping_sub(reinforcement.integer());
        }
        Ok(result)
    }

    /// 初始防御资料按原字段读取，体力和精神不能误用装备物防/魔防字段。
    pub fn initial_character(
        attributes: &CharacterAttributes,
        flags: u32,
        level: i8,
    ) -> Result<Self> {
        Self::character_with_attack(attributes, None, flags, level)
    }

    /// 459A50 先清零；实际攻击只为启用元素读取抗性，独立属性投影才查询全部四项。
    fn character_with_attack(
        attributes: &CharacterAttributes,
        attack: Option<&crate::attack::AttackInfo>,
        flags: u32,
        level: i8,
    ) -> Result<Self> {
        let [_, _, vitality, spirit] = attributes.primary_stats()?;
        let mut result = Self::base(
            flags,
            level,
            [vitality, spirit],
            attributes.equipment_defense.map(|v| v.integer().max(-1500)),
        );
        let mut elemental_resistance = [0; 4];
        for (index, value) in elemental_resistance.iter_mut().enumerate() {
            if attack.is_none_or(|a| a.elemental_properties.contains(&(index as i32))) {
                *value = attributes.integer(dnf_pvf::character::ATTRIBUTE_TAGS[6 + index])?;
            }
        }
        result.elemental_resistance = elemental_resistance;
        result.defense_bonus_percent = attributes.defense_bonus_percent;
        result.flat_reduction = attributes.flat_reduction;
        result.armor_ignore_defense = attributes.armor_ignore_defense;
        Ok(result)
    }
    /// 基础防御只消费防御方自身数值，不能从攻击角色借用装备或抗性。
    pub(crate) fn base(
        flags: u32,
        level: i8,
        [vitality, spirit]: [i32; 2],
        defense: [i32; 2],
    ) -> Self {
        Self {
            object_flags: flags,
            attribute_source_flags: flags,
            level,
            elemental_resistance: [0; 4],
            elemental_resistance_multiplier: 1.,
            defense,
            defense_bonus_percent: [0; 2],
            flat_reduction: [0.; 2],
            vitality: vitality as f32,
            spirit: spirit as f32,
            armor_ignore_defense: [0; 2],
            additional_armor_ignore_defense: [0; 2],
            critical_resistance: 0.,
            normal_appendage_multipliers: [1.; 23],
            critical_appendage_multipliers: [1.; 23],
        }
    }
}
impl DamageEvent {
    /// 普通本体在无模式追加的公共场景封送；随机值由原系统时钟入口抽取后传入。
    pub fn initial_character(
        seed: u32,
        damage_percent: i32,
        back_attack: bool,
        counter_attack: bool,
    ) -> Self {
        Self {
            mode: 0,
            mode6_level: 0,
            mode7_level: 0,
            elemental_affinity: 4,
            target_rate_categories: [true, false, false],
            defense_application_multiplier: 1.,
            armor_ignore_attack_multiplier: 1.,
            damage_percent,
            seed,
            back_attack,
            counter_attack,
            additional_hit_bonus: false,
            recorded_additional_damage: 0,
            hp_damage_addition: None,
            independent: IndependentDamageSource {
                parent_present: false,
                independent_source: false,
                source_level: 0,
                parent_level: 0,
                additional_power: 0.,
                multiplier: 1.,
            },
            defender_has_appendage_6: false,
            attacker_passive_template: 0,
            stage_damage_multiplier: None,
            double_defense_level_term: false,
        }
    }
}

/// 原 4F98F0→4DD2D0→4C96E0，先检查攻击资料有伤害或动作反应，再查询目标是否处于反击状态。
pub fn character_counter_attack(attack: &crate::attack::AttackInfo, state: CharacterState) -> bool {
    let applies = attack.weapon_damage_apply
        || attack.damage > 0.
        || attack.absolute_damage > 0
        || attack.damage_reaction != 0;
    applies
        && !matches!(
            state,
            CharacterState::Standing
                | CharacterState::SittingMotion
                | CharacterState::Knockback
                | CharacterState::Damage
                | CharacterState::Jump
                | CharacterState::Down
                | CharacterState::Running
        )
}
