//! 公共攻击基础数值及原显式精度边界的无窗口入口。
use anyhow::Result;
use dnf_game::combat::offense::OffenseContext;
use serde::Deserialize;
use std::io::{self, Read};

#[derive(Deserialize)]
struct Case {
    #[serde(flatten)]
    context: OffenseContext,
    scaling_bits: [u64; 3],
}

/// 输出原函数未转为 f32 的返回值位模式，避免掩盖外层写回之前的差异。
fn main() -> Result<()> {
    let mut input = String::new();
    io::stdin().read_to_string(&mut input)?;
    let cases: Vec<Case> = serde_json::from_str(&input)?;
    let output: Vec<_> = cases
        .into_iter()
        .map(|mut case| {
            [
                case.context.base_damage_scaling,
                case.context.physical_stat_scaling,
                case.context.magical_stat_scaling,
            ] = case.scaling_bits.map(f64::from_bits);
            case.context.resolve().to_bits()
        })
        .collect();
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
