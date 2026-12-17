//! 48915B、417AA0 主背包物品使用。附魔卷轴和副本消耗品共用命令 47。
use super::*;
pub const USE_STACKABLE: u16 = 47;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UseStackable {
    pub slot: u16,
    pub check: u32,
}
impl UseStackable {
    /// 489177、489194、4891B4 顺序写槽号、主空间、库存校验。
    pub fn body(self) -> Vec<u8> {
        let mut body = self.slot.to_le_bytes().to_vec();
        body.push(0);
        body.extend(self.check.to_le_bytes());
        body
    }
    /// 空间和槽分开读取，不接受其他空间的同号位置。
    pub(crate) fn read(r: &mut Reader<'_>) -> Result<Self> {
        let slot = r.u16()?;
        ensure!(r.u8()? == 0, "invalid stackable space");
        Ok(Self {
            slot,
            check: r.u32()?,
        })
    }
    /// 频道只容许传输层的末尾填充。
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let value = Self::read(&mut r)?;
        r.padding()?;
        Ok(value)
    }
    /// Citris60-Server 成功时只回显实际槽号和空间。
    pub fn success(self) -> Vec<u8> {
        let [lo, hi] = self.slot.to_le_bytes();
        vec![1, lo, hi, 0]
    }
}

impl crate::Client {
    /// 先核对线程中的槽快照，再等待成功回复和同格的真实余量，配方之外不等待通知 219。
    pub fn use_stackable(&mut self, slot: u16, id: u32, costs: &[Material], mask: u16) -> Result<bool> {
        let Some(_) = self
            .player_data
            .inventory
            .item(0, slot)
            .filter(|v| v.id == id && v.additional > 0)
        else {
            return Ok(false);
        };
        let remaining = Material::remaining(costs, &self.player_data.inventory)?;
        let request = UseStackable {
            slot,
            check: self.player_data.inventory_value()? ^ u32::from(mask & 0x7fff),
        };
        self.send(USE_STACKABLE, &request.body())?;
        let reply = self.wait(1, USE_STACKABLE)?;
        if let [0, _, 0] = reply.body.as_slice() {
            return Ok(false);
        }
        ensure!(
            reply.body == request.success(),
            "unexpected stackable response"
        );
        if costs.is_empty() { return Ok(true); }
        self.wait_matching(0, UPDATE_ITEM_LIST, |frame| {
            if frame.body.first() != Some(&0) {
                return Ok(false);
            }
            let list = ItemList::parse(&frame.body, false)?;
            if !list.items.iter().any(|v| v.slot == remaining.items[0].slot) {
                return Ok(false);
            }
            for expected in &remaining.items {
                ensure!(list.items.iter().any(|v| v.slot == expected.slot && v.id == expected.id
                    && (v.id == u32::MAX || v.additional == expected.additional)), "unexpected stackable count");
            }
            Ok(true)
        })?;
        Ok(true)
    }
}
