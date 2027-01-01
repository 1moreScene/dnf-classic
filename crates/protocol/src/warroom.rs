//! 423620 通知表中的竞争地下城，房间与席位编号独立于普通地下城。
use crate::{Frame, Reader};
use anyhow::{Result, bail, ensure};

// CFD468 初始化 116427C，42E535 在查房前减去这个偏移。
const LEVEL_BASE: u8 = 2;
pub const OPEN: u8 = 0xff;
pub const CLOSED: u8 = 0xfe;
pub const WAIT: u8 = 0;
pub const READY: u8 = 1;
pub const READY_LOCK: u8 = 2;
pub const BATTLE_SPAWN: u8 = 3;
pub const BATTLE_PAUSE: u8 = 4;
pub const RESULT: u8 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Enter(u16),
    Seat(u8, u8),
    Die(u8),
    Quick,
}

impl Command {
    /// 9B572C、57AB92、4DEA38、9B61DA。101 的类型零属于决斗场。
    pub fn parse(f: &Frame) -> Result<Self> {
        ensure!(f.kind == 1, "not a war command");
        let mut r = Reader::new(&f.body);
        let v = match f.opcode {
            93 => Self::Enter(r.u16()?),
            94 => {
                let i = index(&mut r)?;
                let state = r.u8()?;
                ensure!(matches!(state, 0..=2 | OPEN), "invalid war seat request");
                Self::Seat(i, state)
            }
            95 => {
                let attacker = r.u8()?;
                ensure!(attacker < 8 || attacker == OPEN, "invalid last attacker");
                Self::Die(attacker)
            }
            101 if r.u8()? == 1 => Self::Quick,
            _ => bail!("unexpected war command"),
        };
        r.padding()?;
        Ok(v)
    }

    /// 与其他房间命令共用连接的顺序队列，入座结果以通知 89 为准。
    pub fn frame(&self) -> Result<Frame> {
        let (opcode, body) = match *self {
            Self::Enter(id) => (93, id.to_le_bytes().to_vec()),
            Self::Seat(i, state) => (94, vec![i, state]),
            Self::Die(i) => (95, vec![i]),
            Self::Quick => (101, vec![1]),
        };
        let f = Frame {
            kind: 1,
            opcode,
            body,
        };
        Self::parse(&f)?;
        Ok(f)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seat {
    pub state: u8,
    pub actor: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WarRoomInfo {
    pub room: u16,
    pub dungeon_kind: u8,
    /// 房间表中保留从零开始的档号，封包恢复原来的档位偏移。
    pub level_separation: u8,
    pub list_index: u8,
    pub state: u8,
    pub map: u16,
    pub seats: [Seat; 8],
}

impl WarRoomInfo {
    /// 57ABD0 保留原来的八个网络席号。空席与锁定席均不参与战斗。
    pub fn members(&self) -> [Option<u16>; 8] {
        self.seats
            .map(|s| (s.state < CLOSED && s.actor != u16::MAX).then_some(s.actor))
    }

    /// 同一角色在房间内只能有一个席位。
    pub fn seat(&self, actor: u16) -> Option<u8> {
        self.members()
            .iter()
            .position(|s| *s == Some(actor))
            .map(|i| i as u8)
    }

    /// 42EC83 更新整批席位后才决定本机是否已进房，允许单包内换座。
    pub fn update_seats(&mut self, rows: &[(u8, Seat)]) -> Result<()> {
        let mut next = self.seats;
        let mut mask = 0u8;
        for &(i, seat) in rows {
            ensure!(i < 8 && mask & (1 << i) == 0, "invalid war seat update");
            mask |= 1 << i;
            *next
                .get_mut(usize::from(i))
                .ok_or_else(|| anyhow::anyhow!("invalid seat"))? = seat;
        }
        let mut actors = std::collections::BTreeSet::new();
        for s in &next {
            ensure!(
                matches!(s.state, 0..=4 | CLOSED | OPEN),
                "invalid seat state"
            );
            if s.state < CLOSED {
                ensure!(
                    s.actor != u16::MAX && actors.insert(s.actor),
                    "invalid war member"
                );
            }
        }
        self.seats = next;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gain {
    Gold(u32),
    Slot(u16),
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
    GetItem {
        uid: u16,
        actor: u16,
        gain: Option<Gain>,
    },
    Kc(u8, u16),
    Fp(Vec<(u8, u32)>),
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
                    let (dungeon_kind, level_separation, list_index, state, map) = (
                        r.u8()?,
                        r.u8()?
                            .checked_sub(LEVEL_BASE)
                            .ok_or_else(|| anyhow::anyhow!("invalid war level"))?,
                        r.u8()?,
                        r.u8()?,
                        r.u16()?,
                    );
                    let mut seats = [Seat { state: 0, actor: 0 }; 8];
                    for s in &mut seats {
                        *s = seat(&mut r)?;
                    }
                    let mut info = WarRoomInfo {
                        room,
                        dungeon_kind,
                        level_separation,
                        list_index,
                        state,
                        map,
                        seats,
                    };
                    info.update_seats(&[])?;
                    rooms.push(info);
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
            // 42DBA1..42DCE9 仅拾取者收到金币或物品栏槽号。
            93 => Self::GetItem {
                uid: r.u16()?,
                actor: r.u16()?,
                gain: match f.body.len() {
                    4 => None,
                    6 => Some(Gain::Slot(r.u16()?)),
                    8 => Some(Gain::Gold(r.u32()?)),
                    _ => bail!("invalid war pickup"),
                },
            },
            94 => Self::Kc(index(&mut r)?, r.u16()?),
            95 => {
                let (seat, live, coin) = (index(&mut r)?, r.u8()?, r.u8()?);
                ensure!(live <= 1 && coin <= 1, "invalid war life");
                Self::Death {
                    seat,
                    live,
                    coin,
                    kp: r.u16()?,
                    attacker: r.u16()?,
                }
            }
            // 434A40..434AC3 按服务器原顺序交给结果窗口，不在客户端按积分二次排序。
            96 => {
                let mut rows = Vec::new();
                let mut mask = 0u8;
                for _ in 0..r.u8()? {
                    let i = index(&mut r)?;
                    ensure!(mask & (1 << i) == 0, "duplicate ranking seat");
                    mask |= 1 << i;
                    rows.push((i, r.u32()?));
                }
                Self::Fp(rows)
            }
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
                    body.extend([
                        m.dungeon_kind,
                        m.level_separation
                            .checked_add(LEVEL_BASE)
                            .ok_or_else(|| anyhow::anyhow!("invalid war level"))?,
                        m.list_index,
                        m.state,
                    ]);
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
            Self::GetItem { uid, actor, gain } => {
                body.extend(uid.to_le_bytes());
                body.extend(actor.to_le_bytes());
                match gain {
                    Some(Gain::Gold(v)) => body.extend(v.to_le_bytes()),
                    Some(Gain::Slot(v)) => body.extend(v.to_le_bytes()),
                    None => {}
                }
                93
            }
            Self::Fp(rows) => {
                body.push(rows.len().try_into()?);
                for (seat, score) in rows {
                    body.push(*seat);
                    body.extend(score.to_le_bytes());
                }
                96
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

/// 87 全量与 89 增量由传输层和场景共享，禁止一次变更将一个角色放入多个房间。
#[derive(Default)]
pub struct Directory {
    pub rooms: Vec<WarRoomInfo>,
}

impl Directory {
    /// 57B750 按角色反查所属房间，邀请者和本机共用。
    pub fn find(&self, actor: u16) -> Option<&WarRoomInfo> {
        self.rooms.iter().find(|m| m.seat(actor).is_some())
    }

    /// 先在临时记录上检查房号、成员及阶段，再替换当前目录。
    pub fn apply(&mut self, update: Notification) -> Result<()> {
        let mut next = match update {
            Notification::Rooms(rows) => rows,
            Notification::Seats(room, rows) => {
                let mut next = self.rooms.clone();
                let found = next
                    .iter_mut()
                    .find(|r| r.room == room)
                    .ok_or_else(|| anyhow::anyhow!("unknown war room"))?;
                found.update_seats(&rows)?;
                next
            }
            Notification::States(rows) => {
                let mut next = self.rooms.clone();
                let mut seen = std::collections::BTreeSet::new();
                for (room, state) in rows {
                    ensure!(seen.insert(room), "duplicate war room state");
                    next.iter_mut()
                        .find(|r| r.room == room)
                        .ok_or_else(|| anyhow::anyhow!("unknown war room"))?
                        .state = state;
                }
                next
            }
            _ => bail!("not a directory update"),
        };
        let mut members = std::collections::BTreeSet::new();
        let mut rooms = std::collections::BTreeSet::new();
        for m in &mut next {
            ensure!(
                rooms.insert(m.room) && matches!(m.state, WAIT..=RESULT | OPEN),
                "invalid war room"
            );
            m.update_seats(&[])?;
            ensure!(
                m.members().into_iter().flatten().all(|a| members.insert(a)),
                "duplicate war actor"
            );
        }
        self.rooms = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
