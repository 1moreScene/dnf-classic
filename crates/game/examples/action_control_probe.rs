//! 公共动作指令分派的无窗口入口；状态应用和完整场景在其它消费者接入。
use anyhow::Result;
use dnf_game::character::{
    StateRequestQueue,
    actions::{CommonActionControl, CommonCommandMatches},
};
use serde::Deserialize;
use serde_json::json;
use std::io::{self, Read};

#[derive(Deserialize)]
struct Case {
    control: CommonActionControl,
    commands: CommonCommandMatches,
    queue: StateRequestQueue,
}
/// 批量驱动实际公共分派，输出排队状态及预输入计数，供 Python 原指令对照。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let output: Vec<_> = cases
        .into_iter()
        .map(|mut case| {
            case.control
                .process_commands(case.commands, &mut case.queue);
            json!({"queue": case.queue, "attack_buffer": case.control.attack_buffer})
        })
        .collect();
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
