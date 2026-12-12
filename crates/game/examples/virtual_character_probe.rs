//! 城镇本地速度、远端校正和点通行消费者的无窗口入口。
use anyhow::Result;
use dnf_game::{
    character::movement::MovementDirection,
    virtual_character::{CNRDVirtualCharacter, decode_direction, town_velocity},
    world::CNRDMap,
};
use serde::Deserialize;
use serde_json::json;
use std::io::{self, Read};

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Case {
    Velocity {
        directions: [MovementDirection; 2],
        multiplier: f32,
    },
    Receive {
        character: CNRDVirtualCharacter,
        position: [i32; 2],
        direction: u8,
        speed: u16,
    },
    Target {
        character: CNRDVirtualCharacter,
    },
    Pass {
        map: Option<CNRDMap>,
        point: [i32; 2],
    },
    Physics {
        character: CNRDVirtualCharacter,
        map: Option<CNRDMap>,
        elapsed_ms: i32,
    },
}
/// 将浮点位模式一并输出，避免 JSON 十进制表示掩盖原截断及单精度存储差异。
fn state(character: &CNRDVirtualCharacter) -> Result<serde_json::Value> {
    let position = dnf_protocol::town::PositionUpdate {
        position: character.position().map(|value| value as u16),
        direction: dnf_game::virtual_character::encode_direction(character.directions)?,
        speed: character.network_speed(),
    };
    Ok(
        json!({"position_bits":character.axes.map(|axis|axis.position.to_bits()),
        "velocity_bits":character.axes.map(|axis|axis.velocity.to_bits()),
        "directions":character.directions,"target":character.target,
        "speed_bits":character.speed_multiplier.to_bits(),"network_speed":character.network_speed(),
        "position_body": position.body()}),
    )
}
/// 批量执行实际城镇移动消费者，独立于窗口、对等网络和副本角色状态。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let mut output = Vec::new();
    for case in cases {
        output.push(match case {
            Case::Velocity {
                directions,
                multiplier,
            } => json!(town_velocity(directions, multiplier)?.map(f32::to_bits)),
            Case::Receive {
                mut character,
                position,
                direction,
                speed,
            } => {
                character.receive_position(position, direction, speed)?;
                json!({"state":state(&character)?,"decoded":decode_direction(direction)})
            }
            Case::Target { mut character } => {
                character.update_target()?;
                state(&character)?
            }
            Case::Pass { map, point } => {
                json!(map.is_none_or(|map| map.in_virtual_movable_area(point[0], point[1])))
            }
            Case::Physics {
                mut character,
                map,
                elapsed_ms,
            } => {
                let results = character.advance_physics(elapsed_ms, map.as_ref())?;
                json!({"state":state(&character)?,"axis_states":results.map(|state|state as u8)})
            }
        });
    }
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
