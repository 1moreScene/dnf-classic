//! 原受击动作时间累计及 PvP STUCK/硬直加成；规则取自原 ETC，不依赖职业。
use crate::numeric::truncate_i32;
use anyhow::{Result, ensure};
use dnf_pvf::{Archive, parameter::EtcParameterDocument};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct DamageMotionBonusRule {
    /// 原 damage motion 1/2、down、overturn 三组权重。
    pub weights: [f32; 3],
    pub magnitude: f32,
    pub time_unit_ms: f32,
    pub reset_after_ms: f32,
}
impl Default for DamageMotionBonusRule {
    /// 原 CF7D10/CF7DE0：前五个保护浮点初始为一，最后一个为零。
    fn default() -> Self {
        Self {
            weights: [1.; 3],
            magnitude: 1.,
            time_unit_ms: 1.,
            reset_after_ms: 0.,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
pub struct DamageMotionBonusRules {
    pub stuck: DamageMotionBonusRule,
    pub hit_recovery: DamageMotionBonusRule,
}
impl DamageMotionBonusRules {
    /// 原 44D202/44D2B7 仅安装对应的六项，不使用另一份备用脚本。
    pub fn load(archive: &Archive) -> Result<Self> {
        Self::from_document(&EtcParameterDocument::parse(
            &archive.read("etc/etcparameter.etc")?,
        )?)
    }
    /// 保留声明次序与重复覆盖；原六次读取遇到标签边界时返回零。
    pub fn from_document(document: &EtcParameterDocument) -> Result<Self> {
        let mut output = Self::default();
        for declaration in &document.declarations {
            let rule = match declaration.tag.as_str() {
                "[pvp stuck bonus by damage motion time]" => &mut output.stuck,
                "[pvp hit recovery bonus by damage motion time]" => &mut output.hit_recovery,
                _ => continue,
            };
            let mut values = [0.; 6];
            for (target, value) in values.iter_mut().zip(&declaration.values) {
                *target = value.float()?;
            }
            *rule = DamageMotionBonusRule {
                weights: [values[0], values[1], values[2]],
                magnitude: values[3],
                time_unit_ms: values[4],
                reset_after_ms: values[5],
            };
        }
        Ok(output)
    }
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct DamageMotionContext {
    /// 原全局模式对象可能为空；为空时不能自动视为禁止。
    pub mode: Option<i32>,
    /// 原 +10927B8；非零绕过模式门，值一另有诊断输出，不参与公式。
    pub mode_override: i32,
}
impl DamageMotionContext {
    pub(crate) const PVP: Self = Self { mode: Some(4), mode_override: 0 };
    /// 原三个入口均使用相同的短路门，普通上下文只在模式四启用。
    pub fn enabled(self) -> bool {
        self.mode_override != 0 || self.mode.is_none_or(|mode| mode == 4)
    }
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub enum DamageMotionCategory {
    Other,
    Damage,
    Down,
    Overturn,
}
impl DamageMotionCategory {
    /// 原 4E1A00 按动作指针比较，两个 damage motion 共用权重零。
    fn index(self) -> i32 {
        match self {
            Self::Other => -1,
            Self::Damage => 0,
            Self::Down => 1,
            Self::Overturn => 2,
        }
    }
}

/// 练习决斗的两项独立开关。重新开启后的第一次有效更新只累计开启后的经过时间。
#[derive(Clone, Copy, Debug, Default)]
enum DamageMotionTracking {
    #[default]
    Active,
    Disabled,
    Resumed(f32),
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct DamageMotionBonusState {
    pub previous_category: i32,
    /// 原上一次本体 +50 计时器的 f32 快照，不是绝对毫秒数。
    pub previous_time_ms: f32,
    pub weighted_time_ms: [f32; 2],
    pub idle_time_ms: [f32; 2],
    /// 练习选择不属于原 4E5380 的字段，原版比对探针始终按两项开启执行。
    #[serde(skip)]
    tracking: [DamageMotionTracking; 2],
}
impl Default for DamageMotionBonusState {
    /// 原 4E5380 将上一类别设为 -1，其余累计和时钟快照清零。
    fn default() -> Self {
        Self {
            previous_category: -1,
            previous_time_ms: 0.,
            weighted_time_ms: [0.; 2],
            idle_time_ms: [0.; 2],
            tracking: Default::default(),
        }
    }
}
impl DamageMotionBonusState {
    /// 4E1A00 先处理 STUCK，再处理硬直恢复。
    pub(crate) fn enabled(&self) -> [bool; 2] {
        self.tracking
            .map(|item| !matches!(item, DamageMotionTracking::Disabled))
    }

    /// 分别撤销加权时间和闲置时间，不重设另一项所依赖的动作类别和时钟。
    pub(crate) fn set_enabled(&mut self, enabled: [bool; 2], now_ms: i32) {
        let previous = self.enabled();
        for (i, on) in enabled.into_iter().enumerate() {
            if on != previous[i] {
                self.weighted_time_ms[i] = 0.;
                self.idle_time_ms[i] = 0.;
                self.tracking[i] = if on {
                    DamageMotionTracking::Resumed(now_ms as f32)
                } else {
                    DamageMotionTracking::Disabled
                };
            }
        }
    }

    /// 原完整 4E1A00 的状态更新；累计上一动作的时间，末尾才保存当前分类。
    pub fn update(
        &mut self,
        current_motion: Option<DamageMotionCategory>,
        context: DamageMotionContext,
        rules: &DamageMotionBonusRules,
        mut actor_elapsed_ms: impl FnMut() -> i32,
    ) -> Result<()> {
        if !context.enabled() {
            return Ok(());
        }
        let Some(current_motion) = current_motion else {
            return Ok(());
        };
        ensure!(
            (-1..=2).contains(&self.previous_category),
            "invalid previous damage motion category"
        );
        for (index, rule) in [&rules.stuck, &rules.hit_recovery].into_iter().enumerate() {
            let now = actor_elapsed_ms() as f32;
            let previous = match self.tracking[index] {
                DamageMotionTracking::Active => self.previous_time_ms,
                DamageMotionTracking::Disabled => continue,
                DamageMotionTracking::Resumed(start) => {
                    self.tracking[index] = DamageMotionTracking::Active;
                    start
                }
            };
            let elapsed = (f64::from(now) - f64::from(previous)) as f32;
            if self.previous_category != -1 {
                let amount = elapsed * rule.weights[self.previous_category as usize];
                self.weighted_time_ms[index] += amount;
                self.idle_time_ms[index] = 0.;
            } else {
                self.idle_time_ms[index] += elapsed;
                if f64::from(truncate_i32(f64::from(rule.reset_after_ms)))
                    <= f64::from(self.idle_time_ms[index])
                {
                    self.weighted_time_ms[index] = 0.;
                }
            }
        }
        self.previous_category = current_motion.index();
        self.previous_time_ms = actor_elapsed_ms() as f32;
        Ok(())
    }
    /// 原共同二次式；倒数与第一次归一化各自写回 f32，最后乘法保留 x87 的 53 位精度。
    fn scaled_time(&self, index: usize, rule: &DamageMotionBonusRule) -> f64 {
        let inverse = (1. / f64::from(rule.time_unit_ms)) as f32;
        let first = (f64::from(self.weighted_time_ms[index]) * f64::from(inverse)) as f32;
        f64::from(self.weighted_time_ms[index])
            * f64::from(inverse)
            * f64::from(first)
            * f64::from(rule.magnitude)
    }
    /// 原 4E1FF0：最终二次式先保存 f32，再乘 D1CAE4 的 f32 0.1 作为 x87 返回值。
    pub fn stuck_bonus(&self, context: DamageMotionContext, rule: &DamageMotionBonusRule) -> f64 {
        if context.enabled() && self.enabled()[0] {
            f64::from(self.scaled_time(0, rule) as f32) * f64::from(0.1_f32)
        } else {
            0.
        }
    }
    /// 原 4E1ED0：直接截断寄存器中的二次式，没有 STUCK 分支的末尾 f32 写回或百分比。
    pub fn hit_recovery_bonus(
        &self,
        context: DamageMotionContext,
        rule: &DamageMotionBonusRule,
    ) -> i32 {
        if context.enabled() && self.enabled()[1] {
            truncate_i32(self.scaled_time(1, rule))
        } else {
            0
        }
    }
}
