//! 423620 通知表中的竞争地下城，房间与席位编号独立于普通地下城。
use crate::{Frame, Reader};
use anyhow::{Result, bail, ensure};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seat {
    pub state: u8,
    pub actor: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WarRoomInfo {
    pub room: u16,
    pub dungeon_kind: u8,
    pub level_separation: u8,
    pub list_index: u8,
    pub state: u8,
    pub map: u16,
    pub seats: [Seat; 8],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spawn {
    pub uid: u16,
    pub kind: u8,
    pub level: u8,
    pub sequence: u8,
    pub position: u8,
    pub interval: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WarRoomResult {
    pub finish_point: u8,
    pub sp: u32,
    pub original: u32,
    pub avatar: u32,
    pub premium: u32,
    pub channel: u32,
    pub member: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notification {
    Rooms(Vec<WarRoomInfo>),
    States(Vec<(u16, u8)>),
    Seats(u16, Vec<(u8, Seat)>),
    Start,
    Monsters(u8, Vec<Spawn>),
    Result(WarRoomResult),
    Kc(u8, u16),
    Death {
        seat: u8,
        live: u8,
        coin: u8,
        kp: u16,
        attacker: u16,
    },
}

/// 42E597、42EBFE 按单字节席位状态、双字节角色顺序读取，保留空席哨兵。
fn seat(r: &mut Reader<'_>) -> Result<Seat> {
    Ok(Seat {
        state: r.u8()?,
        actor: r.u16()?,
    })
}

/// 57AA50 的角色数组固定八席。
fn index(r: &mut Reader<'_>) -> Result<u8> {
    let i = r.u8()?;
    ensure!(i < 8, "invalid war seat");
    Ok(i)
}

impl Notification {
    /// 438438 按原通知号索引。先完整读完再交给房间表，拒绝重复席位与怪物 UID。
    pub fn parse(f: &Frame) -> Result<Self> {
        ensure!(f.kind == 0, "not a war notification");
        let mut r = Reader::new(&f.body);
        let n = match f.opcode {
            87 => {
                let mut rooms = vec![];
                let mut keys = std::collections::BTreeSet::new();
                for _ in 0..r.u16()? {
                    let room = r.u16()?;
                    ensure!(keys.insert(room), "duplicate war room");
                    let (dungeon_kind, level_separation, list_index, state, map) =
                        (r.u8()?, r.u8()?, r.u8()?, r.u8()?, r.u16()?);
                    let mut seats = [Seat { state: 0, actor: 0 }; 8];
                    for s in &mut seats {
                        *s = seat(&mut r)?;
                    }
                    rooms.push(WarRoomInfo {
                        room,
                        dungeon_kind,
                        level_separation,
                        list_index,
                        state,
                        map,
                        seats,
                    });
                }
                Self::Rooms(rooms)
            }
            88 => Self::States(
                (0..r.u16()?)
                    .map(|_| Ok((r.u16()?, r.u8()?)))
                    .collect::<Result<_>>()?,
            ),
            89 => {
                let room = r.u16()?;
                let mut changes = Vec::new();
                let mut mask = 0u8;
                for _ in 0..r.u8()? {
                    let i = index(&mut r)?;
                    ensure!(mask & (1 << i) == 0, "duplicate war seat");
                    mask |= 1 << i;
                    changes.push((i, seat(&mut r)?));
                }
                Self::Seats(room, changes)
            }
            90 => Self::Start,
            91 => {
                let limit = r.u8()?;
                let mut rows = vec![];
                let mut ids = std::collections::BTreeSet::new();
                for _ in 0..r.u16()? {
                    let uid = r.u16()?;
                    ensure!(ids.insert(uid), "duplicate war UID");
                    let row = Spawn {
                        uid,
                        kind: r.u8()?,
                        level: r.u8()?,
                        sequence: r.u8()?,
                        position: r.u8()?,
                        interval: r.u16()?,
                    };
                    ensure!(row.kind < 4, "unknown war monster type");
                    rows.push(row);
                }
                Self::Monsters(limit, rows)
            }
            92 => Self::Result(WarRoomResult {
                finish_point: r.u8()?,
                sp: r.u32()?,
                original: r.u32()?,
                avatar: r.u32()?,
                premium: r.u32()?,
                channel: r.u32()?,
                member: r.u32()?,
            }),
            94 => Self::Kc(index(&mut r)?, r.u16()?),
            95 => Self::Death {
                seat: index(&mut r)?,
                live: r.u8()?,
                coin: r.u8()?,
                kp: r.u16()?,
                attacker: r.u16()?,
            },
            _ => bail!("unexpected war notification"),
        };
        r.finish()?;
        Ok(n)
    }

    /// 42E440…42E655、42EE12…42EF85、42FC7E…42FDDE 的对称封送。
    pub fn frame(&self) -> Result<Frame> {
        let mut body = vec![];
        let opcode = match self {
            Self::Rooms(rows) => {
                body.extend(u16::try_from(rows.len())?.to_le_bytes());
                for m in rows {
                    body.extend(m.room.to_le_bytes());
                    body.extend([m.dungeon_kind, m.level_separation, m.list_index, m.state]);
                    body.extend(m.map.to_le_bytes());
                    for s in m.seats {
                        body.push(s.state);
                        body.extend(s.actor.to_le_bytes());
                    }
                }
                87
            }
            Self::States(rows) => {
                body.extend(u16::try_from(rows.len())?.to_le_bytes());
                for (id, v) in rows {
                    body.extend(id.to_le_bytes());
                    body.push(*v);
                }
                88
            }
            Self::Seats(id, rows) => {
                body.extend(id.to_le_bytes());
                body.push(rows.len().try_into()?);
                for (i, s) in rows {
                    body.extend([*i, s.state]);
                    body.extend(s.actor.to_le_bytes());
                }
                89
            }
            Self::Start => 90,
            Self::Monsters(limit, rows) => {
                body.push(*limit);
                body.extend(u16::try_from(rows.len())?.to_le_bytes());
                for m in rows {
                    body.extend(m.uid.to_le_bytes());
                    body.extend([m.kind, m.level, m.sequence, m.position]);
                    body.extend(m.interval.to_le_bytes());
                }
                91
            }
            Self::Result(v) => {
                body.push(v.finish_point);
                for n in [v.sp, v.original, v.avatar, v.premium, v.channel, v.member] {
                    body.extend(n.to_le_bytes());
                }
                92
            }
            Self::Kc(i, n) => {
                body.push(*i);
                body.extend(n.to_le_bytes());
                94
            }
            Self::Death {
                seat,
                live,
                coin,
                kp,
                attacker,
            } => {
                body.extend([*seat, *live, *coin]);
                body.extend(kp.to_le_bytes());
                body.extend(attacker.to_le_bytes());
                95
            }
        };
        let f = Frame {
            kind: 0,
            opcode,
            body,
        };
        Self::parse(&f)?;
        Ok(f)
    }
}
