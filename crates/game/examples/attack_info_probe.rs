//! ATK 声明到公共攻击信息的安装入口，与后续碰撞、受击和伤害消费者共享。
use anyhow::Result;
use dnf_game::attack::AttackInfo;
use serde::Deserialize;
use std::io::{self, Read};

#[derive(Deserialize)]
struct Case {
    raw: Vec<u8>,
}
/// 批量读取脚本并输出安装后的数值和容器，不依赖窗口或职业。
fn main() -> Result<()> {
    let mut input = String::new();
    io::stdin().read_to_string(&mut input)?;
    let cases: Vec<Case> = serde_json::from_str(&input)?;
    let output: Result<Vec<_>> = cases
        .into_iter()
        .map(|case| AttackInfo::from_document(&dnf_pvf::attack::AttackDocument::parse(&case.raw)?))
        .collect();
    println!("{}", serde_json::to_string(&output?)?);
    Ok(())
}
