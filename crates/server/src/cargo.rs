//! 个人金库与角色背包共用 character_items。锁、取得时间和期限随实例保留。
use crate::Store;
use anyhow::{Result, ensure};
use dnf_game::inventory::{cargo_item, cargo_tier};
use dnf_protocol::{
    Frame,
    avatar::Cell,
    inventory::{Item, PREMIUM, cargo_upgrade},
};
use crate::db::{Transaction, params};
use std::collections::BTreeMap;

impl Store {
    /// CompactMainBag 在每个分栏内按原槽升序补堆、压紧。锁随实体迁移。
    pub(super) fn compact_inventory(
        &self,
        tx: &Transaction<'_>,
        id: i64,
        items: &[(u8, Item, u32)],
        space: u8,
    ) -> Result<dnf_protocol::inventory::ItemList> {
        let (capacity,gold,coins,points):(u16,u32,u32,u32) = tx.query_row(
            "SELECT cargo_capacity,gold,revival_coins,win_points FROM character_progress WHERE character_id=?1",
            [id], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)),
        )?;
        let mut final_rows = Vec::new();
        let ranges: Vec<_> = if space == 0 {
            for (slot, additional) in [gold, coins, points].into_iter().enumerate() {
                final_rows.push(Item {
                    slot: slot as u16,
                    id: slot as u32,
                    additional,
                    ..Default::default()
                });
            }
            (9..169)
                .step_by(32)
                .map(|start| start..start + 32)
                .collect()
        } else {
            std::iter::once(0..capacity).collect()
        };
        final_rows.extend(
            items
                .iter()
                .filter(|(sp, i, _)| *sp == space && !ranges.iter().any(|r| r.contains(&i.slot)))
                .map(|(_, i, _)| i.clone()),
        );
        for range in ranges {
            let mut ordered = Vec::<(Item, Option<i64>)>::new();
            for (_, source, _) in items
                .iter()
                .filter(|(sp, item, _)| *sp == space && range.contains(&item.slot))
            {
                let mut item = source.clone();
                let mut expiry = None;
                if let Ok(rule) =
                    dnf_game::inventory::destination(&self.equipment, &self.archive, item.id)
                    && rule.stackable
                    && !crate::item_attr::locked(tx, id, space, item.slot)?
                {
                    let (start, end) = tx.query_row(
                        "SELECT acquired_at,expires_at FROM character_items WHERE character_id=?1 AND space=?2 AND slot=?3",
                        params![id, space, item.slot],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )?;
                    expiry = Some(self.stack_deadline(item.id, start, end)?);
                    for (prior, until) in &mut ordered {
                        if expiry != *until
                            || prior.id != item.id
                            || prior.additional >= rule.stack_limit
                        {
                            continue;
                        }
                        let expected = Item {
                            slot: prior.slot,
                            additional: prior.additional,
                            ..item.clone()
                        };
                        if *prior != expected {
                            continue;
                        }
                        let amount = item.additional.min(rule.stack_limit - prior.additional);
                        prior.additional += amount;
                        item.additional -= amount;
                        if item.additional == 0 {
                            break;
                        }
                    }
                }
                if expiry.is_some() && item.additional == 0 {
                    tx.execute(
                        "DELETE FROM character_items WHERE character_id=?1 AND space=?2 AND slot=?3",
                        params![id, space, item.slot],
                    )?;
                } else {
                    ordered.push((item, expiry));
                }
            }
            for (slot, (mut item, _)) in range.zip(ordered) {
                let n=tx.execute("UPDATE character_items SET slot=?1,additional=?2 WHERE character_id=?3 AND space=?6 AND slot=?4 AND item_id=?5",
                    params![slot,item.additional,id,item.slot,item.id,space])?;
                ensure!(n == 1, "stale storage row");
                item.slot = slot;
                final_rows.push(item);
            }
        }
        final_rows.sort_by_key(|item| item.slot);
        Ok(dnf_protocol::inventory::ItemList {
            space,
            cargo_capacity: (space == 2).then_some(capacity),
            items: final_rows,
        })
    }

    /// 扩容、扣除礼包和发放其它奖励使用同一个写事务。
    pub(super) fn upgrade_cargo(tx: &Transaction<'_>, owner: i64, target: u16) -> Result<Frame> {
        ensure!(
            cargo_tier(target).is_some_and(|t| t > 0),
            "invalid storage target"
        );
        let current: u16 = tx.query_row(
            "SELECT cargo_capacity FROM character_progress WHERE character_id=?1",
            [owner],
            |r| r.get(0),
        )?;
        ensure!(cargo_tier(current).is_some(), "invalid storage capacity");
        let capacity = current.max(target);
        ensure!(tx.execute("UPDATE character_progress SET cargo_capacity=?1 WHERE character_id=?2 AND cargo_capacity=?3",params![capacity,owner,current])?==1,"stale storage capacity");
        Ok(Frame {
            kind: 0,
            opcode: PREMIUM,
            body: cargo_upgrade(capacity),
        })
    }

    /// 命令 19 校验两个端点及实际拥有的数量，完成整笔规划后才修改原始行。
    pub(super) fn move_cargo(
        &self,
        tx: &Transaction<'_>,
        id: i64,
        items: &[(u8, Item, u32)],
        (from, src): (u8, Cell),
        (to, dst): (u8, Cell),
        amount: u32,
    ) -> Result<Option<Vec<u16>>> {
        let capacity: u16 = tx.query_row(
            "SELECT cargo_capacity FROM character_progress WHERE character_id=?1",
            [id],
            |r| r.get(0),
        )?;
        let Some(rule) = cargo_item(&self.equipment, &self.archive, src.id) else {
            return Ok(None);
        };
        let internal = from == to;
        if (from == 2 && src.slot >= capacity)
            || (from != 2 && !rule.accepts(from, src.slot))
            || (to == 2 && dst.slot >= capacity)
            || (to != 2 && !rule.accepts(to, dst.slot))
        {
            return Ok(None);
        }
        let Some((_, item, _)) = items
            .iter()
            .find(|(s, i, _)| *s == from && i.slot == src.slot && i.id == src.id)
        else {
            return Ok(None);
        };
        let current: BTreeMap<_, _> = items
            .iter()
            .filter(|(s, _, _)| *s == to)
            .map(|(_, i, _)| (i.slot, i.clone()))
            .collect();
        if current.get(&dst.slot).map_or(0, |i| i.id) != dst.id {
            return Ok(None);
        }
        let available = if rule.stackable { item.additional } else { 1 };
        let count = if internal && amount == 0 {
            available
        } else {
            amount
        };
        if count == 0 || count > available {
            return Ok(None);
        }
        if to == 2
            && !internal
            && dnf_game::inventory::cargo_excess(
                &self.equipment,
                capacity,
                current.values(),
                src.id,
                amount,
            )? > 0
        {
            return Ok(None);
        }
        let locked = crate::item_attr::locked(tx, id, from, src.slot)?;
        if crate::item_attr::locked(tx, id, to, dst.slot)?
            || (locked && (internal || rule.stackable || from == 7 || to == 7))
        {
            return Ok(None);
        }
        if internal && dst.id != 0 && (!rule.stackable || dst.id != src.id) {
            if count != available || cargo_item(&self.equipment, &self.archive, dst.id).is_none() {
                return Ok(None);
            }
            Self::relocate(tx, id, [(from, src), (to, dst)], None)?;
            return Ok(Some(vec![dst.slot]));
        }
        let Some(target) = rule.cargo_target(to, capacity) else {
            return Ok(None);
        };
        // StoreItemSplitLocked 取回普通背包时按槽序补堆，拖到空格也不会强制拆堆。
        let plan = if from == 2 && to == 0 && target.stackable {
            if dst.id != 0 && dst.id != src.id {
                return Ok(None);
            }
            // 被锁定或期限不一致的实例仍占格，但不能参与合并。
            let lifetime = |space: u8, slot: u16| -> Result<_> {
                let (start, end) = tx.query_row(
                    "SELECT acquired_at,expires_at FROM character_items WHERE character_id=?1 AND space=?2 AND slot=?3",
                    params![id, space, slot],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?;
                Ok((end, self.stack_deadline(src.id, start, end)?))
            };
            let source_lifetime = lifetime(from, src.slot)?;
            dnf_game::inventory::try_plan_with_merge(&target, item, count, &current, |slot| {
                Ok(!crate::item_attr::locked(tx, id, to, slot)?
                    && lifetime(to, slot)? == source_lifetime)
            })?
        } else {
            target.cargo_plan(item, count, dst, &current, internal)?
        };
        let Some(plan) = plan else {
            return Ok(None);
        };
        let slots = plan.iter().map(|i| i.slot).collect();
        if plan.len() == 1 && !current.contains_key(&plan[0].slot) && count == available {
            let dst = Cell {
                slot: plan[0].slot,
                id: 0,
            };
            // 整件直接移动，外键级联保留锁定和解锁倒计时，装备品质不是件数。
            Self::relocate(tx, id, [(from, src), (to, dst)], None)?;
            return Ok(Some(slots));
        }
        // MySQL 禁止在 UPDATE 子查询中直接读取目标表，合堆前在同一事务取源期限。
        let expiry: Option<i64> = if plan.iter().any(|r| current.contains_key(&r.slot)) {
            Some(tx.query_row(
                "SELECT expires_at FROM character_items WHERE character_id=?1 AND space=?2 AND slot=?3",
                params![id,from,src.slot], |r| r.get(0),
            )?)
        } else {
            None
        };
        for row in &plan {
            if let Some(old) = current.get(&row.slot) {
                // 期限不同的实例不得借合堆延长寿命。
                let written=tx.execute("UPDATE character_items SET additional=?1 WHERE character_id=?2 AND space=?3 AND slot=?4 AND item_id=?5 AND additional=?6
                    AND expires_at=?7",
                    params![row.additional,id,to,row.slot,src.id,old.additional,expiry])?;
                if written != 1 {
                    return Ok(None);
                }
            } else {
                let written=tx.execute("INSERT INTO character_items(character_id,space,slot,item_id,additional,attribute,durability,sealed,enchant,enhance_type,enhance_value,avatar_sockets,look,acquired_at,expires_at)
                    SELECT character_id,?1,?2,item_id,?3,attribute,durability,sealed,enchant,enhance_type,enhance_value,avatar_sockets,look,acquired_at,expires_at
                    FROM character_items WHERE character_id=?4 AND space=?5 AND slot=?6 AND item_id=?7",
                    params![to,row.slot,row.additional,id,from,src.slot,src.id])?;
                if written != 1 {
                    return Ok(None);
                }
            }
        }
        let written = if count == available {
            tx.execute("DELETE FROM character_items WHERE character_id=?1 AND space=?2 AND slot=?3 AND item_id=?4 AND additional=?5",params![id,from,src.slot,src.id,available])?
        } else {
            tx.execute("UPDATE character_items SET additional=additional-?6 WHERE character_id=?1 AND space=?2 AND slot=?3 AND item_id=?4 AND additional=?5",params![id,from,src.slot,src.id,available,count])?
        };
        Ok((written == 1).then_some(slots))
    }
}
