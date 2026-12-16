//! 4FAB70、4F8420。普通装备和 ACT 创建单个 MOB 或 APC 时使用的通知。
use super::StationaryObjectPacket;
use crate::{Reader, nudp::PeerMessage};
use anyhow::{Result, ensure};

pub const CREATE_MONSTER: u16 = 0x16;
pub const CREATE_APC: u16 = 0x2e;
pub const SUMMON_CIRCLE: u16 = 48024;
pub const APC_NETWORK: u16 = 0x111;
pub const SEND_MESSAGE: u16 = 0x34;

/// 459CD0 的七字节块，+3 为持续时间。保留来自装备或 ACT 的三个前导字节。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SummonOptions {
    pub flags: [u8; 3],
    pub duration: i32,
}
impl SummonOptions {
    /// 46DF55、46E1C1。两个装备分支使用同一字段顺序。
    pub fn equipment(duration: i32) -> Self {
        Self {
            flags: [1, 2, 0],
            duration,
        }
    }
    /// AEBD44 和 AF1874。APC 召唤由接收对象类型选择第二个字节。
    pub fn action(duration: i32, apc_on_active: bool) -> Self {
        Self {
            flags: [0, if apc_on_active { 2 } else { 0 }, 0],
            duration,
        }
    }
    /// 4FAEE8 写出整个定长结构，不插入字节对齐。
    fn write(self, bytes: &mut Vec<u8>) {
        bytes.extend(self.flags);
        bytes.extend(self.duration.to_le_bytes());
    }
    /// 94575D、9451EC 所在的读取分支保留持续时间符号。
    fn read(r: &mut Reader<'_>) -> Result<Self> {
        let flags = [r.u8()?, r.u8()?, r.u8()?];
        ensure!(
            matches!(flags, [0, 0, 0] | [0, 2, 0] | [1, 2, 0]),
            "unsupported summon options"
        );
        Ok(Self {
            flags,
            duration: r.u32()? as i32,
        })
    }
}

/// 4FAC35 的 48024 附加数据。普通阵型为零，FFFF 表示在生成时分配新编号。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SummonCircleData {
    pub index: u16,
    pub team: u16,
    pub level: u8,
    pub options: SummonOptions,
}
impl SummonCircleData {
    /// 4FABF3..4FAC23 先写固定十字节再复制七字节的召唤信息。
    pub fn encode(self) -> [u8; 17] {
        let mut b = vec![0];
        b.extend(self.index.to_le_bytes());
        b.extend(self.team.to_le_bytes());
        b.push(self.level);
        b.extend(u16::MAX.to_le_bytes());
        b.extend([0; 2]);
        self.options.write(&mut b);
        b.try_into().expect("fixed summon circle data")
    }
    /// 只接收上游已有装备或 ACT 声明的普通召唤阵。
    pub fn decode(body: &[u8]) -> Result<(StationaryObjectPacket<17>, Self)> {
        let p = StationaryObjectPacket::<17>::decode_body(body)?;
        ensure!(
            p.owner.is_some() && p.index == SUMMON_CIRCLE && p.parameter == 0,
            "invalid circle"
        );
        let mut r = Reader::new(&p.data);
        ensure!(r.u8()? == 0, "unknown circle mode");
        let (index, team, level) = (r.u16()?, r.u16()?, r.u8()?);
        ensure!(
            r.u16()? == u16::MAX && r.u16()? == 0,
            "unexpected circle binding"
        );
        let options = SummonOptions::read(&mut r)?;
        r.finish()?;
        Ok((
            p,
            Self {
                index,
                team,
                level,
                options,
            },
        ))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SummonActor {
    Monster(Option<[u8; 8]>),
    Apc,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SummonPacket {
    pub source: [u16; 2],
    pub identity: [u16; 2],
    pub index: u16,
    pub team: u16,
    pub level: u8,
    pub right: bool,
    pub position: [i16; 3],
    pub stat: i16,
    pub actor: SummonActor,
    pub options: SummonOptions,
}

impl SummonPacket {
    /// 4FAC94 和 4F8456 的创建参数。APC 的网络号由接收端安装，报文只写对象号。
    pub fn message(self) -> Result<PeerMessage> {
        ensure!(
            self.identity[1] != u16::MAX
                && self.source[1] != u16::MAX
                && self.source != self.identity,
            "invalid summon identity"
        );
        let mut body = Vec::new();
        let opcode = match self.actor {
            SummonActor::Monster(jump) => {
                body.push(0);
                body.extend(self.source.into_iter().flat_map(u16::to_le_bytes));
                body.extend(self.stat.to_le_bytes());
                body.extend(self.team.to_le_bytes());
                body.push(1);
                body.extend(self.index.to_le_bytes());
                body.push(self.level);
                body.extend(self.identity.into_iter().flat_map(u16::to_le_bytes));
                body.push(self.right.into());
                body.extend(self.position.into_iter().flat_map(i16::to_le_bytes));
                if let Some(data) = jump {
                    body.push(1);
                    body.extend(8u16.to_le_bytes());
                    body.extend(data);
                } else {
                    body.extend([0; 3]);
                }
                body.push(1);
                self.options.write(&mut body);
                body.extend([0; 6]);
                CREATE_MONSTER
            }
            SummonActor::Apc => {
                ensure!(self.identity[0] == APC_NETWORK, "invalid APC network");
                body.extend(self.index.to_le_bytes());
                body.extend(self.team.to_le_bytes());
                body.push(self.level);
                body.extend(self.identity[1].to_le_bytes());
                body.extend(self.position.into_iter().flat_map(i16::to_le_bytes));
                body.extend([self.right.into(), 0]);
                body.extend(self.source.into_iter().flat_map(u16::to_le_bytes));
                body.extend([0; 3]);
                body.extend(self.stat.to_le_bytes());
                body.push(1);
                self.options.write(&mut body);
                CREATE_APC
            }
        };
        Ok(PeerMessage {
            kind: 2,
            opcode,
            body,
        })
    }
    /// 945597、9450DC 拆分对象。截断及未知附加数据在安装身份前拒绝。
    pub fn decode(opcode: u16, body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let result = match opcode {
            CREATE_MONSTER => {
                ensure!(r.u8()? == 0, "unexpected monster binding");
                let source = [r.u16()?, r.u16()?];
                let stat = r.u16()? as i16;
                let team = r.u16()?;
                ensure!(r.u8()? == 1, "expected one monster");
                let index = r.u16()?;
                let level = r.u8()?;
                let identity = [r.u16()?, r.u16()?];
                let dir = r.u8()?;
                let position = [r.u16()? as i16, r.u16()? as i16, r.u16()? as i16];
                let jump = match (r.u8()?, r.u16()?) {
                    (0, 0) => None,
                    (1, 8) => Some(r.take(8)?.try_into()?),
                    _ => anyhow::bail!("unsupported monster spawn mode"),
                };
                ensure!(
                    dir <= 1 && r.u8()? == 1,
                    "invalid monster direction or options"
                );
                let options = SummonOptions::read(&mut r)?;
                ensure!(r.u32()? == 0 && r.u16()? == 0, "unexpected monster suffix");
                Self {
                    source,
                    identity,
                    index,
                    team,
                    level,
                    right: dir == 1,
                    position,
                    stat,
                    actor: SummonActor::Monster(jump),
                    options,
                }
            }
            CREATE_APC => {
                let index = r.u16()?;
                let team = r.u16()?;
                let level = r.u8()?;
                let identity = [APC_NETWORK, r.u16()?];
                let position = [r.u16()? as i16, r.u16()? as i16, r.u16()? as i16];
                let dir = r.u8()?;
                ensure!(dir <= 1 && r.u8()? == 0, "unexpected APC binding");
                let source = [r.u16()?, r.u16()?];
                ensure!(r.u8()? == 0 && r.u16()? == 0, "unsupported APC spawn mode");
                let stat = r.u16()? as i16;
                ensure!(r.u8()? == 1, "missing APC options");
                let options = SummonOptions::read(&mut r)?;
                Self {
                    source,
                    identity,
                    index,
                    team,
                    level,
                    right: dir == 1,
                    position,
                    stat,
                    actor: SummonActor::Apc,
                    options,
                }
            }
            _ => anyhow::bail!("unexpected summon opcode"),
        };
        r.finish()?;
        ensure!(
            result.identity[1] != u16::MAX
                && result.source[1] != u16::MAX
                && result.source != result.identity,
            "invalid summon identity"
        );
        Ok(result)
    }
}
/// 由被动对象向活动对象发送的 0x34。消息三要求发送者是 CNAIMonster。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SummonCommand {
    Attack(i32),
    Move([i32; 4]),
    Rise,
    Die(i32),
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SummonCommandPacket {
    pub target: [u16; 2],
    pub controller: u16,
    pub command: SummonCommand,
}
impl SummonCommandPacket {
    /// AEDBE8、AEDCC0、AEDE84、AEDF35 先写身份与消息号，再写对应数量的整数。
    pub fn message(self) -> PeerMessage {
        let mut body = Vec::new();
        body.extend(self.target.into_iter().flat_map(u16::to_le_bytes));
        body.extend(self.controller.to_le_bytes());
        let (kind, values): (u16, &[i32]) = match &self.command {
            SummonCommand::Attack(slot) => (1, std::slice::from_ref(slot)),
            SummonCommand::Move(values) => (2, values),
            SummonCommand::Rise => (4, &[]),
            SummonCommand::Die(mode) => (5, std::slice::from_ref(mode)),
        };
        body.extend(kind.to_le_bytes());
        body.extend(values.iter().flat_map(|v| v.to_le_bytes()));
        PeerMessage {
            kind: 2,
            opcode: SEND_MESSAGE,
            body,
        }
    }
    /// 943177 按目标查找活动对象。4F90D0 核对控制角色，7AC510 按消息号分派。
    pub fn decode(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let target = [r.u16()?, r.u16()?];
        let controller = r.u16()?;
        let command = match r.u16()? {
            1 => SummonCommand::Attack(r.u32()? as i32),
            2 => SummonCommand::Move([
                r.u32()? as i32,
                r.u32()? as i32,
                r.u32()? as i32,
                r.u32()? as i32,
            ]),
            4 => SummonCommand::Rise,
            5 => SummonCommand::Die(r.u32()? as i32),
            _ => anyhow::bail!("unsupported passive sender command"),
        };
        r.finish()?;
        Ok(Self {
            target,
            controller,
            command,
        })
    }
}
