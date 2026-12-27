//! 4FAB70、4F8420。普通装备和 ACT 创建单个 MOB 或 APC 时使用的通知。
use super::StationaryObjectPacket;
use crate::{Reader, nudp::PeerMessage};
use anyhow::{Result, ensure};

pub use SUMMON_MONSTER as CREATE_MONSTER;
pub const CREATE_APC: u16 = 0x2e;
pub const SUMMON_NPC: u16 = 0x39;
pub const NPC_NETWORK: u16 = 0x22;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SummonNpcPacket {
    pub index: u16,
    pub uid: u16,
    pub right: bool,
    pub position: [i16;3],
}

impl SummonNpcPacket {
    /// 4F85E0 写入两个短整数、方向和三个坐标，发送者来自同伴席位。
    pub fn message(self) -> PeerMessage {
        let mut body = self.index.to_le_bytes().to_vec();
        body.extend(self.uid.to_le_bytes());
        body.push(u8::from(self.right));
        for n in self.position {body.extend(n.to_le_bytes());}
        PeerMessage{kind:2,opcode:SUMMON_NPC,body}
    }
    /// 94546D 将坐标分别作有符号扩展，FFFF 只在发送前表示尚未分配。
    pub fn decode(body:&[u8])->Result<Self>{
        let mut r=Reader::new(body);
        let index=r.u16()?;
        let uid=r.u16()?;
        let direction=r.u8()?;
        ensure!(direction<=1 && uid!=u16::MAX,"invalid summoned NPC");
        let position=[r.u16()? as i16,r.u16()? as i16,r.u16()? as i16];
        r.finish()?;
        Ok(Self{index,uid,right:direction==1,position})
    }
}
/// 4F8420 的直接创建分支，含七字节参数和有符号继承值，不含 NUDP 包头。
pub const EQUIPMENT_APC_BODY: usize = 32;
/// 4F84FC 的频道预留 APC 没有装备召唤的七字节参数。
pub const MAP_APC_BODY: usize = 25;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MapApcPacket {
    pub index: u16,
    pub team: u16,
    pub level: u8,
    pub uid: u16,
    pub position: [i16; 3],
    pub right: bool,
    pub source: [u16; 2],
    pub inherited: i16,
}

impl MapApcPacket {
    /// 6C47AD → 4F8420 使用 29 预留 UID、直接出场、空动作数据和空附加参数。
    pub fn message(self) -> PeerMessage {
        let mut body = Vec::with_capacity(MAP_APC_BODY);
        body.extend(self.index.to_le_bytes());
        body.extend(self.team.to_le_bytes());
        body.push(self.level);
        body.extend(self.uid.to_le_bytes());
        body.extend(self.position.into_iter().flat_map(i16::to_le_bytes));
        body.extend([self.right.into(), 1]);
        body.extend(self.source.into_iter().flat_map(u16::to_le_bytes));
        body.extend([0; 3]);
        body.extend(self.inherited.to_le_bytes());
        body.push(0);
        PeerMessage { kind: 2, opcode: CREATE_APC, body }
    }

    /// 9450DC 先读取来源和动作模式，预留行不得夹带持续时间和召唤选项。
    pub fn decode(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let index = r.u16()?;
        let team = r.u16()?;
        let level = r.u8()?;
        let uid = r.u16()?;
        let position = [r.u16()? as i16, r.u16()? as i16, r.u16()? as i16];
        let dir = r.u8()?;
        ensure!(dir <= 1 && r.u8()? == 1 && uid != u16::MAX, "invalid map APC binding");
        let source = [r.u16()?, r.u16()?];
        ensure!(r.u8()? == 0 && r.u16()? == 0, "unsupported map APC action");
        let inherited = r.u16()? as i16;
        ensure!(r.u8()? == 0, "unexpected map APC options");
        r.finish()?;
        Ok(Self { index, team, level, uid, position, right: dir == 1, source, inherited })
    }
}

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
        let options = Self {
            flags,
            duration: r.u32()? as i32,
        };
        options.validate()?;
        Ok(options)
    }
    /// 5A9BE0 还写入是否继承、类别二和技能等级，收到阵后由穿戴和 SKL 再核对。
    fn validate(self) -> Result<()> {
        ensure!(
            matches!(self.flags, [0, 0, 0] | [0 | 1, 2, _]),
            "unsupported summon options"
        );
        Ok(())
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
    /// 4FAC5D..4FAC83 在没有七字节扩展时只传十字节，阵型为零，生成时分配编号。
    pub fn base(index: u16, team: u16, level: u8) -> [u8; 10] {
        let [il, ih] = index.to_le_bytes();
        let [tl, th] = team.to_le_bytes();
        [0, il, ih, tl, th, level, 0xff, 0xff, 0, 0]
    }

    /// 4FABF3..4FAC23 先写固定十字节再复制七字节的召唤信息。
    pub fn encode(self) -> [u8; 17] {
        self.encode_with_effect(0)
    }
    /// 4FAC35 首字节是法阵的表现编号。6BD9C8 先按此编号分派，再用模板区分上、下级。
    pub fn encode_with_effect(self, effect: u8) -> [u8; 17] {
        let mut b = Self::base(self.index, self.team, self.level).to_vec();
        b[0] = effect;
        self.options.write(&mut b);
        b.try_into().expect("fixed summon circle data")
    }
    /// 7386D5 的四种精灵及 7385CB 的觉醒保留原字节。调用方还须与来源的出手声明核对。
    pub fn decode(body: &[u8]) -> Result<(StationaryObjectPacket<17>, Self)> {
        let p = StationaryObjectPacket::<17>::decode_body(body)?;
        ensure!(
            p.owner.is_some() && p.index == SUMMON_CIRCLE && p.parameter == 0,
            "invalid circle"
        );
        let mut r = Reader::new(&p.data);
        let effect = r.u8()?;
        let (index, team, level) = (r.u16()?, r.u16()?, r.u8()?);
        ensure!(matches!((effect, index),
            (0, _) | (1, 60007 | 60023) | (2, 60006 | 60020)
            | (3, 60008 | 60021) | (4, 60009 | 60022) | (6, 60024)),
            "invalid summon circle effect");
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
pub struct SummonActorPacket {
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

impl SummonActorPacket {
    /// 4FAC94 和 945597 共用单行 16。已分配的阵后对象号不能交给工厂重新分配。
    pub fn monster_packet(self) -> Result<SummonPacket> {
        let SummonActor::Monster(jump) = self.actor else {
            anyhow::bail!("APC requires 2E");
        };
        let [link, on_source_lost, skill_level] = self.options.flags;
        Ok(SummonPacket {
            channel: false,
            source: self.source,
            inherited: self.stat,
            team: self.team,
            monsters: vec![SummonMonster {
                index: self.index,
                level: self.level,
                identity: self.identity,
                direction: self.right.into(),
                position: self.position,
                action: u8::from(jump.is_some()),
                data: jump.map(Vec::from).unwrap_or_default(),
                parameters: Some(SummonParameters {
                    link, on_source_lost, skill_level, lifetime: self.options.duration,
                }),
                factory_argument: 0,
                field_2d50: 0,
            }],
        })
    }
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
            SummonActor::Monster(_) => return self.monster_packet()?.message(),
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
                let packet = SummonPacket::decode_body(r.take(body.len())?)?;
                let [m] = packet.monsters.as_slice() else {
                    anyhow::bail!("expected one monster")
                };
                ensure!(
                    !packet.channel
                        && m.direction <= 1
                        && m.field_2d50 == 0
                        && m.factory_argument == 0,
                    "invalid monster binding"
                );
                let jump = match (m.action, m.data.as_slice()) {
                    (0, []) => None,
                    (1, data) => Some(data.try_into()?),
                    _ => anyhow::bail!("unsupported monster spawn mode"),
                };
                let params = m
                    .parameters
                    .ok_or_else(|| anyhow::anyhow!("missing monster options"))?;
                let options = SummonOptions {
                    flags: [params.link, params.on_source_lost, params.skill_level],
                    duration: params.lifetime,
                };
                options.validate()?;
                Self {
                    source: packet.source,
                    identity: m.identity,
                    index: m.index,
                    team: packet.team,
                    level: m.level,
                    right: m.direction == 1,
                    position: m.position,
                    stat: packet.inherited,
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
    /// 7AB880 的命令三来自 AI 怪物，目标存在标志后才有双字标识。
    Etc {
        command: i32,
        duration: i32,
        focus: Option<[u16; 2]>,
    },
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
            SummonCommand::Etc { .. } => (3, &[]),
            SummonCommand::Rise => (4, &[]),
            SummonCommand::Die(mode) => (5, std::slice::from_ref(mode)),
        };
        body.extend(kind.to_le_bytes());
        body.extend(values.iter().flat_map(|v| v.to_le_bytes()));
        if let SummonCommand::Etc {
            command,
            duration,
            focus,
        } = self.command
        {
            body.extend(command.to_le_bytes());
            body.extend(duration.to_le_bytes());
            body.push(u8::from(focus.is_some()));
            if let Some(id) = focus {
                body.extend(id.into_iter().flat_map(u16::to_le_bytes));
            }
        }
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
            3 => SummonCommand::Etc {
                command: r.u32()? as i32,
                duration: r.u32()? as i32,
                focus: match r.u8()? {
                    0 => None,
                    1 => Some([r.u16()?, r.u16()?]),
                    _ => anyhow::bail!("invalid command target flag"),
                },
            },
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

pub const SUMMON_MONSTER: u16 = 0x16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SummonParameters {
    pub link: u8,
    pub on_source_lost: u8,
    pub skill_level: u8,
    pub lifetime: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SummonMonster {
    pub index: u16,
    pub level: u8,
    pub identity: [u16; 2],
    pub direction: u8,
    pub position: [i16; 3],
    pub action: u8,
    pub data: Vec<u8>,
    pub parameters: Option<SummonParameters>,
    pub factory_argument: u32,
    pub field_2d50: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SummonPacket {
    pub channel: bool,
    pub source: [u16; 2],
    pub inherited: i16,
    pub team: u16,
    pub monsters: Vec<SummonMonster>,
}

impl SummonPacket {
    /// 4FAC9C 逐字段写入，附加参数为连续七字节，不能使用 Rust 结构体对齐。
    pub fn message(&self) -> Result<PeerMessage> {
        let mut body = vec![self.channel as u8];
        for value in self.source {
            body.extend(value.to_le_bytes());
        }
        body.extend(self.inherited.to_le_bytes());
        body.extend(self.team.to_le_bytes());
        body.push(self.monsters.len().try_into()?);
        for m in &self.monsters {
            body.extend(m.index.to_le_bytes());
            body.push(m.level);
            for value in m.identity {
                body.extend(value.to_le_bytes());
            }
            body.push(m.direction);
            for value in m.position {
                body.extend(value.to_le_bytes());
            }
            body.push(m.action);
            body.extend(u16::try_from(m.data.len())?.to_le_bytes());
            body.extend(&m.data);
            body.push(m.parameters.is_some() as u8);
            if let Some(p) = m.parameters {
                body.extend([p.link, p.on_source_lost, p.skill_level]);
                body.extend(p.lifetime.to_le_bytes());
            }
            body.extend(m.factory_argument.to_le_bytes());
            body.extend(m.field_2d50.to_le_bytes());
        }
        Ok(PeerMessage {
            kind: 2,
            opcode: SUMMON_MONSTER,
            body,
        })
    }

    /// 945597…945779 保留原始等级、出场参数和未知字段，工厂实例化时再应用等级下限。
    pub fn decode_body(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let channel = r.u8()?;
        ensure!(channel <= 1, "invalid summon channel flag");
        let channel = channel != 0;
        let source = [r.u16()?, r.u16()?];
        let inherited = r.u16()? as i16;
        let team = r.u16()?;
        let count = r.u8()?;
        let mut monsters = Vec::with_capacity(count.into());
        for _ in 0..count {
            let index = r.u16()?;
            let level = r.u8()?;
            let identity = [r.u16()?, r.u16()?];
            let direction = r.u8()?;
            let position = [r.u16()? as i16, r.u16()? as i16, r.u16()? as i16];
            let action = r.u8()?;
            let len = r.u16()?;
            let data = r.take(len.into())?.to_vec();
            let present = r.u8()?;
            ensure!(present <= 1, "invalid summon options flag");
            let parameters = if present != 0 {
                Some(SummonParameters {
                    link: r.u8()?,
                    on_source_lost: r.u8()?,
                    skill_level: r.u8()?,
                    lifetime: r.u32()? as i32,
                })
            } else {
                None
            };
            monsters.push(SummonMonster {
                index,
                level,
                identity,
                direction,
                position,
                action,
                data,
                parameters,
                factory_argument: r.u32()?,
                field_2d50: r.u16()?,
            });
        }
        r.finish()?;
        Ok(Self {
            channel,
            source,
            inherited,
            team,
            monsters,
        })
    }
}

#[cfg(test)]
mod command_tests {
    use super::*;
    /// 7AC61F 在目标标志为零时绝不读取后面的两个字。
    #[test]
    fn mob_etc_command() -> Result<()> {
        for focus in [None, Some([0x111, 8])] {
            let p = SummonCommandPacket {
                target: [0x211, 123],
                controller: 7,
                command: SummonCommand::Etc {
                    command: -1,
                    duration: 5000,
                    focus,
                },
            };
            let mut b = p.message().body;
            assert_eq!(&b[..8], &[17, 2, 123, 0, 7, 0, 3, 0]);
            assert_eq!(b.len(), if focus.is_none() { 17 } else { 21 });
            assert_eq!(SummonCommandPacket::decode(&b)?, p);
            for i in 0..b.len() {
                assert!(SummonCommandPacket::decode(&b[..i]).is_err());
            }
            b[16] = 2;
            assert!(SummonCommandPacket::decode(&b).is_err());
        }
        Ok(())
    }
}
