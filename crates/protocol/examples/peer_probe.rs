//! Python 对照原状态参数编解码的独立入口，不打开网络连接。
use anyhow::Result;
use dnf_protocol::peer::{
    HitPacket, PassiveObjectPacket, SetStatePacket, UseSkillPacket, encode_state_arguments,
};
use serde::Deserialize;
use serde_json::json;
use std::io::{self, Read};

#[derive(Deserialize)]
#[serde(untagged)]
enum Query {
    Hit {
        hit: HitPacket,
    },
    HitBody {
        hit_body: Vec<u8>,
    },
    Town {
        town_position: dnf_protocol::town::PositionUpdate,
    },
    TownBody {
        town_position_body: Vec<u8>,
    },
    TownMove {
        town_move: dnf_protocol::town::MoveNotification,
    },
    TownMoveBody {
        town_move_body: Vec<u8>,
    },
    AreaUsers {
        owner: dnf_protocol::town::AreaState,
        area_users: Vec<u8>,
    },
    Skill {
        use_skill: UseSkillPacket,
    },
    SkillBody {
        use_skill_body: Vec<u8>,
    },
    Passive {
        passive: PassiveObjectPacket,
    },
    PassiveBody {
        passive_body: Vec<u8>,
    },
    Packet {
        packet: SetStatePacket,
    },
    Body {
        body: Vec<u8>,
    },
    Arguments {
        arguments: Vec<i32>,
    },
}
/// 批量编码并回读原正文，或严格读取给定网络正文，供 Python 验证长度和边界。
fn main() -> Result<()> {
    let mut input = String::new();
    io::stdin().read_to_string(&mut input)?;
    let queries: Vec<Query> = serde_json::from_str(&input)?;
    let mut results = Vec::new();
    for query in queries {
        results.push(match query {
            Query::Hit {hit}=>{let body=hit.encode_body();json!({"hit":HitPacket::decode_body(&body)?,"body":body})},
            Query::HitBody {hit_body}=>json!({"hit":HitPacket::decode_body(&hit_body)?}),
            Query::Town { town_position } => {
                let body = town_position.body();
                json!({"town_position": dnf_protocol::town::PositionUpdate::parse(&body)?, "body": body})
            }
            Query::TownBody { town_position_body } => json!({"town_position": dnf_protocol::town::PositionUpdate::parse(&town_position_body)?}),
            Query::TownMove { town_move } => {
                let body = town_move.body();
                json!({"town_move": dnf_protocol::town::MoveNotification::parse(&body)?, "body": body})
            }
            Query::TownMoveBody { town_move_body } => json!({"town_move": dnf_protocol::town::MoveNotification::parse(&town_move_body)?}),
            Query::AreaUsers { owner, area_users } => {
                let peers = dnf_protocol::town::area_users(&area_users, &owner)?;
                let body = dnf_protocol::town::area_users_body(&owner, &peers.iter().collect::<Vec<_>>())?;
                json!({"peers": peers, "body": body})
            }
            Query::Skill { use_skill } => {
                let body = use_skill.encode_body();
                json!({"use_skill": UseSkillPacket::decode_body(&body)?, "body": body})
            }
            Query::SkillBody { use_skill_body } => {
                json!({"use_skill": UseSkillPacket::decode_body(&use_skill_body)?})
            }
            Query::Passive { passive } => {
                let body = passive.encode_body()?;
                json!({"passive": PassiveObjectPacket::decode_body(&body)?, "body": body})
            }
            Query::PassiveBody { passive_body } => {
                json!({"passive": PassiveObjectPacket::decode_body(&passive_body)?})
            }
            Query::Packet { packet } => {
                let body = packet.encode_body()?;
                json!({"packet": SetStatePacket::decode_body(&body)?, "body": body})
            }
            Query::Body { body } => json!({"packet": SetStatePacket::decode_body(&body)?}),
            Query::Arguments { arguments } => json!({"bytes": encode_state_arguments(&arguments)}),
        });
    }
    println!("{}", serde_json::to_string(&results)?);
    Ok(())
}
