//! 原 936960 的防御减伤消费者；模式等级与规则项显式输入，不能套用其它版本公式。
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct DefenseContext {
    pub attack_type: i32,
    pub mode: i8,
    pub defender_level: i8,
    /// 原模式 6/7 分别从两张短整数规则表取等级；索引由游戏规则装载层解析。
    pub mode6_level: i16,
    pub mode7_level: i16,
    pub physical_defense: i32,
    pub physical_defense_bonus: i32,
    pub physical_flat_reduction: f32,
    pub magical_defense: i32,
    pub magical_defense_bonus: i32,
    pub magical_flat_reduction: f32,
    pub physical_level_coefficient: f32,
    pub magical_level_coefficient: f32,
    pub double_level_term: bool,
    /// 原 44ABC0(target, 1) 的结果；完整模式属性缩放由公共规则消费者提供。
    pub defense_scaling: f64,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct DefenseReduction {
    pub defense_rate: f32,
    pub flat_reduction: f32,
}
impl DefenseContext {
    /// 原整数先 FILD 精确载入，直到防御及模式缩放的显式写回才转 f32，分母保留原寄存器精度。
    pub fn resolve(&self) -> DefenseReduction {
        let level = match self.mode {
            4 => 50,
            6 => i32::from(self.mode6_level),
            7 => i32::from(self.mode7_level),
            _ => i32::from(self.defender_level),
        };
        let (defense, bonus, coefficient, flat) = match self.attack_type {
            0 => (
                self.physical_defense,
                self.physical_defense_bonus,
                self.physical_level_coefficient,
                self.physical_flat_reduction,
            ),
            1 => (
                self.magical_defense,
                self.magical_defense_bonus,
                self.magical_level_coefficient,
                self.magical_flat_reduction,
            ),
            _ => (0, 0, 0.0, 0.0),
        };
        let base = (f64::from(defense) * (f64::from(bonus) * f64::from(0.01_f32) + 1.0)) as f32;
        let scaled = (self.defense_scaling * f64::from(base)) as f32;
        let mut coefficient = f64::from(coefficient);
        if self.double_level_term {
            coefficient += coefficient;
        }
        let denominator = (coefficient * f64::from(level) + f64::from(scaled)).max(1.0);
        let rate = if scaled < 0.0 && level < 10 {
            f64::from(scaled) * f64::from(0.0025_f32)
        } else {
            f64::from(scaled) / denominator
        };
        DefenseReduction {
            defense_rate: rate as f32,
            flat_reduction: flat * 0.01_f32,
        }
    }
}
