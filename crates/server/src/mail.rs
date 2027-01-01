//! 邮件归属、附件与原库存实例共用角色事务。
use crate::{
    Session, Store,
    avatar::{changed, now},
    item_attr::locked,
    player_store::inventory_item,
};
use anyhow::{Context, Result};
use dnf_game::inventory::{destination, transferable};
use dnf_protocol::{Frame, inventory::Item, mail::*};
use crate::db::{Connection, OptionalExtension, params};

/// 首次入城只统计有效的未读信件和未领取附件，排除过期的商城礼物。
pub(super) fn pending(db: &Connection, id: i64) -> Result<i64> {
    let time = now()?;
    Ok(db
        .prepare_cached(
            "SELECT COUNT(*) FROM character_mail m
        LEFT JOIN cash_gifts g ON g.mail_id=m.id
        LEFT JOIN auction_mail a ON a.mail_id=m.id
        WHERE m.character_id=?1 AND m.created_at>?2 AND m.kept=0 AND
        ((m.is_read=0 AND m.body<>'') OR (m.claimed=0 AND (m.gold<>0 OR (m.item_id<>0 AND (a.expires_at IS NULL OR a.expires_at>?3)))
        AND (g.expires_at IS NULL OR g.expires_at=0 OR g.expires_at>?3)))",
        )?
        .query_row(params![id, time - i64::from(RETENTION), time], |row| {
            row.get(0)
        })?)
}

/// 4342E7 的通知和开箱命令使用相同编号，包方向和正文不同。
pub(super) fn notice(count: i64) -> Frame {
    crate::town_presence::notification(
        MAILBOX_UNLOADED,
        (count.min(i64::from(i16::MAX)) as i16)
            .to_le_bytes()
            .to_vec(),
    )
}

/// 只取成功提交的投递事件。离线角色仍在入城时读未领信件。
pub(super) fn deliver_notices(store: &Store) {
    for (id, count) in store.database.take_mail() {
        store.notify_character(id,&notice(count));
    }
}

/// 翻牌、损毁和玩家发送在各自的扣款事务内创建同一格式的记录。
pub(super) fn post(
    tx: &Connection,
    id: i64,
    sender: &str,
    text: &str,
    gold: u32,
    i: &Item,
) -> Result<()> {
    post_until(tx, id, sender, text, gold, i, 0)
}

/// 托管退件保持原有期限，投递事件交由提交后的通知 99 消费。
pub(super) fn post_until(
    tx: &Connection,
    id: i64,
    sender: &str,
    text: &str,
    gold: u32,
    i: &Item,
    expires_at: i64,
) -> Result<()> {
    insert(tx, id, sender, text, gold, i, expires_at)?;
    tx.posted(id);
    Ok(())
}

/// 普通投递和拍卖结算共用邮件记录。调用方按来源选择通知 99 或 181。
pub(super) fn insert(
    tx: &Connection,
    id: i64,
    sender: &str,
    text: &str,
    gold: u32,
    i: &Item,
    expires_at: i64,
) -> Result<()> {
    tx.execute("INSERT INTO character_mail(character_id,sender,body,gold,item_id,additional,attribute,durability,sealed,enchant,enhance_type,enhance_value,avatar_sockets)
 VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",params![id,sender,text,gold,i.id,i.additional,i.attribute,i.durability,i.sealed,i.enchant,i.enhance_type,i.enhance_value,i.avatar_sockets])?;
    if expires_at > 0 {
        tx.execute(
            "INSERT INTO auction_mail(mail_id,expires_at) VALUES(LAST_INSERT_ID(),?1)",
            [expires_at],
        )?;
    }
    Ok(())
}
/// 附件已提取时仅返回保留的正文和信件状态。
fn list(
    tx: &Connection,
    id: i64,
    key: Option<u32>,
    loaded: &std::collections::BTreeSet<u32>,
) -> Result<(Vec<Mail>, u16)> {
    let time = now()?;
    tx.execute(
        "DELETE FROM character_mail WHERE character_id=?1 AND created_at<=?2",
        params![id, time - i64::from(RETENTION)],
    )?;
    // 到期的拍卖附件及商店退件不能再提取。保留退押金、信件状态及正文。
    tx.execute(
        "UPDATE character_mail SET item_id=0,avatar_sockets=?3 WHERE character_id=?1 AND claimed=0
        AND item_id<>0 AND id IN (SELECT mail_id FROM auction_mail WHERE expires_at<=?2)",
        params![id, time, Vec::<u8>::new()],
    )?;
    // 商城期限从购买日开始。已过期的附件不再可领，正文仍可阅读和删除。
    tx.execute(
        "UPDATE character_mail SET claimed=1 WHERE character_id=?1 AND claimed=0
        AND id IN (SELECT mail_id FROM cash_gifts WHERE expires_at>0 AND expires_at<=?2)",
        params![id, time],
    )?;
    let mut stmt=tx.prepare("SELECT 0,0,item_id,additional,attribute,durability,sealed,enchant,enhance_type,enhance_value,avatar_sockets,
 id,sender,body,gold,claimed,is_read,kept,created_at,coalesce(a.expires_at,0)
 FROM character_mail m LEFT JOIN auction_mail a ON a.mail_id=m.id
 WHERE character_id=?1 AND (?2 IS NULL OR id=?2) AND (body<>'' OR (claimed=0 AND (gold<>0 OR item_id<>0))) ORDER BY id")?;
    let mut result = vec![];
    let mut left = 0u16;
    let mut rows = stmt.query(params![id, key])?;
    while let Some(row) = rows.next()? {
        let n = row.get(11)?;
        if key.is_none() && loaded.contains(&n) {
            continue;
        }
        if result.len() >= PAGE_SIZE {
            left = left.saturating_add(1);
            continue;
        }
        let claimed = row.get::<_, bool>(15)?;
        let created = row.get::<_, u32>(18)?;
        result.push(Mail {
            id: n,
            sender: row.get(12)?,
            text: row.get(13)?,
            gold: if claimed { 0 } else { row.get(14)? },
            item: if claimed {
                Item::default()
            } else {
                let mut item = inventory_item(row)?;
                let expires: i64 = row.get(19)?;
                // 装扮附加值为剩余秒数。其他物品保留原始堆叠数或品级。
                if expires > 0 && item.avatar_sockets.len() == 30 {
                    item.additional = crate::avatar::remaining_seconds(expires, time);
                }
                item
            },
            state: if row.get(17)? {
                3
            } else if row.get(16)? {
                2
            } else {
                1
            },
            time: created,
            seconds: (i64::from(created) + i64::from(RETENTION) - time).clamp(1, RETENTION.into())
                as u32,
        });
    }
    Ok((result, left))
}
impl Session {
    /// 命令 97、98、99、144 共用城镇租约。所有预览通知在事务提交之后才可对外发送。
    pub(super) fn mail(
        &mut self,
        store: &mut Store,
        req: Request,
        before: &mut Vec<Frame>,
    ) -> Result<Vec<u8>> {
        let denied = vec![0, 17];
        let (Some(id), Some(data)) = (self.item_owner(store), &self.loading_data) else {
            return Ok(denied);
        };
        let tx = store.database.unchecked_transaction()?;
        let Some(currency) = data.inventory.item(0, 0) else {
            return Ok(denied);
        };
        let balance = currency.additional;
        let mut gold = balance;
        let mut reply = vec![1];
        let mut updates = vec![];
        match req {
            Request::Open => {
                let (rows, left) = list(&tx, id, None, &self.loaded_mail)?;
                let body = Mail::page(&rows, left)?;
                tx.commit()?;
                self.loaded_mail.extend(rows.iter().map(|m| m.id));
                before.push(Frame {
                    kind: 0,
                    opcode: MAILBOX_LIST,
                    body,
                });
                reply.extend(left.to_le_bytes());
                return Ok(reply);
            }
            Request::Send(d) if d.guild_id != 0 => {
                // 9FF862..9FF886 验证本人的公会编号和职级，不能依赖客户端此前的名册或选择。
                let guild = i64::from(d.guild_id);
                if !matches!(crate::guild::membership(&tx, id)?, Some((member, 1 | 2)) if member == guild)
                {
                    return Ok(denied);
                }
                let Some(after) = balance.checked_sub(d.fee(store.guild_rules.mail)) else {
                    return Ok(vec![0, 10]);
                };
                // 同一事务内按角色发给除本人外的全部成员，包含新进成员和离线角色。
                let recipients = tx.prepare(
                    "SELECT character_id FROM guild_members WHERE guild_id=?1 AND character_id<>?2 ORDER BY character_id",
                )?.query_map(params![guild,id], |r| r.get::<_, i64>(0))?
                    .collect::<crate::db::Result<Vec<_>>>()?;
                if recipients.is_empty() {
                    return Ok(vec![0, 19]);
                }
                let sender = &self.selected.as_ref().context("guild mail sender")?.character.name;
                for target in recipients {
                    post(&tx, target, sender, &d.text, 0, &Item::default())?;
                }
                gold = after;
            }
            Request::Send(d) => {
                let Some(target) = tx
                    .query_row(
                        "SELECT character_id FROM characters WHERE name=?1",
                        [&d.to],
                        |r| r.get::<_, i64>(0),
                    )
                    .optional()?
                else {
                    return Ok(vec![0, 19]);
                };
                if target == id {
                    return Ok(vec![0, 7]);
                }
                let Some(after) = balance.checked_sub(d.gold + d.fee(store.guild_rules.mail)) else {
                    return Ok(vec![0, 10]);
                };
                gold = after;
                let mut item = Item::default();
                if d.item != 0 {
                    let Some(source) = data.inventory.item(d.space, d.slot) else {
                        return Ok(denied);
                    };
                    if source.id != d.item {
                        return Ok(vec![0, 23]);
                    }
                    let Some((sent, row)) = store.take_transfer(&tx, id, d.space, source, d.count)? else {
                        return Ok(vec![0, 23]);
                    };
                    item = sent;
                    updates.push(changed(d.space, vec![row])?);
                }
                post(
                    &tx,
                    target,
                    &self
                        .selected
                        .as_ref()
                        .context("mail sender")?
                        .character
                        .name,
                    &d.text,
                    d.gold,
                    &item,
                )?;
            }
            Request::Extract(key) => {
                let Some(m) = list(&tx, id, Some(key), &self.loaded_mail)?
                    .0
                    .pop()
                    .filter(Mail::attached)
                else {
                    return Ok(denied);
                };
                let Some(total) = balance
                    .checked_add(m.gold)
                    .filter(|&n| n <= i32::MAX as u32)
                else {
                    return Ok(vec![0, 4]);
                };
                gold = total;
                let i = m.item;
                let gift_end = tx
                    .query_row(
                        "SELECT expires_at FROM cash_gifts WHERE mail_id=?1",
                        [key],
                        |r| r.get::<_, i64>(0),
                    )
                    .optional()?;
                if let Some(end) = gift_end {
                    let row = self.selected.as_ref().context("missing recipient")?;
                    let Some(notice) = store.receive_gift(&tx, row, &i, end)? else {
                        return Ok(vec![0, 4]);
                    };
                    updates.push(notice);
                } else if i.id != 0 {
                    let mut preview = data.inventory.clone();
                    let expires = tx.query_row("SELECT expires_at FROM auction_mail WHERE mail_id=?1",
                        [key], |r| r.get::<_, i64>(0)).optional()?.unwrap_or(0);
                    let Some((space, rows)) = store.receive_transfer_until(&tx, id, &i, &mut preview, expires)? else {
                        return Ok(vec![0, 4]);
                    };
                    updates.push(changed(space, rows)?);
                }
                if tx.execute("UPDATE character_mail SET claimed=1 WHERE character_id=?1 AND id=?2 AND claimed=0",params![id,key])?!=1{return Ok(denied)}
                reply.extend(key.to_le_bytes());
            }
            Request::Change(key, action) => {
                let Some(m) = list(&tx, id, Some(key), &self.loaded_mail)?.0.pop() else {
                    return Ok(denied);
                };
                if action != 2 && m.attached() {
                    return Ok(denied);
                }
                let sql = match action {
                    0 => "DELETE FROM character_mail WHERE character_id=?1 AND id=?2",
                    2 => "UPDATE character_mail SET is_read=1 WHERE character_id=?1 AND id=?2",
                    _ => {
                        "UPDATE character_mail SET is_read=1,kept=1 WHERE character_id=?1 AND id=?2"
                    }
                };
                tx.execute(sql, params![id, key])?;
                reply.extend(key.to_le_bytes());
                reply.extend(action.to_le_bytes());
            }
        }
        if gold != balance {
            if tx.execute(
                "UPDATE character_progress SET gold=?2 WHERE character_id=?1 AND gold=?3",
                params![id, gold, balance],
            )? != 1
            {
                return Ok(vec![0, 10]);
            }
            updates.push(changed(
                0,
                vec![Item {
                    additional: gold,
                    ..currency.clone()
                }],
            )?);
        }
        let mut preview = data.clone();
        for u in &updates {
            preview.receive(u.opcode, &u.body)?;
        }
        tx.commit()?;
        self.install_grant(store, id, &updates)?;
        before.extend(updates);
        Ok(reply)
    }
}

impl Store {
    /// 交易、上架和邮件共用扣减。事务中复读整行，排除锁、已孵化宠物、外观覆盖和不能随附件保存的期限。
    /// 返回转移的实例和发送方原格变化，调用方在任一操作失败时回滚整个事务。
    pub(super) fn take_transfer(
        &self,
        tx: &crate::db::Transaction<'_>,
        id: i64,
        space: u8,
        source: &Item,
        amount: u32,
    ) -> Result<Option<(Item, Item)>> {
        Ok(self.take_transfer_with_deadline(tx, id, space, source, amount, false)?
            .map(|(item, change, _)| (item, change)))
    }

    /// 拍卖行能保存非装扮物品的原始截止时间，普通邮件不接受限时实例。
    pub(super) fn take_transfer_with_deadline(
        &self,
        tx: &crate::db::Transaction<'_>,
        id: i64,
        space: u8,
        source: &Item,
        amount: u32,
        allow_timed: bool,
    ) -> Result<Option<(Item, Item, i64)>> {
        self.take_transfer_instance(tx, id, space, source, amount, allow_timed && space != 1)
    }

    /// 直接交易及个人商店保留绝对期限，包含装扮的剩余秒数。
    pub(super) fn take_exchange_transfer(
        &self,
        tx: &crate::db::Transaction<'_>,
        id: i64,
        space: u8,
        source: &Item,
        amount: u32,
    ) -> Result<Option<(Item, Item, i64)>> {
        self.take_transfer_instance(tx, id, space, source, amount, true)
    }

    /// 同一个扣减入口在事务中核实实例。是否允许携带期限由接收方能否保留原值决定。
    fn take_transfer_instance(
        &self,
        tx: &crate::db::Transaction<'_>,
        id: i64,
        space: u8,
        source: &Item,
        amount: u32,
        allow_timed: bool,
    ) -> Result<Option<(Item, Item, i64)>> {
        let Ok(dst) = destination(&self.equipment, &self.archive, source.id) else {
            return Ok(None);
        };
        let slot = source.slot;
        if !dst.accepts(space, slot)
            || (space == 0 && dst.slots.start == 105)
            || (space == 1 && source.avatar_sockets.len() != 30)
            || amount == 0
            || (if dst.stackable {
                source.additional < amount
            } else {
                amount != 1
            })
            || !transferable(&self.equipment.item_info(&self.archive, source.id)?, source)
            || locked(tx, id, space, slot)?
        {
            return Ok(None);
        }
        let Some((mut old, acquired, expires)) = tx.query_row_for_update(
            "SELECT space,slot,item_id,additional,attribute,durability,sealed,enchant,enhance_type,enhance_value,avatar_sockets,acquired_at,expires_at
            FROM character_items WHERE character_id=?1 AND space=?2 AND slot=?3 AND look=0 AND creature_uid=0",
            params![id,space,slot], |row| Ok((inventory_item(row)?, row.get(11)?, row.get(12)?))).optional()?
        else { return Ok(None) };
        let expires = self.grant_deadline(source.id, acquired, expires)?;
        // 选角快照用剩余秒数覆盖装扮的 additional。永久装扮固定为零，
        // 删除时仍须比对旧存档原始字段，不允许把未过期的限时装扮转成永久。
        let stored_additional = old.additional;
        if space == 1 {
            if (source.additional == 0) != (expires == 0) {
                return Ok(None);
            }
            old.additional = source.additional;
        }
        let time = now()?;
        if old != *source || (expires != 0 && (!allow_timed || expires <= time)) {
            return Ok(None);
        }
        let mut item = source.clone();
        if dst.stackable {
            item.additional = amount;
        } else if space == 1 && expires != 0 {
            item.additional = crate::avatar::remaining_seconds(expires, time);
        }
        let (n, change) = if dst.stackable && source.additional > amount {
            let left = source.additional - amount;
            (tx.execute("UPDATE character_items SET additional=?4 WHERE character_id=?1 AND space=?2 AND slot=?3 AND item_id=?5 AND additional=?6",
                params![id,space,slot,left,source.id,source.additional])?, Item { additional:left, ..source.clone() })
        } else {
            (tx.execute("DELETE FROM character_items WHERE character_id=?1 AND space=?2 AND slot=?3 AND item_id=?4 AND additional=?5",
                params![id,space,slot,source.id,stored_additional])?, Item { slot, id:u32::MAX, ..Default::default() })
        };
        Ok((n == 1).then_some((item, change, expires)))
    }

    /// 按原实例规划转入。锁定格不补堆，多件连续交付必须共用同一份暂存背包，避免重复选空格。
    /// 放不下时未执行写入。写入与计划不一致时交由外层事务回滚，不能再按满栏退信。
    pub(super) fn receive_transfer_until(
        &self,
        tx: &crate::db::Transaction<'_>,
        id: i64,
        item: &Item,
        inventory: &mut dnf_protocol::inventory::CNRDInventory,
        expires: i64,
    ) -> Result<Option<(u8, Vec<Item>)>> {
        self.receive_transfer_at(tx, id, item, inventory, expires, None)
    }

    /// 玩家间交付可由调用方指定一个目标槽。锁、数量上限、堆叠属性和期限仍由同一笔事务复核。
    pub(crate) fn receive_transfer_at(
        &self,
        tx: &crate::db::Transaction<'_>,
        id: i64,
        item: &Item,
        inventory: &mut dnf_protocol::inventory::CNRDInventory,
        expires: i64,
        target: Option<dnf_protocol::avatar::Cell>,
    ) -> Result<Option<(u8, Vec<Item>)>> {
        let time = now()?;
        if expires != 0 && expires <= time {
            return Ok(None);
        }
        let dst = destination(&self.equipment, &self.archive, item.id)?;
        let mut avatar;
        let item = if dst.space == 1 && expires > 0 {
            avatar = item.clone();
            avatar.additional = crate::avatar::remaining_seconds(expires, time);
            &avatar
        } else {
            item
        };
        let bag = inventory.spaces.entry(dst.space).or_default();
        let amount = if dst.stackable { item.additional } else { 1 };
        let can_merge = |slot| -> Result<bool> {
            Ok(!locked(tx, id, dst.space, slot)? && tx.prepare_cached(
                "SELECT 1 FROM character_items WHERE character_id=?1 AND space=?2 AND slot=?3 AND expires_at=?4 AND look=0 AND creature_uid=0"
            )?.exists(params![id,dst.space,slot,expires])?)
        };
        let plan = if let Some(cell) = target {
            if amount > dst.remaining_capacity(item.id, bag.values())
                || (bag.contains_key(&cell.slot) && !can_merge(cell.slot)?) {
                return Ok(None);
            }
            // 指定格模式只允许写一个位置，不能把溢出数量隐式转移到别的槽。
            dst.cargo_plan(item, amount, cell, bag, true)?
        } else {
            dnf_game::inventory::try_plan_with_merge(&dst, item, amount, bag, can_merge)?
        };
        let Some(plan) = plan else {
            return Ok(None);
        };
        for i in &plan {
            let n = if let Some(old) = bag.get(&i.slot) {
                tx.execute("UPDATE character_items SET additional=?1 WHERE character_id=?2 AND space=?3 AND slot=?4 AND item_id=?5 AND additional=?6 AND expires_at=?7",
                    params![i.additional,id,dst.space,i.slot,i.id,old.additional,expires])?
            } else {
                tx.execute("INSERT INTO character_items(character_id,space,slot,item_id,additional,attribute,durability,sealed,enchant,enhance_type,enhance_value,avatar_sockets,acquired_at,expires_at)
                    VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,UNIX_TIMESTAMP(),?13)",
                    params![id,dst.space,i.slot,i.id,i.additional,i.attribute,i.durability,i.sealed,i.enchant,i.enhance_type,i.enhance_value,i.avatar_sockets,expires])?
            };
            anyhow::ensure!(n == 1, "转入物品时目标格已改变");
            bag.insert(i.slot, i.clone());
        }
        Ok(Some((dst.space, plan)))
    }
}
