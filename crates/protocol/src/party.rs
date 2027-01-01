//! Citris 2009 的城镇组队命令和通知。名册与 NUDP 复用同一份四席解码结果。
use crate::{Frame, Reader};
use anyhow::{Result, ensure};
use serde::Serialize;
use std::time::Duration;

pub const REQ_PEER: u16 = 10;
pub const RES_PEER: u16 = 11;
pub const SET_PARTY_INFO: u16 = 12;
pub const LEAVE_PARTY: u16 = 13;
pub const WALKOUT_PARTY: u16 = 14;
pub const CHANGE_HOST: u16 = 131;
pub const REQUEST: u16 = 7;
pub const ACCEPTED: u16 = 8;
pub const PARTY_INFO: u16 = 9;
pub const WALKOUT: u16 = 10;
/// 426C4C 的原因表中，2、3 按决斗场八席查人，0、1 按城镇队伍查人。
pub const WALKOUT_PVP_KICK: u8 = 2;
pub const WALKOUT_PVP_NETWORK: u8 = 3;
pub const HOST_INFO: u16 = 26;
pub const INVITATION_DURATION: Duration = Duration::from_secs(30);

/// 9B704E、9B7053 的编辑框参数。参考 TryEncodePartyName 另在编码后检查字节数。
pub const NAME_LIMIT: usize = 31;
pub const NAME_WIDTH: u32 = 180;

/// 自定队名在命令中按客户端代码页写入，通知 9 不携带这段字符串。
pub fn party_name_bytes(name: &str) -> Result<Vec<u8>> {
    let (bytes, _, failed) = encoding_rs::GBK.encode(name);
    ensure!(
        !failed && !bytes.contains(&0) && bytes.len() <= NAME_LIMIT,
        "invalid party name"
    );
    Ok(bytes.into_owned())
}

#[derive(Clone, Debug)]
pub enum Command {
    Invite(u16, u32),
    Accept(u16),
    InvitePvp(u16),
    AcceptPvp(u16),
    InviteWar(u16),
    AcceptWar(u16),
    SetInfo(u8, Vec<u8>, u8),
    Leave,
    Kick(u8),
    ChangeHost(u8),
}
impl Command {
    /// 5712CB、5714AE 的组队与 A2DC0C、A23434 的决斗邀请共用 10 和 11。
    pub fn frame(self) -> Frame {
        let mut body = Vec::new();
        let opcode = match self {
            Self::Invite(id, _) | Self::Accept(id) | Self::InvitePvp(id) | Self::AcceptPvp(id)
            | Self::InviteWar(id) | Self::AcceptWar(id) => {
                body.extend(id.to_le_bytes());
                body.push(match self {
                    Self::InvitePvp(_) | Self::AcceptPvp(_) => 2,
                    Self::InviteWar(_) | Self::AcceptWar(_) => 3,
                    _ => 0,
                });
                let argument = if let Self::Invite(_, coins) = self { coins } else { 0 };
                body.extend(argument.to_le_bytes());
                if matches!(self, Self::Invite(..) | Self::InvitePvp(_) | Self::InviteWar(_)) { REQ_PEER } else { RES_PEER }
            }
            Self::SetInfo(title, name, capacity) => {
                body.push(title);
                if title == 0 {
                    crate::put_string(&mut body, &name);
                }
                body.push(capacity);
                SET_PARTY_INFO
            }
            Self::Leave => LEAVE_PARTY,
            Self::Kick(seat) => {
                body.push(seat);
                WALKOUT_PARTY
            }
            Self::ChangeHost(seat) => {
                body.push(seat);
                CHANGE_HOST
            }
        };
        Frame {
            kind: 1,
            opcode,
            body,
        }
    }

    /// 9B6B38 在命令中保留自定名，426191 的通知却使用本地默认词条。
    pub fn parse(frame: &Frame) -> Result<Self> {
        let mut r = Reader::new(&frame.body);
        let cmd = match frame.opcode {
            REQ_PEER | RES_PEER => {
                let actor = r.u16()?;
                match (frame.opcode, r.u8()?, r.u32()?) {
                    (REQ_PEER, 0, coins) => Self::Invite(actor, coins),
                    (RES_PEER, 0, 0) => Self::Accept(actor),
                    (REQ_PEER, 2, 0) => Self::InvitePvp(actor),
                    (RES_PEER, 2, 0) => Self::AcceptPvp(actor),
                    (REQ_PEER, 3, 0) => Self::InviteWar(actor),
                    (RES_PEER, 3, 0) => Self::AcceptWar(actor),
                    _ => anyhow::bail!("invalid peer request"),
                }
            }
            SET_PARTY_INFO => {
                let title = r.u8()?;
                let name = if title == 0 {
                    let len = r.u32()? as usize;
                    ensure!(len <= NAME_LIMIT, "party name too long");
                    let bytes = r.take(len)?;
                    crate::decode_text(bytes)?;
                    bytes.to_vec()
                } else {
                    Vec::new()
                };
                Self::SetInfo(title, name, r.u8()?)
            }
            LEAVE_PARTY => Self::Leave,
            WALKOUT_PARTY => Self::Kick(r.u8()?),
            CHANGE_HOST => Self::ChangeHost(r.u8()?),
            _ => anyhow::bail!("not a party command"),
        };
        r.padding()?;
        Ok(cmd)
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Invitation {
    pub pvp: bool,
    pub war: bool,
    pub source: u16,
    pub coins: u32,
    pub fatigue: u16,
    pub stamina: u16,
}
impl Invitation {
    /// 425A24 读取来源、类型和参数。425A99 只有组队请求追加疲劳和体力。
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let source = r.u16()?;
        let kind = r.u8()?;
        let coins = r.u32()?;
        ensure!(kind == 0 || (matches!(kind, 2 | 3) && coins == 0), "unexpected peer request type");
        let result = Self {
            source,
            pvp: kind == 2,
            war: kind == 3,
            coins,
            fatigue: if kind == 0 { r.u16()? } else { 0 },
            stamina: if kind == 0 { r.u16()? } else { 0 },
        };
        r.finish()?;
        Ok(result)
    }
    /// 参考 PartyRegistry.Invite 只向实际应答人投递通知 7。
    pub fn body(self) -> Vec<u8> {
        let mut body = self.source.to_le_bytes().to_vec();
        body.push(if self.war { 3 } else if self.pvp { 2 } else { 0 });
        body.extend(self.coins.to_le_bytes());
        if !self.pvp && !self.war {
            body.extend(self.fatigue.to_le_bytes());
            body.extend(self.stamina.to_le_bytes());
        }
        body
    }
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
pub struct Party {
    pub id: u16,
    pub title: u8,
    pub capacity: u8,
    pub members: [Option<u16>; 4],
    pub leader: u8,
}
impl Party {
    /// 426336..426361 的模式 5 只刷新队伍强化标志，不携带标题或席位。
    pub fn power_up_body(&self, enabled: bool) -> Vec<u8> {
        let mut body = self.body(5);
        body.push(u8::from(enabled));
        body
    }
    /// 成员离开后保留空席，不能以迭代时的紧凑序号代替网络槽。
    pub fn seat(&self, actor: u16) -> Option<u8> {
        self.members
            .iter()
            .position(|v| *v == Some(actor))
            .map(|i| i as u8)
    }
    /// 所有安装路径先确认队长座位有效。
    pub fn host(&self) -> u16 {
        self.members[usize::from(self.leader)].expect("validated leader")
    }
    /// 按席位顺序枚举有效角色。
    pub fn actors(&self) -> impl Iterator<Item = u16> + '_ {
        self.members.iter().flatten().copied()
    }
    /// 42601F 对四种发布模式分别读取，空位为 FFFF FF。
    pub fn body(&self, mode: u8) -> Vec<u8> {
        let mut body = 1u16.to_le_bytes().to_vec();
        body.extend(self.id.to_le_bytes());
        body.push(mode);
        if mode <= 1 {
            body.extend([self.title, self.capacity]);
        }
        if matches!(mode, 0 | 2) {
            for actor in self.members {
                body.extend(actor.unwrap_or(u16::MAX).to_le_bytes());
                body.push(if actor.is_some() { 1 } else { u8::MAX });
            }
            body.push(self.leader);
        }
        body
    }
}

pub struct Update {
    pub id: u16,
    pub mode: u8,
    pub info: Option<(u8, u8)>,
    pub seats: Option<([Option<u16>; 4], u8)>,
    pub bonus: Option<u8>,
}
impl Update {
    /// 先校验整批记录再更新画面和网络拓扑，不允许截断包留下半份队伍。
    pub fn parse(body: &[u8]) -> Result<Vec<Self>> {
        let mut r = Reader::new(body);
        let mut result = Vec::new();
        for _ in 0..r.u16()? {
            let id = r.u16()?;
            let mode = r.u8()?;
            ensure!(matches!(mode, 0..=3 | 5), "unknown party mode");
            let info = if mode <= 1 {
                let title = r.u8()?;
                let capacity = r.u8()?;
                ensure!(
                    title <= 6 && (1..=4).contains(&capacity),
                    "invalid party info"
                );
                Some((title, capacity))
            } else {
                None
            };
            let seats = if matches!(mode, 0 | 2) {
                let mut seats = [None; 4];
                for i in 0..4 {
                    let actor = r.u16()?;
                    r.u8()?;
                    if actor != u16::MAX {
                        ensure!(
                            actor != 0 && !seats[..i].contains(&Some(actor)),
                            "invalid party member"
                        );
                        seats[i] = Some(actor);
                    }
                }
                let leader = r.u8()?;
                ensure!(
                    leader < 4 && seats[usize::from(leader)].is_some(),
                    "missing party leader"
                );
                Some((seats, leader))
            } else {
                None
            };
            let bonus = if mode == 5 { Some(r.u8()?) } else { None };
            result.push(Self {
                id,
                mode,
                info,
                seats,
                bonus,
            });
        }
        r.finish()?;
        Ok(result)
    }
}

impl crate::Client {
    /// 命令应答和组队广播独立，等待时到达的广播由频道线程按原次序交付。
    pub fn party_command(&mut self, cmd: Command) -> Result<()> {
        let frame = cmd.frame();
        self.send(frame.opcode, &frame.body)?;
        self.ok(frame.opcode)?;
        Ok(())
    }
}
