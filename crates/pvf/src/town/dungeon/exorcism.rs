//! 8AD641/8AD684 的抗魔值要求和倍率。原始四整数列仍由 DGN 共用参数表保存。
use super::{DungeonScript, Parameter};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Exorcism {
    required: [i32; 4],
    lower: f32,
    minimum: f32,
    upper: f32,
    maximum: f32,
}

impl DungeonScript {
    /// 495EF2、496990 按难度复制最后写入的脚本值。未声明的列由 49D4A0 初始化为零。
    pub fn exorcism(&self) -> Option<Exorcism> {
        let row = |tag: &str| -> Option<[i32; 4]> {
            self.parameters
                .iter()
                .rev()
                .find_map(|(key, value)| match value {
                    Parameter::Integers(v) if key == tag => v.as_slice().try_into().ok(),
                    _ => None,
                })
        };
        let required = row("[evil]")?;
        // 8AD6AF 以单精度常数乘整数后写回单精度，输出槽顺序为 +480、+490、+488、+498。
        let [lower, minimum, upper, maximum] = row("[evil rate]")
            .unwrap_or_default()
            .map(|n| (f64::from(n) * f64::from(0.01_f32)) as f32);
        Some(Exorcism {
            required,
            lower,
            minimum,
            upper,
            maximum,
        })
    }
}

impl Exorcism {
    /// 493670/4936A0 以当前难度取 +31C 的四个门槛，零值不应用修正。
    pub fn required(&self, difficulty: u8) -> i32 {
        self.required
            .get(usize::from(difficulty))
            .copied()
            .unwrap_or(0)
    }

    /// 493800 接收 493700 汇总后的装备抗魔值。按原 fstp 位置舍入，中间乘除保留精度。
    pub fn multiplier(&self, difficulty: u8, total: i32) -> f32 {
        let required = self.required(difficulty);
        if required == 0 {
            return 1.;
        }
        let ratio = (f64::from(total) / f64::from(required)) as f32;
        if ratio < self.lower {
            return self.minimum;
        }
        if ratio > self.upper {
            return self.maximum;
        }
        if ratio < 1. {
            let slope = if self.lower == 0. {
                f64::from(0.01_f32)
            } else {
                f64::from(self.minimum) / f64::from(self.lower)
            };
            return ((slope * f64::from(ratio)) as f32).max(self.minimum);
        }
        if ratio == 1. {
            return 1.;
        }
        let slope = if self.upper == 0. {
            f64::from(0.01_f32)
        } else {
            f64::from(self.maximum - 1.) / (f64::from(self.upper) - 1.)
        };
        let value = (slope * (f64::from(ratio) - 1.) + 1.) as f32;
        if value < 1. {
            1.
        } else {
            value.min(self.maximum)
        }
    }
}

#[cfg(test)]
include!("exorcism_test.rs");
