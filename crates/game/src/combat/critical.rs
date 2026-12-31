//! 原 936790 的暴击消费者，使用公共随机序列并保持单精度存储与乘法顺序。
use super::target_kind::ObjectFlags;
use crate::random::SeededRandom;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct CriticalHitContext {
    pub attack_type: i32,
    pub attacker_flags: u32,
    pub defender_flags: u32,
    pub attacker_is_passive: bool,
    pub back_attack: bool,
    pub attack_critical_hit: f32,
    pub extra_back_critical_hit: f32,
    pub physical_critical_hit: f32,
    pub magical_critical_hit: f32,
    pub physical_back_critical_hit: f32,
    pub magical_back_critical_hit: f32,
    pub passive_critical_hit: f32,
    pub defender_critical_resistance: f32,
    pub critical_damage_rate: f32,
    /// 原全局保护浮点 114F034；此处要求规则提供值，不将静态初始化等同于完整游戏规则装载。
    pub base_critical_multiplier: f32,
}
impl CriticalHitContext {
    /// 原 936790：每次实际检查只消费一次随机值，概率没有额外钳制到 0..100。
    pub fn apply(&self, damage: &mut f32, random: &mut SeededRandom) -> bool {
        // D200F8 的固定基础概率为 3；以下每次赋值都保留原 f32 存储。
        let mut rate = self.attack_critical_hit + 3.0;
        if !self.attacker_is_passive {
            if ObjectFlags(self.attacker_flags).isObjectType(ObjectFlags::ACTIVE) {
                match self.attack_type {
                    0 => rate += self.physical_critical_hit,
                    1 => rate += self.magical_critical_hit,
                    _ => {}
                }
            }
        } else if self.attacker_flags & 0x81 == 0x81 {
            rate += self.passive_critical_hit;
        }
        if self.back_attack {
            rate += self.extra_back_critical_hit;
            if ObjectFlags(self.attacker_flags).isObjectType(ObjectFlags::ACTIVE) {
                match self.attack_type {
                    0 => rate += self.physical_back_critical_hit,
                    1 => rate += self.magical_back_critical_hit,
                    _ => {}
                }
            }
        }
        if ObjectFlags(self.defender_flags).isObjectType(ObjectFlags::ACTIVE) {
            rate -= self.defender_critical_resistance;
        }
        let roll = random.next_value() % 10000;
        if f64::from(rate) * 100.0 <= f64::from(roll) {
            return false;
        }
        let mut multiplier = f64::from(self.base_critical_multiplier);
        if ObjectFlags(self.attacker_flags).isObjectType(ObjectFlags::ACTIVE) {
            multiplier *= f64::from(self.critical_damage_rate);
        }
        *damage = (multiplier * f64::from(*damage)) as f32;
        true
    }
}
