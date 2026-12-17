//! 48915B、A356F0 的配方学习与个人附魔，437D81 的附魔师资料。
use crate::{
    Client, Reader,
    inventory::{ItemList, UPDATE_ITEM_LIST, equipment_bag_slot},
};
use anyhow::{Result, ensure};
pub use crate::inventory::USE_STACKABLE;
use crate::inventory::UseStackable;
pub const TRY_ENCHANT: u16 = 179;
pub const EXPERT_JOB_INFO: u16 = 219;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    Learn { slot: u16 },
    Personal { recipe: u32, slot: u16 },
}

impl Request {
    /// 背包使用卷轴与确定附魔走不同命令，后者只发送配方及一个实际位置。
    pub fn packet(self, check: u32) -> (u16, Vec<u8>) {
        match self {
            Self::Learn { slot } => (USE_STACKABLE, UseStackable { slot, check }.body()),
            Self::Personal { recipe, slot } => {
                let mut b = vec![0];
                b.extend(recipe.to_le_bytes());
                b.extend([1, 0]);
                b.extend(slot.to_le_bytes());
                (TRY_ENCHANT, b)
            }
        }
    }
    /// 9BAEDB 的模式零只允许本人一个背包槽。拒绝委托、取消及额外载荷。
    pub fn parse(opcode: u16, body: &[u8]) -> Result<(Self, Option<u32>)> {
        let mut r = Reader::new(body);
        let request = match opcode {
            USE_STACKABLE => {
                let item = UseStackable::read(&mut r)?;
                (Self::Learn { slot: item.slot }, Some(item.check))
            }
            TRY_ENCHANT => {
                ensure!(r.u8()? == 0, "not personal enchant");
                let recipe = r.u32()?;
                ensure!(
                    recipe != 0 && r.u8()? == 1 && r.u8()? == 0,
                    "invalid target"
                );
                let slot = r.u16()?;
                ensure!(equipment_bag_slot(slot), "invalid equipment slot");
                (Self::Personal { recipe, slot }, None)
            }
            _ => anyhow::bail!("invalid enchant opcode"),
        };
        r.padding()?;
        Ok(request)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    Rejected(u8),
    Learned,
    Attempt {
        success: bool,
        experience: u32,
        money: u32,
        remaining: Vec<(u16, u32)>,
    },
}

impl Reply {
    /// 41E479 先读请求类型和实际结果。余量按原材料槽给出，不重新计算消耗量。
    pub fn read(request: Request, body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let value = if r.u8()? == 0 {
            let code = r.u8()?;
            if matches!(request, Request::Learn { .. }) {
                ensure!(r.u8()? == 0, "wrong space");
            }
            Self::Rejected(code)
        } else if let Request::Learn { slot } = request {
            ensure!(r.u16()? == slot && r.u8()? == 0, "wrong recipe reply");
            Self::Learned
        } else {
            ensure!(r.u8()? == 0, "wrong enchant mode");
            let success = r.u8()? != 0;
            let experience = r.u32()?;
            let money = r.u32()?;
            let mut remaining = Vec::new();
            for _ in 0..r.u8()? {
                ensure!(r.u8()? == 0, "wrong ingredient space");
                let slot = r.u16()?;
                ensure!(
                    !remaining.iter().any(|&(s, _)| s == slot),
                    "duplicate material slot"
                );
                remaining.push((slot, r.u32()?));
            }
            Self::Attempt {
                success,
                experience,
                money,
                remaining,
            }
        };
        r.finish()?;
        Ok(value)
    }
}

impl Client {
    /// 等待对应的库存更新及配方通知后再允许下一次使用，防止旧快照参与校验。
    pub fn enchant(&mut self, request: Request, mask: u16) -> Result<Reply> {
        let (opcode, body) =
            request.packet(self.player_data.inventory_value()? ^ u32::from(mask & 0x7fff));
        self.send(opcode, &body)?;
        let reply = Reply::read(request, &self.wait(1, opcode)?.body)?;
        if matches!(reply, Reply::Rejected(_)) {
            return Ok(reply);
        }
        let slot = match request {
            Request::Learn { slot } => {
                self.wait(0, EXPERT_JOB_INFO)?;
                slot
            }
            Request::Personal { slot, .. } => slot,
        };
        self.wait_matching(0, UPDATE_ITEM_LIST, |f| {
            if f.body.first() != Some(&0) {
                return Ok(false);
            }
            let list = ItemList::parse(&f.body, false)?;
            Ok(list.items.iter().any(|i| i.slot == slot))
        })?;
        Ok(reply)
    }
}
