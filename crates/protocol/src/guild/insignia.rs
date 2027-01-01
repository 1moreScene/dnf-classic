//! 公会名次按公会编号共享。项目单独下发频道快照，不修改原 USERINFO0 或通知 70 的布局。
use crate::Reader;
use anyhow::{Result, ensure};
use std::collections::BTreeMap;

/// 5765E0..576664 的六档取图只认 1 至 100。零分和未上榜的公会不出现在快照里。
pub const GUILD_RANKS: u16 = u16::MAX - 5;
pub const LAST_GUILD_RANK: u8 = 100;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GuildRanks(pub BTreeMap<u32, u8>);

impl GuildRanks {
    /// 同名次可有多个公会，故按条数写入，不按末位名次限制条数。
    pub fn body(&self) -> Result<Vec<u8>> {
        let mut body = u32::try_from(self.0.len())?.to_le_bytes().to_vec();
        for (&id, &rank) in &self.0 {
            ensure!(
                id != 0 && (1..=LAST_GUILD_RANK).contains(&rank),
                "无效的公会名次"
            );
            body.extend(id.to_le_bytes());
            body.push(rank);
        }
        Ok(body)
    }

    /// 全包通过校验才替换前一届名次。空表清空所有勋章，重复公会或尾随字节均拒绝。
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(body);
        let count = reader.u32()? as usize;
        ensure!(count == (body.len() - 4) / 5, "公会排名行数不符");
        let mut rows = BTreeMap::new();
        for _ in 0..count {
            let id = reader.u32()?;
            let rank = reader.u8()?;
            ensure!(
                id != 0 && (1..=LAST_GUILD_RANK).contains(&rank),
                "无效的公会名次"
            );
            ensure!(rows.insert(id, rank).is_none(), "公会编号重复");
        }
        reader.finish()?;
        Ok(Self(rows))
    }
}
