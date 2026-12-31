//! 原 9373F0 的公共伤害计算链；对象资料由 4FD290 对应的所有者/属性消费者提供。
use super::target_kind::ObjectFlags;
use crate::global::attack::{GetAttackType, GetCurrentAttackBonusRate};
use super::{
    critical::CriticalHitContext, defense::DefenseContext, independent::IndependentAttackContext,
    offense::OffenseContext,
};
use crate::character::state::CharacterState;
use crate::{
    attack::AttackInfo,
    numeric::truncate_i32,
    random::{SeededRandom, interpolate_range},
};
use anyhow::{Context, Result};
#[cfg(feature = "probe")]
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug)]
#[cfg_attr(feature = "probe", derive(Deserialize, Serialize))]
pub struct AttackerDamageProperties {
    pub object_flags: u32,
    pub attribute_source_flags: u32,
    pub level: i8,
    pub weapon_attack: [f32; 2],
    pub attack_bonus_percent: [f32; 2],
    pub strength: f32,
    pub intelligence: f32,
    pub appendage_damage_addition: f32,
    pub critical_hit: [f32; 2],
    pub back_critical_hit: [f32; 2],
    pub passive_critical_hit: f32,
    pub armor_ignore_attack: [i32; 2],
    pub damage_multiplier: f32,
    pub critical_damage_multiplier: f32,
    pub attribute_damage_multiplier: f32,
    pub final_damage_multiplier: f32,
    /// 4FE6F2 读取属性来源的抗魔倍率，和攻击对象的 +17E 相互独立。
    #[cfg_attr(feature = "probe", serde(default, skip_serializing_if = "Option::is_none"))]
    pub exorcism_multiplier: Option<f32>,
    pub final_damage_bonus_percent: f32,
    pub final_damage_addition: f32,
}
#[derive(Clone, Debug)]
#[cfg_attr(feature = "probe", derive(Deserialize, Serialize))]
pub struct DefenderDamageProperties {
    pub object_flags: u32,
    pub attribute_source_flags: u32,
    pub level: i8,
    pub elemental_resistance: [i32; 4],
    pub elemental_resistance_multiplier: f32,
    pub defense: [i32; 2],
    pub defense_bonus_percent: [i32; 2],
    pub flat_reduction: [f32; 2],
    pub vitality: f32,
    pub spirit: f32,
    pub armor_ignore_defense: [i32; 2],
    pub additional_armor_ignore_defense: [i32; 2],
    pub critical_resistance: f32,
    pub normal_appendage_multipliers: [f32; 23],
    pub critical_appendage_multipliers: [f32; 23],
}
#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "probe", derive(Deserialize, Serialize))]
pub struct IndependentDamageSource {
    pub parent_present: bool,
    pub independent_source: bool,
    pub source_level: i8,
    pub parent_level: i8,
    pub additional_power: f64,
    pub multiplier: f32,
}
#[derive(Clone, Debug)]
#[cfg_attr(feature = "probe", derive(Deserialize, Serialize))]
pub struct DamageEvent {
    pub mode: i8,
    pub mode6_level: i16,
    pub mode7_level: i16,
    /// 原 1B4 的属性编号，4 表示无属性。
    pub elemental_affinity: u8,
    /// 原 C3/C4/C5 分别控制 human/fort/monster 三项百分比，按原顺序独立处理。
    pub target_rate_categories: [bool; 3],
    pub defense_application_multiplier: f32,
    pub armor_ignore_attack_multiplier: f32,
    /// 原 1AC 参与百分比乘法，不将它误命名为攻击次数。
    pub damage_percent: i32,
    pub seed: u32,
    pub back_attack: bool,
    pub counter_attack: bool,
    pub additional_hit_bonus: bool,
    pub recorded_additional_damage: i32,
    pub hp_damage_addition: Option<i32>,
    pub independent: IndependentDamageSource,
    pub defender_has_appendage_6: bool,
    pub attacker_passive_template: i32,
    pub stage_damage_multiplier: Option<f32>,
    pub double_defense_level_term: bool,
}
#[derive(Clone, Debug)]
#[cfg_attr(feature = "probe", derive(Deserialize, Serialize))]
pub struct DamageRules {
    /// 同一份 ETC 的场景表由各技能共享，普通伤害探针直接传入场景倍率。
    #[cfg_attr(feature = "probe", serde(skip))]
    pub pvp_equalization: Option<std::sync::Arc<dnf_pvf::parameter::PvpEqualization>>,
    pub physical_strength_divisor: f32,
    pub magical_intelligence_divisor: f32,
    pub strength_addition_divisor: f32,
    pub intelligence_addition_divisor: f32,
    pub vitality_subtraction_divisor: f32,
    pub spirit_subtraction_divisor: f32,
    pub physical_defense_level_coefficient: f32,
    pub magical_defense_level_coefficient: f32,
    pub base_critical_multiplier: f32,
    pub elemental_base: f32,
    pub physical_variance_base: f32,
    pub physical_variance_per_level: f32,
    pub magical_variance_base: f32,
    pub magical_variance_per_level: f32,
    pub disable_variance: bool,
    pub independent_power: Vec<i32>,
    pub pvp_aerial_reduction: f32,
    pub pvp_hp_thresholds: [f32; 5],
    pub pvp_hp_reductions: [f32; 5],
}
#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "probe", derive(Deserialize, Serialize))]
pub struct PvpActiveTarget {
    pub state: CharacterState,
    pub height: i32,
}
#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "probe", derive(Deserialize, Serialize))]
pub struct PvpCharacterTarget {
    pub hp: i32,
    pub maximum_hp: i32,
}
#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "probe", derive(Deserialize, Serialize))]
pub struct PvpDamageTarget {
    pub object_flags: u32,
    pub active: Option<PvpActiveTarget>,
    pub character: Option<PvpCharacterTarget>,
}

/// 原数值链还会通知目标并读取实时模式/HP；接口将这些消费者保留在正确的调用位置。
pub trait DamageEnvironment {
    /// 原 44ABC0(attacker, category)，具体模式规则由统一规则装载层提供。
    fn source_scaling(&mut self, category: usize) -> f64;
    /// 原 44ABC0(target, category)，不让职业重复实现模式缩放。
    fn target_scaling(&mut self, category: usize) -> f64;
    /// 原目标 +33C(attacker)；在暴击与实时 PvP 查询之前执行。
    fn on_defense_applied(&mut self);
    /// 原末段直接读取实时 GameInfo 模式，不以先前封送的模式快照代替。
    fn live_mode(&self) -> i32;
    /// 原目标 +2C、RTTI、状态、Z 和 HP getter 的实时结果。
    fn pvp_target(&self) -> PvpDamageTarget;
}

#[derive(Clone, Debug)]
#[cfg_attr(feature = "probe", derive(Deserialize, Serialize))]
pub struct DamageCalculationInput {
    pub attack: AttackInfo,
    pub attacker: AttackerDamageProperties,
    pub defender: DefenderDamageProperties,
    pub event: DamageEvent,
    pub rules: DamageRules,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "probe", derive(Deserialize, Serialize))]
pub struct DamageCalculationResult {
    pub damage: i32,
    pub critical: bool,
    pub recorded_additional_damage: i32,
}

impl AttackInfo {
    /// 4C1A56 和 4FD35F 共用 4F92F0。按房间基准重算同一抽值，不推进命中随机序列。
    pub(crate) fn triggers_weakness(&self, room_seed: u32) -> bool {
        let chance = self.weakness[0];
        chance > 0. && f64::from(chance) * 100.
            > f64::from(crate::random::room_random(room_seed, 0x1ecec1c, 10000))
    }

    /// 4FD37A 先把百分率乘积存为 f32，再乘受击前当前生命、截断，最后按怪物类型整除。
    pub fn weakness_damage(&self, room_seed: u32, hp: i32, monster: Option<(u8, bool)>) -> Option<i32> {
        if !self.has_damage() || !self.triggers_weakness(room_seed) {
            return None;
        }
        let percent = self.weakness[1];
        let addition = truncate_i32(f64::from(hp) * f64::from(percent * 0.01_f32));
        Some(match monster {
            Some((1 | 2, _)) => addition / 3,
            Some((3, _) | (_, true)) => addition / 6,
            _ => addition,
        })
    }
}

impl DamageCalculationInput {
    /// 装备条件和实际命中使用同一套暴击输入。
    fn critical_context(&self) -> CriticalHitContext {
        CriticalHitContext {
            attack_type: GetAttackType(&self.attack),
            attacker_flags: self.attacker.attribute_source_flags,
            defender_flags: self.defender.object_flags,
            attacker_is_passive: self.event.independent.independent_source,
            back_attack: self.event.back_attack,
            attack_critical_hit: self.attack.critical_hit,
            extra_back_critical_hit: self.attack.additional_back_critical_hit,
            physical_critical_hit: self.attacker.critical_hit[0],
            magical_critical_hit: self.attacker.critical_hit[1],
            physical_back_critical_hit: self.attacker.back_critical_hit[0],
            magical_back_critical_hit: self.attacker.back_critical_hit[1],
            passive_critical_hit: self.attacker.passive_critical_hit,
            defender_critical_resistance: self.defender.critical_resistance,
            critical_damage_rate: self.attacker.critical_damage_multiplier,
            base_critical_multiplier: self.rules.base_critical_multiplier,
        }
    }
    /// 预读当前命中的判定。先跳过浮动量抽取，不修改公共随机序列和命中历史。
    pub(crate) fn critical_for_equipment(&self) -> bool {
        let mut random = SeededRandom {
            seed: self.event.seed,
        };
        random.next_value();
        self.critical_context().apply(&mut 0., &mut random)
    }

    /// 原 9368D0 的模式等级选择；武器伤害采用角色属性来源等级，其它分支采用目标等级。
    fn variance_level(&self) -> i32 {
        match self.event.mode {
            4 => 50,
            6 => i32::from(self.event.mode6_level),
            7 => i32::from(self.event.mode7_level),
            _ if self.attack.weapon_damage_apply
                && ObjectFlags(self.attacker.attribute_source_flags).isObjectType(ObjectFlags::CHARACTER) =>
            {
                i32::from(self.attacker.level)
            }
            _ => i32::from(self.defender.level),
        }
    }
    /// 原 937390 的普通/独立攻击选择，进入后仍复用同一条外层结算链。
    fn initial_damage(&self, environment: &mut impl DamageEnvironment) -> f32 {
        let source = self.event.independent;
        let independent = IndependentAttackContext {
            parent_present: source.parent_present,
            independent_source: source.independent_source,
            source_level: source.source_level,
            parent_level: source.parent_level,
            additional_power: source.additional_power,
            damage: self.attack.damage,
            multiplier: source.multiplier,
            rules: self.rules.independent_power.clone(),
        };
        if independent.applies_to(self.attacker.object_flags) {
            return independent.resolve() as f32;
        }
        let mut scales = [1.0; 2];
        if self.event.mode != 4 {
            if GetAttackType(&self.attack) == 0 {
                scales[0] = environment.source_scaling(3);
            } else if GetAttackType(&self.attack) == 1 {
                scales[1] = environment.source_scaling(5);
            }
        }
        let base_scale = environment.source_scaling(0);
        OffenseContext {
            damage: self.attack.damage,
            damage_bonus: GetCurrentAttackBonusRate(&self.attack) as f32,
            weapon_damage_apply: self.attack.weapon_damage_apply,
            attack_type: GetAttackType(&self.attack),
            mode: self.event.mode,
            physical_weapon_attack: self.attacker.weapon_attack[0],
            magical_weapon_attack: self.attacker.weapon_attack[1],
            physical_attack_bonus: self.attacker.attack_bonus_percent[0],
            magical_attack_bonus: self.attacker.attack_bonus_percent[1],
            strength: self.attacker.strength,
            intelligence: self.attacker.intelligence,
            appendage_damage_addition: self.attacker.appendage_damage_addition,
            physical_strength_divisor: self.rules.physical_strength_divisor,
            magical_intelligence_divisor: self.rules.magical_intelligence_divisor,
            base_damage_scaling: base_scale,
            physical_stat_scaling: scales[0],
            magical_stat_scaling: scales[1],
        }
        .resolve() as f32
    }
    /// 原目标防御率和固定减伤率，再按体力/精神规则扣除；此处不应用整数最小伤害限制。
    fn apply_defense(&self, damage: f32, environment: &mut impl DamageEnvironment) -> f32 {
        let scale = environment.target_scaling(1);
        let reduction = DefenseContext {
            attack_type: GetAttackType(&self.attack),
            mode: self.event.mode,
            defender_level: self.defender.level,
            mode6_level: self.event.mode6_level,
            mode7_level: self.event.mode7_level,
            physical_defense: self.defender.defense[0],
            physical_defense_bonus: self.defender.defense_bonus_percent[0],
            physical_flat_reduction: self.defender.flat_reduction[0],
            magical_defense: self.defender.defense[1],
            magical_defense_bonus: self.defender.defense_bonus_percent[1],
            magical_flat_reduction: self.defender.flat_reduction[1],
            physical_level_coefficient: self.rules.physical_defense_level_coefficient,
            magical_level_coefficient: self.rules.magical_defense_level_coefficient,
            double_level_term: self.event.double_defense_level_term,
            defense_scaling: scale,
        }
        .resolve();
        let reduced = ((1.0
            - f64::from(reduction.defense_rate)
            - f64::from(reduction.flat_reduction)
                * f64::from(self.event.defense_application_multiplier))
            * f64::from(damage)) as f32;
        if GetAttackType(&self.attack) != 0 && self.attack.attack_type != 1 {
            return reduced;
        }
        let stat = if GetAttackType(&self.attack) == 0 {
            self.defender.vitality
        } else {
            self.defender.spirit
        };
        let stat = if self.event.mode == 4 {
            stat
        } else {
            (environment.target_scaling(if GetAttackType(&self.attack) == 0 {
                4
            } else {
                6
            }) * f64::from(stat)) as f32
        };
        (f64::from(reduced)
            - f64::from(stat)
                / f64::from(if GetAttackType(&self.attack) == 0 {
                    self.rules.vitality_subtraction_divisor
                } else {
                    self.rules.spirit_subtraction_divisor
                })) as f32
    }
    /// 原 9373F0 完整数值顺序；HP、受击状态和收发属于上层控制端消费者。
    pub fn calculate(
        &self,
        environment: &mut impl DamageEnvironment,
    ) -> Result<DamageCalculationResult> {
        let mut damage = self.initial_damage(environment);
        let elements = std::array::from_fn::<_, 4, _>(|index| {
            self.attack.isValidElement(index as i32)
        });
        if elements.get(usize::from(self.event.elemental_affinity)) == Some(&true)
        {
            damage = (f64::from(damage) * f64::from(1.05_f32)) as f32;
        }
        if ObjectFlags(self.defender.object_flags).isObjectType(ObjectFlags::ACTIVE) && elements.iter().any(|value| *value) {
            let mut best = -1.0_f32;
            for (index, enabled) in elements.into_iter().enumerate() {
                if enabled {
                    let value = (f64::from(self.rules.elemental_base)
                        - f64::from(self.defender.elemental_resistance[index])
                            * f64::from(self.defender.elemental_resistance_multiplier))
                        * f64::from(0.01_f32)
                        * f64::from(damage);
                    if f64::from(best) < value {
                        best = value as f32;
                    }
                }
            }
            damage = best;
        }
        let level = self.variance_level();
        let mut variance = match GetAttackType(&self.attack) {
            0 => {
                (f64::from(self.rules.physical_variance_per_level) * f64::from(level)
                    + f64::from(self.rules.physical_variance_base)) as f32
            }
            1 => {
                (f64::from(self.rules.magical_variance_per_level) * f64::from(level)
                    + f64::from(self.rules.magical_variance_base)) as f32
            }
            2 => (f64::from(damage) * f64::from(0.07_f32)) as f32,
            _ => 0.0,
        };
        if self.rules.disable_variance {
            variance = 0.0;
        }
        let mut random = SeededRandom {
            seed: self.event.seed,
        };
        damage = (interpolate_range(
            -variance,
            variance,
            (random.next_value() % 1000) as i32,
            999,
        ) + f64::from(damage)) as f32;
        if ObjectFlags(self.defender.object_flags).isObjectType(ObjectFlags::ACTIVE)
            && self.attack.attack_type != 2
            && !self.attack.ignore_defense
        {
            damage = self.apply_defense(damage, environment);
        }
        if GetAttackType(&self.attack) == 0 || GetAttackType(&self.attack) == 1 {
            let kind = GetAttackType(&self.attack) as usize;
            let stat = if kind == 0 {
                self.attacker.strength
            } else {
                self.attacker.intelligence
            };
            let stat = if self.event.mode == 4 {
                stat
            } else {
                (environment.source_scaling(if kind == 0 { 3 } else { 5 }) * f64::from(stat)) as f32
            };
            if kind == 0
                || !self.event.defender_has_appendage_6
                || self.event.attacker_passive_template != 0xb3b2
            {
                damage = (f64::from(stat)
                    / f64::from(if kind == 0 {
                        self.rules.strength_addition_divisor
                    } else {
                        self.rules.intelligence_addition_divisor
                    })
                    + f64::from(damage)) as f32;
            }
            let mut absolute = f64::from(self.attack.absolute_damage as f32);
            if self.attack.weapon_damage_apply {
                absolute += f64::from(self.attacker.armor_ignore_attack[kind])
                    * f64::from(self.event.armor_ignore_attack_multiplier);
            }
            let absolute = ((f64::from(GetCurrentAttackBonusRate(&self.attack) as f32)
                * f64::from(0.01_f32)
                + 1.0)
                * absolute
                * (f64::from(self.attacker.attack_bonus_percent[kind]) * f64::from(0.01_f32) + 1.0))
                as f32;
            damage = (environment.source_scaling(if kind == 0 { 7 } else { 9 })
                * f64::from(absolute)
                + f64::from(damage)) as f32;
            if ObjectFlags(self.defender.object_flags).isObjectType(ObjectFlags::ACTIVE) && !self.attack.ignore_defense {
                let defense = (f64::from(self.defender.armor_ignore_defense[kind])
                    * f64::from(self.event.defense_application_multiplier)
                    + f64::from(self.defender.additional_armor_ignore_defense[kind]))
                    as f32;
                damage = (f64::from(damage)
                    - environment.target_scaling(if kind == 0 { 8 } else { 10 })
                        * f64::from(defense)) as f32;
            }
            environment.on_defense_applied();
        }
        if damage < 0.0 {
            damage = 0.0;
        }
        let critical = self.critical_context().apply(&mut damage, &mut random);
        let mut value = f64::from(damage);
        let recorded = if self.event.additional_hit_bonus {
            value *= f64::from(1.1_f32);
            truncate_i32(value - f64::from(damage))
        } else {
            self.event.recorded_additional_damage
        };
        value *= f64::from(self.attack.damage_rate_percent);
        value *= f64::from(0.01_f32);
        value *= f64::from(self.event.damage_percent);
        value *= f64::from(0.01_f32);
        for (enabled, rate) in self.event.target_rate_categories.into_iter().zip([
            self.attack.human_damage_rate,
            self.attack.fort_damage_rate,
            self.attack.monster_damage_rate,
        ]) {
            if enabled {
                value *= f64::from(rate);
                value *= f64::from(0.01_f32);
            }
        }
        value *= f64::from(self.attacker.damage_multiplier);
        if value < 1.0 {
            value = 1.0;
        }
        let mut snapshot = value as f32;
        if ObjectFlags(self.defender.attribute_source_flags).isObjectType(ObjectFlags::CHARACTER) {
            for multiplier in if critical {
                self.defender.critical_appendage_multipliers
            } else {
                self.defender.normal_appendage_multipliers
            } {
                value *= f64::from(multiplier);
            }
            snapshot = value as f32;
        }
        if ObjectFlags(self.attacker.attribute_source_flags).isObjectType(ObjectFlags::ACTIVE)
            && self.attacker.attribute_damage_multiplier.to_bits() != 1.0_f32.to_bits()
        {
            value *= f64::from(self.attacker.attribute_damage_multiplier);
            snapshot = value as f32;
        }
        if environment.live_mode() == 4 {
            let target = environment.pvp_target();
            if ObjectFlags(target.object_flags).isObjectType(ObjectFlags::ACTIVE) {
                if target.active.is_some_and(|target| {
                    target.state == CharacterState::Damage && target.height > 0
                }) {
                    snapshot = ((1.0 - f64::from(self.rules.pvp_aerial_reduction))
                        * f64::from(snapshot)) as f32;
                }
                if ObjectFlags(target.object_flags).isObjectType(ObjectFlags::CHARACTER) {
                    let character = target
                        .character
                        .context("PvP character type has no HP consumer")?;
                    let hp_percent = character
                        .hp
                        .wrapping_mul(100)
                        .checked_div(character.maximum_hp)
                        .context("invalid PvP HP division")?
                        as f32;
                    let mut reduction = None;
                    for index in 0..4 {
                        if self.rules.pvp_hp_thresholds[index] >= hp_percent
                            && hp_percent > self.rules.pvp_hp_thresholds[index + 1]
                        {
                            reduction = Some(self.rules.pvp_hp_reductions[index]);
                            break;
                        }
                    }
                    if reduction.is_none()
                        && self.rules.pvp_hp_thresholds[4] >= hp_percent
                        && hp_percent > 0.0
                    {
                        reduction = Some(self.rules.pvp_hp_reductions[4]);
                    }
                    value = if let Some(reduction) = reduction {
                        (1.0 - f64::from(reduction)) * f64::from(snapshot)
                    } else {
                        f64::from(snapshot)
                    };
                } else {
                    value = f64::from(snapshot);
                }
            } else {
                value = f64::from(snapshot);
            }
        }
        value *= f64::from(self.attacker.final_damage_multiplier);
        if self.event.counter_attack && ObjectFlags(self.attacker.attribute_source_flags).isObjectType(ObjectFlags::CHARACTER) {
            value += f64::from(truncate_i32(value * f64::from(0.25_f32)));
        }
        if let Some(addition) = self.event.hp_damage_addition {
            value += f64::from(addition);
        }
        if let Some(multiplier) = self.event.stage_damage_multiplier.or(self.attacker.exorcism_multiplier)
            && ObjectFlags(self.attacker.attribute_source_flags).isObjectType(ObjectFlags::CHARACTER)
        {
            value *= f64::from(multiplier);
        }
        value *= f64::from(self.attacker.final_damage_bonus_percent) * f64::from(0.01_f32) + 1.0;
        value += f64::from(self.attacker.final_damage_addition);
        Ok(DamageCalculationResult {
            damage: truncate_i32(value),
            critical,
            recorded_additional_damage: recorded,
        })
    }
}
