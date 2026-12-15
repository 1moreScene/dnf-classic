//! IRDCollisionObject::summonMonster 4FAC94 和 CNRDUdpModule 945597 的批量对象通知。
use super::*;
use crate::nudp::PeerMessage;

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
        let channel = r.u8()? != 0;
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
            let parameters = if r.u8()? != 0 {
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
