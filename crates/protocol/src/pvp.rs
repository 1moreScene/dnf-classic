//! WorldAndPvpPackets.BuildPvpSeatsBody 与 42E8BD…42EA55 的座位通知。
use crate::{Frame, Reader, name_bytes, put_string};
use anyhow::{Result, ensure};
#[cfg(test)]
mod practice_test;

pub const PVP_ROOMS: u16 = 41;
pub const PVP_ROOM_STATE: u16 = 42;
pub const PVP_SEATS: u16 = 43;

#[derive(Clone, Copy, Debug)]
pub struct PvpSeatInfo {
    pub seat: u8,
    pub team: u8,
    pub actor: u16,
}

impl PvpSeatInfo {
    /// A2EFD0 统一识别分队观察席和个人观察席，空位与封闭席均不属于观察者。
    pub fn observer(self) -> bool {
        matches!(self.team, 3 | 4)
    }

    /// 56BF10、56C5AA 传给角色虚方法 +1CC 的组号。个人席彼此独立，两种观察席同组。
    pub fn group(self) -> Option<u8> {
        match self.team {
            0 => Some(self.seat + 3),
            1 | 2 => Some(self.team - 1),
            _ if self.observer() => Some(2),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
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
        let count = r.u8()?;
        ensure!(count <= 8, "too many seats");
        let mut seen = 0u8;
        for _ in 0..count {
            let seat = r.u8()?;
            ensure!(seat < 8 && seen & (1 << seat) == 0, "invalid PVP seat");
            seen |= 1 << seat;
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
#[derive(Clone, Debug)]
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
            let name = (title == 0).then(|| r.gbk_string(30)).transpose()?;
            let mut state = PvpRoomState::fields(&mut r, room)?;
            let mut changes = Vec::with_capacity(8);
            for seat in 0..8 {
                changes.push(PvpSeatInfo {
                    seat,
                    team: r.u8()?,
                    actor: r.u16()?,
                });
            }
            let password = flag(&mut r)?;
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

pub const READY: u16 = 44;
pub const START: u16 = 45;
pub const DEAD: u16 = 46;
pub const RESULT: u16 = 47;
pub const RECORD: u16 = 48;
pub const TURN_PLAYER: u16 = 124;
pub const REQUEST_FIGHT: u16 = 125;
pub const REVIVE: u16 = 132;
pub const HEART_BEAT: u16 = 120;
pub const PVP_REQUEST_FIGHT: u16 = 122;
pub const CHANNELS: u16 = 208;
pub const START_REQUEST: u16 = 209;
/// 42E249 → 56C02E 写入房间模式，A99AE3 以 5 选择练习界面。仅由命令 53 的末位开启。
pub const PRACTICE: u8 = 5;
// 4186DC…418719，命令 56 的三种失败原因。
pub const INVALID_TEAM_SIZE: u8 = 14;
pub const READY_UNCHANGED: u8 = 18;
pub const NOT_ALL_READY: u8 = 22;
pub const EMPTY: u16 = u16::MAX;
pub const CLOSED: u8 = 0xfe;
pub const OPEN: u8 = 0xff;

/// 只接受两个合法的布尔编码，避免缺少口令时错误消费后续字段。
fn flag(r: &mut Reader<'_>) -> Result<bool> {
    let v = r.u8()?;
    ensure!(v <= 1, "invalid PVP flag");
    Ok(v != 0)
}

/// 口令上限按客户端编码字节计算。
fn password(r: &mut Reader<'_>) -> Result<String> {
    if flag(r)? {
        r.gbk_string(8)
    } else {
        Ok(String::new())
    }
}

/// 53、54 共用条件口令段。房间快照只携带是否设密。
fn put_password(out: &mut Vec<u8>, value: &str) -> Result<()> {
    out.push(u8::from(!value.is_empty()));
    if !value.is_empty() {
        let bytes = name_bytes(value)?;
        ensure!(bytes.len() <= 8, "PVP password too long");
        put_string(out, &bytes);
    }
    Ok(())
}

/// 418364…4184B0 的频道应答。只携带学校统计，普通频道表另从 PVF 读取。
#[derive(Default)]
pub struct PvpChannels {
    pub school: u32,
    pub rows: Vec<[u32; 3]>,
}

impl PvpChannels {
    /// 完整读取成功响应中的学校编号与变长统计。
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        ensure!(r.u8()? == 1, "PVP channels rejected");
        let school = r.u32()?;
        let mut rows = Vec::new();
        for _ in 0..r.u8()? {
            rows.push([r.u32()?, r.u32()?, r.u32()?]);
        }
        r.finish()?;
        Ok(Self { school, rows })
    }
    /// 学校字段不参与频道号分配，没有活动时行数为零。
    pub fn body(&self) -> Result<Vec<u8>> {
        let mut out = vec![1];
        out.extend(self.school.to_le_bytes());
        out.push(self.rows.len().try_into()?);
        for row in &self.rows {
            for n in row {
                out.extend(n.to_le_bytes());
            }
        }
        Ok(out)
    }
}

/// 49 号通知触发 61 号报告。430180…4303E4 只确认三段的写入次序和宽度。
pub struct PvpRankReport {
    pub counters: [u16; 11],
    pub totals: [u32; 10],
    pub tail: [u16; 2],
}

pub enum Command {
    Channels,
    HeartBeat,
    RequestFight,
    Create {
        title: u8,
        name: String,
        map: u16,
        password: String,
        practice: bool,
    },
    Join {
        room: u16,
        password: String,
    },
    Seat(u8, u8),
    Ready(bool),
    Mode(u8),
    Die(u16),
    TimeOut([u32; 8]),
    End,
    Rank(PvpRankReport),
    Map(u16),
    Quick(u8),
    Start,
}
impl Command {
    /// 61 是独立的排名报告，不与比赛结束确认混用。
    pub fn handles(op: u16) -> bool {
        matches!(
            op,
            53..=62 | 101 | HEART_BEAT | PVP_REQUEST_FIGHT | CHANNELS | START_REQUEST
        )
    }
    /// 按 B3CA20 的命令号和 B3CB00 的每次写入宽度还原。所有修改都在完整解码之后。
    pub fn parse(f: &Frame) -> Result<Self> {
        let mut r = Reader::new(&f.body);
        let cmd = match f.opcode {
            CHANNELS => Self::Channels,
            HEART_BEAT => Self::HeartBeat,
            PVP_REQUEST_FIGHT => Self::RequestFight,
            53 => {
                let title = r.u8()?;
                ensure!(title <= 127, "invalid PVP title");
                let name = if title == 0 {
                    r.gbk_string(29)?
                } else {
                    String::new()
                };
                ensure!(title != 0 || !name.is_empty(), "empty PVP title");
                Self::Create {
                    title,
                    name,
                    map: r.u16()?,
                    password: password(&mut r)?,
                    practice: flag(&mut r)?,
                }
            }
            54 => Self::Join {
                room: r.u16()?,
                password: password(&mut r)?,
            },
            55 => {
                let seat = r.u8()?;
                let state = r.u8()?;
                ensure!(
                    seat < 8 && matches!(state, 0..=4 | CLOSED | OPEN),
                    "invalid seat"
                );
                Self::Seat(seat, state)
            }
            56 => Self::Ready(flag(&mut r)?),
            57 => {
                let mode = r.u8()?;
                ensure!(mode <= 4, "invalid mode");
                Self::Mode(mode)
            }
            58 => Self::Die(r.u16()?),
            59 => {
                let mut values = [0; 8];
                for v in &mut values {
                    *v = r.u32()?;
                }
                Self::TimeOut(values)
            }
            60 => Self::End,
            61 => {
                let mut counters = [0; 11];
                let mut totals = [0; 10];
                let mut tail = [0; 2];
                for x in &mut counters {
                    *x = r.u16()?;
                }
                for x in &mut totals {
                    *x = r.u32()?;
                }
                for x in &mut tail {
                    *x = r.u16()?;
                }
                Self::Rank(PvpRankReport {
                    counters,
                    totals,
                    tail,
                })
            }
            62 => Self::Map(r.u16()?),
            101 => Self::Quick(r.u8()?),
            START_REQUEST => Self::Start,
            _ => anyhow::bail!("unknown PVP command"),
        };
        r.padding()?;
        Ok(cmd)
    }
    /// 和频道连接的 send 共用正文，不在这里加传输头或填充。
    pub fn body(&self) -> Result<(u16, Vec<u8>)> {
        let mut out = Vec::new();
        let op = match self {
            Self::Channels => CHANNELS,
            Self::HeartBeat => HEART_BEAT,
            Self::RequestFight => PVP_REQUEST_FIGHT,
            Self::Create {
                title,
                name,
                map,
                password,
                practice,
            } => {
                out.push(*title);
                if *title == 0 {
                    put_string(&mut out, &name_bytes(name)?);
                }
                out.extend(map.to_le_bytes());
                put_password(&mut out, password)?;
                out.push((*practice).into());
                53
            }
            Self::Join { room, password } => {
                out.extend(room.to_le_bytes());
                put_password(&mut out, password)?;
                54
            }
            Self::Seat(n, v) => {
                out.extend([*n, *v]);
                55
            }
            Self::Ready(v) => {
                out.push((*v).into());
                56
            }
            Self::Mode(mode) => {
                out.push(*mode);
                57
            }
            Self::Die(id) => {
                out.extend(id.to_le_bytes());
                58
            }
            Self::TimeOut(values) => {
                for v in values {
                    out.extend(v.to_le_bytes())
                }
                59
            }
            Self::End => 60,
            Self::Rank(report) => {
                for v in report.counters {
                    out.extend(v.to_le_bytes());
                }
                for v in report.totals {
                    out.extend(v.to_le_bytes());
                }
                for v in report.tail {
                    out.extend(v.to_le_bytes());
                }
                61
            }
            Self::Map(id) => {
                out.extend(id.to_le_bytes());
                62
            }
            Self::Quick(kind) => {
                out.push(*kind);
                101
            }
            Self::Start => START_REQUEST,
        };
        Ok((op, out))
    }
}

impl PvpRoomState {
    /// 41、42 的五字节公用段使用线路战斗模式。
    fn write(&self, out: &mut Vec<u8>) {
        out.extend([self.state, self.host]);
        out.extend(self.map.to_le_bytes());
        out.push(self.mode);
    }
    /// 42 的状态更新不含标题和座位。
    pub fn body(&self) -> Vec<u8> {
        let mut out = self.room.to_le_bytes().to_vec();
        self.write(&mut out);
        out.extend(self.extra.to_le_bytes());
        out
    }
}
impl PvpSeats {
    /// 43 既允许单席增量也允许完整同步。
    pub fn body(&self) -> Vec<u8> {
        let mut out = self.room.to_le_bytes().to_vec();
        out.extend([self.mode, self.changes.len() as u8]);
        for s in &self.changes {
            out.extend([s.seat, s.team]);
            out.extend(s.actor.to_le_bytes());
        }
        out
    }
}
impl PvpRoomInfo {
    /// 练习房共用通知 41、42 的模式字段，不按自定义标题识别。
    pub fn practice(&self) -> bool {
        self.state.mode == PRACTICE
    }

    /// 八席必须按位置完整输出；禁止压紧中间空位导致发送者编号漂移。
    pub fn list_body<'a>(rows: impl ExactSizeIterator<Item = &'a Self>) -> Result<Vec<u8>> {
        let mut out = u16::try_from(rows.len())?.to_le_bytes().to_vec();
        for room in rows {
            out.extend(room.state.room.to_le_bytes());
            out.push(room.title);
            if room.title == 0 {
                put_string(
                    &mut out,
                    &name_bytes(room.name.as_deref().unwrap_or_default())?,
                );
            }
            room.state.write(&mut out);
            ensure!(room.seats.changes.len() == 8, "incomplete PVP snapshot");
            for (i, s) in room.seats.changes.iter().enumerate() {
                ensure!(i == s.seat as usize, "unordered PVP seats");
                out.push(s.team);
                out.extend(s.actor.to_le_bytes());
            }
            out.push(room.password.into());
            out.extend(room.state.extra.to_le_bytes());
        }
        Ok(out)
    }
    /// 56BD70 按服务器角色编号查找位置，FFFF 不指向角色。
    pub fn seat(&self, id: u16) -> Option<usize> {
        self.seats
            .changes
            .iter()
            .position(|s| id != EMPTY && s.actor == id)
    }
    /// 类型 11 使用当前红蓝席。个人战及观察席没有可投递的红蓝队伍。
    pub fn chat_team(&self, actor: u16) -> Option<u8> {
        let team = self.seats.changes[self.seat(actor)?].team;
        matches!(team, 1 | 2).then_some(team)
    }

    /// A97720、A97911…A97B17。普通决斗频道按实际参战席数判断，观察席不计入准备和分队。
    pub fn check_start(&self, ready: &[bool; 8]) -> Result<(), u8> {
        if self.state.state != 1 {
            return Err(NOT_ALL_READY);
        }
        let mut counts = [0; 3];
        let mut host_playing = false;
        for s in &self.seats.changes {
            if s.actor == EMPTY || s.team > 2 {
                continue;
            }
            if s.seat == self.state.host {
                host_playing = true;
            } else if ready.get(usize::from(s.seat)) != Some(&true) {
                return Err(NOT_ALL_READY);
            }
            counts[usize::from(s.team)] += 1;
        }
        let balanced = match self.state.mode {
            0 | 3 => counts[0] >= 2 && counts[1] == 0 && counts[2] == 0,
            1 | 2 | 4 => counts[0] == 0 && counts[1] != 0 && counts[1] == counts[2],
            _ => false,
        };
        if host_playing && balanced {
            Ok(())
        } else {
            Err(INVALID_TEAM_SIZE)
        }
    }

    /// 56C5AA 与 56BF10 在首次入房和变更席位时写入同一个角色组号。
    pub fn group(&self, actor: u16) -> Option<u8> {
        self.seats.changes[self.seat(actor)?].group()
    }

    /// 56BF90 从完整的八席表跳过空位和封闭席，首个有效席位区分个人战和分队战。
    pub fn team_battle(&self) -> bool {
        self.seats.changes.iter()
            .find(|s| !matches!(s.team, OPEN | CLOSED))
            .is_some_and(|s| !matches!(s.team, 0 | 4))
    }

    /// 56BF90 按个人、组队两种座位值分派，观察席不参与攻击。
    pub fn enemies(&self, a: u16, b: u16) -> bool {
        let (Some(i), Some(j)) = (self.seat(a), self.seat(b)) else {
            return false;
        };
        let [x, y] = [i, j].map(|k| self.seats.changes[k].team);
        i != j && x <= 2 && y <= 2 && (x == 0 || x != y)
    }
}

/// 通知 48。42FDE8 依次读取本人战绩、累计决斗经验、区间、等级和排名标志。
#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct PvpRecord {
    pub wins: u32,
    pub losses: u32,
    pub experience: u32,
    pub lower: u32,
    pub upper: u32,
    pub grade: u8,
    pub rank: u8,
}
impl PvpRecord {
    /// 56D590、56D680 和 56D6D0 在有排名时选用最后五张排名图。
    pub fn sprite_index(&self) -> i32 {
        if self.rank == 0 { i32::from(self.grade) } else { 29 + i32::from(self.rank) }
    }

    /// 选角、换频道与结算均使用 BuildPvpRecordBody 的完整布局。
    pub fn body(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(22);
        for value in [self.wins, self.losses, self.experience, self.lower, self.upper] {
            out.extend(value.to_le_bytes());
        }
        out.extend([self.grade, self.rank]);
        out
    }

    /// 完整读完才允许覆盖本机记录，满级时上下限允许相等。
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let record = Self {
            wins: r.u32()?,
            losses: r.u32()?,
            experience: r.u32()?,
            lower: r.u32()?,
            upper: r.u32()?,
            grade: r.u8()?,
            rank: r.u8()?,
        };
        r.finish()?;
        Ok(record)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Score {
    pub actor: u16,
    pub score: u32,
    pub grade: u8,
    pub experience: u32,
    pub lower: u32,
    pub upper: u32,
    pub kills: u32,
    pub deaths: u32,
}
#[derive(Clone, Debug)]
pub struct PvpResult {
    pub winner: u8,
    pub medal: u32,
    pub rank: u8,
    pub experience_delta: i32,
    pub players: Vec<Score>,
    pub top_actor: u16,
    pub all_killer: u16,
    pub experience: u32,
    pub flag: bool,
}
impl PvpResult {
    /// 42F6D9…42FC29。普通模式和死亡竞赛读取相同长度的逐人段。
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let (winner, medal, rank, experience_delta) = (r.u8()?, r.u32()?, r.u8()?, r.u32()? as i32);
        let count = r.u8()?;
        ensure!(count <= 8, "invalid PVP result count");
        let mut players = Vec::new();
        for _ in 0..count {
            players.push(Score {
                actor: r.u16()?,
                score: r.u32()?,
                grade: r.u8()?,
                experience: r.u32()?,
                lower: r.u32()?,
                upper: r.u32()?,
                kills: r.u32()?,
                deaths: r.u32()?,
            });
        }
        let v = Self {
            winner,
            medal,
            rank,
            experience_delta,
            players,
            top_actor: r.u16()?,
            all_killer: r.u16()?,
            experience: r.u32()?,
            flag: flag(&mut r)?,
        };
        r.finish()?;
        Ok(v)
    }
    /// 42FA3F 与 42FAEE 分别读取榜首、全杀者，个人决斗经验增减在包头。
    pub fn body(&self) -> Vec<u8> {
        let mut out = vec![self.winner];
        out.extend(self.medal.to_le_bytes());
        out.push(self.rank);
        out.extend(self.experience_delta.to_le_bytes());
        out.push(self.players.len() as u8);
        for s in &self.players {
            out.extend(s.actor.to_le_bytes());
            out.extend(s.score.to_le_bytes());
            out.push(s.grade);
            for value in [s.experience, s.lower, s.upper, s.kills, s.deaths] {
                out.extend(value.to_le_bytes());
            }
        }
        out.extend(self.top_actor.to_le_bytes());
        out.extend(self.all_killer.to_le_bytes());
        out.extend(self.experience.to_le_bytes());
        out.push(self.flag.into());
        out
    }
}

/// 434EF1 按队读取出战席位，以及该队每个出战候选的席位和短整数。
#[derive(Clone, Debug)]
pub struct PvpTurn {
    pub active: [u8; 2],
    pub candidates: [Vec<(u8, u16)>; 2],
}
impl PvpTurn {
    /// 逐队校验所有引用的席位和队伍，禁止把观察者选为出战者。
    pub fn parse(body: &[u8], room: &PvpRoomInfo) -> Result<Self> {
        let mut r = Reader::new(body);
        ensure!(r.u8()? == 2, "invalid PVP relay team count");
        let mut turn = Self {
            active: [OPEN; 2],
            candidates: Default::default(),
        };
        for side in 0..2 {
            let valid = |n: u8| {
                room.seats
                    .changes
                    .get(n as usize)
                    .is_some_and(|s| s.actor != EMPTY && s.team == side as u8 + 1)
            };
            let n = r.u8()?;
            ensure!(valid(n) || n == OPEN, "invalid PVP turn");
            turn.active[side] = n;
            let count = r.u8()?;
            ensure!(count <= 8, "invalid candidate count");
            for _ in 0..count {
                let seat = r.u8()?;
                ensure!(valid(seat), "invalid PVP candidate");
                turn.candidates[side].push((seat, r.u16()?));
            }
        }
        r.finish()?;
        Ok(turn)
    }
    /// 候选附加数值没有来源时只发送出战者和空候选段。
    pub fn body(&self) -> Result<Vec<u8>> {
        let mut out = vec![2];
        for (n, rows) in self.active.iter().zip(&self.candidates) {
            out.extend([*n, rows.len().try_into()?]);
            for (seat, value) in rows {
                out.push(*seat);
                out.extend(value.to_le_bytes());
            }
        }
        Ok(out)
    }
}

/// B1DC85、B1DCD6 按 56BC90 的登记人数索引两张跳转表，组队共享剩余次数。
pub fn survival_lives(mode: u8, count: usize) -> Option<u8> {
    match (mode, count) {
        (3, 2..=3) => Some(2),
        (3, 4..=8) => Some(count as u8 - 1),
        (4, 2) => Some(2),
        (4, 4) => Some(5),
        (4, 6) => Some(8),
        (4, 8) => Some(10),
        _ => None,
    }
}
