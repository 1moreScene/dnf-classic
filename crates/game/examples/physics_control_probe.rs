//! 原物理写入控制与减速时间的无窗口入口。
use anyhow::Result;
use dnf_game::physics::control::PhysicsControlState;
use serde::Deserialize;
use serde_json::json;
use std::io::{self, Read};

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Operation {
    Velocity { axis: usize, value: f32 },
    Acceleration { axis: usize, value: i32 },
    Remaining { axis: usize, value: i32 },
    Stop { axis: usize },
}
#[derive(Deserialize)]
struct Case {
    state: PhysicsControlState,
    operations: Vec<Operation>,
}
/// 按原顺序执行操作，输出每步三轴、同步标记和速度位模式。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let mut output = Vec::new();
    for mut case in cases {
        let mut trace = Vec::new();
        for operation in case.operations {
            match operation {
                Operation::Velocity { axis, value } => {
                    case.state.set_velocity(axis, value)?;
                }
                Operation::Acceleration { axis, value } => {
                    case.state.set_acceleration(axis, value)?;
                }
                Operation::Remaining { axis, value } => {
                    case.state.set_acceleration_remaining(axis, value)?;
                }
                Operation::Stop { axis } => {
                    case.state.stop_acceleration_at_zero_velocity(axis)?;
                }
            }
            trace.push(json!({"state": case.state, "velocity_bits": case.state.axes.map(|axis| axis.velocity.to_bits())}));
        }
        output.push(trace);
    }
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
