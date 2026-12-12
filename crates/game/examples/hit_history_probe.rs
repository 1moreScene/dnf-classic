//! 公共命中历史、归属转交及重复时钟的无窗口入口。
use anyhow::Result;
use dnf_game::combat::hit_history::CollisionHitHistories;
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    io::{self, Read},
};

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Operation {
    Contains {
        attacker: u32,
        target: Option<u32>,
    },
    Record {
        attacker: u32,
        target: Option<u32>,
    },
    Repeat {
        attacker: u32,
        target: u32,
        already_hit: bool,
        now_ms: i32,
    },
    Reset {
        object: u32,
    },
}
#[derive(Deserialize)]
struct Case {
    owners: BTreeMap<u32, u32>,
    operations: Vec<Operation>,
}
/// 输出每步结果和实际历史，验证多个目标、从属对象与攻击重置的生命周期。
fn main() -> Result<()> {
    let mut input = String::new();
    io::stdin().read_to_string(&mut input)?;
    let cases: Vec<Case> = serde_json::from_str(&input)?;
    let output: Result<Vec<_>> = cases
        .into_iter()
        .map(|case| {
            let mut histories = CollisionHitHistories::from_owners(case.owners)?;
            let mut trace = Vec::new();
            for operation in case.operations {
                let result = match operation {
                    Operation::Contains { attacker, target } => {
                        Some(histories.contains(attacker, target)?)
                    }
                    Operation::Record { attacker, target } => {
                        histories.record(attacker, target)?;
                        None
                    }
                    Operation::Repeat {
                        attacker,
                        target,
                        already_hit,
                        now_ms,
                    } => {
                        Some(histories.repeat_hit_blocked(attacker, target, already_hit, now_ms)?)
                    }
                    Operation::Reset { object } => {
                        histories.reset_for_attack(object)?;
                        None
                    }
                };
                trace.push(serde_json::json!({"result":result,"objects":histories.objects}));
            }
            Ok(trace)
        })
        .collect();
    println!("{}", serde_json::to_string(&output?)?);
    Ok(())
}
