//! ServerSession.Guild 的公会登记和通知 70。
use crate::{Client, Reader, name_bytes, put_string};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
pub mod insignia;
pub mod power;
pub mod storage;

pub const GUILD_INFO: u16 = 70;
pub const GUILD_SECEDE: u16 = 59;
pub const GUILD_DISMISS: u16 = 61;
pub const GUILD_PRESENCE: u16 = 64;
pub const GUILD_CREATED: u16 = 71;
pub const GUILD_MEMBER_GRADE_CHANGED: u16 = 152;
pub const GUILD_MESSAGE: u16 = 153;
pub const GUILD_MASTER_CHANGED: u16 = 161;
pub const GUILD_MASTER_GRANTED: u16 = 162;
pub const GUILD_MEMBER_MEMO: u16 = 211;
pub const WRITE_GUILD_MEMBER_MEMO: u16 = 238;
pub const JOIN_POWER: u16 = 187;
pub const SECEDE_POWER: u16 = 188;
pub const CREATE_GUILD_AGIT: u16 = 241;
pub const DELETE_GUILD_AGIT: u16 = 242;
/// 9A479A 经 576750 发出目标阶段，通知 244 另由势力战处理。
pub const UPGRADE_GUILD_AGIT: u16 = 244;
/// 项目补充 164 窗口的提交，携带曾确认的全部余额，避免旧报价扣掉新增战点。
pub const DONATE_POWER_WAR_POINT: u16 = u16::MAX - 4;
pub const GUILD_AGIT_CREATED: u16 = 203;
pub const GUILD_AGIT_DELETED: u16 = 204;
/// 437A4B 的通知 205 只含阶段字节，与命令 205 JOIN_POWER_WAR 分属两张表。
pub const GUILD_AGIT_INFO: u16 = 205;
pub const CALL_GUILD_CREATE_RIGHT: u16 = 71;
pub const CALL_GUILD_LEVEL_UP: u16 = 76;
pub const CHECK_GUILD_NAME_DOUBLE: u16 = 166;
pub const OPEN_GUILD_CREATE_WINDOW: u16 = 168;

/// Handle_GUILD_REGISTRATION 对公告按客户端编码限长。空公告可清除旧内容，控制字节和不可表示字符拒绝。
pub fn message_bytes(message: &str) -> Result<Vec<u8>> {
    let (raw, _, failed) = encoding_rs::GBK.encode(message);
    ensure!(
        !failed && raw.len() <= 100 && !raw.iter().any(|&b| b < 32 || b == 127),
        "invalid guild message"
    );
    Ok(raw.into_owned())
}

/// 9E58B9 拒绝空备注，9E58EC 限二十字。syncGuildMembers 还要求编码后至多二十字节。
pub fn memo_bytes(memo: &str) -> Result<Vec<u8>> {
    let bytes = message_bytes(memo)?;
    ensure!(!bytes.is_empty() && bytes.len() <= 20, "invalid guild memo");
    Ok(bytes)
}

/// BuildCurrentCharacterInfo 的公开字段，不含只对同公会可见的技能和公告。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PublicGuild {
    pub id: u32,
    pub level: u8,
    pub name: String,
    /// 424CCD..424CFB 的 alliance 字节，经 439974 写入 CNUser +20C。
    pub power: u8,
}

impl PublicGuild {
    /// 未加入公会时仍有长度字段，避免后续副职业和变身数据错位。
    pub(crate) fn write_name(&self, body: &mut Vec<u8>) -> Result<()> {
        body.push(self.level);
        if self.name.is_empty() {
            put_string(body, &[]);
        } else {
            put_string(body, &name_bytes(&self.name)?);
        }
        Ok(())
    }
}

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
        let name = r.gbk_string(64)?;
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
        let message = r.gbk_string(256)?;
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
    /// 与登记窗口共用名称检查。项目仅要求公会名，168 清空旧登记后由 166、71 完成建会。
    pub fn create_guild(&mut self, name: &str) -> Result<Option<u8>> {
        self.manage_guild(&Command::OpenRegistration)?;
        if let Some(code) = self.manage_guild(&Command::CheckName(name.to_owned()))? {
            return Ok(Some(code));
        }
        self.manage_guild(&Command::SubmitRegistration)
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
    /// 419C36 经 573540、572FFD 存入 +150。参考服 syncGuildMembers 在该位置固定填零。
    #[serde(default)]
    pub offline_seconds: u32,
}
#[derive(Clone, Debug)]
pub enum Command {
    OpenRegistration,
    CheckName(String),
    SubmitRegistration,
    Create(String),
    LevelUp,
    CreateAgit,
    DeleteAgit,
    UpgradeAgit(u8),
    DonatePower(u32),
    Storage(storage::Action),
    JoinPower(u8),
    JoinPowerWar(bool),
    CheckEventMessage(u8),
    WriteEventMessage(power::EventMessage),
    SecedePower,
    List(bool),
    Invite(String),
    Reply(bool),
    ChangeGrade(String, u8),
    Delegate(String),
    Remove(String),
    Message(String),
    Memo(String),
}

/// syncGuildMembers 仅在首包携带的公会资料。成员总数始终包含离线角色。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RosterHeader {
    pub name: String,
    pub points: u32,
    pub total: u16,
}

impl Member {
    /// 只需要行数的调用方与客户端共用同一份首包和续包解析。
    pub fn page(body: &[u8], first: bool) -> Result<(u32, Option<u16>, Vec<Member>)> {
        let (id, header, rows) = Self::page_info(body, first)?;
        Ok((id, header.map(|h| h.total), rows))
    }

    /// syncGuildMembers 分组最多 96 人，只有第一页携带公会名、积分和总人数。
    pub fn page_info(body: &[u8], first: bool) -> Result<(u32, Option<RosterHeader>, Vec<Member>)> {
        let mut r = Reader::new(body);
        ensure!(r.u8()? == 1, "invalid guild member page");
        let id = r.u32()?;
        let header = if first {
            Some(RosterHeader { name: r.gbk_string(64)?, points: r.u32()?, total: r.u16()? })
        } else {
            None
        };
        let n = r.u8()?;
        ensure!(n <= 96, "oversized guild member page");
        let mut rows = Vec::new();
        for _ in 0..n {
            let name = r.gbk_string(30)?;
            let memo = r.gbk_string(20)?;
            let level = r.u16()?;
            let job = r.u8()?;
            let growth = r.u8()?;
            let channel = r.u8()?;
            r.take(2)?;
            let grade = r.u8()?;
            let offline_seconds = r.u32()?;
            rows.push(Member {
                name,
                memo,
                level,
                job,
                growth,
                channel,
                grade,
                offline_seconds,
            });
        }
        r.finish()?;
        ensure!(header.as_ref().is_none_or(|h| h.total >= u16::from(n)), "invalid guild member count");
        Ok((id, header, rows))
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
            Command::CheckName(s) => {
                let Ok(bytes) = name_bytes(s) else {
                    return Ok(Some(106));
                };
                if bytes.is_empty() || bytes.len() > 22 {
                    return Ok(Some(106));
                }
                put_string(&mut b, &bytes);
                return self.guild_request(CHECK_GUILD_NAME_DOUBLE, &b);
            }
            Command::SubmitRegistration => return self.guild_request(CALL_GUILD_CREATE_RIGHT, &[]),
            Command::Create(n) => return self.create_guild(n),
            Command::LevelUp => return self.level_up_guild(),
            Command::CreateAgit => CREATE_GUILD_AGIT,
            Command::DeleteAgit => DELETE_GUILD_AGIT,
            Command::UpgradeAgit(stage) => {
                b.push(*stage);
                UPGRADE_GUILD_AGIT
            }
            Command::DonatePower(points) => {
                b.extend(points.to_le_bytes());
                DONATE_POWER_WAR_POINT
            }
            Command::Storage(action) => action.write(&mut b),
            Command::JoinPower(n) => {
                b.push(*n);
                JOIN_POWER
            }
            Command::JoinPowerWar(join) => {
                b.push(u8::from(*join));
                power::JOIN_POWER_WAR
            }
            Command::CheckEventMessage(place) => {
                b.push(*place);
                power::SERVER_MESSAGE_CHECK
            }
            Command::WriteEventMessage(message) => {
                message.write(&mut b)?;
                power::SERVER_MESSAGE_SEND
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
                let Ok(v) = message_bytes(s) else {
                    return Ok(Some(108));
                };
                put_string(&mut b, &v);
                NOTIFY_MESSAGE_TO_GUILD
            }
            Command::Memo(s) => {
                let Ok(v) = memo_bytes(s) else {
                    return Ok(Some(108));
                };
                put_string(&mut b, &v);
                WRITE_GUILD_MEMBER_MEMO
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
        if matches!(cmd, Command::Reply(_)) {
            self.player_data.guild_invitation = None;
        }
        if matches!(cmd, Command::Reply(false)) {
            return Ok(None);
        }
        let f = self.wait(1, op)?;
        // 41F83C 失败也要读取申请的编号。41F7D4 成功后多读取一字节。
        if let Command::CheckEventMessage(place) = cmd {
            return match f.body.as_slice() {
                [1, n] if n == place => Ok(None),
                [0, code, n] if n == place => Ok(Some(*code)),
                _ => anyhow::bail!("invalid event message check response"),
            };
        }
        if let Command::WriteEventMessage(_) = cmd {
            return match f.body.as_slice() {
                [1, _] => Ok(None),
                [0, code] => Ok(Some(*code)),
                _ => anyhow::bail!("invalid event message write response"),
            };
        }
        // Handle_GUILD_MEMBERS 在查询前刚离会时只返回一个失败字节，无成员行和错误码。
        if matches!(cmd, Command::List(_)) && f.body == [0] {
            return Ok(None);
        }
        if let [0, e] = f.body.as_slice() {
            return Ok(Some(*e));
        }
        ensure!(f.body.first() == Some(&1), "bad guild reply");
        if matches!(cmd, Command::Storage(_)) {
            self.wait(0, storage::GUILD_STORAGE)?;
        }
        if let Command::JoinPowerWar(join) = cmd {
            ensure!(f.body == [1, u8::from(*join)], "invalid power war transfer");
            self.player_data.power_war.joined = *join;
        }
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
                | Command::JoinPowerWar(_)
                | Command::SecedePower
                | Command::CreateAgit
                | Command::DeleteAgit
                | Command::UpgradeAgit(_)
                | Command::DonatePower(_)
        ) {
            self.wait(0, GUILD_INFO)?;
        }
        Ok(None)
    }
}
