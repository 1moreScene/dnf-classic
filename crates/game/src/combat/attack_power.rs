//! 原 4BCCC0 的面板攻击力消费者；基础攻击字段与四维分开，不能把面板结果再次送入伤害链。
use crate::numeric::truncate_i32;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct AttackPowerContext {
    /// 原物理零、魔法一；其它类型在此入口得到零。
    pub attack_type: i32,
    pub mode: i8,
    /// 原 4C45E0/4C46C0 已取整并钳制的基础攻击，不是最终面板攻击。
    pub base_attack: i32,
    /// 原 4C43D0/4C4440 已取整并钳制的力量/智力。
    pub primary_stat: i32,
    /// 来自 EtcParameter [damage fomula constant] 的物理/魔法四维除数。
    pub stat_divisor: f32,
    /// 原属性 +360/+370 与独立公共除数 +108C9A8，保留整数先转 f32 的边界。
    pub bonus: i32,
    pub bonus_divisor: f32,
    pub stat_scaling: f64,
    pub base_scaling: f64,
}
impl AttackPowerContext {
    /// 原单精度写回依次位于四维缩放、四维乘攻击、百分比乘攻击；最后一次才执行 CRT 截断。
    pub fn resolve(&self) -> i32 {
        if !matches!(self.attack_type, 0 | 1) {
            return truncate_i32(self.base_scaling * 0.0);
        }
        let stat = if self.mode == 4 {
            self.primary_stat as f32
        } else {
            (self.stat_scaling * f64::from(self.primary_stat as f32)) as f32
        };
        let attack = ((f64::from(stat) / f64::from(self.stat_divisor) + 1.0)
            * f64::from(self.base_attack as f32)) as f32;
        let attack = ((f64::from(self.bonus as f32) / f64::from(self.bonus_divisor) + 1.0)
            * f64::from(attack)) as f32;
        truncate_i32(self.base_scaling * f64::from(attack))
    }
}
