//! Python 验证 CNCommandChecker 的独立入口；不依赖任何界面或职业实现。
use anyhow::Result;
use dnf_game::character::{StateRequest, StateRequestQueue, input::CharacterCommandBindings};
use dnf_game::command::{CNCommandChecker, KeyCommand, STKeyHistoryUnit};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Read},
};

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Query {
    CharacterBindings {
        frames: Vec<Frame>,
    },
    StateQueue {
        object_flags: u32,
        enabled: bool,
        initial: Option<StateRequest>,
        operations: Vec<StateOperation>,
    },
    Evaluate {
        command: KeyCommand,
        history: Vec<STKeyHistoryUnit>,
        now_ms: i32,
    },
    Parse {
        tokens: Vec<String>,
        indexes: BTreeMap<String, i32>,
    },
    Replay {
        key_index: String,
        commands: Vec<KeyCommand>,
        frames: Vec<Frame>,
    },
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum StateOperation {
    Request {
        state: u8,
        arguments: Vec<i32>,
        priority: i32,
        controlling: bool,
        force: bool,
    },
    Sent,
    Acknowledge {
        state: u8,
    },
}
#[derive(Deserialize)]
struct Frame {
    now_ms: i32,
    pressed: BTreeSet<i32>,
}
/// 批量执行原指令语义，返回完整状态或按帧历史，供 Python 对照同版本原机器码。
fn main() -> Result<()> {
    let mut input = String::new();
    io::stdin().read_to_string(&mut input)?;
    let queries: Vec<Query> = serde_json::from_str(&input)?;
    let mut results = Vec::<Value>::new();
    for query in queries {
        results.push(match query {
            Query::CharacterBindings { frames } => {
                let mut checker = CNCommandChecker::new(0..9);
                let bindings = CharacterCommandBindings::initCommandChecker(&mut checker);
                let declarations = checker.commands.clone();
                let mut trace = Vec::new();
                for frame in frames {
                    checker.update(frame.now_ms, &frame.pressed)?;
                    trace.push(json!({"states": checker.commands.iter().map(|command| command.state).collect::<Vec<_>>()}));
                }
                json!({"bindings": bindings, "commands": declarations, "trace": trace})
            }
            Query::StateQueue { object_flags, enabled, initial, operations } => {
                let mut queue = StateRequestQueue::new(object_flags);
                queue.setEnableChangeState(enabled);
                queue.pending = initial;
                let mut trace = Vec::new();
                for op in operations {
                    let accepted = match op {
                        StateOperation::Request { state, arguments, priority, controlling, force } => Some(queue.addSetStatePacket(dnf_game::character::state::CharacterState::from_native(i32::from(state)), arguments, priority, controlling, force)),
                        StateOperation::Sent => { queue.mark_sent(); None },
                        StateOperation::Acknowledge { state } => { queue.acknowledge(dnf_game::character::state::CharacterState::from_native(i32::from(state))); None },
                    };
                    trace.push(json!({"accepted": accepted, "pending": queue.pending}));
                }
                json!(trace)
            }
            Query::Evaluate { mut command, history, now_ms } => {
                command.evaluate(&history, now_ms);
                json!({"state": command.state, "matched": command.matched()})
            }
            Query::Parse { tokens, indexes } => json!(KeyCommand::parse(&tokens, &indexes)?),
            Query::Replay { key_index, commands, frames } => {
                let mut checker = CNCommandChecker::from_key_index(key_index.as_bytes())?;
                for command in commands { checker.register(command); }
                let mut trace = Vec::new();
                for frame in frames {
                    checker.update(frame.now_ms, &frame.pressed)?;
                    trace.push(json!({"history": checker.history, "states": checker.commands.iter().map(|v| v.state).collect::<Vec<_>>()}));
                }
                json!(trace)
            }
        });
    }
    println!("{}", serde_json::to_string(&results)?);
    Ok(())
}
