//! 角色的已完成教学模块，与角色创建时的教学副本完成位分开保存。
use crate::{Session, Store};
use anyhow::{Context, Result, ensure};
use dnf_protocol::inventory::{Item, ItemList};
use dnf_protocol::town::{
    ChangeTutorialFlag, JOB_CHANGE_TUTORIAL, LEARN_SKILL_TUTORIAL, OPEN_SKILL_TUTORIAL,
    USE_SKILL_TUTORIAL,
};
use crate::db::Connection;

/// 角色删除时同时删除记录，重复完成同一模块只保留一次。
pub(super) fn schema(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS character_tutorial_modules(
            character_id INTEGER NOT NULL REFERENCES characters(character_id) ON DELETE CASCADE,
            module INTEGER NOT NULL CHECK(module BETWEEN 0 AND 65),
            PRIMARY KEY(character_id,module));",
    )?;
    Ok(())
}

/// 新角色保留创建时的零值，只有该角色本次选角可启动教学。
pub(super) fn pending(db: &Connection, id: i64) -> Result<bool> {
    Ok(db.query_row(
        "SELECT tutorial_completed=0 FROM characters WHERE character_id=?1",
        [id],
        |r| r.get(0),
    )?)
}

/// 提前回城和正常完成原子保存两个模块，重试不会重复领奖。
pub(super) fn complete(db: &Connection, id: i64) -> Result<()> {
    let tx = db.unchecked_transaction()?;
    finish(&tx, id)?;
    tx.commit()?;
    Ok(())
}

/// 退出结算复用外层事务。
pub(super) fn finish(db: &Connection, id: i64) -> Result<()> {
    db.execute(
        "UPDATE characters SET tutorial_completed=1 WHERE character_id=?1",
        [id],
    )?;
    for module in [30,31] {
        db.execute("INSERT OR IGNORE INTO character_tutorial_modules VALUES(?1,?2)",crate::db::params![id,module])?;
    }
    Ok(())
}

/// 按真实进度发送。30 已保存但未完成 31 的断线角色再次选角直接进城。
pub(super) fn selection(db: &Connection, id: i64, body: &mut Vec<u8>) -> Result<bool> {
    if pending(db, id)?
        && db
            .prepare_cached(
                "SELECT 1 FROM character_tutorial_modules WHERE character_id=?1 AND module=30",
            )?
            .exists([id])?
    {
        complete(db, id)?;
    }
    let modules = db
        .prepare_cached(
            "SELECT 30 FROM characters WHERE character_id=?1 AND tutorial_completed=1 UNION SELECT module FROM character_tutorial_modules
         WHERE character_id=?1 ORDER BY 1",
        )?
        .query_map([id], |r| r.get::<_, u8>(0))?
        .collect::<crate::db::Result<Vec<_>>>()?;
    body.push(modules.len().try_into()?);
    let start = !modules.contains(&30);
    body.extend(modules);
    Ok(start)
}

impl Session {
    /// 由本连接的实际副本判定，禁止在城镇提交教学结算。
    pub(super) fn in_tutorial(&self) -> bool {
        self.dungeon.as_ref().is_some_and(|d| d.entry.is_tutorial())
    }

    /// TownAndTutorialHandlers.cs 414..545。模块写入和物品发放在同一事务，重复或跳过不发奖。
    pub(super) fn change_tutorial_flag(
        &mut self,
        store: &mut Store,
        body: &[u8],
    ) -> Result<Option<Vec<u8>>> {
        let (Some(owner), Ok(flag)) = (&self.selected, ChangeTutorialFlag::parse(body)) else {
            return Ok(None);
        };
        if matches!(flag.module, 30 | 31) {
            let valid = store.leases.contains(&owner.id)
                && self.in_tutorial()
                && (flag.module == 30 || self.room_ready(store));
            if valid && flag.module == 30 {
                store.database.execute(
                    "INSERT OR IGNORE INTO character_tutorial_modules VALUES(?1,30)",
                    [owner.id],
                )?;
            } else if valid {
                // TownAndTutorialHandlers.cs 545..556。领奖位只决定是否应答，31 总是回城。
                self.giveup_game(store)?;
            }
            return Ok(flag
                .request_reward
                .then(|| if valid { vec![1, 0] } else { vec![0, 0x13] }));
        }
        if !store.leases.contains(&owner.id)
            || (!(self.in_tutorial() && matches!(flag.module, 0..=11 | 33))
                && !store.tutorial_rewards.contains_key(&flag.module)
                && !matches!(
                    flag.module,
                    LEARN_SKILL_TUTORIAL
                        | USE_SKILL_TUTORIAL
                        | OPEN_SKILL_TUTORIAL
                        | JOB_CHANGE_TUTORIAL
                ))
        {
            return Ok(None);
        }
        let id = owner.id;
        let tx = store.database.unchecked_transaction()?;
        let first = tx.execute(
            "INSERT INTO character_tutorial_modules(character_id,module) VALUES(?1,?2)
             ON CONFLICT(character_id,module) DO NOTHING",
            crate::db::params![owner.id, flag.module],
        )?;
        if first == 0 || !flag.request_reward {
            tx.commit()?;
            return Ok(flag.request_reward.then(|| vec![1, 0]));
        }
        let mut slots = std::collections::BTreeMap::new();
        let mut gold = 0u32;
        for &[key, count] in store
            .tutorial_rewards
            .get(&flag.module)
            .into_iter()
            .flatten()
        {
            if key == 0 {
                gold = gold.checked_add(count).context("tutorial gold overflow")?;
                continue;
            }
            // 本版 46 的 1012 缺失。按原频道跳过未登记的编号，禁止替换物品。
            if !store.stackables.contains(&key) && !store.equipment.0.contains_key(&key) {
                continue;
            }
            let route = dnf_game::inventory::destination(&store.equipment, &store.archive, key)?;
            ensure!(route.space == 0, "unsupported tutorial item space");
            let seed = if route.stackable {
                0
            } else {
                crate::item_attr::new_equipment_quality_seed(&mut rand::rng())
            };
            let update = store
                .store_item(&tx, owner, key, count, seed, 0)?
                .context("tutorial reward inventory full")?;
            for item in ItemList::parse(&update.body, false)?.items {
                slots.insert(item.slot, item);
            }
        }
        let mut reply = vec![1, u8::try_from(slots.len() + usize::from(gold != 0))?];
        if gold != 0 {
            let balance = tx.update_value(
                "UPDATE character_progress SET gold=gold+?2 WHERE character_id=?1 AND gold+?2<=?3",
                crate::db::params![id, gold, i32::MAX], "SELECT gold FROM character_progress WHERE character_id=?1", id, |r| r.get::<_,u32>(0))?;
            reply.extend([0; 6]);
            reply.extend(gold.to_le_bytes());
            slots.insert(
                0,
                Item {
                    slot: 0,
                    id: 0,
                    additional: balance,
                    ..Default::default()
                },
            );
        }
        for item in slots.values().filter(|item| item.id != 0) {
            reply.extend(item.slot.to_le_bytes());
            reply.extend(item.id.to_le_bytes());
            reply.extend(item.additional.to_le_bytes());
        }
        let mut updates = Vec::new();
        if !slots.is_empty() {
            updates.push(crate::avatar::changed(0, slots.into_values().collect())?);
        }
        tx.commit()?;
        if !updates.is_empty() {
            self.install_grant(store, id, &updates)?;
        }
        Ok(Some(reply))
    }
}
