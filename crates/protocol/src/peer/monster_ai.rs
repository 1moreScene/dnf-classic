//! 51CF90 和 CNRDObjectManager::receiveMonsterAICondition 的对象列表。
use super::*;
use crate::nudp::PeerMessage;

pub const MONSTER_AI_CONDITION: u16 = 0x22;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MonsterAICondition {
    pub object: [u16; 2],
    pub hp: u8,
    pub allies: u8,
}

impl MonsterAICondition {
    /// 51D049 比较两个条件，任意一项改变都发送整行。聚合上限扣除七字节头及末尾 FFFF。
    pub fn messages(rows: &[Self]) -> impl Iterator<Item = PeerMessage> {
        rows.chunks((1024 - 7 - 2) / 6).map(|rows| {
            let mut body = Vec::with_capacity(rows.len() * 6 + 2);
            for row in rows {
                for part in row.object {
                    body.extend(part.to_le_bytes());
                }
                body.extend([row.hp, row.allies]);
            }
            body.extend(u16::MAX.to_le_bytes());
            PeerMessage {
                kind: 2,
                opcode: MONSTER_AI_CONDITION,
                body,
            }
        })
    }

    /// 51D130 读取两个短整数及两个字节。完整验证后才向房间提交，不能让截断包先修改前几行。
    pub fn decode_body(body: &[u8]) -> Result<Vec<Self>> {
        let mut reader = Reader::new(body);
        let mut rows = Vec::new();
        loop {
            let domain = reader.u16()?;
            if domain == u16::MAX {
                break;
            }
            ensure!(rows.len() < 10000, "monster AI condition overflow");
            let row = Self {
                object: [domain, reader.u16()?],
                hp: reader.u8()?,
                allies: reader.u8()?,
            };
            ensure!(
                matches!(row.hp, 0 | 2) && row.allies <= 2,
                "invalid monster AI condition"
            );
            rows.push(row);
        }
        reader.finish()?;
        Ok(rows)
    }
}
