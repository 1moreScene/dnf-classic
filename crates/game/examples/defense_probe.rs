//! 公共防御减伤和模式等级分支的无窗口入口。
use anyhow::Result;
use dnf_game::combat::defense::DefenseContext;
use serde::Deserialize;
use std::io::{self, Read};

#[derive(Deserialize)]
struct Case {
    #[serde(flatten)]
    context: DefenseContext,
    scaling_bits: u64,
}

/// 批量输出两个减伤率的 f32 位模式，供原消费者逐位检查。
fn main() -> Result<()> {
    let mut input = String::new();
    io::stdin().read_to_string(&mut input)?;
    let cases: Vec<Case> = serde_json::from_str(&input)?;
    let output: Vec<_> = cases
        .into_iter()
        .map(|mut case| {
            case.context.defense_scaling = f64::from_bits(case.scaling_bits);
            let value = case.context.resolve();
            [value.defense_rate.to_bits(), value.flat_reduction.to_bits()]
        })
        .collect();
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
