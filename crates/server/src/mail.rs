//! 邮件归属、附件与原库存实例共用角色事务。
use crate::{
    Session, Store,
    avatar::{changed, now},
    item_attr::locked,
    player_store::inventory_item,
};
use anyhow::{Context, Result};
use dnf_game::inventory::{destination, transferable, try_plan};
use dnf_protocol::{Frame, inventory::Item, mail::*};
use rusqlite::{Connection, OptionalExtension, params};

/// 邮件保存原物品字段。品质种子为零的装备也可以有附件。
pub(super) fn schema(db: &Connection) -> Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS character_mail(
 id INTEGER PRIMARY KEY AUTOINCREMENT,character_id INTEGER NOT NULL REFERENCES characters(character_id) ON DELETE CASCADE,
 sender TEXT NOT NULL,body TEXT NOT NULL,gold INTEGER NOT NULL,
 item_id INTEGER NOT NULL,additional INTEGER NOT NULL,attribute INTEGER NOT NULL,durability INTEGER NOT NULL,
 sealed INTEGER NOT NULL,enchant INTEGER NOT NULL,enhance_type INTEGER NOT NULL,enhance_value INTEGER NOT NULL,
 avatar_sockets BLOB NOT NULL,created_at INTEGER NOT NULL DEFAULT(unixepoch()),
 claimed INTEGER NOT NULL DEFAULT 0,is_read INTEGER NOT NULL DEFAULT 0,kept INTEGER NOT NULL DEFAULT 0);
 CREATE INDEX IF NOT EXISTS mail_owner ON character_mail(character_id,id);
 CREATE TABLE IF NOT EXISTS account_cash_purchase_limits(
    account_id INTEGER NOT NULL REFERENCES accounts ON DELETE CASCADE,limit_group INTEGER NOT NULL,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,PRIMARY KEY(account_id,limit_group));
 CREATE TABLE IF NOT EXISTS cash_gifts(
    mail_id INTEGER PRIMARY KEY REFERENCES character_mail ON DELETE CASCADE,expires_at INTEGER NOT NULL);
 CREATE TEMP TABLE IF NOT EXISTS mail_delivery(character_id INTEGER PRIMARY KEY, amount INTEGER NOT NULL);
 CREATE TEMP TRIGGER IF NOT EXISTS enqueue_mail AFTER INSERT ON main.character_mail BEGIN
    INSERT INTO mail_delivery VALUES(new.character_id,1)
    ON CONFLICT(character_id) DO UPDATE SET amount=amount+1;
 END;")?;
    Ok(())
}
/// 首次入城只统计有效的未读信件和未领取附件，排除过期的商城礼物。
pub(super) fn pending(db: &Connection, id: i64) -> Result<i64> {
    let time = now()?;
    Ok(db
        .prepare_cached(
            "SELECT COUNT(*) FROM character_mail m
        LEFT JOIN cash_gifts g ON g.mail_id=m.id
        WHERE m.character_id=?1 AND m.created_at>?2 AND m.kept=0 AND
        ((m.is_read=0 AND m.body<>'') OR (m.claimed=0 AND (m.gold<>0 OR m.item_id<>0)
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

/// 临时表随投递事务回滚。同一次操作给一个角色的多封信只入队一次，离线角色在入城时查询。
pub(super) fn deliver_notices(store: &Store) -> Result<()> {
    let mut statement = store
        .database
        .prepare_cached("DELETE FROM mail_delivery RETURNING character_id,amount")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        if let Some((actor, _)) = store.parties.connected_character(row.get(0)?) {
            store.parties.whisper(actor, &notice(row.get(1)?));
        }
    }
    Ok(())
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
    tx.execute("INSERT INTO character_mail(character_id,sender,body,gold,item_id,additional,attribute,durability,sealed,enchant,enhance_type,enhance_value,avatar_sockets)
 VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",params![id,sender,text,gold,i.id,i.additional,i.attribute,i.durability,i.sealed,i.enchant,i.enhance_type,i.enhance_value,i.avatar_sockets])?;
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
    // 商城期限从购买日开始。已过期的附件不再可领，正文仍可阅读和删除。
    tx.execute(
        "UPDATE character_mail SET claimed=1 WHERE character_id=?1 AND claimed=0
        AND id IN (SELECT mail_id FROM cash_gifts WHERE expires_at>0 AND expires_at<=?2)",
        params![id, time],
    )?;
    let mut stmt=tx.prepare("SELECT 0,0,item_id,additional,attribute,durability,sealed,enchant,enhance_type,enhance_value,avatar_sockets,
 id,sender,body,gold,claimed,is_read,kept,created_at FROM character_mail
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
                inventory_item(row)?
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
        f: &Frame,
        before: &mut Vec<Frame>,
    ) -> Result<Vec<u8>> {
        let denied = vec![0, 17];
        let (Some(id), Some(data), Ok(req)) = (
            self.item_owner(store),
            &self.loading_data,
            Request::parse(f.opcode, &f.body),
        ) else {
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
                let Some(after) = balance.checked_sub(d.gold + d.fee()) else {
                    return Ok(vec![0, 10]);
                };
                gold = after;
                let mut item = Item::default();
                if d.item != 0 {
                    let Some(source) = data.inventory.item(d.space, d.slot) else {
                        return Ok(denied);
                    };
                    if source.id != d.item || locked(&tx, id, d.space, d.slot)? {
                        return Ok(vec![0, 23]);
                    }
                    let Ok(dst) = destination(&store.equipment, &store.archive, d.item) else {
                        return Ok(vec![0, 23]);
                    };
                    let fields = store.equipment.item_info(&store.archive, d.item)?;
                    if !dst.accepts(d.space, d.slot)
                        || !transferable(&fields, source)
                        || (d.space == 0 && dst.slots.start == 105)
                        || if dst.stackable {
                            source.additional < d.count
                        } else {
                            d.count != 1
                        }
                    {
                        return Ok(vec![0, 23]);
                    }
                    let old=tx.query_row("SELECT space,slot,item_id,additional,attribute,durability,sealed,enchant,enhance_type,enhance_value,avatar_sockets FROM character_items WHERE character_id=?1 AND space=?2 AND slot=?3 AND expires_at=0 AND look=0",params![id,d.space,d.slot],inventory_item).optional()?;
                    if old.as_ref() != Some(source)
                        || d.space == 1
                            && (source.additional != 0 || source.avatar_sockets.len() != 30)
                    {
                        return Ok(vec![0, 23]);
                    }
                    item = source.clone();
                    if dst.stackable {
                        item.additional = d.count
                    }
                    let row = if dst.stackable && source.additional > d.count {
                        let n = source.additional - d.count;
                        tx.execute("UPDATE character_items SET additional=?4 WHERE character_id=?1 AND space=?2 AND slot=?3",params![id,d.space,d.slot,n])?;
                        Item {
                            additional: n,
                            ..source.clone()
                        }
                    } else {
                        tx.execute("DELETE FROM character_items WHERE character_id=?1 AND space=?2 AND slot=?3",params![id,d.space,d.slot])?;
                        Item {
                            slot: d.slot,
                            id: u32::MAX,
                            ..Default::default()
                        }
                    };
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
                    let dst = destination(&store.equipment, &store.archive, i.id)?;
                    let mut bag = data
                        .inventory
                        .spaces
                        .get(&dst.space)
                        .cloned()
                        .unwrap_or_default();
                    let plan = if dst.stackable {
                        store.deliver(&tx, id, i.id, i.additional, &mut bag)?
                    } else if let Some(plan) = try_plan(&dst, &i, 1, &bag)? {
                        let slot = plan[0].slot;
                        if tx.execute("INSERT OR IGNORE INTO character_items(character_id,space,slot,item_id,additional,attribute,durability,sealed,enchant,enhance_type,enhance_value,avatar_sockets,acquired_at)
 VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,unixepoch())",params![id,dst.space,slot,i.id,i.additional,i.attribute,i.durability,i.sealed,i.enchant,i.enhance_type,i.enhance_value,i.avatar_sockets])?!=1{return Ok(denied)}
                        Some(plan)
                    } else {
                        None
                    };
                    let Some(rows) = plan else {
                        return Ok(vec![0, 4]);
                    };
                    updates.push(changed(dst.space, rows)?);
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
