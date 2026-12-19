//! 489890 / 415DFD。永久增长道具在成功回复扣减，不另等通知 14。
use super::*;
use crate::avatar::Cell;
pub const INCREASE_STATUS: u16 = 32;

/// INCREASE_STATUS 和 USE_BOOSTER_ITEM 只传主背包槽号，允许补零到一个传输块。
pub fn main_slot(body: &[u8]) -> Result<u16> {
    ensure!(matches!(body.len(), 2 | 16), "invalid slot request size");
    let mut reader = Reader::new(body);
    let slot = reader.u16()?;
    reader.padding()?;
    Ok(slot)
}

#[derive(Clone, Copy, Debug)]
pub struct IncreaseStatus {
    pub source: Cell,
    pub gained: u32,
}

impl IncreaseStatus {
    const EXPERIENCE: u8 = 1;

    /// 415E24..415E44 读取槽号、效果、实际增加量和附加值。
    pub fn body(self) -> Vec<u8> {
        let mut body = vec![1];
        body.extend(self.source.slot.to_le_bytes());
        body.push(Self::EXPERIENCE);
        body.extend(self.gained.to_le_bytes());
        body.extend(0u16.to_le_bytes());
        body
    }

    /// 只接受经验书回复。客户端从回显槽恢复物品编号，服务端不会发送模板或剩余数量。
    pub fn parse(body: &[u8], inventory: &CNRDInventory) -> Result<Self> {
        let mut r = Reader::new(body);
        ensure!(r.u8()? == 1, "not an increase status success");
        let slot = r.u16()?;
        ensure!(r.u8()? == Self::EXPERIENCE, "unexpected effect");
        let gained = r.u32()?;
        ensure!(r.u16()? == 0, "unexpected extra reward");
        r.finish()?;
        let item = inventory
            .item(0, slot)
            .ok_or_else(|| anyhow::anyhow!("missing source"))?;
        Ok(Self {
            source: Cell { slot, id: item.id },
            gained,
        })
    }

    /// 415EBF 按回复槽减一，数量为零时释放原槽。连接、窗口和频道使用同一规则。
    pub fn consume(self, inventory: &mut CNRDInventory) -> Result<()> {
        let bag = inventory
            .spaces
            .get_mut(&0)
            .ok_or_else(|| anyhow::anyhow!("missing main bag"))?;
        let item = bag
            .get_mut(&self.source.slot)
            .ok_or_else(|| anyhow::anyhow!("missing source"))?;
        ensure!(
            item.id == self.source.id && item.additional > 0,
            "stale source"
        );
        item.additional -= 1;
        if item.additional == 0 {
            bag.remove(&self.source.slot);
        }
        Ok(())
    }
}

impl crate::Client {
    /// 本地先核对槽快照。成功后直接更新库存，后续通知 37 仍按顺序安装绝对进度。
    pub fn increase_status(&mut self, source: Cell) -> Result<()> {
        if self
            .player_data
            .inventory
            .first_stack(source.id)
            .map(|i| i.slot)
            != Some(source.slot)
        {
            return Ok(());
        }
        self.send(INCREASE_STATUS, &source.slot.to_le_bytes())?;
        let frame = self.wait(1, INCREASE_STATUS)?;
        if matches!(frame.body.as_slice(), [0, _]) {
            return Ok(());
        }
        let result = IncreaseStatus::parse(&frame.body, &self.player_data.inventory)?;
        ensure!(result.source == source, "unexpected increase status source");
        result.consume(&mut self.player_data.inventory)?;
        // 让窗口按实际顺序处理回复和成长资料，任务清单是本次操作的最后一帧。
        self.notifications.push_back(frame);
        self.wait(0, PROGRESS)?;
        self.wait(0, crate::quest::ACCEPTABLE_QUEST_LIST)?;
        Ok(())
    }
}
