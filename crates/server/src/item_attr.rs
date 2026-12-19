//! Citris60-Server 的物品锁和装备属性事务。锁以角色、空间和槽位定位。
use crate::{Session, Shared, Store, avatar::now};
use anyhow::{Context, Result, ensure};
use dnf_protocol::{Frame, item_attr::*};
use rusqlite::{Connection, OptionalExtension, params};

/// 参考 CharacterStore.Core.cs。复合外键在负槽中转、穿脱与清理时也保持对应关系。
pub(super) fn schema(db: &Connection) -> Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS character_item_locks(
        character_id INTEGER NOT NULL,item_space INTEGER NOT NULL,slot_index INTEGER NOT NULL,
        unlock_at INTEGER NOT NULL CHECK(unlock_at>=0), PRIMARY KEY(character_id,item_space,slot_index),
        FOREIGN KEY(character_id,item_space,slot_index) REFERENCES character_items(character_id,space,slot)
        ON UPDATE CASCADE ON DELETE CASCADE);
        CREATE TRIGGER IF NOT EXISTS protect_locked_item_delete BEFORE DELETE ON character_items
        WHEN (OLD.expires_at=0 OR OLD.expires_at>unixepoch())
        AND EXISTS(SELECT 1 FROM characters WHERE character_id=OLD.character_id)
        AND EXISTS(SELECT 1 FROM character_item_locks WHERE character_id=OLD.character_id
            AND item_space=OLD.space AND slot_index=OLD.slot AND (unlock_at=0 OR unlock_at>unixepoch()))
        BEGIN SELECT RAISE(ABORT,'item is locked'); END;
        CREATE TRIGGER IF NOT EXISTS protect_locked_item_update BEFORE UPDATE ON character_items
        WHEN (NEW.character_id<>OLD.character_id OR NEW.item_id<>OLD.item_id OR NEW.additional<>OLD.additional
            OR NEW.enhance_type<>OLD.enhance_type OR NEW.enhance_value<>OLD.enhance_value
            OR NEW.attribute<>OLD.attribute OR NEW.enchant<>OLD.enchant OR NEW.avatar_sockets<>OLD.avatar_sockets
            OR (NEW.sealed<>OLD.sealed AND NOT(OLD.sealed=1 AND NEW.sealed=0 AND NEW.space=3))
            OR (NEW.space<>OLD.space AND NOT ((OLD.space=0 AND NEW.space=2) OR (OLD.space=2 AND NEW.space=0)
                OR (OLD.space IN (0,1,7) AND NEW.space=3) OR (OLD.space=3 AND NEW.space IN (0,1,7)))))
        AND EXISTS(SELECT 1 FROM character_item_locks WHERE character_id=OLD.character_id
            AND item_space=OLD.space AND slot_index=OLD.slot AND (unlock_at=0 OR unlock_at>unixepoch()))
        BEGIN SELECT RAISE(ABORT,'item is locked'); END;")?;
    Ok(())
}

/// 在写入事务内复查，解锁倒计时即使没有客户端在线也按绝对时间结束。
pub(super) fn locked(db: &Connection, id: i64, space: u8, slot: u16) -> Result<bool> {
    Ok(db
        .prepare(
            "SELECT 1 FROM character_item_locks WHERE character_id=?1 AND item_space=?2
        AND slot_index=?3 AND (unlock_at=0 OR unlock_at>unixepoch())",
        )?
        .exists(params![id, space, slot])?)
}

/// 分解与任务上交都按完整装备实例删除。调用方先检查锁与槽段，事务内复核属性和期限。
pub(super) fn remove_equipment(
    db: &rusqlite::Transaction<'_>,
    id: i64,
    space: u8,
    item: &dnf_protocol::inventory::Item,
) -> Result<bool> {
    Ok(db.execute(
        "DELETE FROM character_items WHERE character_id=?1 AND space=?2 AND slot=?3
         AND item_id=?4 AND additional=?5 AND durability=?6 AND attribute=?7 AND enhance_type=?8
         AND enhance_value=?9 AND sealed=?10 AND enchant=?11 AND (expires_at=0 OR expires_at>unixepoch())",
        params![id, space, item.slot, item.id, item.additional, item.durability, item.attribute,
            item.enhance_type, item.enhance_value, item.sealed, item.enchant],
    )? == 1)
}

/// ItemQualityRules.NewEquipmentQualitySeed，掉落与调整共用完整非负 31 位区间。
pub(crate) fn new_equipment_quality_seed(rng: &mut impl rand::Rng) -> u32 {
    rng.random_range(0..=i32::MAX as u32)
}

impl Session {
    /// 4897D0 的请求。先验证原实例和材料，替换种子、扣箱和通知预检属于同一次提交。
    pub(super) fn modify_item_attr(
        &mut self,
        store: &mut Store,
        f: &Frame,
        updates: &mut Vec<Frame>,
    ) -> Result<Vec<u8>> {
        use dnf_game::inventory::{destination, is_kaleido, item_box_target};
        use dnf_protocol::inventory::{Material, UPDATE_ITEM_LIST};
        let denied = rejected(f.opcode, 19);
        let (
            Some(id),
            Some(data),
            Ok(Request::Modify {
                slot,
                key,
                material,
            }),
        ) = (
            self.item_owner(store),
            &self.loading_data,
            Request::parse(f.opcode, &f.body),
        )
        else {
            return Ok(denied);
        };
        let Some(target) = data.inventory.item(0, slot).filter(|i| i.id == key) else {
            return Ok(denied);
        };
        let tx = store.database.unchecked_transaction()?;
        if locked(&tx, id, 0, slot)? {
            return Ok(rejected(f.opcode, LOCKED));
        }
        let Some(stack) = data.inventory.item(0, material) else {
            return Ok(denied);
        };
        if slot == material
            || item_box_target(&store.equipment, target).is_err()
            || !is_kaleido(&store.equipment, stack.id)
            || !destination(&store.equipment, &store.archive, stack.id)?.accepts(0, material)
        {
            return Ok(denied);
        }
        let costs = [Material {
            slot: material,
            id: stack.id,
            amount: 1,
        }];
        let Ok(mut changes) = Material::remaining(&costs, &data.inventory) else {
            return Ok(denied);
        };
        let mut item = target.clone();
        item.additional = new_equipment_quality_seed(&mut rand::rng());
        if tx.execute("UPDATE character_items SET additional=?1 WHERE character_id=?2 AND space=0
                AND slot=?3 AND item_id=?4 AND additional=?5 AND durability=?6 AND attribute=?7
                AND sealed=?8 AND enchant=?9 AND enhance_type=?10 AND enhance_value=?11 AND expires_at=0",
                params![item.additional,id,slot,key,target.additional,target.durability,target.attribute,
                    target.sealed,target.enchant,target.enhance_type,target.enhance_value])?!=1
            || !crate::dungeon::consume_stacks(&tx,id,data,&costs)? {
            return Ok(denied)
        }
        changes.items.push(item);
        let notification = Frame {
            kind: 0,
            opcode: UPDATE_ITEM_LIST,
            body: changes.body(false)?,
        };
        let mut preview = data.inventory.clone();
        preview.apply(&notification.body, false)?;
        let mut body = vec![1];
        body.extend(material.to_le_bytes());
        body.extend((stack.additional - 1).to_le_bytes());
        body.extend(2u16.to_le_bytes());
        tx.commit()?;
        self.install_updates(store, std::slice::from_ref(&notification))?;
        updates.push(notification);
        Ok(body)
    }

    /// 库存修改仅接受当前租约、城镇内且没有正在准备或进行的副本的角色。
    pub(super) fn item_owner(&self, store: &Store) -> Option<i64> {
        let id = self.selected.as_ref()?.id;
        (self.area.is_some()
            && self.dungeon.is_none()
            && self.selecting_dungeon.is_none()
            && store.parties.run(self.actor_id).is_none()
            && store.leases.contains(&id))
        .then_some(id)
    }

    /// ChangeItemLock 的三种合法转移。重复申请不能延长或跳过 72 小时。
    pub(super) fn change_item_lock(
        &mut self,
        store: &mut Store,
        f: &Frame,
        updates: &mut Vec<Frame>,
    ) -> Result<Vec<u8>> {
        let denied = rejected(f.opcode, 19);
        let (
            Some(id),
            Ok(Request::Lock {
                opcode,
                space,
                slot,
            }),
        ) = (self.item_owner(store), Request::parse(f.opcode, &f.body))
        else {
            return Ok(denied);
        };
        let tx = store.database.unchecked_transaction()?;
        let time = now()?;
        let Some(key) = tx
            .query_row(
                "SELECT item_id FROM character_items WHERE character_id=?1 AND space=?2
            AND slot=?3 AND (expires_at=0 OR expires_at>?4)",
                params![id, space, slot, time],
                |r| r.get::<_, u32>(0),
            )
            .optional()?
        else {
            return Ok(rejected(opcode, 21));
        };
        if !matches!(space, 0 | 1 | 2 | 3 | 7) || !store.equipment.0.contains_key(&key) {
            return Ok(denied);
        }
        let until = tx
            .query_row(
                "SELECT unlock_at FROM character_item_locks WHERE character_id=?1 AND item_space=?2
            AND slot_index=?3 AND (unlock_at=0 OR unlock_at>?4)",
                params![id, space, slot, time],
                |r| r.get::<_, i64>(0),
            )
            .optional()?;
        let mut body = vec![1, space];
        body.extend(slot.to_le_bytes());
        let next = match (opcode, until) {
            (REQUEST_ITEM_LOCK, None) => 0,
            (REQUEST_ITEM_UNLOCK, Some(0)) => {
                body.extend(UNLOCK_SECONDS.to_le_bytes());
                time + i64::from(UNLOCK_SECONDS)
            }
            (REQUEST_ITEM_UNLOCK_CANCEL, Some(t)) if t > time => 0,
            _ => return Ok(denied),
        };
        tx.execute("INSERT INTO character_item_locks(character_id,item_space,slot_index,unlock_at) VALUES(?1,?2,?3,?4)
          ON CONFLICT(character_id,item_space,slot_index) DO UPDATE SET unlock_at=excluded.unlock_at",
          params![id,space,slot,next])?;
        tx.commit()?;
        self.sync_item_locks(store, updates, true)?;
        Ok(body)
    }

    /// 选角、移动与状态变化后按空间和槽位发完整列表。空角色不改变原入场通知序列。
    pub(super) fn sync_item_locks(
        &mut self,
        store: &Store,
        updates: &mut Vec<Frame>,
        force: bool,
    ) -> Result<()> {
        let id = self.selected.as_ref().context("missing character")?.id;
        let data = self.loading_data.as_mut().context("missing snapshot")?;
        let time = now()?;
        let tx = store.database.unchecked_transaction()?;
        let rows=tx.prepare("SELECT item_space,slot_index,unlock_at FROM character_item_locks WHERE character_id=?1
             ORDER BY item_space,slot_index")?.query_map([id],|r|{
             let end=r.get::<_,i64>(2)?;
             let state=if end==0 {1} else if end>time {2} else {0};
             Ok(ItemLockState{space:r.get(0)?,slot:r.get(1)?,state,remaining:(end-time).max(0) as u32})
        })?.collect::<rusqlite::Result<Vec<_>>>()?;
        if rows.iter().any(|r| r.state == 0) {
            tx.execute("DELETE FROM character_item_locks WHERE character_id=?1 AND unlock_at>0 AND unlock_at<=?2",params![id,time])?;
        }
        tx.commit()?;
        self.next_lock_sync = if rows.iter().any(|r| r.state == 2) {
            time + 1
        } else {
            0
        };
        if force || rows != data.item_locks {
            let body = ItemLockState::body(&rows)?;
            data.receive(ITEM_LOCK_LIST, &body)?;
            updates.push(Frame {
                kind: 0,
                opcode: ITEM_LOCK_LIST,
                body,
            });
        }
        Ok(())
    }

    /// 只在有待解锁物品时启用频道空闲检查，不逐帧访问存储。
    pub(super) fn tick_item_locks(&mut self, shared: &Shared) -> Result<()> {
        if self.next_lock_sync == 0 || self.next_lock_sync > now()? {
            return Ok(());
        }
        let store = shared
            .store
            .lock()
            .map_err(|_| anyhow::anyhow!("store poisoned"))?;
        let mut frames = Vec::new();
        self.sync_item_locks(&store, &mut frames, false)?;
        if let Some(q) = &self.outbox {
            for f in frames {
                ensure!(q.queue(&f), "lock queue full");
            }
        }
        Ok(())
    }
}
