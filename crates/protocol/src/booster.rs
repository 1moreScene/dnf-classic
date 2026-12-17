//! 命令 170，原客户端 58A586 写主背包槽，41D9F6 逐项读结果。
use crate::{
    Client, Reader,
    inventory::{ItemList, UPDATE_ITEM_LIST},
};
use anyhow::{Result, ensure};
pub const USE_BOOSTER_ITEM: u16 = 170;
pub const FULL: u8 = 4;
pub const REJECTED: u8 = 17;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PackageReward {
    pub item: u32,
    pub count: u32,
}

/// 参考 Handle_USE_BOOSTER_ITEM，只接受槽号或补齐到十六字节的全零尾部。
pub fn slot(body: &[u8]) -> Result<u16> {
    ensure!(matches!(body.len(), 2 | 16), "invalid booster request size");
    let mut reader = Reader::new(body);
    let slot = reader.u16()?;
    reader.padding()?;
    Ok(slot)
}

/// 保留每抽的原顺序，重复奖励也分别回显。实际合堆由通知 14 反映。
pub fn success(slot: u16, remaining: u32, rewards: &[PackageReward]) -> Result<Vec<u8>> {
    ensure!((1..=100).contains(&rewards.len()), "invalid booster count");
    let mut body = vec![1];
    body.extend(slot.to_le_bytes());
    body.extend(remaining.to_le_bytes());
    body.extend((rewards.len() as u16).to_le_bytes());
    for row in rewards {
        body.extend(row.item.to_le_bytes());
        body.extend(row.count.to_le_bytes());
    }
    Ok(body)
}

impl Client {
    /// 先核实网络线程快照，再等包含来源槽的最终通知。最后一件可能被奖励原位替换。
    pub fn use_booster_item(&mut self, cell: crate::avatar::Cell) -> Result<Vec<PackageReward>> {
        let Some(source) = self
            .player_data
            .inventory
            .item(0, cell.slot)
            .filter(|i| i.id == cell.id && i.additional > 0)
        else {
            return Ok(vec![]);
        };
        let remaining = source.additional - 1;
        self.send(USE_BOOSTER_ITEM, &cell.slot.to_le_bytes())?;
        let frame = self.wait(1, USE_BOOSTER_ITEM)?;
        if matches!(frame.body.as_slice(), [0, _]) {
            return Ok(vec![]);
        }
        let mut r = Reader::new(&frame.body);
        ensure!(
            r.u8()? == 1 && r.u16()? == cell.slot && r.u32()? == remaining,
            "unexpected booster response"
        );
        let count = r.u16()?;
        ensure!((1..=100).contains(&count), "invalid booster result size");
        let mut rewards = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let item = r.u32()?;
            let count = r.u32()?;
            ensure!(item != 0 && count != 0, "invalid reward");
            rewards.push(PackageReward { item, count });
        }
        r.finish()?;
        self.wait_matching(0, UPDATE_ITEM_LIST, |frame| {
            if frame.body.first() != Some(&0) {
                return Ok(false);
            }
            let list = ItemList::parse(&frame.body, false)?;
            let Some(row) = list.items.iter().find(|i| i.slot == cell.slot) else {
                return Ok(false);
            };
            ensure!(
                if remaining == 0 {
                    row.id == u32::MAX || rewards.iter().any(|v| v.item == row.id)
                } else {
                    row.id == cell.id && row.additional == remaining
                },
                "unexpected booster slot"
            );
            Ok(true)
        })?;
        Ok(rewards)
    }
}
