//! ATK 声明到公共攻击信息的安装入口，与后续碰撞、受击和伤害消费者共享。
use anyhow::Result;
use dnf_game::attack::AttackInfo;
use serde::Deserialize;
use std::io::{self, Read};

#[derive(Deserialize)]
struct Case {
    raw: Vec<u8>,
    #[serde(default)]
    playback: bool,
}
/// 批量读取脚本并输出安装后的数值和容器，不依赖窗口或职业。
fn main() -> Result<()> {
    let mut input = String::new();
    io::stdin().read_to_string(&mut input)?;
    if std::env::args().nth(1).as_deref() == Some("--armor") {
        let categories: Vec<Vec<usize>> = serde_json::from_str(&input)?;
        let rates: Vec<_> = categories
            .iter()
            .map(|values| dnf_game::combat::damage::DamageEvent::armor_rates(values))
            .collect();
        println!("{}", serde_json::to_string(&rates)?);
        return Ok(());
    }
    let cases: Vec<Case> = serde_json::from_str(&input)?;
    let output: Result<Vec<_>> = cases
        .into_iter()
        .map(|case| {
            if case.playback {
                AttackInfo::from_script(&case.raw)
            } else {
                AttackInfo::from_document(&dnf_pvf::attack::AttackDocument::parse(&case.raw)?)
            }
        })
        .collect();
    println!("{}", serde_json::to_string(&output?)?);
    Ok(())
}
