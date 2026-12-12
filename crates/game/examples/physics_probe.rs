//! Python 独立验证入口，逐条执行同一公共物理消费者，不启动窗口或用户会话。
use anyhow::Result;
use dnf_game::physics::{GravityParameters, MotionAxis, compute_lift_velocity};
use serde::Deserialize;
use serde_json::json;
use std::io::{self, Read};

#[derive(Deserialize)]
struct Case {
    axis: MotionAxis,
    elapsed_ms: i32,
    allowed: Option<[i32; 2]>,
}
#[derive(Deserialize)]
#[serde(untagged)]
enum Query {
    Gravity {
        gravity: GravityParameters,
        fixed: bool,
    },
    Axis(Case),
    Lift {
        lift: [i32; 3],
    },
}
/// 读取一批确定性物理输入，输出最终轴状态、原返回码及逐步通行查询。
fn main() -> Result<()> {
    let mut input = String::new();
    io::stdin().read_to_string(&mut input)?;
    let cases: Vec<Query> = serde_json::from_str(&input)?;
    let mut results = Vec::new();
    for query in cases {
        if let Query::Gravity { gravity, fixed } = query {
            results.push(json!({"acceleration": gravity.acceleration(fixed)?}));
            continue;
        }
        let Query::Axis(mut case) = query else {
            let Query::Lift {
                lift: [power, weight, jump_speed],
            } = query
            else {
                unreachable!()
            };
            results.push(json!({"velocity": compute_lift_velocity(power, weight, jump_speed)?}));
            continue;
        };
        let mut visited = Vec::new();
        let mut passable = |coordinate| {
            visited.push(coordinate);
            case.allowed
                .is_none_or(|[min, max]| (min..=max).contains(&coordinate))
        };
        let state = case.axis.advance(
            case.elapsed_ms,
            case.allowed
                .map(|_| &mut passable as &mut dyn FnMut(i32) -> bool),
        )?;
        results.push(json!({"axis": case.axis, "state": state as u8, "visited": visited}));
    }
    println!("{}", serde_json::to_string(&results)?);
    Ok(())
}
