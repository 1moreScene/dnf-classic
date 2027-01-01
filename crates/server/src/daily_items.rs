//! 参考服 daily_items.etc 的每日补足规则，按角色和物品记录最后一次成功检查的游戏日。
use crate::{
    Session, Shared, Store, Stored, avatar,
    db::{OptionalExtension, params},
    stamina,
};
use anyhow::{Context, Result, bail, ensure};
use dnf_game::inventory::{self, ClaimCategory, Destination};
use dnf_protocol::{Frame, inventory::QUICK_ITEM_SLOTS};
use dnf_pvf::{Archive, equipment::Catalog};
use std::{collections::BTreeMap, sync::Arc};

pub(super) struct Rule {
    item: u32,
    minimum_level: u8,
    target: u32,
    destination: Destination,
}

/// 每行依次为物品编号、最低等级和补足后的数量。同一物品以后一次声明为准。
fn parse(raw: &[u8]) -> Result<BTreeMap<u32, (u8, u32)>> {
    let tokens = dnf_pvf::script::text_and_tokens(raw)?.2.tokens;
    let [begin, rows @ .., end] = tokens.as_slice() else {
        bail!("缺少每日补足配置");
    };
    ensure!(
        begin.value == "[refill]" && end.value == "[/refill]",
        "每日补足标签不完整"
    );
    let (rows, tail) = rows.as_chunks::<3>();
    ensure!(tail.is_empty(), "每日补足配置缺少字段");
    let mut rules = BTreeMap::new();
    for [item, level, amount] in rows {
        let id = item.value.parse::<u32>()?;
        let target = amount.value.parse::<u32>()?;
        ensure!(id > 0 && target > 0, "每日补足的物品编号和数量必须为正");
        rules.insert(id, (level.value.parse()?, target));
    }
    Ok(rules)
}

/// 各频道与副本共享按原 STK 核对过的物品分栏，任务物品不计仓库和快捷栏。
pub(super) fn load(catalog: &Catalog, archive: &Archive) -> Result<Arc<[Rule]>> {
    let mut rules = Vec::new();
    for (item, (minimum_level, target)) in parse(include_bytes!("../../../config/daily_items.etc"))?
    {
        let destination = inventory::destination(catalog, archive, item)?;
        ensure!(
            destination.stackable && destination.carry_limit.is_none_or(|max| target <= max),
            "每日物品 {item} 无法按脚本补足"
        );
        rules.push(Rule {
            item,
            minimum_level,
            target,
            destination,
        });
    }
    Ok(rules.into())
}

impl Store {
    /// 先锁角色防止首领时记录尚不存在，再在同一事务内补足并登记。满栏的物品保留重试机会。
    fn refill_items(&self, row: &Stored, day: i64) -> Result<(Vec<Frame>, bool)> {
        let tx = self
            .database
            .unchecked_transaction()?;
        tx.query_row_for_update(
            "SELECT character_id FROM characters WHERE character_id=?1",
            [row.id],
            |_| Ok(()),
        )?;
        let mut updates = Vec::new();
        let mut retry = false;
        for rule in self
            .daily_item_rules
            .iter()
            .filter(|r| row.character.level >= r.minimum_level)
        {
            let item = rule.item;
            let previous = tx.query_row_for_update(
                "SELECT refresh_day FROM character_daily_items WHERE character_id=?1 AND item_id=?2",
                params![row.id, item], |r| r.get::<_, i64>(0),
            ).optional()?;
            if previous.is_some_and(|last| last >= day) {
                continue;
            }
            let dest = &rule.destination;
            let quick = dest.claim_category(item, &self.entry_consumables)
                == Some(ClaimCategory::Consumable);
            let missing = self
                .inventory(&tx, row, true)?
                .iter()
                .filter(|(space, stack, _)| {
                    *space == dest.space
                        && stack.id == item
                        && (dest.slots.contains(&stack.slot)
                            || quick && QUICK_ITEM_SLOTS.contains(&stack.slot))
                })
                .fold(rule.target, |left, (_, stack, _)| {
                    left.saturating_sub(stack.additional)
                });
            if missing > 0 {
                let Some(frame) = self.store_item(&tx, row, item, missing, 0, 0)? else {
                    retry = true;
                    continue;
                };
                updates.push(frame);
            }
            // 已达上限也要登记，防止当天用掉后重新选角再领。
            tx.execute(
                "INSERT INTO character_daily_items(character_id,item_id,refresh_day) VALUES(?1,?2,?3)
                 ON DUPLICATE KEY UPDATE refresh_day=VALUES(refresh_day)",
                params![row.id, item, day],
            )?;
        }
        tx.commit()?;
        Ok((updates, retry))
    }
}

/// 只在选角、游戏日切换、等级变化或满栏重试时查库。
#[derive(Default)]
pub(super) struct Refresh {
    next: i64,
    level: u8,
}

impl Session {
    /// 选角初始物品通知发出后再按变化格增量同步，加载校验中途不改变库存。
    pub(super) fn refresh_daily_items(
        &mut self,
        store: &mut Store,
        now: i64,
    ) -> Result<Vec<Frame>> {
        let Some(row) = &self.selected else {
            return Ok(Vec::new());
        };
        let level = row.character.level;
        if (now < self.daily_items.next && level == self.daily_items.level)
            || self.loading_frozen(store)
        {
            return Ok(Vec::new());
        }
        let (updates, retry) = store.refill_items(row, stamina::day(now))?;
        if !updates.is_empty() {
            self.install_grant(store, row.id, &updates)?;
        }
        // 参考服 ServerSession.MainLoop 对背包无空间的角色每五秒重试。
        let tomorrow = stamina::next_day(now);
        self.daily_items = Refresh {
            level,
            next: if retry {
                tomorrow.min(now + 5)
            } else {
                tomorrow
            },
        };
        Ok(updates)
    }

    /// 在频道读循环中检查在线角色，即使玩家没有发送指令也能跨六点补票。
    pub(super) fn tick_daily_items(&mut self, shared: &Shared) -> Result<()> {
        let Some(row) = &self.selected else {
            return Ok(());
        };
        let now = avatar::now()?;
        if now < self.daily_items.next && row.character.level == self.daily_items.level {
            return Ok(());
        }
        let mut store = shared.actor_store(self.channel, self.actor_id)?;
        store.parties.sync_progress(self);
        let updates = self.refresh_daily_items(&mut store, now)?;
        let out = self.outbox.as_ref().context("missing channel queue")?;
        for update in updates {
            ensure!(out.queue(&update), "daily item queue full");
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "daily_items_test.rs"]
mod tests;
