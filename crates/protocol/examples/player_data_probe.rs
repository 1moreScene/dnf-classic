//! 供 Python 独立构造原生通知，验证会话缓存与完整正文往返。
use anyhow::{Context, Result};
use dnf_protocol::{
    inventory::ItemList,
    player::{CharacterDetails, PlayerData},
};
use serde_json::{Value, json};

/// 只接收显式二进制正文及物品类型上下文，不创建账号或发起网络连接。
fn main() -> Result<()> {
    let input = std::env::args()
        .nth(1)
        .context("packet JSON path required")?;
    let source: Value = serde_json::from_slice(&std::fs::read(input)?)?;
    let mut data = PlayerData {
        actor_id: serde_json::from_value(source["actor_id"].clone())?,
        ..Default::default()
    };
    let mut records = Vec::new();
    for action in source["packets"]
        .as_array()
        .context("packet list required")?
    {
        let bytes: Vec<u8> = serde_json::from_value(action["body"].clone())?;
        let opcode: u16 = serde_json::from_value(action["opcode"].clone())?;
        let result = data.receive(opcode, &bytes);
        let encoded = match opcode {
            13 | 14 => ItemList::parse(&bytes, opcode == 13)
                .and_then(|packet| packet.body(opcode == 13))
                .ok(),
            37 => data
                .progress
                .as_ref()
                .filter(|_| result.is_ok())
                .map(|packet| packet.body()),
            2 => CharacterDetails::parse(&bytes).ok().and_then(|packets| {
                (packets.len() == 1)
                    .then(|| packets[0].body().ok())
                    .flatten()
            }),
            _ => None,
        };
        records.push(json!({"error":result.err().map(|error|error.to_string()),"data":data,"local":data.local_details(),"encoded":encoded}));
    }
    let mut typed = Vec::new();
    if let Some(packets) = source["typed_inventory"].as_array() {
        for action in packets {
            let bytes: Vec<u8> = serde_json::from_value(action["body"].clone())?;
            let avatars: Vec<u32> = serde_json::from_value(action["avatars"].clone())?;
            let parsed = ItemList::parse_with(&bytes, false, |id| Ok(avatars.contains(&id)))?;
            let encoded = parsed.body_with(false, |id| Ok(avatars.contains(&id)))?;
            typed.push(json!({"packet":parsed,"encoded":encoded}));
        }
    }
    serde_json::to_writer(std::io::stdout(), &json!({"records":records,"typed":typed}))?;
    Ok(())
}
