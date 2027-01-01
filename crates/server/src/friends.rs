//! CharacterStore.Social 和 ServerSession.FriendsAndBlacklist 的单向角色好友及跨频道状态。
use crate::{
    Frame, Session, Shared, Store, blacklist,
    db::{Connection, OptionalExtension, params},
    town_presence::Outbox,
    world::World,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::{
    blacklist::{DELETE_TO_BLACKLIST, REGISTER_TO_BLACKLIST, REQUEST_BLACKLIST},
    friends::*,
    name_bytes, put_string,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(super) struct Watches {
    friends: BTreeMap<i64, Vec<i64>>,
    watching: BTreeMap<i64, BTreeSet<i64>>,
}

impl Watches {
    /// 按在线角色反查需要更新的连接，离线时不扫描全服，也不保留旧角色的队列。
    fn replace(&mut self, owner: i64, ids: Vec<i64>) {
        if self.friends.get(&owner) == Some(&ids) {
            return;
        }
        if let Some(previous) = self.friends.remove(&owner) {
            for id in previous {
                if let Some(owners) = self.watching.get_mut(&id) {
                    owners.remove(&owner);
                    if owners.is_empty() {
                        self.watching.remove(&id);
                    }
                }
            }
        }
        if !ids.is_empty() {
            for &id in &ids {
                self.watching.entry(id).or_default().insert(owner);
            }
            self.friends.insert(owner, ids);
        }
    }
}

impl World {
    /// WatchFriends 和注销共用替换逻辑，进入副本、换区不清理关注关系。
    fn watch_friends(&self, owner: i64, entries: &[Entry]) {
        self.friend_watches.lock().unwrap().replace(
            owner,
            entries.iter().map(|e| i64::from(e.character_id)).collect(),
        );
    }

    /// MarkFriendsChangedLocked 将连续变化合并到每个接收方的下一次同步，锁内不查询角色库。
    pub(super) fn mark_friends_changed(&self, character: i64) {
        let owners = self
            .friend_watches
            .lock()
            .unwrap()
            .watching
            .get(&character)
            .cloned();
        if let Some(owners) = owners {
            for owner in owners {
                if let Some((_, _, out)) = self.social_recipient(owner) {
                    out.mark_friends_changed();
                }
            }
        }
    }

    /// 离线角色不再接收通知，其他仍然关注它的连接收到离线状态。
    pub(super) fn unwatch_friends(&self, character: i64) {
        self.watch_friends(character, &[]);
        self.mark_friends_changed(character);
    }
}

/// 跨频道以角色号查注册目录。副本和房间保留租约，离线频道为 0xFF。
fn presence(world: &World, entry: &mut Entry) {
    let route = world.social_recipient(i64::from(entry.character_id));
    entry.online = route.is_some();
    entry.channel = route.map_or(OFFLINE, |(_, channel, _)| channel);
}

/// 原版将转职和觉醒打包。本项目存档的 grow_type 已是 USERINFO0 使用的组合字节。
fn entry(r: &crate::db::Row) -> Result<Entry> {
    let entry = Entry {
        character_id: r.get(0)?,
        name: r.get(1)?,
        level: r.get(2)?,
        job: r.get(3)?,
        grow: r.get(4)?,
        channel: OFFLINE,
        online: false,
        blocks_owner: r.get(5)?,
    };
    ensure!(entry.character_id > 0, "invalid friend id");
    name_bytes(&entry.name)?;
    Ok(entry)
}

/// ListFriends 的黑名单方向是对方账号是否屏蔽列表所有者，不是双方任一方向。
fn list(db: &Connection, world: &World, owner: i64) -> Result<Vec<Entry>> {
    let mut entries = db.prepare(
        "SELECT c.character_id,c.name,c.level,c.job,c.grow_type,
            EXISTS(SELECT 1 FROM account_blacklist b WHERE b.account_id=c.account_id AND b.target_character=?1)
         FROM character_friends f JOIN characters c ON c.character_id=f.friend_id
         WHERE f.character_id=?1 ORDER BY c.character_id"
    )?.query_map([owner], entry)?.collect::<Result<Vec<_>>>()?;
    ensure!(entries.len() <= LIMIT, "friend list exceeds limit");
    world.watch_friends(owner, &entries);
    for friend in &mut entries {
        presence(world, friend);
    }
    Ok(entries)
}

/// 按 CharacterStore.ChangeFriend 的顺序判定目标、GM、重复和容量。加入与解除账号黑名单同事务。
fn change(
    tx: &Connection,
    account: i64,
    owner: i64,
    name: &str,
    remove: bool,
) -> Result<std::result::Result<Entry, u8>> {
    let Some((candidate, forbidden, exists, count)) = tx.query_row(
        "SELECT t.character_id,t.name,t.level,t.job,t.grow_type,
            EXISTS(SELECT 1 FROM account_blacklist b WHERE b.account_id=t.account_id AND b.target_character=?2),
            (a.gm_enabled<>0 AND o.gm_enabled=0),
            EXISTS(SELECT 1 FROM character_friends WHERE character_id=?2 AND friend_id=t.character_id),
            (SELECT count(*) FROM character_friends WHERE character_id=?2)
         FROM characters t JOIN accounts a ON a.account_id=t.account_id
         JOIN characters c ON c.character_id=?2 AND c.account_id=?3
         JOIN accounts o ON o.account_id=c.account_id WHERE t.name=?1 AND t.character_id BETWEEN 1 AND 4294967295",
        params![name, owner, account],
        |r| Ok((entry(r)?, r.get::<_,bool>(6)?, r.get::<_,bool>(7)?, r.get::<_,usize>(8)?))
    ).optional()? else {return Ok(Err(1))};
    let id = i64::from(candidate.character_id);
    if id == owner {
        return Ok(Err(1));
    }
    if !remove && forbidden {
        return Ok(Err(90));
    }
    if remove && !exists {
        return Ok(Err(21));
    }
    if !remove && exists {
        return Ok(Err(18));
    }
    if !remove && count >= LIMIT {
        return Ok(Err(4));
    }
    let sql = if remove {
        "DELETE FROM character_friends WHERE character_id=?1 AND friend_id=?2"
    } else {
        "INSERT INTO character_friends(character_id,friend_id) VALUES(?1,?2)"
    };
    ensure!(tx.execute(sql, [owner, id])? == 1, "friend row not changed");
    if !remove {
        blacklist::unblock(tx, account, id)?;
    }
    Ok(Ok(candidate))
}

/// Handle_FRIEND_CHANGE 与 Handle_BLACKLIST_CHANGE 均在成功应答前给同账号角色推送解除通知。
fn account_notice(
    store: &Store,
    members: Vec<i64>,
    owner: i64,
    notice: Option<Frame>,
    before: &mut Vec<Frame>,
) {
    for id in members {
        if let Some(ref frame) = notice
            && let Some((_, _, out)) = store.world.social_recipient(id)
        {
            if id == owner {
                before.push(frame.clone());
            } else {
                out.queue(frame);
            }
        }
        // Handle_BLACKLIST_CHANGE 只刷新关注本账号角色的人。拉黑后的 64 已撤掉本人条目，
        // 下次 syncFriends 再替换关注集合，避免无故重播其余所有好友的状态。
        store.world.mark_friends_changed(id);
    }
}

impl Session {
    /// 首次入城登记即时路由后读取整表，后续换区和副本返回不重播。
    pub(super) fn initial_friends(&self, store: &Store) -> Result<Frame> {
        let owner = self.selected.as_ref().context("未选角")?.id;
        list_frame(&list(&store.database, &store.world, owner)?)
    }

    /// TakeFriendsChanged 仅在上下线、好友变更或拉黑状态变化后查询，跨频道 SQL 不持有频道锁。
    pub(super) fn tick_friends(&self, shared: &Shared, out: &Outbox) -> Result<()> {
        if !out.take_friends_changed() || !self.town_announced {
            return Ok(());
        }
        let owner = self.selected.as_ref().context("未选角")?.id;
        let entries = list(&Connection::from_pool(shared.pool.clone()), &shared.world, owner)?;
        for entry in entries {
            out.queue(&entry.status_frame()?);
        }
        Ok(())
    }

    /// 同一账号的拉黑与添加互斥到联动通知入队为止。先释放连接池配额，再等待账号业务锁。
    pub(super) fn social(
        &self,
        store: &Store,
        f: &Frame,
        before: &mut Vec<Frame>,
    ) -> Result<Vec<u8>> {
        let invalid = match f.opcode {
            ADD_FRIEND | REMOVE_FRIEND => 1,
            REQUEST_BLACKLIST => 19,
            _ => 76,
        };
        let (Some(account), Some(row)) = (self.account, &self.selected) else {
            return Ok(vec![0, invalid]);
        };
        if !store.leases.contains(&row.id) {
            return Ok(vec![0, invalid]);
        }
        store.database.release();
        let key = store.world.accounts.key(account);
        let _guard = key
            .lock()
            .map_err(|_| anyhow::anyhow!("account poisoned"))?;
        if let Some(out) = &self.outbox {
            out.before_social_command(before)?;
        }
        if f.opcode == REQUEST_BLACKLIST {
            return if f.body.is_empty() {
                blacklist::list(&store.database, account)
            } else {
                Ok(vec![0, 19])
            };
        }
        let Ok(name) = request_name(&f.body) else {
            return Ok(vec![0, invalid]);
        };
        let tx = store
            .database
            .unchecked_transaction()?;
        tx.query_row_for_update(
            "SELECT account_id FROM accounts WHERE account_id=?1",
            [account],
            |_| Ok(()),
        )?;
        let mut name_reply = vec![1];
        put_string(&mut name_reply, &name_bytes(&name)?);
        let (reply, linked) = match f.opcode {
            ADD_FRIEND | REMOVE_FRIEND => {
                let mut target =
                    match change(&tx, account, row.id, &name, f.opcode == REMOVE_FRIEND)? {
                        Ok(entry) => entry,
                        Err(code) => return Ok(vec![0, code]),
                    };
                if f.opcode == ADD_FRIEND {
                    presence(&store.world, &mut target);
                    (target.add_body()?, Some(DELETE_TO_BLACKLIST))
                } else {
                    (name_reply.clone(), None)
                }
            }
            REGISTER_TO_BLACKLIST | DELETE_TO_BLACKLIST => {
                let remove = f.opcode == DELETE_TO_BLACKLIST;
                let error = blacklist::change(&tx, account, row.id, &name, remove)?;
                if error != 0 {
                    return Ok(vec![0, error]);
                }
                (name_reply.clone(), (!remove).then_some(REMOVE_FRIEND))
            }
            _ => anyhow::bail!("invalid social command"),
        };
        // 提交前读齐联动对象。事务之后不再做可能失败的查询，以免已入库却回复失败。
        let members = if f.opcode == REMOVE_FRIEND {
            Vec::new()
        } else {
            tx.prepare("SELECT character_id FROM characters WHERE account_id=?1")?
                .query_map([account], |r| r.get::<_, i64>(0))?
                .collect::<Result<Vec<_>>>()?
        };
        tx.commit()?;
        let notice = linked.map(|opcode| Frame {
            kind: 1,
            opcode,
            body: name_reply,
        });
        account_notice(store, members, row.id, notice, before);
        if self.town_announced
            && matches!(f.opcode, ADD_FRIEND | REMOVE_FRIEND)
            && let Some(out) = &self.outbox
        {
            out.mark_friends_changed();
        }
        Ok(reply)
    }
}
