//! Citris 60 的师徒关系。命令应答与通知分别分派，拒绝邀请时只有发起人收到通知 74。
use crate::{Client, Frame, Reader, friends::request_name, name_bytes, put_string};
use anyhow::{Result, bail, ensure};

pub const REQUEST_MEMBER_ENTER: u16 = 79;
pub const REQUEST_MEMBER_ENTER_REPLY: u16 = 80;
pub const MEMBER_SECEDE: u16 = 81;
pub const CALL_MEMBER_LIST: u16 = 82;
pub const OFFLINE: u8 = u8::MAX;
pub const MAX_STUDENTS: usize = 10;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Enter(String),
    Reply(u8),
    Secede(String),
    List,
}

impl Request {
    /// Handle_MENTOR 按命令区分姓名、单字节决定和空正文，拒绝截断或非零填充。
    pub fn parse(opcode: u16, body: &[u8]) -> Result<Self> {
        match opcode {
            REQUEST_MEMBER_ENTER => Ok(Self::Enter(request_name(body)?)),
            MEMBER_SECEDE => Ok(Self::Secede(request_name(body)?)),
            REQUEST_MEMBER_ENTER_REPLY => {
                let mut r = Reader::new(body);
                let decision = r.u8()?;
                ensure!(decision <= 4, "invalid mentor decision");
                r.padding()?;
                Ok(Self::Reply(decision))
            }
            CALL_MEMBER_LIST if body.is_empty() => Ok(Self::List),
            _ => bail!("invalid mentor command"),
        }
    }

    /// 9DE27A、9E3D2D。发起方不用指定师父或徒弟，由双方实际等级决定。
    pub fn command(&self) -> Result<(u16, Vec<u8>)> {
        let mut body = vec![];
        let opcode = match self {
            Self::Enter(name) | Self::Secede(name) => {
                put_name(&mut body, name)?;
                if matches!(self, Self::Enter(_)) {
                    REQUEST_MEMBER_ENTER
                } else {
                    MEMBER_SECEDE
                }
            }
            Self::Reply(decision) => {
                ensure!(*decision <= 4, "invalid mentor decision");
                body.push(*decision);
                REQUEST_MEMBER_ENTER_REPLY
            }
            Self::List => CALL_MEMBER_LIST,
        };
        Ok((opcode, body))
    }
}

impl Client {
    /// 各命令可能在同一次交互中收到多次应答或没有应答，交回异步队列按到达顺序消费。
    pub fn mentor(&mut self, request: &Request) -> Result<()> {
        let (opcode, body) = request.command()?;
        self.send(opcode, &body)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub name: String,
    pub channel: u8,
    pub level: u8,
    pub blocks_owner: bool,
    pub intimacy: u8,
    pub experience: u32,
    pub required: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberInfo {
    pub role: u8,
    pub level: u8,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    Requested {
        name: String,
        error: u8,
    },
    Invited {
        name: String,
        level: u16,
    },
    Decision {
        decision: u8,
        role: u8,
        level: u8,
        name: String,
    },
    Reply(Option<MemberInfo>),
    Seceded(Option<String>),
    Removed(String),
    List {
        master: Option<Member>,
        students: Vec<Member>,
    },
    Presence {
        online: bool,
        channel: u8,
        role: u8,
        name: String,
    },
    Reward {
        gold: u32,
        fatigue: u16,
        name: String,
    },
}

/// 79 至 82 只在命令应答空间中表示师徒交互。
pub(crate) fn is_reply(frame: &Frame) -> bool {
    frame.kind == 1 && matches!(frame.opcode, REQUEST_MEMBER_ENTER..=CALL_MEMBER_LIST)
}

/// 师徒姓名与好友同为最多 29 个客户端代码页字节。
fn put_name(body: &mut Vec<u8>, name: &str) -> Result<()> {
    put_string(body, &name_bytes(name)?);
    Ok(())
}

/// 非空姓名不能用空的师父占位行代替。
fn read_name(r: &mut Reader<'_>) -> Result<String> {
    let name = r.gbk_string(29)?;
    ensure!(!name.is_empty(), "missing mentor name");
    Ok(name)
}

/// 41A67B..41A6CD 和 41A78A..41A7E2 按相同顺序读取师父和每位徒弟。
fn write_member(b: &mut Vec<u8>, member: Option<&Member>) -> Result<()> {
    if let Some(m) = member {
        ensure!(
            m.level > 0 && m.intimacy > 0 && m.experience <= m.required && m.required > 0,
            "invalid mentor progress"
        );
        b.extend([m.channel, m.level]);
        put_name(b, &m.name)?;
        b.extend([m.blocks_owner.into(), m.intimacy]);
        b.extend(m.experience.to_le_bytes());
        b.extend(m.required.to_le_bytes());
    } else {
        b.push(OFFLINE);
        b.extend([0; 15]);
    }
    Ok(())
}

/// 参考服空师父仍占完整一行。亲密经验是本级进度，达到上界时仍可处于本级。
fn read_member(r: &mut Reader<'_>) -> Result<Option<Member>> {
    let channel = r.u8()?;
    let level = r.u8()?;
    let name = r.gbk_string(29)?;
    let blocked = r.u8()?;
    let intimacy = r.u8()?;
    let experience = r.u32()?;
    let required = r.u32()?;
    if name.is_empty() {
        ensure!(
            (channel, level, blocked, intimacy, experience, required) == (OFFLINE, 0, 0, 0, 0, 0),
            "invalid empty master"
        );
        return Ok(None);
    }
    ensure!(
        blocked <= 1 && level > 0 && intimacy > 0 && experience <= required && required > 0,
        "invalid mentor member"
    );
    Ok(Some(Member {
        name,
        channel,
        level,
        blocks_owner: blocked != 0,
        intimacy,
        experience,
        required,
    }))
}

/// 41AB26 与 431C54 从接收者视角取相对身份和角色等级。
fn read_info(r: &mut Reader<'_>) -> Result<MemberInfo> {
    let role = r.u8()?;
    let level = r.u8()?;
    // 41AB5B..41AB9C 的 80 成功体还可用身份 0 表示已拒绝邀请。
    ensure!(level > 0 && role <= 2, "invalid mentor role");
    Ok(MemberInfo {
        role,
        level,
        name: read_name(r)?,
    })
}

impl Notice {
    /// 对照 MentorRegistry 的双向应答、在线通知、结算与名册。请求失败包先写姓名再写错误号。
    pub fn frame(&self) -> Result<Frame> {
        let mut body = vec![];
        let (kind, opcode) = match self {
            Self::Requested { name, error } => {
                body.push((*error == 0).into());
                put_name(&mut body, name)?;
                if *error != 0 {
                    body.push(*error);
                }
                (1, REQUEST_MEMBER_ENTER)
            }
            Self::Invited { name, level } => {
                body.extend(level.to_le_bytes());
                put_name(&mut body, name)?;
                (0, 73)
            }
            Self::Decision {
                decision,
                role,
                level,
                name,
            } => {
                body.extend([*decision, *role, *level]);
                put_name(&mut body, name)?;
                (0, 74)
            }
            Self::Reply(info) => {
                body.push(info.is_some().into());
                if let Some(info) = info {
                    body.extend([info.role, info.level]);
                    put_name(&mut body, &info.name)?;
                }
                (1, REQUEST_MEMBER_ENTER_REPLY)
            }
            Self::Seceded(name) => {
                body.push(name.is_some().into());
                if let Some(name) = name {
                    put_name(&mut body, name)?;
                }
                (1, MEMBER_SECEDE)
            }
            Self::Removed(name) => {
                put_name(&mut body, name)?;
                (0, 77)
            }
            Self::List { master, students } => {
                ensure!(students.len() <= MAX_STUDENTS, "too many students");
                body.push(1);
                write_member(&mut body, master.as_ref())?;
                body.push(students.len() as u8);
                for m in students {
                    write_member(&mut body, Some(m))?;
                }
                (1, CALL_MEMBER_LIST)
            }
            Self::Presence {
                online,
                channel,
                role,
                name,
            } => {
                body.extend([(*online).into(), *channel, *role]);
                put_name(&mut body, name)?;
                (0, 72)
            }
            Self::Reward {
                gold,
                fatigue,
                name,
            } => {
                body.extend(gold.to_le_bytes());
                body.extend(fatigue.to_le_bytes());
                put_name(&mut body, name)?;
                (0, 76)
            }
        };
        Ok(Frame { kind, opcode, body })
    }
}

/// 431B1C..431F54。75 只清空关系表，参考服通常直接发送含空师父行的 82。
pub fn parse_notice(frame: &Frame) -> Result<Option<Notice>> {
    let mut r = Reader::new(&frame.body);
    let notice = match (frame.kind, frame.opcode) {
        (0, 72) => {
            let online = r.u8()?;
            let channel = r.u8()?;
            let role = r.u8()?;
            ensure!(
                online <= 1 && matches!(role, 1 | 2),
                "invalid mentor presence"
            );
            Notice::Presence {
                online: online == 1,
                channel,
                role,
                name: read_name(&mut r)?,
            }
        }
        (0, 73) => {
            let level = r.u16()?;
            ensure!(level > 0, "invalid inviter level");
            Notice::Invited {
                level,
                name: read_name(&mut r)?,
            }
        }
        (0, 74) => {
            let decision = r.u8()?;
            ensure!((1..=4).contains(&decision), "invalid invitation result");
            let MemberInfo { role, level, name } = read_info(&mut r)?;
            ensure!((decision == 1) == (role != 0), "inconsistent mentor role");
            Notice::Decision {
                decision,
                role,
                level,
                name,
            }
        }
        (0, 75) => Notice::List {
            master: None,
            students: vec![],
        },
        (0, 76) => Notice::Reward {
            gold: r.u32()?,
            fatigue: r.u16()?,
            name: read_name(&mut r)?,
        },
        (0, 77) => Notice::Removed(read_name(&mut r)?),
        _ if is_reply(frame) => {
            let ok = r.u8()?;
            ensure!(ok <= 1, "invalid mentor result");
            match frame.opcode {
                REQUEST_MEMBER_ENTER => {
                    let name = read_name(&mut r)?;
                    let error = if ok == 1 { 0 } else { r.u8()? };
                    ensure!(ok == 1 || error != 0, "invalid mentor error");
                    Notice::Requested { name, error }
                }
                REQUEST_MEMBER_ENTER_REPLY => {
                    Notice::Reply((ok == 1).then(|| read_info(&mut r)).transpose()?)
                }
                MEMBER_SECEDE => Notice::Seceded((ok == 1).then(|| read_name(&mut r)).transpose()?),
                CALL_MEMBER_LIST => {
                    ensure!(ok == 1, "missing mentor list");
                    let master = read_member(&mut r)?;
                    let count = usize::from(r.u8()?);
                    ensure!(count <= MAX_STUDENTS, "too many students");
                    let mut students = Vec::<Member>::with_capacity(count);
                    for _ in 0..count {
                        let Some(m) = read_member(&mut r)? else {
                            bail!("empty student")
                        };
                        ensure!(
                            !master
                                .iter()
                                .chain(&students)
                                .any(|item| item.name == m.name),
                            "duplicate member"
                        );
                        students.push(m);
                    }
                    Notice::List { master, students }
                }
                _ => unreachable!(),
            }
        }
        _ => return Ok(None),
    };
    r.finish()?;
    Ok(Some(notice))
}
