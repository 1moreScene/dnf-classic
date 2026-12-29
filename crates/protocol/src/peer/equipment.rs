//! 4645BB..464C2B 发送、946318..9464CA 接收的装备效果，沿用角色状态整数压缩。
use super::{Reader, Result, decode_state_arguments, encode_state_arguments};

pub const EQUIPMENT_EFFECT: u16 = 0x2d;

/// 项目可靠对等扩展。独立编号，不修改原 13、14、2D 的正文或事件含义。
pub const EQUIPMENT_STATUS: u16 = u16::MAX;

/// 原项目的 19 字节限时状态保持不变。快捷栏状态用穿戴品质校验同编号换装，末字节只传种类数。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EquipmentState {
    Timed(u32),
    QuickSlots { additional: u32, count: u8 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EquipmentStatusPacket {
    pub owner: [u16; 2],
    pub position: [u8; 2],
    pub seed: u32,
    pub slot: u8,
    pub item: u32,
    pub state: EquipmentState,
}

impl EquipmentStatusPacket {
    /// 只发送触发状态，属性、倍率和最大时长由接收端自行查询。
    pub fn message(self) -> crate::nudp::PeerMessage {
        let mut body = Vec::with_capacity(20);
        for id in self.owner {
            body.extend(id.to_le_bytes());
        }
        body.extend(self.position);
        body.extend(self.seed.to_le_bytes());
        body.push(self.slot);
        body.extend(self.item.to_le_bytes());
        match self.state {
            EquipmentState::Timed(ms) => body.extend(ms.to_le_bytes()),
            EquipmentState::QuickSlots { additional, count } => {
                body.extend(additional.to_le_bytes());
                body.push(count);
            }
        }
        crate::nudp::PeerMessage { kind: 2, opcode: EQUIPMENT_STATUS, body }
    }

    /// 两种状态分别严格消费固定长度，接收者再按已穿戴实例核对类型。
    pub fn decode_body(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let packet = Self {
            owner: [r.u16()?, r.u16()?],
            position: [r.u8()?, r.u8()?],
            seed: r.u32()?,
            slot: r.u8()?,
            item: r.u32()?,
            state: if body.len() == 20 {
                EquipmentState::QuickSlots { additional: r.u32()?, count: r.u8()? }
            } else {
                EquipmentState::Timed(r.u32()?)
            },
        };
        r.finish()?;
        Ok(packet)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EquipmentEffectPacket {
    pub owner: [u16; 2],
    pub event: u8,
    pub slot: u8,
    pub target: Option<[u16; 2]>,
    pub condition: u8,
    pub source: u8,
    pub arguments: Vec<i32>,
}

impl EquipmentEffectPacket {
    /// 4646E4、46491F 只有攻击与被击带伤害、属性集合和攻击类型。
    pub fn valid_arguments(&self) -> bool {
        match (self.event, self.target, self.arguments.as_slice()) {
            (0 | 1, Some(_), [0 | 1, _, n, rest @ ..]) => usize::try_from(*n)
                .ok()
                .is_some_and(|n| n + 1 == rest.len() && rest[..n].windows(2).all(|v| v[0] < v[1])),
            (0, None, [0 | 1, 0, 0]) => true,
            (2..=9, _, [0 | 1]) => true,
            _ => false,
        }
    }
    /// 46463E 无目标时两段均为 FFFF。原消息的长度以压缩后的字节数计。
    pub fn message(&self) -> Result<crate::nudp::PeerMessage> {
        let mut body = Vec::new();
        for id in self.owner {
            body.extend(id.to_le_bytes());
        }
        body.extend([self.event, self.slot]);
        for id in self.target.unwrap_or([u16::MAX; 2]) {
            body.extend(id.to_le_bytes());
        }
        body.extend([self.condition, self.source]);
        let args = encode_state_arguments(&self.arguments);
        body.extend(u16::try_from(args.len())?.to_le_bytes());
        body.extend(args);
        Ok(crate::nudp::PeerMessage {
            kind: 2,
            opcode: EQUIPMENT_EFFECT,
            body,
        })
    }

    /// 946483 交给原 4FC870 还原参数，先验证整包再允许按角色和穿戴部位分派。
    pub fn decode_body(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let owner = [r.u16()?, r.u16()?];
        let event = r.u8()?;
        let slot = r.u8()?;
        let target = [r.u16()?, r.u16()?];
        let condition = r.u8()?;
        let source = r.u8()?;
        let size = usize::from(r.u16()?);
        let arguments = decode_state_arguments(r.take(size)?)?;
        r.finish()?;
        Ok(Self {
            owner,
            event,
            slot,
            target: (target != [u16::MAX; 2]).then_some(target),
            condition,
            source,
            arguments,
        })
    }
}
