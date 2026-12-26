//! 物品店的城镇与通关交易。扣料、变更装备、余额与胜点必须同时生效。
use crate::{Session, Store, item_attr::locked};
use anyhow::Result;
use dnf_game::inventory::{commerce::price, destination, template, try_plan_with_merge};
use dnf_protocol::{
    Frame,
    commerce::Trade,
    inventory::{Item, Material},
};
use crate::db::params;

impl Session {
    /// 参考 CommerceHandlers，地下城专用物品店必须已清场且完成加载。
    fn shop_owner(&self, store: &Store, trade: Trade) -> Option<i64> {
        let id = self.selected.as_ref()?.id;
        let town = self.item_owner(store).is_some();
        if !town {
            let clear = match store.parties.run(self.actor_id) {
                Some(crate::party::Run::Dungeon { combat, .. }) => combat.cleared(),
                _ => self.dungeon.as_ref().is_some_and(|d| d.combat.cleared()),
            };
            if !clear || !self.room_ready(store) || !store.leases.contains(&id) {
                return None;
            }
        }
        if let Trade::Buy { shop, .. } = trade
            && town == matches!(shop, 1000 | 1001)
        {
            return None;
        }
        Some(id)
    }

    /// 只从频道库存生成交易计划。所有写操作核对原行，提交前预读通知。
    pub(super) fn commerce(
        &mut self,
        store: &mut Store,
        f: &Frame,
        updates: &mut Vec<Frame>,
    ) -> Result<Vec<u8>> {
        let denied = vec![0, 17];
        let Ok(trade) = Trade::parse(f.opcode, &f.body) else {
            return Ok(denied);
        };
        let (Some(id), Some(data)) = (self.shop_owner(store, trade), &self.loading_data) else {
            return Ok(denied);
        };
        let inv = &data.inventory;
        let Ok(q) = price(&store.equipment, &store.archive, inv, trade) else {
            return Ok(if matches!(trade, Trade::Sell { .. }) {
                vec![0, 23]
            } else {
                denied
            });
        };
        let key = q.item.id;
        let dst = destination(&store.equipment, &store.archive, key)?;
        let (Some(gold), Some(points)) = (inv.currency(0), inv.currency(2)) else {
            return Ok(denied);
        };
        let balance = match trade {
            Trade::Buy { .. } => gold.checked_sub(q.gold),
            Trade::Sell { .. } => gold.checked_add(q.gold).filter(|&n| n <= i32::MAX as u32),
        };
        let Some(balance) = balance else {
            return Ok(vec![0, 10]);
        };
        let Some(win) = points.checked_sub(q.points) else {
            return Ok(denied);
        };
        let tx = store.database.unchecked_transaction()?;
        let mut body = vec![1];
        body.extend(balance.to_le_bytes());
        let mut main = vec![Item {
            additional: balance,
            ..inv.spaces[&0][&0].clone()
        }];
        if points != win {
            main.push(Item {
                additional: win,
                ..inv.spaces[&0][&2].clone()
            });
        }
        let mut rows = vec![];
        match trade {
            Trade::Buy { count, .. } => {
                let mut current = inv.spaces.get(&dst.space).cloned().unwrap_or_default();
                if let Some((material, n)) = q.material {
                    if material==key {return Ok(denied);}
                    let Some(changes)=store.pay_material(&tx,id,data,material,n)? else{return Ok(denied)};
                    for m in changes {
                        if dst.space == 0 && m.id == u32::MAX {
                            current.remove(&m.slot);
                        }
                        main.push(m);
                    }
                }
                let Some(plan) = store.deliver(&tx, id, key, count, &mut current)? else {
                    return Ok(vec![0, 4]);
                };
                let item = &plan[0];
                for v in [win, 0, 0] {
                    body.extend(v.to_le_bytes());
                }
                body.extend(item.slot.to_le_bytes());
                body.extend(key.to_le_bytes());
                body.extend(item.additional.to_le_bytes());
                body.push(item.enhance_type);
                body.extend(item.enhance_value.to_le_bytes());
                body.extend(u32::MAX.to_le_bytes());
                body.extend(0u32.to_le_bytes());
                rows = plan;
            }
            Trade::Sell { space, slot, count } => {
                if locked(&tx, id, space, slot)? {
                    return Ok(vec![0, 199]);
                }
                let m = q.item;
                let left = if dst.stackable {
                    m.additional - u32::from(count)
                } else {
                    0
                };
                let filter = " WHERE character_id=?1 AND space=?2 AND slot=?3 AND item_id=?4 AND additional=?5 AND durability=?6 AND attribute=?7 AND enhance_type=?8 AND enhance_value=?9 AND sealed=?10 AND enchant=?11 AND (expires_at=0 OR expires_at>unixepoch())";
                let sql = if left == 0 {
                    "DELETE FROM character_items"
                } else {
                    "UPDATE character_items SET additional=additional-?12"
                };
                let mut args = vec![
                    id,
                    i64::from(space),
                    slot.into(),
                    key.into(),
                    m.additional.into(),
                    m.durability.into(),
                    m.attribute.into(),
                    m.enhance_type.into(),
                    m.enhance_value.into(),
                    m.sealed.into(),
                    m.enchant.into(),
                ];
                if left != 0 {
                    args.push(count.into());
                }
                if tx.execute(&format!("{sql}{filter}"), crate::db::params_from_iter(args))? != 1 {
                    return Ok(denied);
                }
                rows.push(if left == 0 {
                    Item {
                        slot,
                        id: u32::MAX,
                        ..Default::default()
                    }
                } else {
                    Item {
                        additional: left,
                        ..m
                    }
                });
                body.push(space);
                body.extend(slot.to_le_bytes());
                body.extend(count.to_le_bytes());
            }
        }
        if tx.execute("UPDATE character_progress SET gold=?1,win_points=?2 WHERE character_id=?3 AND gold=?4 AND win_points=?5",params![balance,win,id,gold,points])?!=1{return Ok(denied);}
        let mut frames = vec![];
        if dst.space == 0 {
            main.retain(|m| !rows.iter().any(|r| m.slot == r.slot));
            main.extend(rows);
        } else {
            frames.push(crate::avatar::changed(dst.space, rows)?);
        }
        frames.push(crate::avatar::changed(0, main)?);
        let mut preview = data.clone();
        for u in &frames {
            preview.receive(u.opcode, &u.body)?;
        }
        tx.commit()?;
        self.install_updates(store, &frames)?;
        updates.extend(frames);
        Ok(body)
    }
}

impl Store {
    /// 购买、合成与分解同用期限、品质、背包分栏、同实例补堆和原行检查。
    pub(super) fn deliver(
        &self,
        tx: &crate::db::Transaction,
        id: i64,
        key: u32,
        count: u32,
        current: &mut std::collections::BTreeMap<u16, Item>,
    ) -> Result<Option<Vec<Item>>> {
        let dst = destination(&self.equipment, &self.archive, key)?;
        let seed = if dst.stackable {
            0
        } else {
            crate::item_attr::new_equipment_quality_seed(&mut rand::rng())
        };
        let (_, sample) = template(&self.equipment, &self.archive, key, seed, 0)?;
        let now = crate::avatar::now()?;
        let fields = self.equipment.item_info(&self.archive, key)?;
        let end = self.stack_deadline(
            key,
            now,
            crate::avatar::absolute_deadline(fields.number("[expiration date]"), 0),
        )?;
        if end != 0 && end <= now {
            return Ok(None);
        }
        let Some(plan) = try_plan_with_merge(&dst, &sample, count, current, |slot| {
            Ok(!locked(tx, id, dst.space, slot)? && tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM character_items WHERE character_id=?1 AND space=?2
                 AND slot=?3 AND expires_at=?4 AND look=0)",
                params![id, dst.space, slot, end],
                |r| r.get::<_, bool>(0),
            )?)
        })? else {
            return Ok(None);
        };
        for row in &plan {
            let written = if let Some(old) = current.get(&row.slot) {
                tx.execute("UPDATE character_items SET additional=?1 WHERE character_id=?2 AND space=?3 AND slot=?4 AND item_id=?5 AND additional=?6 AND expires_at=?7",params![row.additional,id,dst.space,row.slot,key,old.additional,end])?
            } else {
                tx.execute("INSERT OR IGNORE INTO character_items(character_id,space,slot,item_id,additional,durability,sealed,acquired_at,expires_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",params![id,dst.space,row.slot,key,row.additional,row.durability,row.sealed,now,end])?
            };
            if written != 1 {
                return Ok(None);
            }
        }

        for m in &plan {
            current.insert(m.slot, m.clone());
        }
        Ok(Some(plan))
    }
}

impl Store {
    /// 商店、基地、强化和增幅共用材料校验。依调用方顺序选堆，跳过已过期、
    /// 锁定或与会话快照不一致的记录。计划只在当前事务内有效。
    pub(super) fn material_costs<'a>(
        &self,
        tx: &crate::db::Transaction<'_>,
        id: i64,
        material: u32,
        mut count: u32,
        candidates: impl Iterator<Item = &'a Item>,
    ) -> Result<Option<Vec<Material>>> {
        let Ok(route) = destination(&self.equipment, &self.archive, material) else {
            return Ok(None);
        };
        if !route.stackable || route.space != 0 || count == 0 {
            return Ok(None);
        }
        let mut valid = tx.prepare_cached(
            "SELECT 1 FROM character_items WHERE character_id=?1 AND space=0 AND slot=?2
             AND item_id=?3 AND additional=?4 AND (expires_at=0 OR expires_at>unixepoch())"
        )?;
        let mut costs = Vec::new();
        for m in candidates.filter(|m| m.id == material && m.additional > 0 && route.accepts(0, m.slot)) {
            if locked(tx, id, 0, m.slot)? || !valid.exists(params![id,m.slot,material,m.additional])? {
                continue;
            }
            let amount = count.min(m.additional);
            costs.push(Material { slot: m.slot, id: material, amount });
            count -= amount;
            if count == 0 {
                return Ok(Some(costs));
            }
        }
        Ok(None)
    }

    /// 商店和公会基地没有指定首堆，按背包顺序扣除并返回实际变更。
    pub(super) fn pay_material(
        &self, tx: &crate::db::Transaction<'_>, id: i64,
        data: &dnf_protocol::player::PlayerData, material: u32, count: u32,
    ) -> Result<Option<Vec<Item>>> {
        let Some(bag) = data.inventory.spaces.get(&0) else { return Ok(None) };
        let Some(costs) = self.material_costs(tx,id,material,count,bag.values())? else {
            return Ok(None);
        };
        if !crate::dungeon::consume_stacks(tx,id,data,&costs)? {
            return Ok(None);
        }
        Ok(Some(Material::remaining(&costs,&data.inventory)?.items))
    }
}
