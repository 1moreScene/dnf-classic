//! QuestsHandler.gmComplete 与 HandlePlayerShortcut 的任务准备。
use super::*;
mod complete;
use crate::{Stored, town_presence::notification};
use std::collections::BTreeMap;

impl Session {
    /// 强制交付也要走奖励选择、库存容量、转职和已完成校验。
    pub(crate) fn gm_quest(
        &mut self,
        store: &mut Store,
        key: u16,
        choice: u16,
        out: &mut Vec<Frame>,
    ) -> Result<()> {
        let id = self.item_owner(store).context("not in town")?;
        let accepted = store
            .database
            .prepare_cached("SELECT 1 FROM character_quests WHERE character_id=?1 AND quest_id=?2")?
            .exists(params![id, key])?;
        let mut frames = vec![];
        let body = self.quest_request(
            store,
            Request::Finish(key, choice, 1),
            &mut frames,
            vec![0, 0x16],
            true,
        )?;
        ensure!(body.first() == Some(&1), "quest rejected");
        if !accepted {
            let mut body = vec![1];
            body.extend(key.to_le_bytes());
            body.extend([0; 5]);
            out.push(Frame {
                kind: 1,
                opcode: ACCEPT_QUEST,
                body,
            });
        }
        out.push(Frame {
            kind: 1,
            opcode: FINISH_QUEST,
            body,
        });
        out.extend(frames);
        Ok(())
    }

    /// 每个任务独立保留材料，单项失败时撤销该任务的补发，不影响其它可完成的任务。
    pub(crate) fn gm_prepare_quests(
        &mut self,
        store: &mut Store,
        out: &mut Vec<Frame>,
    ) -> Result<()> {
        let row = self.selected.as_ref().context("missing character")?;
        let id = row.id;
        let mut tx = store.database.unchecked_transaction()?;
        refresh_daily(store, &tx, id)?;
        let active = tx
            .prepare("SELECT quest_id FROM character_quests WHERE character_id=?1 ORDER BY rowid")?
            .query_map([id], |r| r.get::<_, u16>(0))?
            .collect::<crate::db::Result<Vec<_>>>()?;
        let mut reserved = BTreeMap::new();
        let mut frames = vec![];
        let mut replies = vec![];
        for &key in &active {
            let Some(q) = store.quests.get(&key) else {
                continue;
            };
            if let Objective::Seeking(items) = &q.objective {
                let save = tx.savepoint()?;
                let mut totals = reserved.clone();
                let mut added = vec![];
                let mut keys = BTreeSet::new();
                for &(item, n) in items {
                    let required = totals.entry(item).or_insert(0u32);
                    *required = required.checked_add(n).context("invalid quest target")?;
                    keys.insert(item);
                }
                if !keys
                    .into_iter()
                    .try_fold(true, |ok, item| -> Result<bool> {
                        Ok(ok && supply(store, &save, row, item, totals[&item], &mut added)?)
                    })?
                {
                    continue;
                }
                save.commit()?;
                frames.extend(added);
                reserved = totals;
            }
            tx.execute(
                "UPDATE character_quests SET progress=0 WHERE character_id=?1 AND quest_id=?2",
                params![id, key],
            )?;
            let mut body = vec![1];
            body.extend(key.to_le_bytes());
            body.extend([0; 4]);
            replies.push(Frame {
                kind: 1,
                opcode: SET_QUEST_TRIGGER,
                body,
            });
        }
        let mut preview = self.loading_data.clone().context("missing player data")?;
        for f in &frames {
            preview.receive(f.opcode, &f.body)?;
        }
        tx.commit()?;
        self.install_grant(store, id, &frames)?;
        let text = format!("Quests ready: {}/{}", replies.len(), active.len());
        out.extend(frames);
        out.extend(replies);
        out.push(notification(
            dnf_protocol::chat::CHAT,
            dnf_protocol::chat::Chat::system_body(&text)?,
        ));
        Ok(())
    }
}

/// 只计入主背包可交付的物品，按任务合计数量补差，重复执行不重复发放。
fn supply(
    store: &Store,
    db: &Connection,
    row: &Stored,
    key: u32,
    count: u32,
    frames: &mut Vec<Frame>,
) -> Result<bool> {
    if matches!(key, 0 | 2) {
        let column = if key == 0 { "gold" } else { "win_points" };
        if db.execute(
            &format!(
                "UPDATE character_progress SET {column}=?2 WHERE character_id=?1 AND {column}<?2"
            ),
            params![row.id, count],
        )? != 0
        {
            frames.push(crate::cash_shop::currency(key.try_into()?, count)?);
        }
        return Ok(true);
    }
    let dest = dnf_game::inventory::destination(&store.equipment, &store.archive, key)?;
    if dest.space != 0 {
        return Ok(false);
    }
    let mut missing = count;
    for (space, item, _) in store.inventory(db, row, true)? {
        if space == 0
            && item.id == key
            && dest.accepts(0, item.slot)
            && !crate::item_attr::locked(db, row.id, 0, item.slot)?
        {
            missing = missing.saturating_sub(if store.equipment.0.contains_key(&key) {
                1
            } else {
                item.additional
            });
        }
    }
    if missing != 0 {
        let Some(update) = store.store_item(db, row, key, missing, 0, 0)? else {
            return Ok(false);
        };
        frames.push(update);
    }
    Ok(true)
}
