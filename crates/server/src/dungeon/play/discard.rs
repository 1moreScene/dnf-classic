//! 487BC0 / 488080 手动丢弃。地面 UID 与库存实例同时生效、同时回收。
use super::*;
use dnf_game::inventory::{Destination, DiscardKind, destination, discard_kind, try_plan};
use dnf_protocol::inventory::{Discard, Item};
use rusqlite::{Connection, OptionalExtension, params};

pub(super) struct Instance {
    item: Item,
    look: u32,
    acquired: i64,
    pub(super) expires: i64,
    destination: Destination,
    pub(super) routing: super::super::rewards::loot::Routing,
}

impl Instance {
    /// 掷骰试写和正式入包使用同一路径。过期、满包和锁定的堆都不会导致原物品被覆盖。
    pub(super) fn grant(&self, db: &Connection, id: i64) -> Result<Option<(u16, Frame)>> {
        let end = self.expires;
        if end != 0 && end <= crate::avatar::now()? {
            return Ok(None);
        }
        let mut stmt=db.prepare("SELECT space,slot,item_id,additional,attribute,durability,sealed,enchant,enhance_type,
           enhance_value,avatar_sockets,look,expires_at FROM character_items WHERE character_id=?1 AND space=0")?;
        let mut current = BTreeMap::new();
        let mut rows = stmt.query([id])?;
        while let Some(row) = rows.next()? {
            let mut item = crate::player_store::inventory_item(row)?;
            if item.id == self.item.id
                && (row.get::<_, u32>(11)? != self.look
                    || row.get::<_, i64>(12)? != end
                    || crate::item_attr::locked(db, id, 0, item.slot)?)
            {
                item.id = u32::MAX;
            }
            current.insert(item.slot, item);
        }
        let count = if self.destination.stackable {
            self.item.additional
        } else {
            1
        };
        let Some(plan) = try_plan(&self.destination, &self.item, count, &current)? else {
            return Ok(None);
        };
        for item in &plan {
            db.execute("INSERT INTO character_items(character_id,space,slot,item_id,additional,attribute,durability,sealed,
                       enchant,enhance_type,enhance_value,avatar_sockets,look,acquired_at,expires_at)
                       VALUES(?1,0,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)
                       ON CONFLICT(character_id,space,slot) DO UPDATE SET additional=excluded.additional",
                       params![id,item.slot,item.id,item.additional,item.attribute,item.durability,item.sealed,
                         item.enchant,item.enhance_type,item.enhance_value,item.avatar_sockets,self.look,self.acquired,end])?;
        }
        Ok(Some((plan[0].slot, crate::avatar::changed(0, plan)?)))
    }
}

impl Session {
    /// 先核对角色状态、库存快照与锁，再扣除来源。副本落地失败不能降级为销毁。
    pub(crate) fn discard(
        &mut self,
        store: &mut Store,
        frame: &Frame,
        out: &mut Vec<Frame>,
    ) -> Result<Vec<u8>> {
        let denied = vec![0, 23, 0];
        let (Some(row), Some(data)) = (&self.selected, &self.loading_data) else {
            return Ok(denied);
        };
        let actor = self.actor_id;
        let town = self.area.is_some()
            && self.selecting_dungeon.is_none()
            && self.dungeon.is_none()
            && store.parties.run(actor).is_none();
        if !store.leases.contains(&row.id) || !(town || self.room_ready(store)) {
            return Ok(denied);
        }
        let Ok((req, check)) = Discard::parse(frame.opcode, &frame.body, &data.inventory) else {
            return Ok(denied);
        };
        let mask = if let Some(check) = check {
            let value = data.inventory_value()? ^ check;
            if value > 0x7fff || self.loading_mask.is_some_and(|v| v != value) {
                return Ok(denied);
            }
            Some(value)
        } else {
            self.loading_mask
        };
        let slot = req.item.slot;
        let Some(item) = data.inventory.item(0, slot).filter(|i| i.id == req.item.id) else {
            return Ok(denied);
        };
        let expected = if req.ground.is_some() {
            DiscardKind::Drop
        } else {
            DiscardKind::Destroy
        };
        if discard_kind(&store.equipment, &store.archive, item, !town) != Some(expected) {
            return Ok(denied);
        }
        let dest = destination(&store.equipment, &store.archive, item.id)?;
        let total = if dest.stackable { item.additional } else { 1 };
        if req.item.amount > total {
            return Ok(denied);
        }
        let left = total - req.item.amount;
        let remaining = if left == 0 {
            Item {
                slot,
                id: u32::MAX,
                ..Default::default()
            }
        } else {
            Item {
                additional: left,
                ..item.clone()
            }
        };
        let update = crate::avatar::changed(0, vec![remaining])?;
        let tx = store.database.unchecked_transaction()?;
        if crate::item_attr::locked(&tx, row.id, 0, slot)? {
            return Ok(denied);
        }
        let Some((mut stored,look,acquired,expires))=tx.query_row(
            "SELECT space,slot,item_id,additional,attribute,durability,sealed,enchant,enhance_type,enhance_value,
             avatar_sockets,look,acquired_at,expires_at FROM character_items WHERE character_id=?1 AND space=0 AND slot=?2",
            params![row.id,slot],|r|Ok((crate::player_store::inventory_item(r)?,r.get(11)?,r.get(12)?,r.get(13)?))).optional()? else {return Ok(denied)};
        let expires = store.stack_deadline(item.id, acquired, expires)?;
        if stored != *item || (expires != 0 && expires <= crate::avatar::now()?) {
            return Ok(denied);
        }
        let n = if left == 0 {
            tx.execute(
                "DELETE FROM character_items WHERE character_id=?1 AND space=0 AND slot=?2",
                params![row.id, slot],
            )?
        } else {
            tx.execute("UPDATE character_items SET additional=?3 WHERE character_id=?1 AND space=0 AND slot=?2",params![row.id,slot,left])?
        };
        if n != 1 {
            return Ok(denied);
        }
        if let Some(xy) = req.ground {
            let party = store.parties.find(actor);
            let Some((entry, state)) = (if let Some(p) = party {
                store.parties.battle(p)
            } else {
                self.dungeon.as_mut().map(|d| (&mut d.entry, &mut d.combat))
            }) else {
                return Ok(denied);
            };
            if state.dead.contains(&actor) || entry.phase() != EntryPhase::Ready {
                return Ok(denied);
            }
            let pos = entry.room().context("missing current room")?.start.position;
            let Some(uid) = state
                .next_drop
                .checked_add(1)
                .filter(|u| *u < u16::MAX && !state.ground.contains_key(u))
            else {
                return Ok(denied);
            };
            if dest.stackable {
                stored.additional = req.item.amount
            }
            let ground = GroundItem {
                uid,
                index: item.id,
                additional: stored.additional,
                durability: item.durability,
                enhance: item.enhance_type,
                value: item.enhance_value,
                owner: u16::MAX,
            };
            let notice = notification(dnf_protocol::dungeon::DROP_ITEM, ground.dropped(actor, xy));
            let fields = store.equipment.item_info(&store.archive, item.id)?;
            let routing = super::super::rewards::loot::Routing::read(&fields, dest.stackable, 0);
            tx.commit()?;
            state.next_drop = uid;
            state.ground.insert(uid, (pos, ground));
            state.transferred.insert(
                uid,
                Instance {
                    item: stored,
                    look,
                    acquired,
                    expires,
                    destination: dest,
                    routing,
                },
            );
            if let Some(p) = party {
                store.parties.broadcast(p, &notice);
            } else {
                out.push(notice);
            }
        } else {
            tx.commit()?;
        }
        self.loading_mask = mask;
        self.install_updates(store, std::slice::from_ref(&update))?;
        out.push(update);
        Ok(req.success())
    }
}
