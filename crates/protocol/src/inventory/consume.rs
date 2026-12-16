//! 487D50 的 DELETE_ITEM 副本自动耗材分支，回复后继续接收 14 号库存通知。
use super::*;
use anyhow::Context;
pub const DELETE_ITEM: u16 = 18;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Material {
    pub slot: u16,
    pub id: u32,
    pub amount: u32,
}

impl Material {
    /// 487E54 写原因 2、主空间槽、当前模板和实际数量，最后附 936050 库存值。
    pub fn body(rows: &[Self], value: u32) -> Result<Vec<u8>> {
        ensure!((1..=100).contains(&rows.len()), "invalid material count");
        let mut body = vec![0, rows.len() as u8];
        for row in rows {
            body.extend(2u16.to_le_bytes());
            body.extend(row.slot.to_le_bytes());
            body.extend(row.id.to_le_bytes());
            body.extend(row.amount.to_le_bytes());
        }
        body.extend(value.to_le_bytes());
        Ok(body)
    }

    /// 一次只能结算一份槽位快照，重复行和原因不符均整批拒绝。
    pub fn parse(body: &[u8]) -> Result<(Vec<Self>, u32)> {
        let mut r = Reader::new(body);
        ensure!(r.u8()? == 0, "unexpected material space");
        let count = r.u8()?;
        ensure!((1..=100).contains(&count), "unexpected material count");
        let mut rows = Vec::new();
        for _ in 0..count {
            ensure!(r.u16()? == 2, "unexpected deletion reason");
            let row = Self {
                slot: r.u16()?,
                id: r.u32()?,
                amount: r.u32()?,
            };
            ensure!(
                row.amount > 0
                    && row.amount <= i32::MAX as u32
                    && !rows.iter().any(|v: &Self| v.slot == row.slot),
                "invalid material row"
            );
            rows.push(row);
        }
        let value = r.u32()?;
        r.padding()?;
        Ok((rows, value))
    }

    /// Citris60-Server 的成功响应仅回传槽和实际扣减量。
    pub fn success(rows: &[Self]) -> Vec<u8> {
        let mut body = vec![1, 0, rows.len() as u8];
        for row in rows {
            body.extend(row.slot.to_le_bytes());
            body.extend(row.amount.to_le_bytes());
        }
        body
    }

    /// 先从同一快照推导整批通知，不在检查过程中修改背包。
    pub fn remaining(rows: &[Self], inv: &CNRDInventory) -> Result<ItemList> {
        let bag = inv.spaces.get(&0).context("missing main bag")?;
        let mut items = Vec::new();
        for row in rows {
            let item = bag.get(&row.slot).context("missing material")?;
            ensure!(
                item.id == row.id
                    && item.additional >= row.amount
                    && row.amount > 0
                    && !items.iter().any(|i: &Item| i.slot == row.slot),
                "material mismatch"
            );
            items.push(if item.additional == row.amount {
                Item {
                    slot: row.slot,
                    id: u32::MAX,
                    ..Default::default()
                }
            } else {
                Item {
                    additional: item.additional - row.amount,
                    ..item.clone()
                }
            });
        }
        Ok(ItemList {
            space: 0,
            cargo_capacity: None,
            items,
        })
    }
}

impl crate::Client {
    /// 成功后等待对应的主背包更新，再交给公共通知队列，防止客户端提前重复使用余量。
    pub fn consume_materials(&mut self, rows: &[Material], mask: u16) -> Result<bool> {
        let body = Material::body(
            rows,
            self.player_data.inventory_value()? ^ u32::from(mask & 0x7fff),
        )?;
        self.send(DELETE_ITEM, &body)?;
        let reply = self.wait(1, DELETE_ITEM)?;
        if reply.body == [0, 23, 0] {
            return Ok(false);
        }
        ensure!(
            reply.body == Material::success(rows),
            "unexpected material response"
        );
        self.wait_matching(0, UPDATE_ITEM_LIST, |frame| {
            if frame.body.first() != Some(&0) {
                return Ok(false);
            }
            let list = ItemList::parse(&frame.body, false)?;
            Ok(rows
                .iter()
                .all(|row| list.items.iter().any(|item| item.slot == row.slot)))
        })?;
        Ok(true)
    }
}
