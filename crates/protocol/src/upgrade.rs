//! 489670、48A230、4853E0。物品编号与所在主背包槽同时传递，频道独立取得材料和价格。
use crate::{
    Client, Reader,
    inventory::{ItemList, UPDATE_ITEM_LIST},
};
use anyhow::{Result, ensure};

pub const UPGRADE_ITEM: u16 = 83;
pub const ITEM_NOTICE: u16 = 86;

/// 432D93 的子类 1。失败正文保留惩罚前等级，显示时才加一。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UpgradeNotice {
    pub lottery: bool,
    pub success: bool,
    pub actor: u16,
    pub item: u32,
    pub level: u8,
}

impl UpgradeNotice {
    /// UpgradeHandlers.cs 446..464 的九字节频道公告。
    pub fn body(self) -> Vec<u8> {
        let mut raw = vec![if self.lottery {2} else {1}, self.success.into()];
        raw.extend(self.actor.to_le_bytes());
        raw.extend(self.item.to_le_bytes());
        raw.push(self.level);
        raw
    }

    /// 433094 和 432F3B 使用相同的字段，词条和频道颜色分别处理。
    pub fn read(raw: &[u8]) -> Result<Option<Self>> {
        let mut r = Reader::new(raw);
        let kind = r.u8()?;
        if !matches!(kind, 1 | 2) {
            return Ok(None);
        }
        let success = r.u8()?;
        ensure!(success <= 1, "invalid upgrade notice result");
        let value = Self {
            lottery: kind == 2,
            success: success == 1,
            actor: r.u16()?,
            item: r.u32()?,
            level: r.u8()?,
        };
        r.finish()?;
        Ok(Some(value))
    }
}
pub const PURIFY_ITEM: u16 = 217;
pub const INVEST_ITEM_AMPLIFY_OPTION: u16 = 218;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Upgrade(bool),
    Purify,
    Invest(bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    pub operation: Operation,
    pub slot: u16,
    pub item: u32,
    pub material_slot: u16,
    pub material: u32,
}

impl Request {
    /// 83 只传材料槽，217 无模式字节，218 两端都包含物品编号。
    pub fn packet(self) -> (u16, Vec<u8>) {
        let mut body = Vec::new();
        let opcode = match self.operation {
            Operation::Upgrade(v) => {
                body.push(v.into());
                UPGRADE_ITEM
            }
            Operation::Purify => PURIFY_ITEM,
            Operation::Invest(v) => {
                body.push(v.into());
                INVEST_ITEM_AMPLIFY_OPTION
            }
        };
        body.extend(self.slot.to_le_bytes());
        body.extend(self.item.to_le_bytes());
        body.extend(self.material_slot.to_le_bytes());
        if opcode != UPGRADE_ITEM {
            body.extend(self.material.to_le_bytes());
        }
        (opcode, body)
    }
    /// 只允许精确长度或一个 AES 零填充块。
    pub fn parse(opcode: u16, body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let operation = if opcode == PURIFY_ITEM {
            Operation::Purify
        } else {
            let mode = r.u8()?;
            ensure!(mode <= 1, "invalid upgrade mode");
            match opcode {
                UPGRADE_ITEM => Operation::Upgrade(mode == 1),
                INVEST_ITEM_AMPLIFY_OPTION => Operation::Invest(mode == 1),
                _ => anyhow::bail!("invalid upgrade opcode"),
            }
        };
        let req = Self {
            operation,
            slot: r.u16()?,
            item: r.u32()?,
            material_slot: r.u16()?,
            material: if opcode == UPGRADE_ITEM { 0 } else { r.u32()? },
        };
        if body.len() == 16 {
            r.padding()?;
        } else {
            r.finish()?;
        }
        Ok(req)
    }
}

#[derive(Clone, Debug)]
pub enum Reply {
    Rejected(u8),
    Level {
        before: u8,
        result: u8,
        after: u8,
        ticket: bool,
        rewards: Vec<(u16, u32, u32)>,
    },
    Option {
        kind: u8,
        value: u16,
    },
}

impl Reply {
    /// 41AF50、41EF0E 和 41F0E4 的正文顺序。销毁时附实际到账的材料格。
    pub fn body(&self, req: Request, remaining: u32) -> Vec<u8> {
        if let Self::Rejected(code) = self {
            return vec![0, *code];
        }
        let mut b = vec![1];
        if let Operation::Upgrade(v) | Operation::Invest(v) = req.operation {
            b.push(v.into());
        }
        b.extend(req.material_slot.to_le_bytes());
        b.extend(remaining.to_le_bytes());
        match self {
            Self::Level {
                before,
                result,
                after,
                ticket,
                rewards,
            } => {
                b.extend([u8::from(*ticket), *before, *result, *after]);
                b.extend(req.slot.to_le_bytes());
                if *result == 3 {
                    b.push(rewards.len() as u8);
                    for (slot, id, count) in rewards {
                        b.extend(slot.to_le_bytes());
                        b.extend(id.to_le_bytes());
                        b.extend(count.to_le_bytes());
                    }
                }
            }
            Self::Option { kind, value } => {
                b.extend(req.slot.to_le_bytes());
                b.push(*kind);
                b.extend(value.to_le_bytes());
            }
            Self::Rejected(_) => unreachable!(),
        }
        b
    }

    /// 核对本次请求身份，避免把其他操作的结果交给当前确认窗口。
    fn parse(req: Request, raw: &[u8]) -> Result<Self> {
        if let [0, code] = raw {
            return Ok(Self::Rejected(*code));
        }
        let mut r = Reader::new(raw);
        ensure!(r.u8()? == 1, "bad upgrade status");
        if let Operation::Upgrade(v) | Operation::Invest(v) = req.operation {
            ensure!(r.u8()? == u8::from(v), "bad upgrade mode");
        }
        ensure!(r.u16()? == req.material_slot, "bad material slot");
        let _remaining = r.u32()?;
        let reply = if let Operation::Upgrade(_) = req.operation {
            let (ticket, before, result, after) = (r.u8()?, r.u8()?, r.u8()?, r.u8()?);
            ensure!(
                ticket < 2 && before < 32 && after < 32 && result < 4 && r.u16()? == req.slot,
                "bad upgrade result"
            );
            let mut rewards = vec![];
            if result == 3 {
                for _ in 0..r.u8()? {
                    rewards.push((r.u16()?, r.u32()?, r.u32()?));
                }
            }
            Self::Level {
                before,
                result,
                after,
                ticket: ticket == 1,
                rewards,
            }
        } else {
            ensure!(r.u16()? == req.slot, "bad option target");
            let kind = r.u8()?;
            ensure!((1..=4).contains(&kind), "bad option type");
            Self::Option {
                kind,
                value: r.u16()?,
            }
        };
        r.finish()?;
        Ok(reply)
    }
}

impl Client {
    /// 频道随成功应答下发同一事务内的格子变化，和附魔共用库存同步入口。
    pub fn upgrade_item(&mut self, request: Request) -> Result<Reply> {
        let (opcode, body) = request.packet();
        self.send(opcode, &body)?;
        let reply = Reply::parse(request, &self.wait(1, opcode)?.body)?;
        if !matches!(reply, Reply::Rejected(_)) {
            self.wait_matching(0, UPDATE_ITEM_LIST, |f| {
                if f.body.first() != Some(&0) {
                    return Ok(false);
                }
                Ok(ItemList::parse(&f.body, false)?
                    .items
                    .iter()
                    .any(|i| i.slot == request.slot))
            })?;
        }
        Ok(reply)
    }
}
