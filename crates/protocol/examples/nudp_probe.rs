//! 逐行输出生产 NUDPCore 的消息、块和有状态队列，Python 负责独立原版期待值。
use anyhow::{Context, Result};
use dnf_protocol::nudp::{Block, NUDPCore, PeerMessage};
use serde_json::{Value, json};
use std::io::{self, BufRead};

/// 每行创建独立对象，乱序、丢包、ACK 和移除均走生产状态机。
fn main() -> Result<()> {
    for line in io::stdin().lock().lines() {
        let input: Value = serde_json::from_str(&line?)?;
        let output = match input["op"].as_str().context("op missing")? {
            "message" => {
                let message: PeerMessage = serde_json::from_value(input["message"].clone())?;
                let bytes = message.encode();
                json!({"bytes":bytes,"decoded":PeerMessage::decode(&bytes)?})
            }
            "block" => {
                let block: Block = serde_json::from_value(input["block"].clone())?;
                let bytes = block.encode()?;
                json!({"bytes":bytes,"decoded":Block::decode_all(&bytes)?})
            }
            "core" => {
                let mut core = NUDPCore::new(serde_json::from_value(input["local"].clone())?)?;
                for slot in input["peers"].as_array().context("peers missing")? {
                    core.register(serde_json::from_value(slot.clone())?)?;
                }
                let mut trace = Vec::new();
                for event in input["events"].as_array().context("events missing")? {
                    let slot = event["slot"].as_u64().unwrap_or(0) as u8;
                    let now = event["now"].as_u64().unwrap_or(0) as u32;
                    let result: Result<Value> =
                        match event["type"].as_str().context("event missing")? {
                            "send" => core
                                .send(
                                    slot,
                                    &serde_json::from_value::<Vec<u8>>(event["bytes"].clone())?,
                                    event["reliable"].as_bool().unwrap_or(true),
                                    now,
                                )
                                .map(|packets| json!(packets)),
                            "receive" => core
                                .receive(
                                    slot,
                                    &serde_json::from_value::<Vec<u8>>(event["bytes"].clone())?,
                                )
                                .map(|bytes| json!(bytes)),
                            "update" => core.update(now).map(|packets| json!(packets)),
                            "remove" => {
                                core.remove(slot);
                                Ok(Value::Null)
                            }
                            "register" => core.register(slot).map(|()| Value::Null),
                            "mtu" => core
                                .set_mtu(slot, event["mtu"].as_u64().context("MTU missing")? as u32)
                                .map(|()| Value::Null),
                            _ => anyhow::bail!("unknown probe event"),
                        };
                    let output = match result {
                        Ok(value) => json!({"value":value}),
                        Err(error) => json!({"error":error.to_string()}),
                    };
                    trace.push(json!({"result":output,"deliveries":core.drain().collect::<Vec<_>>(),"pending":core.pending()}));
                }
                json!({"trace":trace})
            }
            _ => anyhow::bail!("unknown probe operation"),
        };
        println!("{output}");
    }
    Ok(())
}
