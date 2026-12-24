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
mod tests {
    use super::*;

    /// 对照原 500840 实际四次写入的 64 组案例；控制及空目标门由 Game 生产者另验。
    #[test]
    fn noirpera_targeting_original_packet() -> Result<()> {
        let data: serde_json::Value = serde_json::from_slice(&std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"), "/../../docs/pvf-script/evidence/monster-targeting.json"))?)?;
        for row in data["original_target_sends"].as_array().unwrap() {
            if row["words"].as_array().unwrap().is_empty() {continue;}
            let pair = |name: &str| [row[name][0].as_u64().unwrap() as u16, row[name][1].as_u64().unwrap() as u16];
            let packet = MonsterTargetPacket {identity: pair("identity"), target: pair("target")};
            let message = packet.message();
            assert_eq!((message.kind, message.opcode), (2, 0x20));
            assert_eq!(message.body.iter().map(|v|format!("{v:02x}")).collect::<String>(), row["body"].as_str().unwrap());
            assert_eq!(MonsterTargetPacket::decode_body(&message.body)?, packet);
        }
        for length in (0..=10).filter(|&n|n != 8) {
            assert!(MonsterTargetPacket::decode_body(&vec![0; length]).is_err());
        }
        Ok(())
    }
}
