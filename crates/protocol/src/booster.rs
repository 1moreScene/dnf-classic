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
    crate::inventory::main_slot(body)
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

/// 96EB2F、9F9BDE、A052BE 均只提交主背包槽，奖励由频道选择。
pub const LOTTERY: u16 = 29;

/// 41547E 的应答含实际落位后的整堆余量或装备品质，不能按开包数量解释。
pub fn lottery_success(slot: u16, row: &crate::inventory::Item) -> Vec<u8> {
    let mut body = vec![1];
    body.extend(slot.to_le_bytes());
    body.extend(row.slot.to_le_bytes());
    body.extend(row.id.to_le_bytes());
    body.extend(row.additional.to_le_bytes());
    body.extend(row.durability.to_le_bytes());
    body.push(row.attribute);
    body.push(row.enhance_type);
    body.extend(row.enhance_value.to_le_bytes());
    body
}

impl Client {
    /// 验证来源余量和实际奖励。通知 14 可能将末件直接替换为新物品。
    pub fn lottery(&mut self, cell: crate::avatar::Cell) -> Result<Option<crate::inventory::Item>> {
        let Some(src) = self.player_data.inventory.first_stack(cell.id)
            .filter(|i| i.slot == cell.slot && i.additional > 0)
        else { return Ok(None) };
        let left = src.additional - 1;
        self.send(LOTTERY, &cell.slot.to_le_bytes())?;
        let frame = self.wait(1, LOTTERY)?;
        if matches!(frame.body.as_slice(), [0, _]) {
            return Ok(None);
        }
        let mut r = Reader::new(&frame.body);
        ensure!(r.u8()? == 1 && r.u16()? == cell.slot, "invalid lottery source");
        let slot = r.u16()?;
        let id = r.u32()?;
        ensure!(frame.body.len() == 19 && id != 0, "invalid lottery reward");
        self.wait_matching(0, UPDATE_ITEM_LIST, |f| {
            let list = ItemList::parse(&f.body, false)?;
            if list.space != 0 { return Ok(false) }
            let Some(row) = list.items.iter().find(|i| i.slot == cell.slot) else {return Ok(false)};
            ensure!(if left == 0 {
                row.id == u32::MAX || (row.id == id && row.slot == slot)
            } else {
                row.id == cell.id && row.additional == left
            }, "unexpected lottery remainder");
            Ok(true)
        })?;
        let reward = [0, 1, 7].into_iter()
            .filter_map(|space| self.player_data.inventory.item(space, slot))
            .find(|i| i.id == id && lottery_success(cell.slot, i) == frame.body)
            .ok_or_else(|| anyhow::anyhow!("missing lottery reward"))?;
        Ok(Some(reward.clone()))
    }
}
