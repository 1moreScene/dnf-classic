//! 怪物与角色联机用例共用的角色候选。
use crate::action::{Candidate, Key, Kind};

/// 与房间每帧安装的角色候选保持相同的身份和队伍。
pub(super) fn character(id: u16, seat: u8, position: [i32; 3]) -> Candidate {
    let identity = [0x111, id];
    Candidate {
        key: Key::Character(identity),
        network: Some(identity),
        kind: Kind::Character(seat),
        team: Some(0),
        position,
        right: false,
        level: 60,
        hp: Some(100),
        max: Some(100),
        mp: None,
        alive: true,
        confused: false,
        master: None,
        ai_target: None,
        attack: None,
        velocity: None,
    }
}
