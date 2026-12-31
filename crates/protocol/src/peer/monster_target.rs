//! 500840 的目标变化通知与 943037 的四个短整数接收。
use super::*;

pub const MONSTER_TARGET: u16 = 0x20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MonsterTargetPacket {
    pub identity: [u16; 2],
    pub target: [u16; 2],
}

impl MonsterTargetPacket {
    /// 500867…5008D4 依次写本体和目标的 +40/+44；正文没有时间、席位或目标存在位。
    pub fn message(self) -> crate::nudp::PeerMessage {
        let mut body = Vec::with_capacity(8);
        for value in self.identity.into_iter().chain(self.target) {
            body.extend(value.to_le_bytes());
        }
        crate::nudp::PeerMessage {kind: 2, opcode: MONSTER_TARGET, body}
    }

    /// 94304D、943058、943063、94306E 均调用 +54，拒绝残缺及尾随字段。
    pub fn decode_body(body: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(body);
        let result = Self {identity: [reader.u16()?, reader.u16()?], target: [reader.u16()?, reader.u16()?]};
        reader.finish()?;
        Ok(result)
    }
}

#[cfg(test)]
#[path = "monster_target_test.rs"]
mod tests;
