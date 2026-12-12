//! Python 比较原方向、斜向和属性率消费者的无窗口入口。
use anyhow::Result;
use dnf_game::{
    character::movement::{
        MovementAxisParameters, MovementDirection, jumping_parameters, movement_directions,
        running_parameters, walking_parameters,
    },
    command::CNCommandChecker,
};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::BTreeSet,
    io::{self, Read},
};
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Case {
    Axis {
        parameters: MovementAxisParameters,
        direction: MovementDirection,
        diagonal: bool,
        movement_rate: i32,
    },
    Parameters {
        running: bool,
        modifiers: [f32; 2],
        #[serde(default)]
        jumping: bool,
    },
    Directions {
        frames: Vec<Frame>,
        confused: bool,
    },
}
#[derive(Deserialize)]
struct Frame {
    now_ms: i32,
    pressed: BTreeSet<i32>,
}
/// 批量输出公共参数或真实按键历史产生的方向。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let mut output = Vec::new();
    for case in cases {
        output.push(match case {
            Case::Axis {
                parameters,
                direction,
                diagonal,
                movement_rate,
            } => json!(parameters.resolve(direction, diagonal, movement_rate)),
            Case::Parameters {
                running,
                modifiers,
                jumping,
            } => json!(if jumping {
                jumping_parameters(running, modifiers)?
            } else if running {
                running_parameters(modifiers)?
            } else {
                walking_parameters(modifiers)?
            }),
            Case::Directions { frames, confused } => {
                let mut checker = CNCommandChecker::new(0..9);
                let mut trace = Vec::new();
                for frame in frames {
                    checker.update(frame.now_ms, &frame.pressed)?;
                    trace.push(movement_directions(&checker, confused));
                }
                json!(trace)
            }
        });
    }
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
