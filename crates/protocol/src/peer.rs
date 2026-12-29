//! 原对象状态报文：0x4FD040 写入，0x942550 的 case 5 读取；与频道 CREATE 命令分属不同协议。
use crate::Reader;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

mod monster_ai;
pub use monster_ai::{MonsterAICondition, MONSTER_AI_CONDITION};
mod monster_armor;
pub use monster_armor::{MonsterArmorPacket, MONSTER_ARMOR};
mod monster_target;
pub use monster_target::{MonsterTargetPacket, MONSTER_TARGET};
mod monster_message;
pub use monster_message::*;
mod combat;
pub use combat::*;
mod summon;
pub use summon::*;
mod object_action;
pub use object_action::*;

pub const SET_STATE: u16 = 5;
pub const USE_SKILL: u16 = 0x19;
pub const USE_ITEM: u16 = 0x18;
pub const THROW_MASTERY: u16 = 0x11;

/// 4E2407 和 94427E 先读两个对象标识，再把第三个短整数符号扩展。
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct ThrowMasteryPacket {
    pub identity: [u16;2],
    pub bonus: i16,
}
impl ThrowMasteryPacket {
    /// 消息必须跟在对应投掷物的创建之后。
    pub fn message(self) -> crate::nudp::PeerMessage {
        let mut body=Vec::with_capacity(6);
        for v in self.identity { body.extend(v.to_le_bytes()); }
        body.extend(self.bonus.to_le_bytes());
        crate::nudp::PeerMessage{kind:2,opcode:THROW_MASTERY,body}
    }
    /// 只接收一个对象的参数，不接受残包或尾随数据。
    pub fn decode_body(body:&[u8])->Result<Self>{
        let mut r=Reader::new(body);
        let packet=Self{identity:[r.u16()?,r.u16()?], bonus:r.u16()? as i16};
        r.finish()?;
        Ok(packet)
    }
}

/// 4C6BB0 和 945A97 共用对象身份、物品编号与发送时钟。没有格号和客户端提供的效果数值。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UseItemPacket {
    pub identity: [u16; 2],
    pub item: u32,
    pub time: u32,
}

impl UseItemPacket {
    /// 类型二的 18h 先写两个短整数，再写两个双字。
    pub fn message(self) -> crate::nudp::PeerMessage {
        let mut body = Vec::with_capacity(12);
        for v in self.identity { body.extend_from_slice(&v.to_le_bytes()); }
        body.extend_from_slice(&self.item.to_le_bytes());
        body.extend_from_slice(&self.time.to_le_bytes());
        crate::nudp::PeerMessage { kind: 2, opcode: USE_ITEM, body }
    }

    /// 945AAD…945ACE 按 +54、+54、+5C、+5C 的顺序读取完整正文。
    pub fn decode_body(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let packet = Self {
            identity: [r.u16()?, r.u16()?],
            item: r.u32()?,
            time: r.u32()?,
        };
        r.finish()?;
        Ok(packet)
    }
}
pub const HIT: u16 = 0x13;
pub const CREATE_PASSIVE_OBJECT: u16 = 0x15;
mod equipment;
pub use equipment::{EQUIPMENT_EFFECT, EquipmentEffectPacket, EQUIPMENT_STATUS, EquipmentState, EquipmentStatusPacket};
mod passive;
pub use passive::{ParticleMovement, PassiveObjectPacket, StraightParticle};
mod master;
pub(crate) use master::Assignments;
mod object;
pub use object::{DESTROY_OBJECT, MAP_OBJECT_NETWORK, ObjectMessage, SET_MASTER, passive_network};
pub const SET_HP: u16 = 0x0c;
pub const SET_MP: u16 = 0x0d;
pub const SET_LEVEL: u16 = 0x0f;

/// 原 42C600..42C663 发送两个对象标识和新旧等级。对等消息没有经验或技能点。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LevelPacket {
    pub identity: [u16; 2],
    pub previous: u8,
    pub level: u8,
}

impl LevelPacket {
    /// 复用可靠类型二广播，正文依次为网络编号、对象编号、原等级、新等级。
    pub fn message(self) -> crate::nudp::PeerMessage {
        let mut body = self.identity[0].to_le_bytes().to_vec();
        body.extend(self.identity[1].to_le_bytes());
        body.extend([self.previous, self.level]);
        crate::nudp::PeerMessage {
            kind: 2,
            opcode: SET_LEVEL,
            body,
        }
    }

    /// 944006..94403D 按两个字和两个字节读取，禁止部分写入及额外字段。
    pub fn decode_body(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let packet = Self {
            identity: [r.u16()?, r.u16()?],
            previous: r.u8()?,
            level: r.u8()?,
        };
        r.finish()?;
        Ok(packet)
    }
}

/// 原 4BEC30 写入、942550 case 0x0D 读取的 MP 通知。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MpPacket {
    pub identity: [u16; 2],
    pub value: i32,
}
impl MpPacket {
    /// 原正文为两个 u16 标识和一个 i32，共八字节，保留有符号位模式。
    pub fn encode_body(&self) -> Vec<u8> {
        let mut body = Vec::with_capacity(8);
        for value in self.identity {
            body.extend_from_slice(&value.to_le_bytes());
        }
        body.extend_from_slice(&self.value.to_le_bytes());
        body
    }
    /// 严格消费整个 MP 正文；截断或多余数据不得进入实际写入消费者。
    pub fn decode_body(body: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(body);
        let identity = [reader.u16()?, reader.u16()?];
        let value = reader.u32()? as i32;
        reader.finish()?;
        Ok(Self { identity, value })
    }
}

/// 原 4BE060 写入、942550 case 0x0C 读取的 HP 通知，减少量保持钳制前的请求差值。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HpPacket {
    pub identity: [u16; 2],
    pub requested: i32,
    pub decrease: i32,
}
impl HpPacket {
    /// 原正文固定十二字节；数值保留有符号位模式。
    pub fn encode_body(&self) -> Vec<u8> {
        let mut body = Vec::with_capacity(12);
        for value in self.identity {
            body.extend_from_slice(&value.to_le_bytes());
        }
        body.extend_from_slice(&self.requested.to_le_bytes());
        body.extend_from_slice(&self.decrease.to_le_bytes());
        body
    }
    /// 完整匹配正文后才允许交给对象 HP 消费者。
    pub fn decode_body(body: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(body);
        let identity = [reader.u16()?, reader.u16()?];
        let requested = reader.u32()? as i32;
        let decrease = reader.u32()? as i32;
        reader.finish()?;
        Ok(Self {
            identity,
            requested,
            decrease,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HitPacket {
    pub attacker: [u16; 2],
    pub target: [u16; 2],
    /// 原接触框第一个坐标直接写四字节浮点位模式，其余五个值先截断成 i32 再取低十六位。
    pub contact_x_bits: u32,
    pub contact_remaining: [i16; 5],
    pub stuck: bool,
    /// 原发送调用 +24、接收调用 +54，仅传输随机返回值的低十六位。
    pub random_seed: u16,
}
impl HitPacket {
    /// 原 4FAF50 的完整 25 字节正文；接触框的不对称字段宽度不能归一成六个 float。
    pub fn encode_body(&self) -> Vec<u8> {
        let mut body = Vec::with_capacity(25);
        for value in self.attacker.into_iter().chain(self.target) {
            body.extend_from_slice(&value.to_le_bytes());
        }
        body.extend_from_slice(&self.contact_x_bits.to_le_bytes());
        for value in self.contact_remaining {
            body.extend_from_slice(&value.to_le_bytes());
        }
        body.push(u8::from(self.stuck));
        body.extend_from_slice(&self.random_seed.to_le_bytes());
        body
    }
    /// 原 942550 case 0x13 的字段读取顺序；解码只产生通知数据，不提前执行伤害或受击回调。
    pub fn decode_body(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let attacker = [r.u16()?, r.u16()?];
        let target = [r.u16()?, r.u16()?];
        let contact_x_bits = r.u32()?;
        let mut contact_remaining = [0; 5];
        for value in &mut contact_remaining {
            *value = r.u16()? as i16;
        }
        let stuck = r.u8()?;
        let random_seed = r.u16()?;
        r.finish()?;
        Ok(Self {
            attacker,
            target,
            contact_x_bits,
            contact_remaining,
            stuck: stuck != 0,
            random_seed,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UseSkillPacket {
    pub network_id: u16,
    pub object_id: u16,
    pub skill: u8,
    pub level: u8,
    pub remaining_mp: i32,
    /// 原接收分支为真时再调用技能对象 56BA90 和角色 4F27C0；不是技能按键编号。
    pub run_skill_hooks: bool,
}
impl UseSkillPacket {
    /// 原 4EE9E0 写入的 P2P 0x19 正文；与频道 USE_SKILL 命令 0x29 分开。
    pub fn encode_body(&self) -> Vec<u8> {
        let mut body = Vec::with_capacity(11);
        body.extend_from_slice(&self.network_id.to_le_bytes());
        body.extend_from_slice(&self.object_id.to_le_bytes());
        body.extend([self.skill, self.level]);
        body.extend_from_slice(&self.remaining_mp.to_le_bytes());
        body.push(u8::from(self.run_skill_hooks));
        body
    }
    /// 原 942550 case 0x19 的读取顺序；MP 由非控制对象消费者更新，控制端已在入口扣除。
    pub fn decode_body(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let network_id = r.u16()?;
        let object_id = r.u16()?;
        let skill = r.u8()?;
        let level = r.u8()?;
        let remaining_mp = r.u32()? as i32;
        let run_skill_hooks = r.u8()?;
        r.finish()?;
        Ok(Self {
            network_id,
            object_id,
            skill,
            level,
            remaining_mp,
            run_skill_hooks: run_skill_hooks != 0,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetStatePacket {
    pub network_id: u16,
    pub object_id: u16,
    pub state: u8,
    pub arguments: Vec<i32>,
}

/// 原 0x4FC6C0：整数按原有符号位模式分成最高组在前的七位组，负数使用五字节，不做 ZigZag。
pub fn encode_state_arguments(arguments: &[i32]) -> Vec<u8> {
    let mut output = Vec::new();
    for value in arguments {
        let value = *value as u32;
        let groups = ((32 - value.leading_zeros()).max(1)).div_ceil(7);
        for group in (0..groups).rev() {
            let byte = ((value >> (group * 7)) & 0x7f) as u8;
            output.push(byte | if group != 0 { 0x80 } else { 0 });
        }
    }
    output
}

/// 原 0x4FC870 解码完整七位组序列；网络边界拒绝截断及溢出，不把未终止值静默丢弃。
pub fn decode_state_arguments(bytes: &[u8]) -> Result<Vec<i32>> {
    let mut values = Vec::new();
    let mut current = 0_u32;
    let mut count = 0;
    for byte in bytes {
        count += 1;
        ensure!(
            count <= 5 && current <= u32::MAX >> 7,
            "state argument overflow"
        );
        current = (current << 7) | u32::from(byte & 0x7f);
        if byte & 0x80 == 0 {
            values.push(current as i32);
            count = 0;
            current = 0;
        }
    }
    ensure!(count == 0, "unterminated state argument");
    Ok(values)
}
impl SetStatePacket {
    /// 只编码原 case 5 的正文；外层 P2P 包头、压缩和传输由各自消费者负责。
    pub fn encode_body(&self) -> Result<Vec<u8>> {
        let arguments = encode_state_arguments(&self.arguments);
        let length =
            u16::try_from(arguments.len()).context("state arguments exceed original u16 length")?;
        let mut body = Vec::with_capacity(7 + arguments.len());
        body.extend_from_slice(&self.network_id.to_le_bytes());
        body.extend_from_slice(&self.object_id.to_le_bytes());
        body.push(self.state);
        body.extend_from_slice(&length.to_le_bytes());
        body.extend_from_slice(&arguments);
        Ok(body)
    }
    /// 按原字段顺序解析正文，完整长度匹配后才将参数交给角色状态消费者。
    pub fn decode_body(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let network_id = r.u16()?;
        let object_id = r.u16()?;
        let state = r.u8()?;
        let length = usize::from(r.u16()?);
        let arguments = decode_state_arguments(r.take(length)?)?;
        r.finish()?;
        Ok(Self {
            network_id,
            object_id,
            state,
            arguments,
        })
    }
}

pub const MOTION: u16 = 4;

/// 5228A0→942B3D→520F60 的完整运动记录。对象与控制角色分别校验。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionPacket {
    pub object: [u16; 2],
    pub owner: [u16; 2],
    pub room: [u8; 2],
    pub position: [f32; 3],
    pub velocity: [f32; 3],
    pub acceleration: [i32; 3],
    pub remaining: [i32; 3],
    pub direction: u8,
}
impl MotionPacket {
    /// 房间切换或控制权转交时，丢弃旧房通知和早于新基准抵达的增量，等待下一次完整校正。
    pub fn ready_for(bytes: &[u8], room: [u8; 2], has_baseline: bool) -> Result<bool> {
        let mut r = Reader::new(bytes);
        r.take(8)?;
        Ok(r.take(2)? == room && (r.u32()? == 0x10 || has_baseline))
    }
    /// 5228F4..5229A0 的公共前缀。增量不能跨房间、网络对象或控制者复用。
    fn header(&self) -> Vec<u8> {
        let mut body = Vec::new();
        for value in self.object.into_iter().chain(self.owner) {
            body.extend(value.to_le_bytes());
        }
        body.extend(self.room);
        body
    }
    /// 验证前一份运动记录属于同一个受控对象和房间。
    fn matches(&self, last: &Self) -> bool {
        self.object == last.object && self.owner == last.owner && self.room == last.room
    }
    /// 5229B6 的位 4 表示完整三轴数据，后跟两组三个浮点数和两组三个整数。
    pub fn encode_body(&self) -> Vec<u8> {
        let mut body = self.header();
        body.extend(0x10u32.to_le_bytes());
        for value in self.position.into_iter().chain(self.velocity) {
            body.extend(value.to_le_bytes());
        }
        for value in self.acceleration.into_iter().chain(self.remaining) {
            body.extend(value.to_le_bytes());
        }
        body.push(self.direction);
        body
    }
    /// 521CA0 对四组三轴从第 26、20、14、8 位起各写两位。0 附原值，1 置零，2 继承，3 仅用于无限时长。
    pub fn encode_after(&self, last: &Self) -> Vec<u8> {
        if !self.matches(last) {
            return self.encode_body();
        }
        let mut mask = u32::from(self.direction) << 5;
        let mut body = self.header();
        let at = body.len();
        body.extend(0u32.to_le_bytes());
        for (shift, current, previous) in [
            (
                26,
                self.position.map(f32::to_bits),
                last.position.map(f32::to_bits),
            ),
            (
                20,
                self.velocity.map(f32::to_bits),
                last.velocity.map(f32::to_bits),
            ),
            (
                14,
                self.acceleration.map(|v| v as u32),
                last.acceleration.map(|v| v as u32),
            ),
            (
                8,
                self.remaining.map(|v| v as u32),
                last.remaining.map(|v| v as u32),
            ),
        ] {
            // DD38A0 为 10.0f，C5C294 向零截断。仅比较时缩放，实际传送原始 float。
            let compare = |bits| {
                if shift >= 20 {
                    (f64::from(f32::from_bits(bits)) * 10.) as i32
                } else {
                    bits as i32
                }
            };
            for axis in 0..3 {
                let value = compare(current[axis]);
                let code = if value == 0 {
                    1u32
                } else if value == compare(previous[axis]) {
                    2
                } else if shift == 8 && value == -1 {
                    3
                } else {
                    body.extend(current[axis].to_le_bytes());
                    0
                };
                mask |= code << (shift + 2 * axis);
            }
        }
        body[at..at + 4].copy_from_slice(&mask.to_le_bytes());
        body
    }
    /// 首条记录没有可继承的基准，完整包和不引用基准的增量均可独立解析。
    pub fn decode_body(bytes: &[u8]) -> Result<Self> {
        Self::decode_after(bytes, None)
    }
    /// 520F60 从高位分组读入。严格消费整条消息后由场景安装，坏包不污染下一条的基准。
    pub fn decode_after(bytes: &[u8], last: Option<&Self>) -> Result<Self> {
        let mut r = Reader::new(bytes);
        let object = [r.u16()?, r.u16()?];
        let owner = [r.u16()?, r.u16()?];
        let room = [r.u8()?, r.u8()?];
        let mask = r.u32()?;
        let full = mask == 0x10;
        ensure!(full || mask & 0x1f == 0, "invalid motion mask");
        let last = last.filter(|p| p.object == object && p.owner == owner && p.room == room);
        let mut triple = |shift: usize, previous: Option<[u32; 3]>| -> Result<[u32; 3]> {
            let mut values = [0; 3];
            for (axis, dst) in values.iter_mut().enumerate() {
                *dst = match (mask >> (shift + 2 * axis)) & 3 {
                    0 => r.u32()?,
                    1 => 0,
                    2 => previous.context("motion baseline missing")?[axis],
                    3 if shift == 8 => u32::MAX,
                    _ => anyhow::bail!("invalid axis mask"),
                };
            }
            Ok(values)
        };
        let position = triple(26, last.map(|p| p.position.map(f32::to_bits)))?.map(f32::from_bits);
        let velocity = triple(20, last.map(|p| p.velocity.map(f32::to_bits)))?.map(f32::from_bits);
        let acceleration =
            triple(14, last.map(|p| p.acceleration.map(|v| v as u32)))?.map(|v| v as i32);
        let remaining = triple(8, last.map(|p| p.remaining.map(|v| v as u32)))?.map(|v| v as i32);
        let direction = if full {
            r.u8()?
        } else {
            ((mask >> 5) & 7) as u8
        };
        r.finish()?;
        ensure!(
            position
                .into_iter()
                .chain(velocity)
                .all(|v| v.is_finite() && v.abs() < i32::MAX as f32)
                && direction <= 1
                && remaining.iter().all(|&t| t >= -1),
            "invalid motion"
        );
        Ok(Self {
            object,
            owner,
            room,
            position,
            velocity,
            acceleration,
            remaining,
            direction,
        })
    }
}

/// 52CD72…52CDB6 普通地下城的评分增量。与频道通知 35 属于不同的分派表。
pub const DUNGEON_SCORE: u16 = 0x23;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScorePacket {
    pub actor: u16,
    pub category: u8,
    pub amount: i32,
}
impl ScorePacket {
    /// 角色 UID 后跟一个分类字节和一个有符号计数，受击写入负一。
    pub fn message(self) -> crate::nudp::PeerMessage {
        let mut body = self.actor.to_le_bytes().to_vec();
        body.push(self.category);
        body.extend(self.amount.to_le_bytes());
        crate::nudp::PeerMessage {
            kind: 2,
            opcode: DUNGEON_SCORE,
            body,
        }
    }
    /// 52D335…52D353 严格读取三个字段，拒绝扩展尾部。
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let result = Self {
            actor: r.u16()?,
            category: r.u8()?,
            amount: r.u32()? as i32,
        };
        r.finish()?;
        Ok(result)
    }
}

#[cfg(test)]
mod party_motion_tests {
    use super::*;

    /// 固定掩码独立核对零值、向零截断后的相等、原值、负一、方向与截断校验。
    #[test]
    fn motion_axis_flags_and_baseline() {
        let last = MotionPacket {
            object: [0x111, 8],
            owner: [0x111, 8],
            room: [1, 2],
            position: [20., 15., 0.],
            velocity: [1.22, 0., 0.],
            acceleration: [10, 30, -11],
            remaining: [0, -1, 10],
            direction: 0,
        };
        let current = MotionPacket {
            position: [20.01, 17., -0.09],
            velocity: [1.23, -2.3, 0.05],
            acceleration: [0, 30, -9],
            remaining: [-1, 0, 10],
            direction: 1,
            ..last
        };
        let bytes = current.encode_after(&last);
        let mut expected = vec![0x11, 1, 8, 0, 0x11, 1, 8, 0, 1, 2, 0x20, 0x67, 0x22, 0x49];
        expected.extend(17f32.to_le_bytes());
        expected.extend((-2.3f32).to_le_bytes());
        expected.extend((-9i32).to_le_bytes());
        assert_eq!(bytes, expected);
        let decoded = MotionPacket::decode_after(&bytes, Some(&last)).unwrap();
        assert_eq!(
            decoded,
            MotionPacket {
                position: [20., 17., 0.],
                velocity: [1.22, -2.3, 0.],
                ..current
            }
        );
        assert!(MotionPacket::decode_body(&bytes).is_err());
        let changed = MotionPacket {
            room: [3, 2],
            ..last
        };
        assert!(MotionPacket::decode_after(&bytes, Some(&changed)).is_err());
        assert_eq!(
            MotionPacket::decode_body(&current.encode_after(&changed)).unwrap(),
            current
        );
        for len in 0..bytes.len() {
            assert!(MotionPacket::decode_after(&bytes[..len], Some(&last)).is_err());
        }
    }
}
