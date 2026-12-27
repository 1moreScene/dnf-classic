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
        Self::delete_body(rows, value, 2)
    }

    /// 487BC0 手动丢弃与自动耗材共用行格式。
    fn delete_body(rows: &[Self], value: u32, reason: u16) -> Result<Vec<u8>> {
        ensure!((1..=100).contains(&rows.len()), "invalid material count");
        let mut body = vec![0, rows.len() as u8];
        for row in rows {
            body.extend(reason.to_le_bytes());
            body.extend(row.slot.to_le_bytes());
            body.extend(row.id.to_le_bytes());
            body.extend(row.amount.to_le_bytes());
        }
        body.extend(value.to_le_bytes());
        Ok(body)
    }

    /// 一次只能结算一份槽位快照，重复行和原因不符均整批拒绝。
    pub fn parse(body: &[u8]) -> Result<(Vec<Self>, u32)> {
        Self::parse_delete(body, 2)
    }

    /// 校验每行原因，禁止手动丢弃与技能耗材混用。
    fn parse_delete(body: &[u8], reason: u16) -> Result<(Vec<Self>, u32)> {
        let mut r = Reader::new(body);
        ensure!(r.u8()? == 0, "unexpected material space");
        let count = r.u8()?;
        ensure!((1..=100).contains(&count), "unexpected material count");
        let mut rows = Vec::new();
        for _ in 0..count {
            ensure!(r.u16()? == reason, "unexpected deletion reason");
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
            // 4118E1 的主空间零号金币槽即便余额归零也必须保留。
            items.push(if item.additional == row.amount && !(item.slot == 0 && item.id == 0) {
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
        self.wait_inventory(DELETE_ITEM, &body, rows, Material::success(rows))
    }

    /// 发送手动丢弃指令，不触发技能耗材回调。
    pub fn discard(&mut self, req: &Discard, mask: u16) -> Result<bool> {
        let (opcode, body) =
            req.body(self.player_data.inventory_value()? ^ u32::from(mask & 0x7fff))?;
        self.wait_inventory(
            opcode,
            &body,
            std::slice::from_ref(&req.item),
            req.success(),
        )
    }

    /// 先收命令结果，再收本席对应槽位的最终值。
    fn wait_inventory(
        &mut self,
        opcode: u16,
        body: &[u8],
        rows: &[Material],
        expected: Vec<u8>,
    ) -> Result<bool> {
        self.send(opcode, body)?;
        let reply = self.wait(1, opcode)?;
        if reply.body == [0, 23, 0] {
            return Ok(false);
        }
        ensure!(reply.body == expected, "unexpected material response");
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

pub const DROP_ITEM: u16 = 50;

#[derive(Debug, Clone)]
pub struct Discard {
    pub item: Material,
    pub ground: Option<[i16; 2]>,
}

impl Discard {
    /// 488080 落地使用角色坐标，487BC0 销毁附带背包校验。
    fn body(&self, value: u32) -> Result<(u16, Vec<u8>)> {
        if let Some([x, y]) = self.ground {
            let mut b = x.to_le_bytes().to_vec();
            b.extend(y.to_le_bytes());
            b.push(0);
            b.extend(self.item.slot.to_le_bytes());
            b.extend(self.item.amount.to_le_bytes());
            b.push(0);
            Ok((DROP_ITEM, b))
        } else {
            Ok((
                DELETE_ITEM,
                Material::delete_body(std::slice::from_ref(&self.item), value, 1)?,
            ))
        }
    }

    /// 落地命令不含模板，从当前背包快照取出。
    pub fn parse(
        opcode: u16,
        body: &[u8],
        inventory: &CNRDInventory,
    ) -> Result<(Self, Option<u32>)> {
        if opcode == DELETE_ITEM {
            let (mut rows, value) = Material::parse_delete(body, 1)?;
            ensure!(rows.len() == 1, "expected one discard");
            return Ok((
                Self {
                    item: rows.remove(0),
                    ground: None,
                },
                Some(value),
            ));
        }
        let mut r = Reader::new(body);
        let ground = Some([r.u16()? as i16, r.u16()? as i16]);
        ensure!(opcode == DROP_ITEM && r.u8()? == 0, "invalid drop space");
        let slot = r.u16()?;
        let amount = r.u32()?;
        ensure!(
            (1..=i32::MAX as u32).contains(&amount) && r.u8()? == 0,
            "invalid drop"
        );
        r.padding()?;
        let id = inventory.item(0, slot).context("missing source")?.id;
        Ok((
            Self {
                item: Material { slot, id, amount },
                ground,
            },
            None,
        ))
    }

    /// 417DFB 单槽应答没有 DELETE_ITEM 的行数字节。
    pub fn success(&self) -> Vec<u8> {
        let mut b = Material::success(std::slice::from_ref(&self.item));
        if self.ground.is_some() {
            b.remove(2);
        }
        b
    }
}
