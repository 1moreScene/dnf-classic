//! 9A94E1 的 GIVE_GIFT_TO_NPC 及 4142A1 的对话结果。
use crate::{
    Client, Reader,
    inventory::{ItemList, UPDATE_ITEM_LIST},
};
use anyhow::{Result, ensure};
pub const NPC_FAVOR: u16 = 208;
pub const NPC_MOOD: u16 = 209;
pub const GIVE_GIFT_TO_NPC: u16 = 236;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gift {
    pub npc: u16,
    pub space: u8,
    pub slot: u16,
    pub item: u32,
    pub count: u32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GiftReply {
    pub mood: u8,
    pub remaining: u32,
    pub mood_gift: bool,
    pub level_change: u8,
    pub change: u8,
    pub limit: u8,
    pub favor: u16,
    pub reward: [u32; 2],
}
impl Gift {
    /// 保留真实空间、槽位和编号以便核对物品是否已移动。
    pub fn parse(body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let gift = Self {
            npc: r.u16()?,
            space: r.u8()?,
            slot: r.u16()?,
            item: r.u32()?,
            count: r.u32()?,
        };
        r.padding()?;
        Ok(gift)
    }
    /// 请求与应答共享赠礼物品标识。
    fn source(&self, b: &mut Vec<u8>) {
        b.push(self.space);
        b.extend(self.slot.to_le_bytes());
        b.extend(self.item.to_le_bytes());
    }
}
impl GiftReply {
    /// 心情道具没有回礼段，次数用尽时保留原数量。
    pub fn body(&self, g: Gift) -> Vec<u8> {
        let mut b = vec![1, 0];
        b.extend(g.npc.to_le_bytes());
        b.extend([0, self.mood]);
        g.source(&mut b);
        b.extend(self.remaining.to_le_bytes());
        b.extend([
            self.mood_gift.into(),
            self.level_change,
            self.change,
            self.limit,
        ]);
        b.extend(self.favor.to_le_bytes());
        if !self.mood_gift {
            for v in self.reward {
                b.extend(v.to_le_bytes());
            }
        }
        b
    }
}
impl Client {
    /// 只等待实际发生扣除时的库存通知，避免达到每日上限时阻塞。
    pub fn give_gift(&mut self, g: Gift) -> Result<Result<GiftReply, u8>> {
        let mut b = g.npc.to_le_bytes().to_vec();
        g.source(&mut b);
        b.extend(g.count.to_le_bytes());
        self.send(GIVE_GIFT_TO_NPC, &b)?;
        let f = self.wait(1, GIVE_GIFT_TO_NPC)?;
        if let [0, e] = f.body.as_slice() {
            return Ok(Err(*e));
        }
        let mut r = Reader::new(&f.body);
        ensure!(
            r.u16()? == 1 && r.u16()? == g.npc && r.u8()? == 0,
            "invalid NPC gift"
        );
        let mood = r.u8()?;
        ensure!(
            (r.u8()?, r.u16()?, r.u32()?) == (g.space, g.slot, g.item),
            "wrong gift source"
        );
        let remaining = r.u32()?;
        let key = r.u8()?;
        let (level_change, change, limit, favor) = (r.u8()?, r.u8()?, r.u8()?, r.u16()?);
        ensure!(
            key <= 1 && mood <= 2 && level_change <= 2 && change <= 2 && limit <= 2,
            "invalid gift reply"
        );
        let reward = if key == 0 {
            [r.u32()?, r.u32()?]
        } else {
            [0; 2]
        };
        r.finish()?;
        if limit != 2 {
            self.wait_matching(0, UPDATE_ITEM_LIST, |f| {
                Ok(f.body.first() == Some(&0)
                    && ItemList::parse(&f.body, false)?
                        .items
                        .iter()
                        .any(|i| i.slot == g.slot))
            })?;
        }
        self.player_data.npc_favor.insert(g.npc, favor);
        self.player_data.npc_mood.insert(g.npc, mood);
        Ok(Ok(GiftReply {
            mood,
            remaining,
            mood_gift: key == 1,
            level_change,
            change,
            limit,
            favor,
            reward,
        }))
    }
}

pub const USE_VENDING_MACHINE: u16 = 229;
#[derive(Debug, Clone, Copy)]
pub struct Vending {
    pub machine: u32,
    pub group: u32,
    pub slot: u16,
}

impl Vending {
    /// 96D063..96D0AF。命令按十字节正文或补零至十六字节读取。
    pub fn parse(body: &[u8]) -> Result<Self> {
        ensure!(matches!(body.len(), 10 | 16), "bad vending size");
        let mut r = Reader::new(body);
        let value = Self {
            machine: r.u32()?,
            group: r.u32()?,
            slot: r.u16()?,
        };
        r.padding()?;
        Ok(value)
    }
    /// 机器回包自带库存变化，条目省略普通物品列表的数量字段。
    pub fn result(
        self,
        remaining: u32,
        reward: [u32; 2],
        updates: &[crate::inventory::Item],
    ) -> Result<Vec<u8>> {
        let mut b = vec![1];
        b.extend(self.slot.to_le_bytes());
        b.extend(remaining.to_le_bytes());
        for value in [reward[0], reward[1], u32::MAX, 0] {
            b.extend(value.to_le_bytes());
        }
        b.extend(u16::try_from(updates.len())?.to_le_bytes());
        for item in updates {
            let list = ItemList {
                space: 0,
                cargo_capacity: None,
                items: vec![item.clone()],
            }
            .body(false)?;
            b.push(0);
            b.extend(&list[3..]);
        }
        Ok(b)
    }
}

impl Client {
    /// 恢复被扣的硬币格及随响应传入的主背包奖励，统一交给库存消费者。
    pub fn vending(&mut self, v: Vending) -> Result<Result<[u32; 2], u8>> {
        use crate::inventory::Item;
        let mut b = v.machine.to_le_bytes().to_vec();
        b.extend(v.group.to_le_bytes());
        b.extend(v.slot.to_le_bytes());
        self.send(USE_VENDING_MACHINE, &b)?;
        let f = self.wait(1, USE_VENDING_MACHINE)?;
        if let [0, e] = f.body.as_slice() {
            return Ok(Err(*e));
        }
        let mut r = Reader::new(&f.body);
        ensure!(
            r.u8()? == 1 && r.u16()? == v.slot,
            "invalid vending response"
        );
        let left = r.u32()?;
        let reward = [r.u32()?, r.u32()?];
        ensure!(
            r.u32()? == u32::MAX && r.u32()? == 0,
            "unknown vending result"
        );
        let Some(source) = self.player_data.inventory.item(0, v.slot) else {
            anyhow::bail!("missing vending source")
        };
        ensure!(left < source.additional, "no token spent");
        let mut items = vec![if left == 0 {
            Item {
                slot: v.slot,
                id: u32::MAX,
                ..Default::default()
            }
        } else {
            Item {
                additional: left,
                ..source.clone()
            }
        }];
        for _ in 0..r.u16()? {
            ensure!(r.u8()? == 0, "unknown vending destination");
            let row = Item::read(&mut r, 0, &mut |_| Ok(false))?;
            items.retain(|i| i.slot != row.slot);
            items.push(row);
        }
        r.finish()?;
        let list = ItemList {
            space: 0,
            cargo_capacity: None,
            items,
        };
        self.receive_notification(&crate::Frame {
            kind: 0,
            opcode: UPDATE_ITEM_LIST,
            body: list.body(false)?,
        })?;
        Ok(Ok(reward))
    }
}
