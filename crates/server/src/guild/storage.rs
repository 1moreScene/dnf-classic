//! 公会仓库项目扩展。先在同一公会锁内验证职级、版本及两个端点，再提交库存、余额和流水。
use super::{Roster, membership, notice};
use crate::{
    Session, Store, Stored, avatar,
    db::{Connection, OptionalExtension, Transaction, params},
    player_store::inventory_item,
    town_presence::notification,
};
use anyhow::{Context, Result, ensure};
use dnf_game::inventory::guild_cargo_item;
use dnf_protocol::{
    Frame,
    avatar::Cell,
    guild::storage::{Action, Entry, GUILD_STORAGE, LOG_PAGE_SIZE, Snapshot, Transfer},
    inventory::Item,
    player::PlayerData,
};
use std::{collections::BTreeMap, sync::Arc};

/// 已过期的实例既不能取回，也不能因其占位而永久阻止解散。调用方总在公会写事务中。
fn expire(tx: &Connection, guild: i64) -> Result<()> {
    if tx.execute(
        "DELETE FROM guild_storage_items WHERE guild_id=?1 AND expires_at<>0 AND expires_at<=UNIX_TIMESTAMP()",
        [guild],
    )? != 0 {
        tx.execute("UPDATE guild_storage SET revision=revision+1 WHERE guild_id=?1", [guild])?;
    }
    Ok(())
}

/// 删除基地、会长单人退出、聊天解散必须共用这一项检查，历史流水不占格。
pub(crate) fn empty(tx: &Transaction<'_>, guild: i64) -> Result<bool> {
    expire(tx, guild)?;
    Ok(!tx
        .prepare(
            "SELECT 1 FROM guild_storage WHERE guild_id=?1 AND (gold<>0 OR
        EXISTS(SELECT 1 FROM guild_storage_items WHERE guild_id=?1))",
        )?
        .exists([guild])?)
}

/// 期限不随客户端的剩余秒数回写。只在入仓或出仓时换算装扮的可见时间。
struct Cargo {
    snapshot: Snapshot,
    deadlines: BTreeMap<u16, i64>,
}

impl Cargo {
    /// 行投影顺序与 character_items 一致。每次命令均从数据库取当期实例，不复用别人的窗口。
    fn load(tx: &Transaction<'_>, store: &Store, guild: i64) -> Result<Self> {
        expire(tx, guild)?;
        let (stage, gold, revision) = tx
            .query_row_for_update(
                "SELECT stage,gold,revision FROM guild_storage WHERE guild_id=?1",
                [guild],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?
            .unwrap_or_default();
        let mut snapshot = Snapshot {
            guild_id: guild.try_into()?,
            stage,
            gold,
            revision,
            capacity: store
                .guild_rules
                .storage_capacity(stage)
                .context("invalid guild storage stage")?,
            ..Default::default()
        };
        let mut deadlines = BTreeMap::new();
        let time = avatar::now()?;
        let mut query = tx.prepare(
            "SELECT guild_id,slot,item_id,additional,attribute,durability,sealed,enchant,enhance_type,enhance_value,avatar_sockets,expires_at
            FROM guild_storage_items WHERE guild_id=?1",
        )?;
        for row in query.query_map([guild], |r| Ok((inventory_item(r)?, r.get::<_, i64>(11)?)))? {
            let (mut item, end) = row?;
            if !item.avatar_sockets.is_empty() {
                item.additional = avatar::remaining_seconds(end, time);
            }
            deadlines.insert(item.slot, end);
            snapshot.items.insert(item.slot, item);
        }
        Ok(Self {
            snapshot,
            deadlines,
        })
    }

    /// 日志按同会事务版本倒序。查询多取一条只用于判断末页，角色退会改名均不影响原记录。
    fn frame(mut self, tx: &Transaction<'_>, page: u32) -> Result<Frame> {
        let s = &mut self.snapshot;
        s.page = page;
        s.log = tx
            .prepare(
                "SELECT recorded_at,name,deposit,item_id,amount FROM guild_storage_log
             WHERE guild_id=?1 ORDER BY revision DESC LIMIT ?2 OFFSET ?3",
            )?
            .query_map(
                params![
                    s.guild_id,
                    LOG_PAGE_SIZE + 1,
                    i64::from(page) * LOG_PAGE_SIZE as i64
                ],
                |r| {
                    Ok(Entry {
                        timestamp: r.get(0)?,
                        name: r.get(1)?,
                        deposit: r.get(2)?,
                        item: r.get(3)?,
                        amount: r.get(4)?,
                    })
                },
            )?
            .collect::<crate::db::Result<Vec<_>>>()?;
        s.more = s.log.len() > LOG_PAGE_SIZE;
        s.log.truncate(LOG_PAGE_SIZE);
        Ok(notification(GUILD_STORAGE, s.body()?))
    }

    /// 只改动一次请求触及的格子，保留装备品质、强化增幅、装扮插槽和绝对截止时间。
    fn put(&mut self, tx: &Transaction<'_>, slot: u16, item: Option<Item>, end: i64) -> Result<()> {
        let guild = self.snapshot.guild_id;
        ensure!(slot < self.snapshot.capacity, "invalid guild storage slot");
        if self.snapshot.items.remove(&slot).is_some() {
            ensure!(
                tx.execute(
                    "DELETE FROM guild_storage_items WHERE guild_id=?1 AND slot=?2",
                    params![guild, slot],
                )? == 1,
                "stale guild storage item"
            );
            self.deadlines.remove(&slot);
        }
        if let Some(mut i) = item {
            i.slot = slot;
            tx.execute(
                "INSERT INTO guild_storage_items(guild_id,slot,item_id,additional,attribute,durability,sealed,enchant,enhance_type,enhance_value,avatar_sockets,expires_at)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
                params![guild,slot,i.id,i.additional,i.attribute,i.durability,i.sealed,i.enchant,i.enhance_type,i.enhance_value,i.avatar_sockets,end],
            )?;
            self.snapshot.items.insert(slot, i);
            self.deadlines.insert(slot, end);
        }
        Ok(())
    }

    /// 角色背包与仓库共用存取的可交易判定。指定格放不下时整笔失败，禁止跨不同期限合堆。
    fn transfer(
        &mut self,
        tx: &Transaction<'_>,
        store: &Store,
        id: i64,
        data: &PlayerData,
        (kind, from, to, amount): (Transfer, Cell, Cell, u32),
        frames: &mut Vec<Frame>,
    ) -> Result<bool> {
        if amount == 0 || kind == Transfer::Move && from.slot == to.slot {
            return Ok(false);
        }
        let source = if kind == Transfer::Push {
            let Ok(rule) =
                dnf_game::inventory::destination(&store.equipment, &store.archive, from.id)
            else {
                return Ok(false);
            };
            data.inventory.item(rule.space, from.slot)
        } else {
            self.snapshot.items.get(&from.slot)
        };
        let Some(source) = source.filter(|i| i.id == from.id).cloned() else {
            return Ok(false);
        };
        let Some(rule) = guild_cargo_item(&store.equipment, &store.archive, &source) else {
            return Ok(false);
        };
        let available = if rule.stackable { source.additional } else { 1 };
        if amount > available {
            return Ok(false);
        }
        let mut part = source.clone();
        let mut rest = None;
        if rule.stackable {
            part.additional = amount;
            if available > amount {
                rest = Some(Item {
                    additional: available - amount,
                    ..source.clone()
                });
            }
        }
        if kind == Transfer::Pop {
            let end = self.deadlines[&from.slot];
            let Some((space, items)) = store.receive_transfer_at(
                tx,
                id,
                &part,
                &mut data.inventory.clone(),
                end,
                Some(to),
            )?
            else {
                return Ok(false);
            };
            self.put(tx, from.slot, rest, end)?;
            frames.push(avatar::changed(space, items)?);
            return Ok(true);
        }
        let target = self.snapshot.items.get(&to.slot);
        if to.slot >= self.snapshot.capacity || target.map_or(0, |i| i.id) != to.id {
            return Ok(false);
        }
        if kind == Transfer::Move
            && let Some(other) = target
            && (!rule.stackable || other.id != source.id)
        {
            if available != amount {
                return Ok(false);
            }
            let (left, right) = (self.deadlines[&from.slot], self.deadlines[&to.slot]);
            self.put(tx, from.slot, Some(other.clone()), right)?;
            self.put(tx, to.slot, Some(source), left)?;
            return Ok(true);
        }
        let space = rule.space;
        let Some(layout) = rule.cargo_target(2, self.snapshot.capacity) else {
            return Ok(false);
        };
        let Some(plan) = layout.cargo_plan(&source, amount, to, &self.snapshot.items, true)? else {
            return Ok(false);
        };
        let [mut placed] = <[_; 1]>::try_from(plan)
            .map_err(|_| anyhow::anyhow!("expected one guild storage destination"))?;
        let end = if kind == Transfer::Push {
            let Some((transferred, change, end)) =
                store.take_exchange_transfer(tx, id, space, &source, amount)?
            else {
                return Ok(false);
            };
            if space == 1 {
                placed.additional = transferred.additional;
            }
            frames.push(avatar::changed(space, vec![change])?);
            end
        } else {
            let end = self.deadlines[&from.slot];
            self.put(tx, from.slot, rest, end)?;
            end
        };
        if self
            .deadlines
            .get(&to.slot)
            .is_some_and(|&existing| existing != end)
        {
            return Ok(false);
        }
        self.put(tx, to.slot, Some(placed), end)?;
        Ok(true)
    }

    /// 角色的持金上限仍从 goldlimitbylevel.etc 取值。双方均做有界加减，失败不产生流水。
    fn gold(
        &mut self,
        tx: &Transaction<'_>,
        store: &Store,
        owner: &Stored,
        deposit: bool,
        amount: u32,
    ) -> Result<Option<Frame>> {
        if amount == 0 {
            return Ok(None);
        }
        let before: u32 = tx.query_row_for_update(
            "SELECT gold FROM character_progress WHERE character_id=?1",
            [owner.id],
            |r| r.get(0),
        )?;
        let (balance, total) = if deposit {
            (
                before.checked_sub(amount),
                self.snapshot.gold.checked_add(amount),
            )
        } else {
            let Some(limit) = store.gold_limit(owner.character.level)? else {
                return Ok(None);
            };
            (
                before.checked_add(amount).filter(|&g| g <= limit),
                self.snapshot.gold.checked_sub(amount),
            )
        };
        let (Some(balance), Some(total)) = (balance, total) else {
            return Ok(None);
        };
        if tx.execute(
            "UPDATE character_progress SET gold=?2 WHERE character_id=?1 AND gold=?3",
            params![owner.id, balance, before],
        )? != 1
        {
            return Ok(None);
        }
        self.snapshot.gold = total;
        Ok(Some(avatar::changed(
            0,
            vec![Item {
                additional: balance,
                ..Default::default()
            }],
        )?))
    }
}

impl Session {
    /// 命令只接受当前有效成员。操作记录和双方余额同事务提交，提交后的快照只投给仍有权限的在线成员。
    pub(crate) fn guild_storage(
        &mut self,
        store: &mut Store,
        frame: &Frame,
        updates: &mut Vec<Frame>,
    ) -> Result<Vec<u8>> {
        let Ok(action) = Action::parse(frame.opcode, &frame.body) else {
            return Ok(vec![0, 1]);
        };
        let Some(id) = self.item_owner(store) else {
            return Ok(vec![0, 19]);
        };
        let row = self.selected.as_ref().context("missing storage owner")?;
        let data = self
            .loading_data
            .as_ref()
            .context("missing storage inventory")?;
        let tx = store.database.unchecked_transaction()?;
        let Some((guild, grade)) = membership(&tx, id)? else {
            return Ok(vec![0, 100]);
        };
        if !matches!(grade, 1..=3) {
            return Ok(vec![0, 36]);
        }
        if !tx
            .prepare("SELECT 1 FROM guild_agit WHERE guild_id=?1")?
            .exists([guild])?
        {
            return Ok(vec![0, 180]);
        }
        let mut cargo = Cargo::load(&tx, store, guild)?;
        let mut frames = vec![];
        let mut page = 0;
        let mut movement = None;
        let old = cargo.snapshot.revision;
        let stage = cargo.snapshot.stage;
        // 到期清理可能刚推进版本。拒绝旧请求后仍提交清理并同步当前快照，避免无限重复使用旧格子。
        if let Action::Gold { revision, .. } | Action::Item { revision, .. } = action
            && revision != old
        {
            let snapshot = cargo.frame(&tx, 0)?;
            tx.commit()?;
            self.install_updates(store, std::slice::from_ref(&snapshot))?;
            updates.push(snapshot);
            return Ok(vec![0, 23]);
        }
        let changed = !matches!(action, Action::Open | Action::History(_));
        match action {
            Action::Open => (),
            Action::History(n) => page = n,
            Action::Upgrade(target) => {
                if grade != 1
                    || !tx
                        .prepare("SELECT 1 FROM guild_state WHERE guild_id=?1 AND master=?2")?
                        .exists(params![guild, id])?
                {
                    return Ok(vec![0, 36]);
                }
                let Some([next, price, points, tickets, _]) =
                    store.guild_rules.storage_upgrade(stage)
                else {
                    return Ok(vec![0, 186]);
                };
                if next != u32::from(target) {
                    return Ok(vec![0, 186]);
                }
                if stage == 0 {
                    tx.insert_if_absent(
                        "INSERT INTO guild_storage(guild_id) VALUES(?1)",
                        [guild],
                    )?;
                }
                let items =
                    match store.charge_facility(&tx, id, guild, data, [price, points, tickets])? {
                        Ok(items) => items,
                        Err(code) => return Ok(vec![0, code]),
                    };
                frames.push(avatar::changed(0, items)?);
                frames.push(notice(&tx, id)?.context("missing guild")?);
                cargo.snapshot.stage = target;
                cargo.snapshot.capacity = store
                    .guild_rules
                    .storage_capacity(target)
                    .context("invalid guild storage capacity")?;
            }
            Action::Gold {
                deposit, amount, ..
            } => {
                if stage == 0 {
                    return Ok(vec![0, 23]);
                }
                let Some(update) = cargo.gold(&tx, store, row, deposit, amount)? else {
                    return Ok(vec![0, if deposit { 185 } else { 23 }]);
                };
                frames.push(update);
                movement = Some((deposit, 0, amount));
            }
            Action::Item {
                kind,
                from,
                to,
                amount,
                ..
            } => {
                if stage == 0
                    || !cargo.transfer(
                        &tx,
                        store,
                        id,
                        data,
                        (kind, from, to, amount),
                        &mut frames,
                    )?
                {
                    return Ok(vec![0, 23]);
                }
                if kind != Transfer::Move {
                    movement = Some((kind == Transfer::Push, from.id, amount));
                }
            }
        }
        let recipients = if changed {
            let Some(next) = old.checked_add(1) else {
                return Ok(vec![0, 1]);
            };
            if tx.execute(
                "UPDATE guild_storage SET stage=?2,gold=?3,revision=?4 WHERE guild_id=?1 AND revision=?5 AND stage=?6",
                params![guild,cargo.snapshot.stage,cargo.snapshot.gold,next,old,stage],
            )? != 1 {return Ok(vec![0,23])}
            cargo.snapshot.revision = next;
            if let Some((deposit, item, amount)) = movement {
                tx.execute(
                    "INSERT INTO guild_storage_log(guild_id,revision,recorded_at,character_id,name,deposit,item_id,amount)
                    VALUES(?1,?2,UNIX_TIMESTAMP(),?3,?4,?5,?6,?7)",
                    params![guild,next,id,row.character.name,deposit,item,amount],
                )?;
            }
            Some(Roster::load(store, guild)?)
        } else {
            None
        };
        let snapshot = cargo.frame(&tx, page)?;
        tx.commit()?;
        if let Some(roster) = recipients {
            if matches!(action, Action::Upgrade(_)) {
                store.publish_guild_data(&roster, id, Some(id), false, None, false)?;
            }
            let shared = Arc::new(snapshot.clone());
            for (member, grade, out) in roster.online() {
                if member != id && matches!(grade, 1..=3) {
                    out.enqueue(shared.clone(), false);
                }
            }
        }
        frames.push(snapshot);
        self.install_updates(store, &frames)?;
        updates.extend(frames);
        Ok(vec![1])
    }
}
