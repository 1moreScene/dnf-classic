//! 公共独立攻击规则和所有者分支的确定性入口。
use anyhow::Result;
use dnf_game::combat::independent::{IndependentAttackContext, independent_attack_power};
use serde::Deserialize;
use std::io::{self, Read};

#[derive(Deserialize)]
#[serde(untagged)]
enum Case {
    Power {
        level: i32,
        parent_level: i32,
        additional: i32,
        rules: Vec<i32>,
    },
    Context {
        context: IndependentAttackContext,
        additional_power_bits: u64,
        source_flags: u32,
    },
}
/// 返回原未写回 f32 的结果和选择分支，双精度参数通过位模式传递。
fn main() -> Result<()> {
    let mut input = String::new();
    io::stdin().read_to_string(&mut input)?;
    let cases: Vec<Case> = serde_json::from_str(&input)?;
    let output:Vec<_>=cases.into_iter().map(|case|match case {
        Case::Power {level,parent_level,additional,rules}=>serde_json::json!(independent_attack_power(level,parent_level,additional,&rules).to_bits()),
        Case::Context {mut context,additional_power_bits,source_flags}=>{context.additional_power=f64::from_bits(additional_power_bits);serde_json::json!({"bits":context.resolve().to_bits(),"applies":context.applies_to(source_flags)})},
    }).collect();
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
