//! 公共移动控制的无窗口探针，调用实际物理写入和倍率消费者。
use anyhow::Result;
use dnf_game::{
    character::{
        movement::MovementDirection,
        movement_control::{MovementAxisControl, MovementControlState, MovementEnvironment},
    },
    physics::control::PhysicsControlState,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{self, Read},
};

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Operation {
    Parameters {
        axis: usize,
        setting: MovementAxisControl,
    },
    Directions {
        directions: [MovementDirection; 2],
        force: bool,
    },
    Rates {
        sources: [i32; 2],
        fixed_rates: [i32; 2],
        multipliers: [f32; 2],
    },
    MovementRate {
        value: i32,
    },
    AnimationRate {
        value: i32,
    },
    Input {
        directions: [MovementDirection; 2],
    },
    Refresh,
}
#[derive(Deserialize)]
struct Case {
    movement: MovementControlState,
    physics: PhysicsControlState,
    rates: BTreeMap<i32, i32>,
    operations: Vec<Operation>,
    input_directions: [MovementDirection; 2],
}
struct Environment {
    rates: BTreeMap<i32, i32>,
    calls: Vec<Value>,
    input_directions: [MovementDirection; 2],
}
impl MovementEnvironment for Environment {
    /// 提供已求值速度属性，原属性求值本身不由此探针替代实现。
    fn rate_for_source(&mut self, source: i32) -> i32 {
        self.calls.push(json!(["rate", source]));
        *self.rates.get(&source).unwrap_or(&1000)
    }
    /// 此探针保留一个活动主体 ANI，记录原速度位模式。
    fn set_animation_speed(&mut self, percent: f32) -> Result<()> {
        self.calls.push(json!(["speed", percent.to_bits()]));
        Ok(())
    }
    /// 原公共输入方向查询。
    fn input_direction(&mut self, axis: usize) -> MovementDirection {
        self.calls.push(json!(["input", axis]));
        self.input_directions[axis]
    }
}
/// 按原顺序运行多步参数、方向及倍率改变，返回实际轴状态和副作用。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let mut output = Vec::new();
    for mut case in cases {
        let mut environment = Environment {
            rates: case.rates,
            calls: Vec::new(),
            input_directions: case.input_directions,
        };
        let mut trace = Vec::new();
        for operation in case.operations {
            environment.calls.clear();
            match operation {
                Operation::Parameters { axis, setting } => {
                    case.movement
                        .SetStaticMoveInfo(axis, setting, &mut case.physics)?
                }
                Operation::Directions { directions, force } => case.movement.set_directions(
                    directions,
                    force,
                    &mut case.physics,
                    &mut environment,
                )?,
                Operation::Rates {
                    sources,
                    fixed_rates,
                    multipliers,
                } => case.movement.SetStaticSpeedInfo(
                    sources,
                    fixed_rates,
                    multipliers,
                    &mut case.physics,
                    &mut environment,
                )?,
                Operation::MovementRate { value } => {
                    case.movement
                        .set_movement_rate(value, &mut case.physics, &mut environment)?
                }
                Operation::AnimationRate { value } => {
                    case.movement.set_animation_rate(value, &mut environment)?
                }
                Operation::Input { directions } => {
                    environment.input_directions = directions;
                    case.movement
                        .update_input_from_environment(&mut case.physics, &mut environment)?;
                }
                Operation::Refresh => case
                    .movement
                    .refresh_rates(&mut case.physics, &mut environment)?,
            }
            trace.push(json!({"movement":case.movement,"physics":{"state":case.physics,"velocity_bits":case.physics.axes.map(|axis|axis.velocity.to_bits())},"calls":environment.calls}));
        }
        output.push(trace);
    }
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
