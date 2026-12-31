//! ServerSession.Guild 的公会登记和通知 70。
use crate::{Client, Reader, name_bytes, put_string};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

pub const GUILD_INFO: u16 = 70;
pub const JOIN_POWER: u16 = 187;
pub const SECEDE_POWER: u16 = 188;
pub const CREATE_GUILD_AGIT: u16 = 241;
pub const DELETE_GUILD_AGIT: u16 = 242;
pub const GUILD_AGIT_CREATED: u16 = 203;
pub const GUILD_AGIT_DELETED: u16 = 204;
pub const CALL_GUILD_CREATE_RIGHT: u16 = 71;
pub const CALL_GUILD_LEVEL_UP: u16 = 76;
pub const CHECK_GUILD_NAME_DOUBLE: u16 = 166;
pub const CHECK_GUILD_ADDRESS_DOUBLE: u16 = 167;
pub const OPEN_GUILD_CREATE_WINDOW: u16 = 168;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct GuildInfo {
    pub name: String,
    pub master: bool,
    pub level: u8,
    pub members: u16,
    pub points: u32,
    pub rank: u8,
    pub experience: u32,
    pub skill_points: u16,
    pub skills: Vec<[u8; 2]>,
    pub message: String,
    /// 43176C 写入势力，431772 判断基地是否已存在。
    pub power: u8,
    pub agit: bool,
}
impl GuildInfo {
    /// 按参考服 syncGuild 的线序写入，技能编号在此通知占四字节。
    pub fn body(&self) -> Result<Vec<u8>> {
        let mut b = Vec::new();
        put_string(&mut b, &name_bytes(&self.name)?);
        b.extend([self.master.into(), self.level, (self.level != 0).into()]);
        b.extend(self.members.to_le_bytes());
        b.push(2);
        b.extend(self.points.to_le_bytes());
        b.push(self.rank);
        b.extend(self.experience.to_le_bytes());
        b.extend(self.skill_points.to_le_bytes());
        b.push(self.skills.len().try_into()?);
        for &[key, level] in &self.skills {
            b.extend(u32::from(key).to_le_bytes());
            b.push(level);
        }
        let (text, _, failed) = encoding_rs::GBK.encode(&self.message);
        ensure!(!failed && text.len() <= 256, "invalid guild message");
        put_string(&mut b, &text);
        b.extend([self.power, self.agit.into()]);
        b.extend([0; 4]);
        Ok(b)
    }
    /// 校验技能范围和重复项后才替换本地公会资料。
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let name = r.string(64)?;
        let master = r.u8()? != 0;
        let level = r.u8()?;
        let _active = r.u8()?;
        let members = r.u16()?;
        let _kind = r.u8()?;
        let points = r.u32()?;
        let rank = r.u8()?;
        let experience = r.u32()?;
        let skill_points = r.u16()?;
        let mut skills: Vec<[u8; 2]> = vec![];
        for _ in 0..r.u8()? {
            let key = u8::try_from(r.u32()?)?;
            let n = r.u8()?;
            ensure!(
                crate::skill::is_guild_skill(key) && n > 0 && !skills.iter().any(|&[k, _]| k == key),
                "invalid guild skill"
            );
            skills.push([key, n]);
        }
        let message = r.string(256)?;
        let power = r.u8()?;
        let agit = r.u8()?;
        ensure!(power <= 4 && agit <= 1, "invalid guild power or agit");
        let agit = agit != 0;
        r.take(4)?;
        r.finish()?;
        Ok(Self {
            name,
            master,
            level,
            members,
            points,
            rank,
            experience,
            skill_points,
            skills,
            message,
            power,
            agit,
        })
    }
}

impl Client {
    /// 9E6486、9E74E3、9E7577、9E7390 分别清空状态、检查名字与地址、申请建会。
    pub fn create_guild(&mut self, name: &str, address: &str) -> Result<Option<u8>> {
        if !name_bytes(name).is_ok_and(|v| v.len() <= 22) {
            return Ok(Some(106));
        }
        if !name_bytes(address).is_ok_and(|v| v.len() <= 12) {
            return Ok(Some(110));
        }
        self.send(OPEN_GUILD_CREATE_WINDOW, &[])?;
        for (op, s) in [
            (CHECK_GUILD_NAME_DOUBLE, name),
            (CHECK_GUILD_ADDRESS_DOUBLE, address),
        ] {
            let mut b = Vec::new();
            put_string(&mut b, &name_bytes(s)?);
            if let Some(code) = self.guild_request(op, &b)? {
                return Ok(Some(code));
            }
        }
        self.guild_request(CALL_GUILD_CREATE_RIGHT, &[])
    }
    /// 9E655B 不传等级、价格或公会编号。
    pub fn level_up_guild(&mut self) -> Result<Option<u8>> {
        self.guild_request(CALL_GUILD_LEVEL_UP, &[])
    }
    /// 建会和升级使用相同成功字节，检查请求不修改个人资产。
    fn guild_request(&mut self, op: u16, b: &[u8]) -> Result<Option<u8>> {
        self.send(op, b)?;
        match self.wait(1, op)?.body.as_slice() {
            [1] => {
                if matches!(op, CALL_GUILD_CREATE_RIGHT | CALL_GUILD_LEVEL_UP) {
                    self.wait(0, GUILD_INFO)?;
                }
                Ok(None)
            }
            [0, e] => Ok(Some(*e)),
            _ => anyhow::bail!("invalid guild response"),
        }
    }
}

pub const CALL_GUILD_MEMBERS: u16 = 70;
pub const SET_SUB_GUILD_MASTER: u16 = 136;
pub const GUILD_MEMBER_GRADE: u16 = 139;
pub const CALL_GUILD_MEMBERS_NEXT: u16 = 149;
pub const CALL_GUILD_ALL_MEMBERS: u16 = 150;
pub const CALL_GUILD_ALL_MEMBERS_NEXT: u16 = 151;
pub const GUILD_INVITATION: u16 = 159;
pub const GUILD_INVITATION_RESULT: u16 = 160;
pub const CALL_GUILD_INVITE: u16 = 161;
pub const REPLY_GUILD_INVITE: u16 = 162;
pub const REQUEST_GUILD_SECEDE: u16 = 163;
pub const NOTIFY_MESSAGE_TO_GUILD: u16 = 164;
pub const GUILD_MASTER_DELEGATE: u16 = 165;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    pub name: String,
    pub memo: String,
    pub level: u16,
    pub job: u8,
    pub growth: u8,
    pub channel: u8,
    pub grade: u8,
}
#[derive(Clone, Debug)]
pub enum Command {
    OpenRegistration,
    CheckName(String),
    CheckAddress(String),
    SubmitRegistration,
    Create(String, String),
    LevelUp,
    CreateAgit,
    DeleteAgit,
    JoinPower(u8),
    SecedePower,
    List(bool),
    Invite(String),
    Reply(bool),
    ChangeGrade(String, u8),
    Delegate(String),
    Remove(String),
    Message(String),
}

impl Member {
    /// syncGuildMembers 分组最多 96 人，只有第一页携带公会名、积分和总人数。
    pub fn page(body: &[u8], first: bool) -> Result<(u32, Option<u16>, Vec<Member>)> {
        let mut r = Reader::new(body);
        ensure!(r.u8()? == 1, "invalid guild member page");
        let id = r.u32()?;
        let total = if first {
            r.string(64)?;
            r.u32()?;
            Some(r.u16()?)
        } else {
            None
        };
        let n = r.u8()?;
        ensure!(n <= 96, "oversized guild member page");
        let mut rows = Vec::new();
        for _ in 0..n {
            let name = r.string(30)?;
            let memo = r.string(20)?;
            let level = r.u16()?;
            let job = r.u8()?;
            let growth = r.u8()?;
            let channel = r.u8()?;
            r.take(2)?;
            let grade = r.u8()?;
            r.u32()?;
            rows.push(Member {
                name,
                memo,
                level,
                job,
                growth,
                channel,
                grade,
            });
        }
        r.finish()?;
        Ok((id, total, rows))
    }
}

impl Client {
    /// 9A611C、9A6392、9A66D2、A6DED2、A6E007 分别写选择、名称和成员等级。
    pub fn manage_guild(&mut self, cmd: &Command) -> Result<Option<u8>> {
        let mut b = Vec::new();
        let op = match cmd {
            Command::OpenRegistration => {
                self.send(OPEN_GUILD_CREATE_WINDOW, &[])?;
                return Ok(None);
            }
            Command::CheckName(s) | Command::CheckAddress(s) => {
                let address = matches!(cmd, Command::CheckAddress(_));
                let (op, limit, code) = if address {
                    (CHECK_GUILD_ADDRESS_DOUBLE, 12, 110)
                } else {
                    (CHECK_GUILD_NAME_DOUBLE, 22, 106)
                };
                let Ok(bytes) = name_bytes(s) else {
                    return Ok(Some(code));
                };
                if bytes.is_empty() || bytes.len() > limit {
                    return Ok(Some(code));
                }
                put_string(&mut b, &bytes);
                return self.guild_request(op, &b);
            }
            Command::SubmitRegistration => return self.guild_request(CALL_GUILD_CREATE_RIGHT, &[]),
            Command::Create(n, a) => return self.create_guild(n, a),
            Command::LevelUp => return self.level_up_guild(),
            Command::CreateAgit => CREATE_GUILD_AGIT,
            Command::DeleteAgit => DELETE_GUILD_AGIT,
            Command::JoinPower(n) => {
                b.push(*n);
                JOIN_POWER
            }
            Command::SecedePower => SECEDE_POWER,
            Command::List(all) => {
                if *all {
                    CALL_GUILD_ALL_MEMBERS
                } else {
                    CALL_GUILD_MEMBERS
                }
            }
            Command::Reply(yes) => {
                b.push((*yes).into());
                REPLY_GUILD_INVITE
            }
            Command::Message(s) => {
                let (v, _, err) = encoding_rs::GBK.encode(s);
                if err || v.len() > 100 {
                    return Ok(Some(108));
                }
                put_string(&mut b, &v);
                NOTIFY_MESSAGE_TO_GUILD
            }
            Command::Invite(n)
            | Command::ChangeGrade(n, _)
            | Command::Delegate(n)
            | Command::Remove(n) => {
                if n.is_empty() {
                    put_string(&mut b, &[])
                } else {
                    let Ok(raw) = name_bytes(n) else {
                        return Ok(Some(108));
                    };
                    put_string(&mut b, &raw)
                }
                match cmd {
                    Command::ChangeGrade(_, g) => {
                        b.push(*g);
                        SET_SUB_GUILD_MASTER
                    }
                    Command::Remove(_) => REQUEST_GUILD_SECEDE,
                    Command::Delegate(_) => GUILD_MASTER_DELEGATE,
                    _ => CALL_GUILD_INVITE,
                }
            }
        };
        self.send(op, &b)?;
        if matches!(cmd, Command::Reply(false)) {
            return Ok(None);
        }
        let f = self.wait(1, op)?;
        if let [0, e] = f.body.as_slice() {
            return Ok(Some(*e));
        }
        ensure!(f.body.first() == Some(&1), "bad guild reply");
        if let Command::JoinPower(n) = cmd {
            ensure!(
                matches!(n, 1 | 2) && f.body.as_slice() == [1, n + 2],
                "invalid pending power"
            );
        }
        if matches!(
            cmd,
            Command::Reply(true)
                | Command::JoinPower(_)
                | Command::SecedePower
                | Command::CreateAgit
                | Command::DeleteAgit
        ) {
            self.wait(0, GUILD_INFO)?;
        }
        Ok(None)
    }
}
