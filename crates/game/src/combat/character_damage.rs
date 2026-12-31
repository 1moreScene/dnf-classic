//! 普通角色的 4FD290 属性封送，读取含装备的当前值，异常和模式追加由各自机制提供。
use super::damage::{
    AttackerDamageProperties, DamageEvent, DefenderDamageProperties, IndependentDamageSource,
};
use crate::character::{attributes::CharacterAttributes, state::CharacterState};
use anyhow::Result;

/// 4AA39D..4AA432 复制的攻击资料。元素强化和暴击率仍由 4FD290 回查所属角色。
#[derive(Clone, Copy, Debug)]
pub(crate) struct InheritedAttack {
    pub(crate) level: i8,
    strength: i32,
    intelligence: i32,
    weapon_attack: [f32; 2],
    attack_bonus_percent: [i32; 2],
    armor_ignore_attack: [i32; 2],
}

impl InheritedAttack {
    /// 6739A0…673AB1 将已有的力量和智力增量只写入物件的属性副本。
    pub(crate) fn add_primary_stats(&mut self, current: Option<Self>, [strength, intelligence]: [i32; 2]) {
        let source = current.unwrap_or(*self);
        self.strength = source.strength.wrapping_add(strength);
        self.intelligence = source.intelligence.wrapping_add(intelligence);
    }

    /// 525254 从实际被动对象的 +1D8/+1F0 读取已复制的等级与智力，来源不替换为当前控制角色。
    pub(crate) fn status_source(self,identity:[u16;2])->crate::character::active_status::ActiveStatusSource {
        crate::character::active_status::ActiveStatusSource {
            identity:Some(identity),level:i32::from(self.level as u8),intelligence:self.intelligence,
            ..Default::default()
        }
    }

    /// 4FAD0B 读取被动对象创建时复制的力量和智力，不从当前控制角色重取装备属性。
    pub(crate) fn summon_inheritance(self) -> i16 {
        self.strength.max(self.intelligence) as i16
    }

    /// DF48A4、DFCE74 与角色的 +1DC..+1FC 使用同一组读取器。4AA360 只复制这九项。
    pub(crate) fn monster(stats: &AttackerDamageProperties) -> Self {
        Self {
            level: stats.level,
            strength: stats.strength as i32,
            intelligence: stats.intelligence as i32,
            weapon_attack: stats.weapon_attack,
            attack_bonus_percent: stats.attack_bonus_percent.map(|v| v as i32),
            armor_ignore_attack: stats.armor_ignore_attack,
        }
    }

    /// 7A6C10..7A6D22 取第 3 组属性，沿用本体的倍率截断和武器攻击下限。
    pub(crate) fn capture(attributes: &CharacterAttributes, level: i8) -> Result<Self> {
        let [strength, intelligence, _, _] = attributes.primary_stats()?;
        Ok(Self {
            level,
            strength,
            intelligence,
            weapon_attack: attributes.weapon_attack.map(|v| v.integer().max(crate::character::attributes::MIN_COMBAT_STAT) as f32),
            attack_bonus_percent: attributes.attack_bonus_percent,
            armor_ignore_attack: attributes.armor_ignore_attack,
        })
    }
}

impl AttackerDamageProperties {
    /// 4FD2FD 区分物件与属性来源。只替换创建时复制的九项，其余仍取怪物的现值。
    pub(crate) fn monster_projectile(&self, object: &crate::passive_object::PassiveObject) -> Self {
        let mut result = self.clone();
        if let Some(saved) = object.inherited_attack {
            result.object_flags = object.object_flags();
            result.level = saved.level;
            result.strength = saved.strength as f32;
            result.intelligence = saved.intelligence as f32;
            result.weapon_attack = saved.weapon_attack;
            result.attack_bonus_percent = saved.attack_bonus_percent.map(|v| v as f32);
            result.armor_ignore_attack = saved.armor_ignore_attack;
        }
        result
    }

    /// 4FD2FD、4F8A10 分别取实体和属性源标志，4FD7BA..4FD901 从这次攻击的对象读值。
    pub(crate) fn from_attack_source(
        owner: &crate::character::runtime::CharacterRuntime,
        object: Option<&crate::passive_object::PassiveObject>,
    ) -> Result<Self> {
        let mut result = match object.and_then(|o| o.inherited_attack) {
            Some(saved) => Self::character_attack(&owner.attributes, owner.queue.object_flags, saved),
            None => Self::initial_character(&owner.attributes, owner.queue.object_flags, owner.level)?,
        };
        if let Some(object) = object {
            result.object_flags = object.object_flags();
        }
        result.critical_damage_multiplier = crate::jobs::gunner::ranger::critical_rate(owner,object);
        result.final_damage_multiplier = owner.attack_damage_rate;
        Ok(result)
    }
    /// 基础攻击、无视追加和四维分别进入 9373F0，避免再次放大面板攻击。
    pub fn initial_character(
        attributes: &CharacterAttributes,
        flags: u32,
        level: i8,
    ) -> Result<Self> {
        let saved = InheritedAttack::capture(attributes, level)?;
        Ok(Self::character_attack(attributes, flags, saved))
    }
    /// 已复制的攻击资料直接用于本次命中，只对实时属性重新取值。
    fn character_attack(attributes: &CharacterAttributes, flags: u32, saved: InheritedAttack) -> Self {
        let mut result = Self::base(
            flags,
            saved.level,
            [saved.strength, saved.intelligence],
            saved.weapon_attack,
        );
        result.exorcism_multiplier = attributes.exorcism_multiplier;
        result.critical_hit = attributes.critical_hit;
        result.back_critical_hit = attributes.back_critical_hit;
        result.attack_bonus_percent = saved.attack_bonus_percent.map(|v| v as f32);
        result.armor_ignore_attack = saved.armor_ignore_attack;
        result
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
            exorcism_multiplier: None,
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
            attributes.equipment_defense.map(|v| v.integer().max(crate::character::attributes::MIN_COMBAT_STAT)),
        );
        let mut elemental_resistance = [0; 4];
        for (index, value) in elemental_resistance.iter_mut().enumerate() {
            if attack.is_none_or(|a| a.isValidElement(index as i32)) {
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
    /// 4FDE4D..4FDEAB 分别查人型、建筑护甲，4FB5B0 还计入神圣护甲。
    /// 三种护甲都不存在时才使用 monster damage rate，其他类别不影响这一判断。
    pub fn armor_rates(categories: &[usize]) -> [bool; 3] {
        let mut rates = [false, false, true];
        for &index in categories {
            match dnf_pvf::monster::MonsterDocument::CATEGORIES.get(index) {
                Some(&"[human armor]") => rates[0] = true,
                Some(&"[fort armor]") => rates[1] = true,
                Some(&"[divine armor]") => {}
                _ => continue,
            }
            rates[2] = false;
        }
        rates
    }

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
    attack.can_counter_attack() && character_counter_state(state)
}

/// 4DD2D0 → 4C96E0。心眼直接调用目标 +480，无需先判攻击资料能否产生破招。
pub(crate) fn character_counter_state(state: CharacterState) -> bool {
    !matches!(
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
