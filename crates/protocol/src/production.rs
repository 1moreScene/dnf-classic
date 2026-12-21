//! 9BB834 的生产与 489495 的装备分解。
use crate::{
    Client, Reader,
    inventory::{ItemList, UPDATE_ITEM_LIST},
};
use anyhow::{Result, ensure};
pub const REPAIR_DISJOINT_MACHINE: u16 = 250;
pub const GIVEUP_EXPERT_JOB: u16 = 253;
pub const UPGRADE_DISJOINT_MACHINE: u16 = 254;
pub const COMPOUND: u16 = 27;
pub const COMPOUND_ITEM_BY_EXPERT_JOB: u16 = 252;
pub const LEARN_EXPERT_RECIPE: u16 = 265;
pub const DISJOINT_ITEM: u16 = 28;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Production {
    Expert { recipe: u32, count: u8 },
    Learn { recipe: u32, slot: u16 },
    Compound { source: u32, npc: bool, count: u16 },
    Disjoint { space: u8, slot: u16 },
}
/// 28 的每行是目标槽、物品编号和交付后的数量，不能与副职业成功、失败次数混用。
#[derive(Debug)]
pub enum ProductionReply {
    Done,
    Expert([u32; 2]),
    Disjoint(Vec<(u16, u32, u32)>),
}

impl Production {
    /// 设计图来源为槽位，NPC 生产来源为配方物品编号。
    pub fn parse(op: u16, body: &[u8]) -> Result<Self> {
        let mut r = Reader::new(body);
        let req = match op {
            COMPOUND_ITEM_BY_EXPERT_JOB => {
                let (recipe, count) = (r.u32()?, r.u8()?);
                ensure!(recipe > 0 && count > 0, "invalid expert compound");
                Self::Expert { recipe, count }
            }
            LEARN_EXPERT_RECIPE => {
                let (recipe, slot) = (r.u32()?, r.u16()?);
                ensure!(recipe > 0 && slot >= 3, "invalid recipe slot");
                Self::Learn { recipe, slot }
            }
            COMPOUND => {
                let (source, mode, count) = (r.u32()?, r.u8()?, r.u16()?);
                ensure!(
                    source != 0 && mode <= 1 && count != 0,
                    "invalid recipe source"
                );
                if body.len() >= 8 {
                    ensure!(r.u8()? <= 1, "invalid recipe tail");
                }
                Self::Compound {
                    source,
                    npc: mode == 1,
                    count,
                }
            }
            DISJOINT_ITEM => Self::Disjoint {
                slot: r.u16()?,
                space: r.u8()?,
            },
            _ => anyhow::bail!("unknown production"),
        };
        r.padding()?;
        Ok(req)
    }
}
impl Client {
    /// 9A4986、9A4BD6、9A5A66 的管理命令都是空载荷，成功后等候职业与余额更新。
    pub fn manage_expert(&mut self, op: u16) -> Result<Option<u8>> {
        ensure!(
            matches!(
                op,
                REPAIR_DISJOINT_MACHINE | GIVEUP_EXPERT_JOB | UPGRADE_DISJOINT_MACHINE
            ),
            "unknown expert operation"
        );
        self.send(op, &[])?;
        let response = self.wait(1, op)?;
        if let [0, e] = response.body.as_slice() {
            return Ok(Some(*e));
        }
        let mut r = Reader::new(&response.body);
        ensure!(r.u8()? == 1, "invalid expert response");
        let _gold = r.u32()?;
        if op == GIVEUP_EXPERT_JOB {
            r.u8()?;
        } else {
            r.u32()?;
        }
        r.finish()?;
        self.wait(0, crate::enchant::EXPERT_JOB_INFO)?;
        if op == GIVEUP_EXPERT_JOB {
            self.wait(0, crate::skill::SKILL_INFO)?;
        }
        self.wait(0, UPDATE_ITEM_LIST)?;
        Ok(None)
    }

    /// 4148B7、414A18、414CCD 核对消耗和结果段，再接收相应背包通知。
    pub fn produce(&mut self, request: Production) -> Result<Result<ProductionReply, u8>> {
        let mut b = vec![];
        let op = match request {
            // 489A16 和 9F81B1 均先写配方编号，第二项分别是槽号和次数。
            Production::Learn { recipe, slot } => {
                b.extend(recipe.to_le_bytes());
                b.extend(slot.to_le_bytes());
                LEARN_EXPERT_RECIPE
            }
            Production::Expert { recipe, count } => {
                b.extend(recipe.to_le_bytes());
                b.push(count);
                COMPOUND_ITEM_BY_EXPERT_JOB
            }
            Production::Compound { source, npc, count } => {
                b.extend(source.to_le_bytes());
                b.push(npc.into());
                b.extend(count.to_le_bytes());
                b.push(1);
                COMPOUND
            }
            Production::Disjoint { space, slot } => {
                b.extend(slot.to_le_bytes());
                b.push(space);
                DISJOINT_ITEM
            }
        };
        self.send(op, &b)?;
        let response = self.wait(1, op)?;
        if let [0, e] = response.body.as_slice() {
            return Ok(Err(*e));
        }
        let mut r = Reader::new(&response.body);
        ensure!(r.u8()? == 1, "bad production response");
        if let Production::Learn { slot, .. } = request {
            ensure!(r.u16()? == slot, "wrong recipe slot");
            r.finish()?;
            self.wait(0, crate::enchant::EXPERT_JOB_INFO)?;
            self.wait(0, UPDATE_ITEM_LIST)?;
            return Ok(Ok(ProductionReply::Done));
        }
        if let Production::Expert { count, .. } = request {
            for _ in 0..r.u8()? {
                let _product = (r.u32()?, r.u32()?);
            }
            let totals = [r.u32()?, r.u32()?];
            ensure!(
                totals[0].checked_add(totals[1]) == Some(u32::from(count)),
                "wrong production count"
            );
            for _ in 0..r.u8()? {
                let _cost = (r.u8()?, r.u16()?, r.u32()?);
            }
            match r.u8()? {
                0 => {}
                1 => {
                    let _result = (
                        r.u16()?,
                        r.u32()?,
                        r.u32()?,
                        r.u8()?,
                        r.u16()?,
                        r.u8()?,
                        r.u16()?,
                    );
                }
                _ => anyhow::bail!("invalid expert item"),
            }
            r.finish()?;
            self.wait(0, UPDATE_ITEM_LIST)?;
            self.wait(0, crate::enchant::EXPERT_JOB_INFO)?;
            return Ok(Ok(ProductionReply::Expert(totals)));
        }
        if let Production::Disjoint { space, slot } = request {
            ensure!(
                r.u16()? == slot && r.u8()? == space,
                "wrong disjoint target"
            );
        } else {
            for _ in 0..r.u8()? {
                let _spent = (r.u8()?, r.u16()?, r.u32()?);
            }
        }
        let mut product = None;
        let mut rewards = Vec::new();
        for _ in 0..r.u8()? {
            let (slot, id, amount) = (r.u16()?, r.u32()?, r.u32()?);
            product = Some((slot, id));
            if op == DISJOINT_ITEM {
                rewards.push((slot, id, amount));
            } else {
                let _options = (r.u8()?, r.u16()?, r.u8()?, r.u16()?);
            }
        }
        r.finish()?;
        ensure!(product.is_some(), "empty production");
        self.wait_matching(0, UPDATE_ITEM_LIST, |f| {
            Ok(f.body.first() == Some(&0)
                && ItemList::parse(&f.body, false)?
                    .items
                    .iter()
                    .any(|i| Some((i.slot, i.id)) == product))
        })?;
        Ok(Ok(if op == DISJOINT_ITEM {
            ProductionReply::Disjoint(rewards)
        } else {
            ProductionReply::Done
        }))
    }
}
