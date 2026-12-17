//! WorldAndPvpPackets.BuildPvpSeatsBody 与 42E8BD…42EA55 的座位通知。
use crate::Reader;
use anyhow::{Result, ensure};

pub const PVP_ROOMS: u16 = 41;
pub const PVP_ROOM_STATE: u16 = 42;
pub const PVP_SEATS: u16 = 43;

#[derive(Clone, Copy, Debug)]
pub struct PvpSeatInfo {
    pub seat: u8,
    pub team: u8,
    pub actor: u16,
}

pub struct PvpSeats {
    pub room: u16,
    pub mode: u8,
    pub changes: Vec<PvpSeatInfo>,
}

impl PvpSeats {
    /// 完整读完才提交增量。56BD90 的座位表共八项，FFFF 表示空位。
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let room = r.u16()?;
        let mode = r.u8()?;
        let mut changes = Vec::new();
        for _ in 0..r.u8()? {
            let seat = r.u8()?;
            ensure!(seat < 8, "invalid PVP seat");
            changes.push(PvpSeatInfo {
                seat,
                team: r.u8()?,
                actor: r.u16()?,
            });
        }
        r.finish()?;
        Ok(Self {
            room,
            mode,
            changes,
        })
    }
}

/// WorldAndPvpPackets.WritePvpRoomStateFields。线路模式不等于客户端场景编号。
#[derive(Clone, Copy, Debug)]
pub struct PvpRoomState {
    pub room: u16,
    pub state: u8,
    pub host: u8,
    pub map: u16,
    pub mode: u8,
    pub extra: u32,
}
impl PvpRoomState {
    /// 41 和 42 共用五字节状态段，Extra 在各自记录尾部。
    fn fields(r: &mut Reader<'_>, room: u16) -> Result<Self> {
        Ok(Self {
            room,
            state: r.u8()?,
            host: r.u8()?,
            map: r.u16()?,
            mode: r.u8()?,
            extra: 0,
        })
    }
    /// 42 不携带座位，不能用状态更新覆盖现有观察者。
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let room = r.u16()?;
        let mut state = Self::fields(&mut r, room)?;
        state.extra = r.u32()?;
        r.finish()?;
        Ok(state)
    }
}
pub struct PvpRoomInfo {
    pub title: u8,
    pub name: Option<String>,
    pub state: PvpRoomState,
    pub seats: PvpSeats,
    pub password: bool,
}
impl PvpRoomInfo {
    /// 42E275…42E31E 读取固定八席，带自定义标题时先跳过带长度的客户端文本。
    pub fn parse_list(body: &[u8]) -> Result<Vec<Self>> {
        let mut r = Reader::new(body);
        let mut rooms = Vec::new();
        for _ in 0..r.u16()? {
            let room = r.u16()?;
            let title = r.u8()?;
            let name = (title == 0).then(|| r.string(30)).transpose()?;
            let mut state = PvpRoomState::fields(&mut r, room)?;
            let mut changes = Vec::with_capacity(8);
            for seat in 0..8 {
                changes.push(PvpSeatInfo {
                    seat,
                    team: r.u8()?,
                    actor: r.u16()?,
                });
            }
            let password = r.u8()? != 0;
            state.extra = r.u32()?;
            rooms.push(Self {
                title,
                name,
                state,
                seats: PvpSeats {
                    room,
                    mode: state.mode,
                    changes,
                },
                password,
            });
        }
        r.finish()?;
        Ok(rooms)
    }
}
