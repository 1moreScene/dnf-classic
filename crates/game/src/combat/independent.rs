//! 原 937160/937300 的独立攻击数值；归属对象、标记和等级必须由真实所有者链提供。
use crate::numeric::truncate_i32;
use serde::{Deserialize, Serialize};

/// 原七项规则的完整有序输入；不足七项时原函数直接返回一，后续多余项不参与运算。
pub fn independent_attack_power(
    level: i32,
    parent_level: i32,
    additional: i32,
    rules: &[i32],
) -> f64 {
    if rules.len() < 7 {
        return 1.0;
    }
    let levels = f64::from(level.min(50).wrapping_add(parent_level));
    let multiplier =
        (f64::from(rules[3]) * levels + f64::from(rules[2])) / f64::from(rules[4]) + 1.0;
    let base =
        (f64::from(rules[1]) * levels + f64::from(rules[0]) + f64::from(additional)) * multiplier;
    let addition = (f64::from(rules[3]) * levels + f64::from(rules[5])) / f64::from(rules[6]);
    (base + addition) * 0.01_f64
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct IndependentAttackContext {
    pub parent_present: bool,
    pub independent_source: bool,
    pub source_level: i8,
    pub parent_level: i8,
    pub additional_power: f64,
    pub damage: f32,
    pub multiplier: f32,
    pub rules: Vec<i32>,
}
impl IndependentAttackContext {
    /// 原 937390 按类型位选用独立攻击；不能只根据是否为被动对象就跳过普通公共攻击函数。
    pub fn applies_to(&self, source_flags: u32) -> bool {
        if source_flags & 0x21 == 0x21 {
            self.parent_present && self.independent_source
        } else {
            source_flags & 0x81 == 0x81
        }
    }
    /// 原 937300：无父对象返回零，额外数值先用原 CRT 规则截断，再计算并保留寄存器结果。
    pub fn resolve(&self) -> f64 {
        if !self.parent_present {
            return 0.0;
        }
        (independent_attack_power(
            i32::from(self.source_level),
            i32::from(self.parent_level),
            truncate_i32(self.additional_power),
            &self.rules,
        ) * f64::from(self.damage))
            * f64::from(self.multiplier)
    }
}
