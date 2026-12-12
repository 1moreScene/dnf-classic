//! 原 9366A0 的攻击基础数值消费者；显式保留原 x87 与 f32 写回边界。
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct OffenseContext {
    pub damage: f32,
    pub damage_bonus: f32,
    pub weapon_damage_apply: bool,
    pub attack_type: i32,
    pub mode: i8,
    pub physical_weapon_attack: f32,
    pub magical_weapon_attack: f32,
    pub physical_attack_bonus: f32,
    pub magical_attack_bonus: f32,
    pub strength: f32,
    pub intelligence: f32,
    /// 原 +204 遍历二十三个附加效果槽求和，完整对象消费者先于此函数提供结果。
    pub appendage_damage_addition: f32,
    pub physical_strength_divisor: f32,
    pub magical_intelligence_divisor: f32,
    /// 原 44ABC0 的参数 0、3、5 返回值，模式 4 跳过其中 3/5。
    pub base_damage_scaling: f64,
    pub physical_stat_scaling: f64,
    pub magical_stat_scaling: f64,
}
impl OffenseContext {
    /// 原返回 x87 寄存器结果，外层 9373F0 才写回 f32；不能在此提前截断整段返回值。
    pub fn resolve(&self) -> f64 {
        let mut value = f64::from(self.damage);
        if self.weapon_damage_apply {
            match self.attack_type {
                0 | 2 => value += f64::from(self.physical_weapon_attack),
                1 => value += f64::from(self.magical_weapon_attack),
                _ => {}
            }
        }
        let mut stored =
            ((f64::from(self.damage_bonus) * f64::from(0.01_f32) + 1.0) * value) as f32;
        let stat = match self.attack_type {
            0 => Some((
                self.physical_attack_bonus,
                self.strength,
                self.physical_stat_scaling,
                self.physical_strength_divisor,
            )),
            1 => Some((
                self.magical_attack_bonus,
                self.intelligence,
                self.magical_stat_scaling,
                self.magical_intelligence_divisor,
            )),
            _ => None,
        };
        if let Some((bonus, stat, scale, divisor)) = stat {
            stored = ((f64::from(bonus) * f64::from(0.01_f32) + 1.0) * f64::from(stored)) as f32;
            let stat = if self.mode == 4 {
                stat
            } else {
                (scale * f64::from(stat)) as f32
            };
            stored = ((f64::from(stat) / f64::from(divisor) + 1.0) * f64::from(stored)) as f32;
        }
        (self.base_damage_scaling * f64::from(stored))
            * (f64::from(self.appendage_damage_addition) + 1.0)
    }
}
