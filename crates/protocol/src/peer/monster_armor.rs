//! 501980 的怪物霸体通知。5007D0 在三个短整数之后连续写入十三字节。
use super::*;

pub const MONSTER_ARMOR: u16 = 0x30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonsterArmorPacket {
    pub identity: [u16; 2],
    pub actor: u16,
    pub condition: i32,
    pub kind: i32,
    pub index: i32,
    pub active: bool,
}
impl MonsterArmorPacket {
    /// 7B1DC0 保存条件、种类、分表序号和开关。攻击表的条件初始为负一。
    pub fn message(self) -> crate::nudp::PeerMessage {
        let mut body = Vec::with_capacity(19);
        for n in [self.identity[0], self.identity[1], self.actor] {
            body.extend(n.to_le_bytes());
        }
        for n in [self.condition, self.kind, self.index] {
            body.extend(n.to_le_bytes());
        }
        body.push(self.active.into());
        crate::nudp::PeerMessage {
            kind: 2,
            opcode: MONSTER_ARMOR,
            body,
        }
    }

    /// 94339B、505200 先定位怪物、核对控制者，再按种类选择事件或攻击表。
    pub fn decode_body(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let packet = Self {
            identity: [r.u16()?, r.u16()?],
            actor: r.u16()?,
            condition: r.u32()? as i32,
            kind: r.u32()? as i32,
            index: r.u32()? as i32,
            active: r.u8()? != 0,
        };
        r.finish()?;
        Ok(packet)
    }
}
