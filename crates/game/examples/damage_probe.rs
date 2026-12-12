//! 公共伤害完整数值链、外部回调和模式缩放的无窗口入口。
use anyhow::Result;
use dnf_game::combat::damage::{DamageCalculationInput, DamageEnvironment, PvpDamageTarget};
use serde::Deserialize;
use std::io::{self, Read};

#[derive(Deserialize)]
struct Environment {
    source_scaling_bits: [u64; 11],
    target_scaling_bits: [u64; 11],
    live_mode: i32,
    mode_after_callback: Option<i32>,
    target: PvpDamageTarget,
    target_after_callback: Option<PvpDamageTarget>,
    #[serde(skip)]
    calls: Vec<(&'static str, usize)>,
}
impl DamageEnvironment for Environment {
    /// 记录原类别和来源端，以位模式提供真实双精度上下文。
    fn source_scaling(&mut self, category: usize) -> f64 {
        self.calls.push(("source", category));
        f64::from_bits(self.source_scaling_bits[category])
    }
    /// 记录目标端的原类别，避免把同编号的来源/目标缩放混用。
    fn target_scaling(&mut self, category: usize) -> f64 {
        self.calls.push(("target", category));
        f64::from_bits(self.target_scaling_bits[category])
    }
    /// 在原 +33C 所在的位置改变测试上下文，验证后段读取实时模式及 HP。
    fn on_defense_applied(&mut self) {
        self.calls.push(("defense", 0));
        if let Some(mode) = self.mode_after_callback {
            self.live_mode = mode;
        }
        if let Some(target) = self.target_after_callback {
            self.target = target;
        }
    }
    /// 返回回调之后的实时模式。
    fn live_mode(&self) -> i32 {
        self.live_mode
    }
    /// 返回回调之后的实际目标状态快照。
    fn pvp_target(&self) -> PvpDamageTarget {
        self.target
    }
}
#[derive(Deserialize)]
struct Case {
    input: DamageCalculationInput,
    environment: Environment,
    additional_power_bits: u64,
}
/// 批量输出伤害、暴击、原追加记录与有序公共接口调用，供整函数比较。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let output: Result<Vec<_>> = cases
        .into_iter()
        .map(|mut case| {
            case.input.event.independent.additional_power =
                f64::from_bits(case.additional_power_bits);
            let result = case.input.calculate(&mut case.environment)?;
            Ok(serde_json::json!({"result":result,"calls":case.environment.calls}))
        })
        .collect();
    println!("{}", serde_json::to_string(&output?)?);
    Ok(())
}
