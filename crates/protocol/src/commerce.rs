//! 9A7BB5、9AA306。物品店命令不携带客户端单价。
use crate::{
    Client, Reader,
    inventory::{ItemList, UPDATE_ITEM_LIST},
};
use anyhow::{Result, ensure};
pub const BUY_ITEM: u16 = 21;
pub const SELL_ITEM: u16 = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trade {
    Buy { shop: u32, id: u32, count: u32 },
    Sell { space: u8, slot: u16, count: u16 },
}

impl Trade {
    /// 购买按物品、件数和店铺编号发送，出售按空间、槽位、件数和校验和发送。
    fn packet(self) -> (u16, Vec<u8>) {
        match self {
            Self::Buy { shop, id, count } => (
                BUY_ITEM,
                [id, count, shop]
                    .into_iter()
                    .flat_map(u32::to_le_bytes)
                    .collect(),
            ),
            Self::Sell { space, slot, count } => {
                let mut b = vec![space];
                b.extend(slot.to_le_bytes());
                b.extend(count.to_le_bytes());
                b.extend((u32::from(space) + u32::from(slot) + u32::from(count)).to_le_bytes());
                (SELL_ITEM, b)
            }
        }
    }
    /// Citris60-Server CommerceHandlers 对出售额外检查三个字段的和。
    pub fn parse(op: u16, raw: &[u8]) -> Result<Self> {
        let mut r = Reader::new(raw);
        let trade = match op {
            BUY_ITEM => Self::Buy {
                id: r.u32()?,
                count: r.u32()?,
                shop: r.u32()?,
            },
            SELL_ITEM => {
                let (space, slot, count) = (r.u8()?, r.u16()?, r.u16()?);
                ensure!(
                    u32::from(space) + u32::from(slot) + u32::from(count) == r.u32()?,
                    "invalid sale"
                );
                Self::Sell { space, slot, count }
            }
            _ => anyhow::bail!("unknown trade"),
        };
        r.padding()?;
        Ok(trade)
    }
}
impl Client {
    /// 成功时核对目标，等待频道最后一份带余额的库存更新。
    pub fn trade(&mut self, trade: Trade) -> Result<Option<u8>> {
        let (op, body) = trade.packet();
        self.send(op, &body)?;
        let frame = self.wait(1, op)?;
        if let [0, err] = frame.body.as_slice() {
            return Ok(Some(*err));
        }
        let mut r = Reader::new(&frame.body);
        ensure!(r.u8()? == 1, "bad commerce status");
        let balance = r.u32()?;
        match trade {
            Trade::Buy { id, .. } => {
                let _balances = [r.u32()?, r.u32()?, r.u32()?];
                let _slot = r.u16()?;
                ensure!(r.u32()? == id, "wrong purchase");
                let _instance = (r.u32()?, r.u8()?, r.u16()?, r.u32()?, r.u32()?);
            }
            Trade::Sell { space, slot, count } => ensure!(
                (r.u8()?, r.u16()?, r.u16()?) == (space, slot, count),
                "wrong sale"
            ),
        }
        r.finish()?;
        self.wait_matching(0, UPDATE_ITEM_LIST, |f| {
            Ok(f.body.first() == Some(&0)
                && ItemList::parse(&f.body, false)?
                    .items
                    .iter()
                    .any(|i| i.slot == 0 && i.additional == balance))
        })?;
        Ok(None)
    }
}
