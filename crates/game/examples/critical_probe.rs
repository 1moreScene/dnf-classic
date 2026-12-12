//! 公共暴击结算与随机状态的确定性无窗口入口。
use anyhow::Result;
use dnf_game::{combat::critical::CriticalHitContext, random::SeededRandom};
use serde::Deserialize;
use std::io::{self, Read};

#[derive(Deserialize)]
struct Case {
    context: CriticalHitContext,
    damage: f32,
    seed: u32,
}
/// 输出伤害位模式与最终种子，避免以十进制近似掩盖数值顺序差异。
fn main() -> Result<()> {
    let mut input = String::new();
    io::stdin().read_to_string(&mut input)?;
    let cases: Vec<Case> = serde_json::from_str(&input)?;
    let output:Vec<_>=cases.into_iter().map(|mut case| {
        let mut random=SeededRandom {seed:case.seed};
        let critical=case.context.apply(&mut case.damage,&mut random);
        serde_json::json!({"critical":critical,"damage_bits":case.damage.to_bits(),"seed":random.seed})
    }).collect();
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
