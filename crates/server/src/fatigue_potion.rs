//! Citris60-Server InventoryHandlers 的城镇药剂、购物券和变身道具。命令 47 已提交的消耗不会在 32 重做。
use crate::{Session, Store, avatar, dungeon, item_attr, stamina, timed_items, town_presence};
use anyhow::{Context, Result, ensure};
use dnf_game::inventory::{fatigue_recovery, permanent_item_source};
use dnf_protocol::{
    Frame,
    inventory::{
        INCREASE_STATUS, IncreaseEffect, IncreaseStatus, Item, Material, UseStackable, main_slot,
    },
    town::FATIGUE,
};
use crate::db::params;

impl Session {
    /// 城镇命令 32 和 47 按实际库存分派药剂、购物券和变身道具，其余交给经验书或附魔卷轴。
    pub(super) fn fatigue_potion(
        &mut self,
        store: &mut Store,
        frame: &Frame,
        updates: &mut Vec<Frame>,
    ) -> Result<Option<Vec<u8>>> {
        let request = if frame.opcode == INCREASE_STATUS {
            None
        } else {
            let Ok(req) = UseStackable::parse(&frame.body) else {
                return Ok(None);
            };
            Some(req)
        };
        let pending = self.pending_derived_status.take();
        let slot = match request {
            Some(req) => req.slot,
            None => match main_slot(&frame.body) {
                Ok(slot) => slot,
                Err(_) => return Ok(None),
            },
        };
        let Some(data) = &self.loading_data else {
            return Ok(None);
        };
        if let Some(result) = pending {
            if result.source.slot != slot {
                return Ok(Some(vec![0, 19]));
            }
            // 末件在第一段已删除，此时仍需回复原槽和通知 14 的空槽标记。
            let item = data.inventory.item(0, slot).cloned().unwrap_or(Item {
                slot,
                id: u32::MAX,
                ..Default::default()
            });
            updates.push(avatar::changed(0, vec![item])?);
            return Ok(Some(result.body()));
        }
        let Some(item) = data.inventory.item(0, slot) else {
            return Ok(None);
        };
        let id = item.id;
        let Some(stk) = store.equipment.1.stackables.get(&id) else {
            return Ok(None);
        };
        let fatigue = fatigue_recovery(id, stk);
        let upgrade = dnf_game::inventory::upgrade_potion(id, stk).is_some();
        let disguise = stk.disguise;
        if !upgrade && disguise.is_none() && fatigue.is_none() && stk.cera_voucher.is_none() {
            return Ok(None);
        }
        let denied = Some(if request.is_some() {
            vec![0, 19, 0]
        } else {
            vec![0, 19]
        });
        let Some(owner) = self.item_owner(store) else {
            return Ok(denied);
        };
        if (disguise.is_some() && (request.is_none() || self.selected.as_ref().is_some_and(|row| row.costume.is_some())))
            || (upgrade && request.is_none())
            || (fatigue.is_some() && request.is_some() != (stk.kind == "[expert town potion]"))
            || store.parties.pvp_room(self.actor_id).is_some()
        {
            return Ok(denied);
        }
        let Some(source) = permanent_item_source(data, id, stk).filter(|s| s.slot == slot) else {
            return Ok(denied);
        };
        let mask = if let Some(req) = request {
            let mask = data.inventory_value()? ^ req.check;
            if mask > 0x7fff || self.loading_mask.is_some_and(|m| m != mask) {
                return Ok(denied);
            }
            Some(mask)
        } else {
            self.loading_mask
        };
        let account = self.account.context("missing account")?;
        let now = avatar::now()?;
        let committed = (|| -> Result<_> {
            let tx = store.database.unchecked_transaction()?;
            let (start, end) = tx.query_row(
                "SELECT acquired_at,expires_at FROM character_items
                 WHERE character_id=?1 AND space=0 AND slot=?2 AND item_id=?3 AND additional=?4",
                params![owner, slot, id, item.additional],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            let expires = store.stack_deadline(id, start, end)?;
            ensure!(expires == 0 || expires > now, "expired potion");
            ensure!(!item_attr::locked(&tx, owner, 0, slot)?, "locked potion");
            ensure!(
                timed_items::activate(&tx, owner, id, stk, now)?,
                "potion cooling"
            );
            let cost = Material {
                slot,
                id,
                amount: 1,
            };
            ensure!(
                dungeon::consume_stacks(&tx, owner, data, std::slice::from_ref(&cost))?,
                "stale potion"
            );
            if upgrade || disguise.is_some() {
                let list = Material::remaining(&[cost], &data.inventory)?;
                let mut frames = vec![avatar::changed(0, list.items)?];
                timed_items::restore(&tx, owner, &mut frames)?;
                tx.commit()?;
                return Ok((None, frames));
            }
            if let Some(amount) = stk.cera_voucher {
                // InventoryHandlers:744、884。两种命令均先回槽余量，再通知账号余额。
                let list = Material::remaining(&[cost], &data.inventory)?;
                let frames = vec![
                    avatar::changed(0, list.items)?,
                    crate::cash_shop::credit_voucher(&tx, account, owner, amount)?
                        .context("missing account balance")?,
                ];
                tx.commit()?;
                return Ok((None, frames));
            }
            let amount = fatigue.context("missing fatigue amount")?;
            let (value, gained) = stamina::recover_fatigue(&tx, account, owner, amount, now)?;
            let mut frames = vec![town_presence::notification(FATIGUE, value.body())];
            if stk.cool_time.duration_ms > 0 {
                timed_items::restore(&tx, owner, &mut frames)?;
            }
            tx.commit()?;
            Ok((Some((value, gained)), frames))
        })();
        let Ok((fatigue, frames)) = committed else {
            return Ok(denied);
        };
        let Some((value, gained)) = fatigue else {
            if let Some(item) = disguise {
                self.selected.as_mut().context("missing disguise owner")?.costume = Some(crate::disguise::Costume::used(item));
            }
            self.install_updates(store, &frames)?;
            self.loading_mask = mask;
            updates.extend(frames);
            return Ok(Some(if let Some(req) = request {
                req.success()
            } else {
                IncreaseStatus {
                    source,
                    effect: IncreaseEffect::CeraVoucher,
                    gained: 0,
                }
                .body()
            }));
        };
        let result = IncreaseStatus {
            source,
            effect: IncreaseEffect::Fatigue,
            gained: gained.into(),
        };
        let data = self.loading_data.as_mut().context("missing player data")?;
        result.consume(&mut data.inventory)?;
        data.fatigue = Some(value);
        self.loading_mask = mask;
        store.parties.slots_changed(self.actor_id, data);
        updates.extend(frames);
        Ok(Some(if let Some(req) = request {
            self.pending_derived_status = Some(result);
            req.success()
        } else {
            result.body()
        }))
    }
}
