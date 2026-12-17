//! Citris60-Server 的装备锁请求、列表及 4897D0 的 MOD_ITEM_ATTR。
use crate::{
    Client, Reader,
    inventory::{ItemList, UPDATE_ITEM_LIST},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

pub const REQUEST_ITEM_LOCK: u16 = 286;
pub const REQUEST_ITEM_UNLOCK: u16 = 287;
pub const REQUEST_ITEM_UNLOCK_CANCEL: u16 = 288;
pub const ITEM_LOCK_LIST: u16 = 270;
pub const MOD_ITEM_ATTR: u16 = 84;
pub const LOCKED: u8 = 199;
pub const UNLOCK_SECONDS: u32 = 259_200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemLockState {
    pub space: u8,
    pub slot: u16,
    pub state: u8,
    pub remaining: u32,
}

impl ItemLockState {
    /// BuildItemLockList 仅状态二携带剩余秒数。状态零在到期当次发送。
    pub fn body(rows: &[Self]) -> Result<Vec<u8>> {
        let mut b = u16::try_from(rows.len())?.to_le_bytes().to_vec();
        for row in rows {
            b.push(row.space);
            b.extend(row.slot.to_le_bytes());
            b.push(row.state);
            if row.state == 2 {
                b.extend(row.remaining.to_le_bytes());
            }
        }
        Ok(b)
    }

    /// 完整解析后再替换旧列表，重复槽、缺少剩余时间或尾随数据均拒绝。
    pub fn parse(body: &[u8]) -> Result<Vec<Self>> {
        let mut r = Reader::new(body);
        let mut seen = std::collections::BTreeSet::new();
        let mut rows = Vec::new();
        for _ in 0..r.u16()? {
            let (space, slot, state) = (r.u8()?, r.u16()?, r.u8()?);
            ensure!(state <= 2 && seen.insert((space, slot)), "invalid lock row");
            if state == 0 {
                continue;
            }
            let remaining = if state == 2 { r.u32()? } else { 0 };
            ensure!(state != 2 || remaining != 0, "invalid unlock time");
            rows.push(Self {
                space,
                slot,
                state,
                remaining,
            });
        }
        r.finish()?;
        Ok(rows)
    }
}

impl crate::player::PlayerData {
    /// 锁定和解锁等待期均保护物品，客户端只信频道的列表。
    pub fn item_lock(&self, space: u8, slot: u16) -> Option<&ItemLockState> {
        self.item_locks
            .iter()
            .find(|r| r.space == space && r.slot == slot)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    Lock { opcode: u16, space: u8, slot: u16 },
    Modify { slot: u16, key: u32, material: u16 },
}

impl Request {
    /// 锁请求只有空间与位置，调级另带实际装备编号和材料槽。
    pub fn packet(self) -> (u16, Vec<u8>) {
        match self {
            Self::Lock {
                opcode,
                space,
                slot,
            } => {
                let mut b = vec![space];
                b.extend(slot.to_le_bytes());
                (opcode, b)
            }
            Self::Modify {
                slot,
                key,
                material,
            } => {
                let mut b = slot.to_le_bytes().to_vec();
                b.extend(key.to_le_bytes());
                b.extend(material.to_le_bytes());
                (MOD_ITEM_ATTR, b)
            }
        }
    }

    /// 两类命令均只允许实际长度或单块零填充。
    pub fn parse(opcode: u16, body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let req = match opcode {
            REQUEST_ITEM_LOCK..=REQUEST_ITEM_UNLOCK_CANCEL => Self::Lock {
                opcode,
                space: r.u8()?,
                slot: r.u16()?,
            },
            MOD_ITEM_ATTR => Self::Modify {
                slot: r.u16()?,
                key: r.u32()?,
                material: r.u16()?,
            },
            _ => anyhow::bail!("invalid item command"),
        };
        r.padding()?;
        Ok(req)
    }
}

/// 解锁失败时仍保留参考服的零秒字段。
pub fn rejected(opcode: u16, code: u8) -> Vec<u8> {
    let mut b = vec![0, code];
    if opcode == REQUEST_ITEM_UNLOCK {
        b.extend(0u32.to_le_bytes());
    }
    b
}

impl Client {
    /// 核对应答的位置与消耗，再等对应列表。失败不提前扣箱或更改锁。
    pub fn item_attr(&mut self, req: Request) -> Result<Option<u8>> {
        let (opcode, body) = req.packet();
        self.send(opcode, &body)?;
        let reply = self.wait(1, opcode)?;
        let mut r = Reader::new(&reply.body);
        if r.u8()? == 0 {
            let code = r.u8()?;
            ensure!(reply.body == rejected(opcode, code), "invalid rejection");
            return Ok(Some(code));
        }
        ensure!(reply.body[0] == 1, "invalid response");
        match req {
            Request::Lock { space, slot, .. } => {
                ensure!(r.u8()? == space && r.u16()? == slot, "lock slot mismatch");
                if opcode == REQUEST_ITEM_UNLOCK {
                    ensure!(r.u32()? > 0, "invalid unlock timer");
                }
                r.finish()?;
                self.wait(0, ITEM_LOCK_LIST)?;
            }
            Request::Modify {
                slot,
                key,
                material,
            } => {
                ensure!(r.u16()? == material, "wrong material slot");
                let remaining = r.u32()?;
                ensure!(r.u16()? == 2, "unexpected item operation");
                r.finish()?;
                self.wait_matching(0, UPDATE_ITEM_LIST, |f| {
                    if f.body.first() != Some(&0) {
                        return Ok(false);
                    }
                    let list = ItemList::parse(&f.body, false)?;
                    Ok(list.items.iter().any(|i| i.slot == slot && i.id == key))
                })?;
                let stack = self.player_data.inventory.item(0, material);
                ensure!(
                    stack.map_or(0, |i| i.additional) == remaining,
                    "material count mismatch"
                );
            }
        }
        Ok(None)
    }
}
