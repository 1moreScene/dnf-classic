//! 原公共动作完成、转向与帧定位链的无窗口消费者。
use anyhow::Result;
use dnf_game::character::{StateRequestQueue, lifecycle::CommonActionLifecycle};
use serde::Deserialize;
use std::io::{self, Read};

#[derive(Deserialize)]
struct Case {
    lifecycle: CommonActionLifecycle,
    queue: StateRequestQueue,
}
/// 批量输出共享请求队列和有序副作用，由独立原机器码夹具检查。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let output: Vec<_> = cases
        .into_iter()
        .map(|mut case| {
            let effects = case.lifecycle.process_completion(&mut case.queue);
            serde_json::json!({"queue":case.queue,"effects":effects})
        })
        .collect();
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
