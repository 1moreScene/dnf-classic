//! 42368A → 438438 通知表中的势力战资料。命令和通知按包类型分派。
mod ghost;
pub use ghost::*;
mod hp;
pub use hp::*;
use crate::Reader;
use anyhow::{Result, ensure};

/// 57F550、57F5D0 共用命令 205，通知 205 仍然是公会基地阶段。
pub const JOIN_POWER_WAR: u16 = 205;
pub const COMPLETE_LOAD_ASSAULT: u16 = 155;
pub const DIE_ASSAULT_PLAYER: u16 = 157;
pub const LOAD_COMPLETE_AFTER_ASSAULT: u16 = 258;
pub const MOVE_ASSAULT_PLACE: u16 = 140;
pub const COMPLETE_LOAD_NOTICE: u16 = 141;
pub const START_ASSAULT: u16 = 142;
pub const DIE_ASSAULT_NOTICE: u16 = 143;
pub const END_ASSAULT: u16 = 144;

/// 4355C3 以原席序解包突袭发起者、被突袭者和在场人员，不信任座位数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assault {
    pub room: u32,
    pub town: u8,
    pub area: u8,
    pub source: u16,
    pub target: u16,
    pub seats: Vec<(u8, u8, u16)>,
    pub observers: Vec<u16>,
}
impl Assault {
    /// B01A75 选择请求类型 5，金币参数保持零。
    pub fn request(target: u16) -> Vec<u8> {
        let mut out = target.to_le_bytes().to_vec();
        out.push(5);
        out.extend(0u32.to_le_bytes());
        out
    }
    /// 435736..435839 按席号、队伍、角色编号写出，观察者另跟一段。
    pub fn body(&self) -> Result<Vec<u8>> {
        let mut out = self.room.to_le_bytes().to_vec();
        out.extend([self.town, self.area]);
        out.extend(self.source.to_le_bytes());
        out.extend(self.target.to_le_bytes());
        out.push(self.seats.len().try_into()?);
        for &(seat, team, id) in &self.seats {
            out.extend([seat, team]);
            out.extend(id.to_le_bytes());
        }
        out.push(self.observers.len().try_into()?);
        for id in &self.observers {
            out.extend(id.to_le_bytes());
        }
        Self::parse(&out)?;
        Ok(out)
    }
    /// 解析完成后才进入加载，拒绝重复角色、越界席位及同队目标。
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let (room, town, area, source, target) = (r.u32()?, r.u8()?, r.u8()?, r.u16()?, r.u16()?);
        let count = r.u8()?;
        ensure!((2..=8).contains(&count), "invalid assault seats");
        let mut seats = Vec::new();
        for _ in 0..count {
            let row = (r.u8()?, r.u8()?, r.u16()?);
            ensure!(
                row.0 < 8
                    && matches!(row.1, 1 | 2)
                    && !seats
                        .iter()
                        .any(|&(seat, _, actor)| seat == row.0 || actor == row.2),
                "invalid assault actor"
            );
            seats.push(row);
        }
        let side = |id| seats.iter().find(|s| s.2 == id).map(|s| s.1);
        ensure!(
            side(source).is_some() && side(target).is_some() && side(source) != side(target),
            "invalid assault pair"
        );
        let observers = (0..r.u8()?).map(|_| r.u16()).collect::<Result<_>>()?;
        r.finish()?;
        Ok(Self {
            room,
            town,
            area,
            source,
            target,
            seats,
            observers,
        })
    }
}
pub const POWER_WAR_INFO: u16 = 243;

/// USERINFO3 的 42462B..4246A8 与命令 243 的 41F95B..41FA2F 共用这段资料。
/// A06A58、A06CD1 的 +21C 为个人势力战点数，A06AAF、A06D16 的 +220 为公会势力战点数。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PowerWarInfo {
    pub personal_points: u16,
    pub guild_points: u32,
    pub signature: Vec<u8>,
    pub flag: u8,
    pub power: u8,
    pub agit: bool,
}

impl PowerWarInfo {
    /// 从已经提交的公会快照取已知字段，其余按参考服的空值发送。
    pub fn from_guild(guild: Option<&super::GuildInfo>) -> Self {
        guild.map_or_else(Self::default, |g| Self {
            guild_points: g.points,
            power: g.power,
            agit: g.agit,
            ..Default::default()
        })
    }

    /// 两个原函数均传 32 给 B3E570。保留签名字节，不按固定长度跨过后续标志。
    pub(crate) fn read(r: &mut Reader<'_>) -> Result<Self> {
        let personal_points = r.u16()?;
        let guild_points = r.u32()?;
        let bytes = r.u32()? as usize;
        ensure!(bytes <= 32, "oversized power signature");
        let signature = r.take(bytes)?.to_vec();
        let flag = r.u8()?;
        let power = r.u8()?;
        let agit = r.u8()?;
        ensure!(power <= 4 && agit <= 1, "invalid power info");
        Ok(Self {
            personal_points,
            guild_points,
            signature,
            flag,
            power,
            agit: agit != 0,
        })
    }

    /// 21C 在结构中扩展为整型，在线上只占两个字节。
    pub(crate) fn write(&self, out: &mut Vec<u8>) -> Result<()> {
        ensure!(
            self.signature.len() <= 32 && self.power <= 4,
            "invalid power info"
        );
        out.extend(self.personal_points.to_le_bytes());
        out.extend(self.guild_points.to_le_bytes());
        crate::put_string(out, &self.signature);
        out.extend([self.flag, self.power, self.agit.into()]);
        Ok(())
    }

    /// 41FA62..41FAF0 的四个时间字段仅在 243 成功应答中出现。
    pub fn reply(&self, schedule: [u8; 4]) -> Result<Vec<u8>> {
        let mut out = vec![1];
        self.write(&mut out)?;
        out.extend(schedule);
        Ok(out)
    }

    /// 41F90A 仅在请求成功时读取角色资料，完整解码后才更新当前玩家。
    pub fn parse_reply(body: &[u8]) -> Result<Option<(Self, [u8; 4])>> {
        let mut r = Reader::new(body);
        if r.u8()? == 0 {
            return Ok(None);
        }
        let info = Self::read(&mut r)?;
        let schedule = r.take(4)?.try_into()?;
        r.finish()?;
        Ok(Some((info, schedule)))
    }
}

impl crate::Client {
    /// ENTER_GAMEWORLD_COMPLETE 在 4353C4 调 57F500。原发包函数限制五秒内只查一次。
    pub fn refresh_power_war(&mut self) -> Result<()> {
        if self
            .player_data
            .power_war
            .last_query
            .is_some_and(|t| t.elapsed().as_millis() < 5000)
        {
            return Ok(());
        }
        self.send(POWER_WAR_INFO, &[])?;
        self.player_data.power_war.last_query = Some(std::time::Instant::now());
        let response = self.wait(1, POWER_WAR_INFO)?;
        if let Some((info, schedule)) = PowerWarInfo::parse_reply(&response.body)? {
            self.player_data.power_war.personal_points = info.personal_points;
            if let Some(g) = &mut self.player_data.guild {
                g.points = info.guild_points;
                g.power = info.power;
                if info.agit {
                    g.agit = true;
                    self.player_data.guild_agit_stage.get_or_insert(1);
                }
            }
            self.player_data.power_war.schedule = (schedule != [0; 4]).then_some(schedule);
        }
        Ok(())
    }
}

pub const EVENT_INFO: u16 = 120;
pub const TOTAL_POWER_WAR_POINT: u16 = 167;
pub const POWER_WAR_START: u16 = 171;
pub const POWER_WAR_END: u16 = 172;
pub const POWER_WAR_START_TIME: u16 = 173;
pub const POWER_WAR_END_TIME: u16 = 174;
pub const POWER_WAR_REWARD_CHARACTER_RANKING: u16 = 196;
pub const POWER_WAR_WINNER_SIDE: u16 = 202;
pub const SERVER_MESSAGE_INFO: u16 = 206;
pub const SERVER_MESSAGE_SEND: u16 = 232;
pub const SERVER_MESSAGE_CHECK: u16 = 233;
pub const EVENT_MESSAGE_LIMIT: usize = 40;
pub const POWER_WAR_POINT_AFTER_ASSAULT: u16 = 214;
pub const POWER_WAR_PROCESS_INFO: u16 = 215;
pub const POWER_WAR_POWER_UP_TIME: u16 = 233;
pub const POWER_WAR_POWER_UP_INFO: u16 = 234;
pub const POWER_WAR_RESULT: u16 = 236;
pub const POWER_WAR_STRAIGHT_VICTORIES: u16 = 237;
pub const POWER_WAR_BAN_ABUSER: u16 = 239;
pub const POWER_WAR_USER_JOIN_INFO: u16 = 244;

/// 434349、434950。活动 44 的两项参数是行号和从 1 开始的等级，任何阵营都可看到公告。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RandomBuff {
    pub kind: u8,
    pub grade: u8,
}

impl RandomBuff {
    const EVENT: u16 = 44;
    pub const TYPES: u8 = 8;
    pub const GRADES: u8 = 4;

    /// 5C0570 的 0 级没有对应脚本数值。无奖励时通知应移除事件。
    fn validate(self) -> Result<Self> {
        ensure!(self.kind < Self::TYPES && (1..=Self::GRADES).contains(&self.grade),
            "invalid power war random buff");
        Ok(self)
    }

    /// 服务器只登记本次实际有参数的活动。空表同样携带末尾的参数数量。
    pub fn event_body(buff: Option<Self>) -> Result<Vec<u8>> {
        let Some(buff) = buff else { return Ok(vec![0; 3]) };
        buff.validate()?;
        let mut b = 1u16.to_le_bytes().to_vec();
        b.extend(Self::EVENT.to_le_bytes());
        b.push(1);
        for part in [Self::EVENT, u16::from(buff.kind), u16::from(buff.grade)] {
            b.extend(part.to_le_bytes());
        }
        Ok(b)
    }

    /// 434882 在活动 9 启用时另读一字节频道数和各两字节的频道号，不能错读为奖励。
    fn read_events(r: &mut Reader<'_>) -> Result<Option<Self>> {
        let mut enabled = false;
        let mut school = false;
        for _ in 0..r.u16()? {
            match r.u16()? {
                Self::EVENT => enabled = true,
                9 => school = true,
                _ => {}
            }
        }
        if school {
            let size = usize::from(r.u8()?) * 2;
            r.take(size)?;
        }
        let mut bonus = None;
        for _ in 0..r.u8()? {
            let (event, kind, grade) = (r.u16()?, r.u16()?, r.u16()?);
            if event == Self::EVENT {
                ensure!(enabled && bonus.is_none(), "inconsistent power war event");
                bonus = Some(Self { kind: kind.try_into()?, grade: grade.try_into()? }.validate()?);
            }
        }
        ensure!(!enabled || bonus.is_some(), "missing power war random buff");
        Ok(bonus)
    }
}

/// 4373D7..4375A3 保存用于城镇雕像的排行资料，装备编号保留原值。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RankedCharacter {
    pub name: String,
    pub level: u8,
    pub job: u8,
    pub growth: u8,
    pub guild_name: String,
    pub guild_id: u32,
    pub equipment: [u32; 10],
}

/// 9F7290 拒绝空串和超过四十个宽字符的留言。9F7554 和 9F71C7 还按当前代码页计输入字节。
pub fn event_message_bytes(text: &str) -> Result<Vec<u8>> {
    let bytes = super::message_bytes(text)?;
    ensure!(
        !bytes.is_empty() && bytes.len() <= EVENT_MESSAGE_LIMIT
            && text.encode_utf16().count() <= EVENT_MESSAGE_LIMIT,
        "invalid event message"
    );
    Ok(bytes)
}

/// 5386A0、5386E0 共用场景配置的角色编号，后者按留言、作者的顺序写两段变长字符串。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventMessage {
    pub place: u8,
    pub message: String,
    pub author: String,
}

impl EventMessage {
    /// 437890 从 206 的每行读编号及两次 B3E570，其他活动 NPC 也可能出现在同一张表。
    pub fn read(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            place: r.u8()?,
            message: r.gbk_string(256)?,
            author: r.gbk_string(256)?,
        })
    }

    /// 232 与 206 的行格式一致，校验完全部文本后才写入。
    pub fn write(&self, b: &mut Vec<u8>) -> Result<()> {
        let message = event_message_bytes(&self.message)?;
        let author = crate::name_bytes(&self.author)?;
        b.push(self.place);
        crate::put_string(b, &message);
        crate::put_string(b, &author);
        Ok(())
    }
}

/// 43647A..436568 与 D12920 的六项成绩，不直接写入个人货币或公会余额。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WarResult {
    pub won: bool,
    pub personal_points: u32,
    pub personal_rank: u32,
    pub guild_points: u32,
    pub guild_rank_points: u32,
    pub guild_rank: u32,
    pub guild_win_points: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    Events(Option<RandomBuff>),
    Points([u32; 2]),
    Start,
    End {
        side: u8,
        actors: Vec<u16>,
    },
    StartTime([u8; 4]),
    EndTime {
        minutes: u8,
        points: [u32; 2],
    },
    Ranking(Vec<RankedCharacter>),
    Messages(u8, Vec<EventMessage>),
    Winner(u8),
    AssaultPoints(u8),
    Process {
        points: [u32; 2],
        personal: u32,
        guild_rank: u32,
        personal_rank: u32,
    },
    PowerUpTime(u32),
    PowerUp([u32; 2]),
    Result(WarResult),
    Victories {
        names: Vec<String>,
        count: u32,
        side: u8,
    },
    Banned,
    Participants([u32; 2]),
}

impl Notice {
    /// 43609A..4366D8、4373D7 和 437801 的字段宽度来自 BC8210、BC8250、BC82A0。
    /// 先完整验证再变化状态，未知通知留给原分派器。
    pub fn parse(opcode: u16, body: &[u8]) -> Result<Option<Self>> {
        let mut r = Reader::new(body);
        let n = match opcode {
            EVENT_INFO => Self::Events(RandomBuff::read_events(&mut r)?),
            TOTAL_POWER_WAR_POINT => Self::Points([r.u32()?, r.u32()?]),
            POWER_WAR_START => Self::Start,
            POWER_WAR_END => Self::End {
                side: r.u8()?,
                actors: (0..r.u16()?).map(|_| r.u16()).collect::<Result<_>>()?,
            },
            POWER_WAR_START_TIME => Self::StartTime([r.u8()?, r.u8()?, r.u8()?, r.u8()?]),
            POWER_WAR_END_TIME => Self::EndTime {
                minutes: r.u8()?,
                points: [r.u32()?, r.u32()?],
            },
            POWER_WAR_REWARD_CHARACTER_RANKING => {
                let mut rows = Vec::new();
                let count = r.u8()?;
                ensure!(count <= 3, "invalid ranking count");
                for _ in 0..count {
                    let mut row = RankedCharacter {
                        name: r.gbk_string(255)?,
                        level: r.u8()?,
                        job: r.u8()?,
                        growth: r.u8()?,
                        guild_name: r.gbk_string(255)?,
                        guild_id: r.u32()?,
                        equipment: [0; 10],
                    };
                    for item in &mut row.equipment {
                        *item = r.u32()?;
                    }
                    rows.push(row);
                }
                Self::Ranking(rows)
            }
            POWER_WAR_WINNER_SIDE => Self::Winner(r.u8()?),
            SERVER_MESSAGE_INFO => Self::Messages(
                r.u8()?,
                (0..r.u8()?).map(|_| EventMessage::read(&mut r)).collect::<Result<_>>()?,
            ),
            POWER_WAR_POINT_AFTER_ASSAULT => Self::AssaultPoints(r.u8()?),
            POWER_WAR_PROCESS_INFO => Self::Process {
                points: [r.u32()?, r.u32()?],
                personal: r.u32()?,
                guild_rank: r.u32()?,
                personal_rank: r.u32()?,
            },
            POWER_WAR_POWER_UP_TIME => Self::PowerUpTime(r.u32()?),
            POWER_WAR_POWER_UP_INFO => Self::PowerUp([r.u32()?, r.u32()?]),
            POWER_WAR_RESULT => Self::Result(WarResult {
                won: r.u8()? != 0,
                personal_points: r.u32()?,
                personal_rank: r.u32()?,
                guild_points: r.u32()?,
                guild_rank_points: r.u32()?,
                guild_rank: r.u32()?,
                guild_win_points: r.u32()?,
            }),
            POWER_WAR_STRAIGHT_VICTORIES => Self::Victories {
                names: (0..r.u8()?).map(|_| r.gbk_string(32)).collect::<Result<_>>()?,
                count: r.u32()?,
                side: r.u8()?,
            },
            // 438438[239] 跳至 43841E，未读取正文。项目只对被判罚者发空通知。
            POWER_WAR_BAN_ABUSER => Self::Banned,
            POWER_WAR_USER_JOIN_INFO => Self::Participants([r.u32()?, r.u32()?]),
            _ => return Ok(None),
        };
        r.finish()?;
        Ok(Some(n))
    }
}

/// CNRDPowerWar 当前场次与城镇展示资料。双方总分、个人分和公会消费点数各自独立。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PowerWar {
    pub schedule: Option<[u8; 4]>,
    last_query: Option<std::time::Instant>,
    pub active: bool,
    /// 只有本人 205 应答能确认进出战区，公会 70 只决定归属。
    pub joined: bool,
    /// 435FE4 更新的 CNUser +214，按本次频道连接的 ActorId 索引。未出现的角色取满血。
    assault_hp: std::collections::BTreeMap<u16, u32>,
    pub points: [u32; 2],
    pub personal: u32,
    /// 命令 243 的个人可用点数，独立于通知 215 的本场成绩。
    pub personal_points: u16,
    pub guild_rank: u32,
    pub personal_rank: u32,
    pub winner: u8,
    pub random_buff: Option<RandomBuff>,
    pub ranking: Vec<RankedCharacter>,
    pub messages: std::collections::BTreeMap<u8, EventMessage>,
    pub result: Option<WarResult>,
}

impl PowerWar {
    /// B26068..B260BF、57F4D0 只为正式加入获胜势力的成员激活活动 44。
    pub fn winner_buff(&self, side: u8) -> Option<RandomBuff> {
        self.random_buff.filter(|_| matches!(side, 1 | 2) && side == self.winner)
    }

    /// 5809A0 开战时仅清场次数据。580A40 结束时保留最后一次分数供成绩消费。
    pub fn apply(&mut self, notice: Notice) {
        match notice {
            Notice::Events(buff) => self.random_buff = buff,
            Notice::Start => {
                self.assault_hp.clear();
                self.active = true;
                self.joined = false;
                self.points = [0; 2];
                self.personal = 0;
                self.guild_rank = 0;
                self.personal_rank = 0;
                self.result = None;
            }
            Notice::Banned => self.joined = false,
            Notice::End { side, .. } => {
                self.assault_hp.clear();
                self.active = false;
                self.joined = false;
                self.winner = side;
                self.schedule = None;
            }
            Notice::Points(p) | Notice::EndTime { points: p, .. } => self.points = p,
            Notice::Process {
                points,
                personal,
                guild_rank,
                personal_rank,
            } => {
                self.points = points;
                self.personal = personal;
                self.guild_rank = guild_rank;
                self.personal_rank = personal_rank;
            }
            Notice::AssaultPoints(n) => self.personal = self.personal.wrapping_add(u32::from(n)),
            Notice::Winner(side) => self.winner = side,
            Notice::Ranking(rows) => self.ranking = rows,
            Notice::Messages(kind, rows) => {
                // 43785C 先清全表，4378CB 类型 2 逐行清表，其余按角色编号覆盖。
                if kind == 0 || kind == 2 && !rows.is_empty() {
                    self.messages.clear();
                }
                if kind != 2 {
                    for row in rows {
                        self.messages.insert(row.place, row);
                    }
                }
            }
            Notice::Result(result) => {
                // 成绩没有携带可用余额。下次打开个人信息时由频道重新查询，不能把成绩重复入账。
                self.last_query = None;
                self.result = Some(result);
            }
            Notice::StartTime(schedule) => self.schedule = (schedule != [0; 4]).then_some(schedule),
            Notice::PowerUpTime(_)
            | Notice::PowerUp(_)
            | Notice::Victories { .. }
            | Notice::Participants(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{guild::*, player::PlayerData, put_string};

    /// 120 前置活动和参数逐段解码，44 只作用于正式获胜方，同阵营候补也不能取得。
    #[test]
    fn guild_winner_random_buff() -> Result<()> {
        let mut p = PlayerData::default();
        let bonus = RandomBuff { kind: 7, grade: 4 };
        let b = RandomBuff::event_body(Some(bonus))?;
        assert_eq!(b, [1, 0, 44, 0, 1, 44, 0, 7, 0, 4, 0]);
        for end in 0..b.len() {
            assert!(p.receive(EVENT_INFO, &b[..end]).is_err());
        }
        for (offset, value) in [(7, 8), (8, 1), (9, 0), (9, 5), (5, 45), (2, 45)] {
            let mut invalid = b.clone();
            invalid[offset] = value;
            assert!(p.receive(EVENT_INFO, &invalid).is_err());
        }
        p.receive(POWER_WAR_WINNER_SIDE, &[2])?;
        p.receive(EVENT_INFO, &b)?;
        assert_eq!(p.power_war.winner_buff(2), Some(bonus));
        for side in [0, 1, 3, 4] {
            assert_eq!(p.power_war.winner_buff(side), None);
        }
        p.receive(POWER_WAR_START, &[])?;
        assert_eq!(p.power_war.winner_buff(2), Some(bonus));
        p.receive(EVENT_INFO, &[1, 0, 9, 0, 2, 1, 0, 3, 0, 0])?;
        assert_eq!(p.power_war.random_buff, None);
        p.receive(EVENT_INFO, &RandomBuff::event_body(None)?)?;
        Ok(())
    }

    /// 43783D、5389E0 和 538A10。增量按名次覆盖，新场通知清空，文本按中文代码页保真。
    #[test]
    fn server_message_info() -> Result<()> {
        let mut war = PowerWar::default();
        let mut row = EventMessage { place: 1, message: "失效".into(), author: "装扮甲".into() };
        let mut body = vec![0,1];
        row.write(&mut body)?;
        for i in 0..body.len() {
            assert!(Notice::parse(SERVER_MESSAGE_INFO, &body[..i]).is_err());
        }
        war.apply(Notice::parse(SERVER_MESSAGE_INFO, &body)?.unwrap());
        assert_eq!(war.messages[&1], row);
        row.place = 2;
        war.apply(Notice::Messages(1, vec![row.clone()]));
        assert_eq!(war.messages.len(),2);
        war.apply(Notice::Messages(2,vec![row]));
        assert!(war.messages.is_empty());
        assert!(event_message_bytes(&"胜".repeat(20)).is_ok());
        assert!(event_message_bytes(&"胜".repeat(21)).is_err());
        assert!(event_message_bytes("").is_err());
        Ok(())
    }

    /// 命令 243 的返回尾部只在请求本人时有时间，USERINFO3 复用前段。
    #[test]
    fn guild_power_info_reply() -> Result<()> {
        let info = PowerWarInfo {
            personal_points: 6,
            guild_points: 501,
            signature: b"Citris".to_vec(),
            flag: 1,
            power: 3,
            agit: true,
        };
        let date = [1, 2, 18, 20];
        let body = info.reply(date)?;
        assert_eq!(&body[0..7], &[1, 6, 0, 245, 1, 0, 0]);
        assert_eq!(
            PowerWarInfo::parse_reply(&body)?,
            Some((info.clone(), date))
        );
        for size in 0..body.len() {
            assert!(PowerWarInfo::parse_reply(&body[..size]).is_err());
        }
        let mut r = Reader::new(&body[1..body.len() - 4]);
        assert_eq!(PowerWarInfo::read(&mut r)?, info);
        r.finish()?;
        assert!(PowerWarInfo::parse_reply(&[0, 100])?.is_none());
        Ok(())
    }

    /// 见习仅看得到公会资料。登录顺序、升降职、重复通知及退出不改变个人技能和剩余 SP。
    #[test]
    fn guild_power_membership_skills() -> Result<()> {
        use crate::player::{CharacterDetails, CharacterStats};
        use crate::skill::{SKILL_INFO, SkillInfo};
        let info = GuildInfo {
            name: "Citris".into(),
            skills: vec![[200, 2], [201, 1]],
            ..Default::default()
        };
        let personal = SkillInfo {
            sp: 17,
            skills: vec![[4, 7, 1], [204, 200, 2], [205, 201, 1]],
            ..Default::default()
        };
        for first in [true, false] {
            let mut p = PlayerData::default();
            p.actor_id = Some(1);
            p.details.push(CharacterDetails {
                actor_id: 1,
                experience: 0,
                stats: CharacterStats::new(vec![0; 83])?,
                equipment: vec![],
                skills: vec![],
                creature_level: 0,
                extensions: [0; 3],
            });
            p.receive(SKILL_INFO, &personal.body()?)?;
            if first {
                p.receive(GUILD_INFO, &info.body()?)?;
            }
            p.receive(GUILD_MEMBER_GRADE, &[0])?;
            if !first {
                p.receive(GUILD_INFO, &info.body()?)?;
            }
            assert_eq!(p.guild.as_ref().unwrap().skills, info.skills);
            assert_eq!(p.local_details().unwrap().skills, [[7, 1]]);
            for op in [GUILD_MEMBER_GRADE, GUILD_MEMBER_GRADE_CHANGED] {
                p.receive(op, &[4])?;
                p.receive(GUILD_INFO, &info.body()?)?;
                assert_eq!(p.skill_info.as_ref().unwrap(), &personal);
                assert_eq!(
                    p.local_details().unwrap().skills,
                    [[7, 1], [200, 2], [201, 1]]
                );
                p.receive(op, &[0])?;
                p.receive(SKILL_INFO, &personal.body()?)?;
                p.receive(GUILD_INFO, &info.body()?)?;
                assert_eq!(p.skill_info.as_ref().unwrap().skills, [[4, 7, 1]]);
                assert_eq!(p.local_details().unwrap().skills, [[7, 1]]);
                assert_eq!(p.skill_info.as_ref().unwrap().sp, 17);
            }
            p.receive(GUILD_MEMBER_GRADE, &[4])?;
            p.receive(GUILD_DISMISS, &[])?;
            assert_eq!(p.local_details().unwrap().skills, [[7, 1]]);
        }
        Ok(())
    }

    /// 70 不带阶段。204、退会或切换公会后不能沿用上一公会的阶段。
    #[test]
    fn guild_power_agit_stage() -> Result<()> {
        let mut p = PlayerData::default();
        let mut info = GuildInfo {
            name: "Citris".into(),
            ..Default::default()
        };
        p.receive(GUILD_INFO, &info.body()?)?;
        p.receive(GUILD_AGIT_CREATED, &[])?;
        assert_eq!(p.guild_agit_stage, Some(1));
        p.receive(GUILD_AGIT_INFO, &[4])?;
        for data in [&[][..], &[0], &[2, 3]] {
            assert!(p.receive(GUILD_AGIT_INFO, data).is_err());
            assert_eq!(p.guild_agit_stage, Some(4));
        }
        info.agit = true;
        p.receive(GUILD_INFO, &info.body()?)?;
        assert_eq!(p.guild_agit_stage, Some(4));
        info.name = "Another".into();
        p.receive(GUILD_INFO, &info.body()?)?;
        assert_eq!(p.guild_agit_stage, Some(1));
        p.receive(GUILD_AGIT_DELETED, &[])?;
        assert_eq!(p.guild_agit_stage, None);
        assert!(!p.guild.as_ref().unwrap().agit);
        for (op, body) in [(GUILD_MEMBER_GRADE, &[5][..]), (GUILD_DISMISS, &[])] {
            p.receive(GUILD_INFO, &info.body()?)?;
            p.receive(GUILD_AGIT_INFO, &[2])?;
            assert_eq!(p.guild_agit_stage, Some(2));
            p.receive(op, body)?;
            assert_eq!(p.guild_agit_stage, None);
            assert!(p.guild.is_none());
        }
        Ok(())
    }

    /// 原通知表的线序、分数覆盖和累加，以及不完整成绩和排行不能覆盖上次资料。
    #[test]
    fn guild_power_war_frames() -> Result<()> {
        let mut p = PlayerData::default();
        let words = |values: &[u32]| {
            values
                .iter()
                .flat_map(|n| n.to_le_bytes())
                .collect::<Vec<_>>()
        };
        let mut ranking = vec![1];
        put_string(&mut ranking, b"Name");
        ranking.extend([60, 3, 2]);
        put_string(&mut ranking, b"Citris");
        ranking.extend(words(&[42, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]));
        let mut wins = vec![2];
        put_string(&mut wins, b"Name");
        put_string(&mut wins, b"Other");
        wins.extend(words(&[5]));
        wins.push(2);
        for (op, body) in [
            (202, vec![1]),
            (196, ranking),
            (173, vec![11, 20, 12, 14]),
            (171, vec![]),
            (167, words(&[100, 200])),
            (174, [vec![5], words(&[120, 240])].concat()),
            (233, words(&[60])),
            (234, words(&[2, 3])),
            (237, wins),
            (244, words(&[10, 15])),
            (215, words(&[300, 500, 12, 3, 5])),
            (214, vec![7]),
            (172, vec![2, 2, 0, 3, 0, 7, 0]),
            (236, [vec![1], words(&[19, 5, 300, 4, 3, 8])].concat()),
        ] {
            let before = p.power_war.clone();
            let mut invalid = body.clone();
            invalid.push(0);
            assert!(p.receive(op, &invalid).is_err());
            if !body.is_empty() {
                assert!(p.receive(op, &body[..body.len() - 1]).is_err());
            }
            assert_eq!(before, p.power_war);
            assert!(p.receive(op, &body)?);
            match op {
                171 => assert!(p.power_war.active),
                167 => assert_eq!(p.power_war.points, [100, 200]),
                174 => assert_eq!(p.power_war.points, [120, 240]),
                172 => assert_eq!(
                    Notice::parse(op, &body)?,
                    Some(Notice::End {
                        side: 2,
                        actors: vec![3, 7]
                    })
                ),
                237 => assert_eq!(
                    Notice::parse(op, &body)?,
                    Some(Notice::Victories {
                        names: vec!["Name".into(), "Other".into()],
                        count: 5,
                        side: 2
                    })
                ),
                _ => {}
            }
        }
        let w = &p.power_war;
        assert_eq!(w.points, [300, 500]);
        assert_eq!(
            (
                w.active,
                w.winner,
                w.personal,
                w.guild_rank,
                w.personal_rank
            ),
            (false, 2, 19, 3, 5)
        );
        assert_eq!(w.ranking[0].equipment, [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
        assert_eq!(w.ranking[0].guild_id, 42);
        assert_eq!(w.result.as_ref().unwrap().guild_win_points, 8);
        p.receive(171, &[])?;
        assert!(p.power_war.result.is_none());
        assert_eq!(p.power_war.personal, 0);
        assert_eq!(p.power_war.ranking.len(), 1);
        p.power_war.joined = true;
        p.receive(POWER_WAR_BAN_ABUSER, &[])?;
        assert!(!p.power_war.joined);
        assert!(p.power_war.active);
        assert_eq!(p.power_war.winner, 2);
        assert_eq!(p.power_war.ranking.len(), 1);
        assert!(Notice::parse(POWER_WAR_BAN_ABUSER, &[1]).is_err());
        for op in [175, 229, 240] {
            assert!(Notice::parse(op, &[])?.is_none());
        }
        Ok(())
    }
}
