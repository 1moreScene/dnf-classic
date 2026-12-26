//! Citris60 账号契约。续期、技能快照、越级消费和到期返还与来源物品共用事务。
use crate::{Frame, Session, Shared, Store, Stored, avatar, wire};
use anyhow::{Context, Result, ensure};
use dnf_pvf::equipment::{EXPERT, LETHE, MONARCH};
use crate::db::{Connection, OptionalExtension, Transaction, params};
use std::collections::BTreeMap;

/// 技能等级的实际花费独立保存，洗点时连同技能槽备份，避免按新价格计算退款。
pub(super) fn schema(db: &Connection) -> Result<()> {
    db.execute_batch("
    CREATE TABLE IF NOT EXISTS character_premium_skills(
        character_id INTEGER NOT NULL,skill_id INTEGER NOT NULL,skill_level INTEGER NOT NULL,
        required_level INTEGER NOT NULL,sp_cost INTEGER NOT NULL,PRIMARY KEY(character_id,skill_id,skill_level),
        FOREIGN KEY(character_id,skill_id) REFERENCES character_skills(character_id,skill_id) ON DELETE CASCADE);
    CREATE TABLE IF NOT EXISTS character_lethe(
        character_id INTEGER PRIMARY KEY REFERENCES characters ON DELETE CASCADE,
        job INTEGER NOT NULL,grow_type INTEGER NOT NULL,level INTEGER NOT NULL,sp INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS lethe_skills(
        character_id INTEGER REFERENCES character_lethe ON DELETE CASCADE,
        skill_id INTEGER,level INTEGER,slot_index INTEGER,PRIMARY KEY(character_id,skill_id));
    CREATE TABLE IF NOT EXISTS lethe_costs(
        character_id INTEGER REFERENCES character_lethe ON DELETE CASCADE,
        skill_id INTEGER,skill_level INTEGER,required_level INTEGER,sp_cost INTEGER,
        PRIMARY KEY(character_id,skill_id,skill_level));
    CREATE TABLE IF NOT EXISTS character_pending_returns(
        character_id INTEGER REFERENCES characters ON DELETE CASCADE,
        item_id INTEGER,additional INTEGER,attribute INTEGER,durability INTEGER,sealed INTEGER,
        enchant INTEGER,enhance_type INTEGER,enhance_value INTEGER,avatar_sockets BLOB,look INTEGER,
        acquired_at INTEGER,expires_at INTEGER,unlock_at INTEGER);")?;
    if !db.prepare("SELECT 1 FROM pragma_table_info('character_lethe') WHERE name='permanent_sp'")?.exists([])? {
        db.execute_batch("ALTER TABLE character_lethe ADD COLUMN permanent_sp INTEGER NOT NULL DEFAULT 0;")?;
    }
    Ok(())
}

/// 在线资格使用数据库的绝对截止时间，客户端剩余秒数不能作为授权依据。
pub(super) fn active(db: &Connection, id: i64, kind: u8) -> Result<bool> {
    Ok(db
        .prepare_cached(
            "SELECT 1 FROM account_premiums JOIN characters USING(account_id)
        WHERE character_id=?1 AND service_id=?2 AND expires_at>unixepoch()",
        )?
        .exists(params![id, kind])?)
}

/// 仅取三种契约，黑钻仍由疲劳值流程换算服务号。
pub(super) fn deadlines(db: &Connection, id: i64) -> Result<BTreeMap<u8, i64>> {
    Ok(db
        .prepare_cached(
            "SELECT service_id,expires_at FROM account_premiums JOIN characters USING(account_id)
        WHERE character_id=?1 AND service_id IN (22,27,33) AND expires_at>unixepoch()",
        )?
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<crate::db::Result<_>>()?)
}

/// 430AD5 对应 PREMIUM 子类型二，零秒关闭对应服务。
fn notice(kind: u8, seconds: u32) -> Frame {
    let mut body = vec![2, 0, kind];
    body.extend(seconds.to_le_bytes());
    Frame {
        kind: 0,
        opcode: wire::inventory::PREMIUM,
        body,
    }
}

/// 430A1A 遗忘之契约开始和到期通知。
pub(super) fn lethe_notice(event: u8) -> Frame {
    Frame {
        kind: 0,
        opcode: wire::skill::LETHE_NOTICE,
        body: vec![event],
    }
}

/// 购买者和首次使用的其他角色各自只保存一次，续期和重复重置不得覆盖。
fn snapshot(tx: &Transaction, id: i64) -> Result<bool> {
    if tx.execute(
        "INSERT OR IGNORE INTO character_lethe(character_id,job,grow_type,level,sp,permanent_sp)
        SELECT character_id,job,grow_type,level,skill_points,?2
        FROM characters JOIN character_progress USING(character_id) WHERE character_id=?1",
        params![id, crate::experience::permanent_sp(tx, id)?],
    )? == 0
    {
        return Ok(false);
    }
    tx.execute("INSERT INTO lethe_skills SELECT character_id,skill_id,level,slot_index FROM character_skills
        LEFT JOIN character_skill_slots USING(character_id,skill_id) WHERE character_id=?1",[id])?;
    tx.execute(
        "INSERT INTO lethe_costs SELECT * FROM character_premium_skills WHERE character_id=?1",
        [id],
    )?;
    Ok(true)
}

/// 选角和返还后记录是否还有未放回的装备。
pub(super) fn has_returns(db:&Connection,id:i64)->Result<bool>{
    db.prepare_cached("SELECT 1 FROM character_pending_returns WHERE character_id=?1 LIMIT 1")?.exists([id])
}

/// 195 固定账号各角色当前加点，移除备份，不撤销尚有效的达人之契约。
pub(super) fn confirm(tx: &Transaction, id: i64) -> Result<Option<Frame>> {
    if tx.execute(
        "UPDATE account_premiums SET expires_at=0 WHERE service_id=33 AND expires_at>unixepoch()
        AND account_id=(SELECT account_id FROM characters WHERE character_id=?1)",
        [id],
    )? != 1
    {
        return Ok(None);
    }
    tx.premium_changed(id, LETHE, 0);
    tx.execute("DELETE FROM character_lethe WHERE character_id IN
        (SELECT character_id FROM characters WHERE account_id=(SELECT account_id FROM characters WHERE character_id=?1))",[id])?;
    Ok(Some(notice(LETHE, 0)))
}

impl Store {
    /// 先结清上一个已失效周期，再从当前时间或有效期末续期。来源事务负责提交。
    pub(super) fn extend_contract(
        &self,
        tx: &Transaction,
        id: i64,
        (kind, seconds): (u8, u32),
        count: u32,
    ) -> Result<(Frame, bool)> {
        let account: i64 = tx.query_row(
            "SELECT account_id FROM characters WHERE character_id=?1",
            [id],
            |r| r.get(0),
        )?;
        // 首次开通也按账号和服务号串行。先插入或锁住主键，避免并发读取空行后争用间隙锁。
        tx.execute(
            "INSERT INTO account_premiums VALUES(?1,?2,0) ON CONFLICT(account_id,service_id)
            DO UPDATE SET expires_at=expires_at",
            params![account, kind],
        )?;
        // 开包和提取附件可能早已建立快照，须取前一笔续期实际提交的截止时间。
        let old: i64 = tx.query_row_for_update(
            "SELECT expires_at FROM account_premiums WHERE account_id=?1 AND service_id=?2",
            params![account, kind],
            |r| r.get(0),
        )?;
        let now = avatar::now()?;
        if old != 0 && old <= now {
            let others = tx
                .prepare("SELECT character_id,level FROM characters WHERE account_id=?1")?
                .query_map([account], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, u8>(1)?)))?
                .collect::<crate::db::Result<Vec<_>>>()?;
            for (other, level) in others {
                if other == id {
                    continue;
                }
                ensure!(
                    !self.leases.contains(&other),
                    "previous premium cycle still in use"
                );
                self.reconcile_skills(tx, other, level)?;
                self.return_equipment(tx, other, level)?;
            }
        }
        let duration = seconds
            .checked_mul(count)
            .context("contract duration overflow")?;
        let end = old
            .max(now)
            .checked_add(i64::from(duration))
            .context("contract deadline overflow")?;
        ensure!(
            duration > 0 && end - now <= i64::from(i32::MAX),
            "invalid contract term"
        );
        ensure!(
            tx.execute(
                "UPDATE account_premiums SET expires_at=?3 WHERE account_id=?1 AND service_id=?2",
                params![account, kind, end],
            )? == 1,
            "契约续期失败"
        );
        tx.premium_changed(id, kind, end);
        let saved = kind == LETHE && snapshot(tx, id)?;
        Ok((notice(kind, (end - now) as u32), saved))
    }

    /// 先恢复同职业的原加点和期间新增的整级 SP，再按当前等级回收仍然越级的技能。
    pub(super) fn reconcile_skills(
        &self,
        tx: &Transaction,
        id: i64,
        level: u8,
    ) -> Result<(bool, bool)> {
        let mut restored = false;
        if !active(tx, id, LETHE)? {
            if let Some((base, sp, saved)) = tx
                .query_row(
                    "SELECT s.level,s.sp,s.permanent_sp FROM character_lethe s
                JOIN characters c USING(character_id,job,grow_type) WHERE character_id=?1",
                    [id],
                    |r| Ok((r.get::<_, u8>(0)?, r.get::<_, u16>(1)?, r.get::<_, u32>(2)?)),
                )
                .optional()?
            {
                let earned = self
                    .progression
                    .earned_sp(level)?
                    .saturating_sub(self.progression.earned_sp(base)?);
                let books = crate::experience::permanent_sp(tx, id)?.saturating_sub(saved);
                let balance = u32::from(sp.saturating_add(earned)).saturating_add(books).min(u16::MAX.into());
                tx.execute(
                    "UPDATE character_progress SET skill_points=?2 WHERE character_id=?1",
                    params![id, balance],
                )?;
                tx.execute("DELETE FROM character_skills WHERE character_id=?1", [id])?;
                tx.execute("INSERT INTO character_skills SELECT character_id,skill_id,level FROM lethe_skills WHERE character_id=?1",[id])?;
                tx.execute("INSERT INTO character_skill_slots SELECT character_id,skill_id,slot_index FROM lethe_skills
                    WHERE character_id=?1 AND slot_index IS NOT NULL",[id])?;
                tx.execute("INSERT INTO character_premium_skills SELECT * FROM lethe_costs WHERE character_id=?1",[id])?;
                restored = true;
            }
            tx.execute("DELETE FROM character_lethe WHERE character_id=?1", [id])?;
        }
        let mut changed = restored;
        if !active(tx, id, EXPERT)? {
            let costs=tx.prepare("SELECT skill_id,min(skill_level)-1,sum(sp_cost) FROM character_premium_skills
                JOIN character_skills USING(character_id,skill_id) WHERE character_id=?1 AND required_level>?2
                AND skill_level<=level GROUP BY skill_id")?.query_map(params![id,level],
                |r|Ok((r.get::<_,u8>(0)?,r.get::<_,u8>(1)?,r.get::<_,u16>(2)?)))?.collect::<crate::db::Result<Vec<_>>>()?;
            for (skill, keep, cost) in costs {
                if keep == 0 {
                    tx.execute(
                        "DELETE FROM character_skills WHERE character_id=?1 AND skill_id=?2",
                        params![id, skill],
                    )?;
                } else {
                    tx.execute("UPDATE character_skills SET level=?3 WHERE character_id=?1 AND skill_id=?2",params![id,skill,keep])?;
                }
                ensure!(
                    tx.execute(
                        "UPDATE character_progress SET skill_points=skill_points+?2
                    WHERE character_id=?1 AND skill_points+?2<=65535",
                        params![id, cost]
                    )? == 1,
                    "premium SP overflow"
                );
                changed = true;
            }
            tx.execute(
                "DELETE FROM character_premium_skills WHERE character_id=?1",
                [id],
            )?;
        }
        Ok((changed, restored))
    }

    /// 原装备移至待返还表，背包空位可用时原样取回，锁定和解锁倒计时随实例移动。
    pub(super) fn return_equipment(
        &self,
        tx: &Transaction,
        id: i64,
        level: u8,
    ) -> Result<(bool, BTreeMap<u8, Vec<wire::inventory::Item>>)> {
        let mut worn = false;
        if tx
            .prepare_cached(
                "SELECT 1 FROM account_premiums JOIN characters USING(account_id)
            WHERE character_id=?1 AND service_id=22 AND expires_at<=unixepoch()",
            )?
            .exists([id])?
        {
            let slots=tx.prepare("SELECT slot,item_id FROM character_items WHERE character_id=?1 AND space=3 AND slot BETWEEN 0 AND 18")?
                .query_map([id],|r|Ok((r.get::<_,u8>(0)?,r.get::<_,u32>(1)?)))?.collect::<crate::db::Result<Vec<_>>>()?;
            for (slot, item) in slots {
                if self.equipment.get(item)?.minimum_level.unwrap_or_default() <= u32::from(level) {
                    continue;
                }
                tx.execute("INSERT INTO character_pending_returns SELECT i.character_id,item_id,additional,attribute,durability,
                    sealed,enchant,enhance_type,enhance_value,avatar_sockets,look,acquired_at,expires_at,unlock_at
                    FROM character_items i LEFT JOIN character_item_locks l ON l.character_id=i.character_id AND
                    l.item_space=i.space AND l.slot_index=i.slot WHERE i.character_id=?1 AND space=3 AND slot=?2",params![id,slot])?;
                tx.execute("DELETE FROM character_item_locks WHERE character_id=?1 AND item_space=3 AND slot_index=?2",params![id,slot])?;
                tx.execute(
                    "DELETE FROM character_items WHERE character_id=?1 AND space=3 AND slot=?2",
                    params![id, slot],
                )?;
                worn = true;
            }
        }
        let mut items = BTreeMap::<u8, Vec<wire::inventory::Item>>::new();
        let pending = tx.prepare("SELECT rowid,item_id,acquired_at,expires_at FROM character_pending_returns WHERE character_id=?1 ORDER BY rowid")?
            .query_map([id], |r| Ok((r.get::<_,i64>(0)?,r.get::<_,u32>(1)?,r.get(2)?,r.get(3)?)))?
            .collect::<crate::db::Result<Vec<_>>>()?;
        let now = avatar::now()?;
        // 装扮与普通装备分别寻找空位。待返还期间沿用实例原期限，锁和孔位随同一行转移。
        for (key, item, start, end) in pending {
            let dest = dnf_game::inventory::destination(&self.equipment, &self.archive, item)?;
            let space = dest.space;
            let end = self.grant_deadline(item, start, end)?;
            if end == 0 || end > now {
                let Some(slot)=tx.query_row("WITH RECURSIVE slots(n) AS (SELECT CAST(?2 AS SIGNED) UNION ALL SELECT n+1 FROM slots WHERE n+1<?3)
                    SELECT n FROM slots WHERE n NOT IN (SELECT slot FROM character_items WHERE character_id=?1 AND space=?4)
                    ORDER BY n LIMIT 1",params![id,dest.slots.start,dest.slots.end,space],|r|r.get::<_,u16>(0)).optional()? else {continue};
                tx.execute("INSERT INTO character_items(character_id,space,slot,item_id,additional,attribute,durability,
                    sealed,enchant,enhance_type,enhance_value,avatar_sockets,look,acquired_at,expires_at)
                    SELECT character_id,?3,?2,item_id,additional,attribute,durability,sealed,enchant,enhance_type,enhance_value,
                    avatar_sockets,look,acquired_at,expires_at FROM character_pending_returns WHERE rowid=?1",
                    params![key,slot,space])?;
                let mut returned=tx.query_row("SELECT space,slot,item_id,additional,attribute,durability,sealed,enchant,enhance_type,enhance_value,avatar_sockets
                    FROM character_items WHERE character_id=?1 AND slot=?2 AND space=?3",
                    params![id,slot,space],crate::player_store::inventory_item)?;
                tx.execute("INSERT INTO character_item_locks SELECT character_id,?3,?2,unlock_at FROM character_pending_returns
                    WHERE rowid=?1 AND (unlock_at=0 OR unlock_at>unixepoch())",params![key,slot,space])?;
                if space == 1 {
                    returned.additional = (end - now).clamp(0, i64::from(i32::MAX)) as u32;
                    if returned.avatar_sockets.is_empty() {
                        returned.avatar_sockets.resize(30, 0);
                    }
                }
                items.entry(space).or_default().push(returned);
            }
            tx.execute(
                "DELETE FROM character_pending_returns WHERE rowid=?1",
                [key],
            )?;
        }
        Ok((worn, items))
    }
}

impl Session {
    /// 223 仅允许城镇中的当前角色，复用转职初始化、觉醒赠送、副职业与技能槽分配。
    pub(super) fn reset_by_lethe(
        &mut self,
        store: &mut Store,
        body: &[u8],
        updates: &mut Vec<Frame>,
    ) -> Result<Vec<u8>> {
        let Some(id) = self.item_owner(store) else {
            return Ok(vec![0, 1]);
        };
        let mut reader = wire::Reader::new(body);
        if store.channels.pvp(self.channel) || reader.u8().is_err() || reader.padding().is_err() {
            return Ok(vec![0, 1]);
        }
        let mut row = self.selected.clone().context("missing character")?;
        let tx = store.database.unchecked_transaction()?;
        // 固定券和洗点都先锁定账号契约再操作角色备份。等候前一笔结算时不使用旧快照。
        let end: Option<i64> = tx
            .query_row_for_update(
                "SELECT expires_at FROM account_premiums WHERE
                 account_id=(SELECT account_id FROM characters WHERE character_id=?1) AND service_id=?2",
                params![id, LETHE],
                |r| r.get(0),
            )
            .optional()?;
        if end.unwrap_or(0) <= avatar::now()? {
            return Ok(vec![0, 3]);
        }
        snapshot(&tx, id)?;
        let Some((_, mut frames)) = store.reset_lethe_tree(&tx, &mut row, self.actor_id)? else {
            return Ok(vec![0, 1]);
        };
        // 223 的通知顺序与转职不同。先发 19，再同步角色属性。
        frames.sort_by_key(|f| f.opcode != wire::skill::SKILL_INFO);
        tx.commit()?;
        self.install_updates(store, &frames)?;
        store.parties.slots_changed(
            self.actor_id,
            self.loading_data.as_ref().context("missing character")?,
        );
        updates.extend(frames);
        Ok(vec![1])
    }

    /// 检查本地期限与已提交的契约版本。只有续期、到期或待返还装备获得空位才读库。
    pub(super) fn sync_premiums(&mut self, shared: &Shared) -> Result<()> {
        let Some(row) = &self.selected else {
            return Ok(());
        };
        let now = avatar::now()?;
        if now < self.next_premium_sync {
            return Ok(());
        }
        self.next_premium_sync = now + 1;
        let mut store = shared.actor_store(self.channel,self.actor_id)?;
        let id = row.id;
        let version=store.database.premium_version();
        let external=store.database.external_version()?;
        let due=self.premium_deadlines.values().any(|&end|end<=now);
        let retry=self.pending_returns && (self.retry_returns || self.premium_external!=external);
        if !due && !retry && self.premium_version==version && self.premium_external==external{
            return Ok(());
        }
        self.premium_version=version;
        self.premium_external=external;
        let current = deadlines(&store.database, id)?;
        if current == self.premium_deadlines && !retry {
            return Ok(());
        }
        store.parties.sync_progress(self);
        let row = self.selected.as_ref().context("missing character")?;
        let tx = store.database.unchecked_transaction()?;
        let mut frames = Vec::new();
        let (skills, restored) = self.reconcile_for_session(&store, &tx, row, &mut frames)?;
        if restored {
            frames.push(lethe_notice(1));
        }
        for kind in [MONARCH, EXPERT, LETHE] {
            if current.get(&kind) != self.premium_deadlines.get(&kind) {
                let seconds = (current.get(&kind).copied().unwrap_or(now) - now)
                    .clamp(0, i64::from(i32::MAX));
                frames.push(notice(kind, seconds as u32));
            }
        }
        let remains=has_returns(&tx,id)?;
        tx.commit()?;
        self.pending_returns=remains;
        self.premium_deadlines = current;
        if frames
            .iter()
            .any(|f| f.opcode == wire::inventory::UPDATE_ITEM_LIST)
        {
            self.install_grant(&mut store, id, &frames)?;
        } else {
            self.install_updates(&mut store, &frames)?;
        }
        if skills {
            store.parties.slots_changed(
                self.actor_id,
                self.loading_data.as_ref().context("missing character")?,
            );
        }
        self.retry_returns=false;
        self.sync_item_locks(&store, &mut frames, false)?;
        if let Some(q) = &self.outbox {
            for frame in frames {
                ensure!(q.queue(&frame), "premium queue full");
            }
        }
        Ok(())
    }

    /// 同一次到期只推送一份最终技能表和角色属性。
    fn reconcile_for_session(
        &self,
        store: &Store,
        tx: &Transaction,
        row: &Stored,
        frames: &mut Vec<Frame>,
    ) -> Result<(bool, bool)> {
        let (changed, restored) = store.reconcile_skills(tx, row.id, row.character.level)?;
        let skills = changed
            || (self.premium_deadlines.contains_key(&EXPERT) && !active(tx, row.id, EXPERT)?);
        let (worn, items) = store.return_equipment(tx, row.id, row.character.level)?;
        for (space, rows) in items {
            frames.push(avatar::changed(space, rows)?);
        }
        if skills {
            let doc = &store.character_documents[&row.character.job];
            frames.push(Frame {
                kind: 0,
                opcode: wire::skill::SKILL_INFO,
                body: store.skill_info(tx, row, doc)?.body()?,
            });
            frames.extend(store.character_frames(tx, row, self.actor_id, doc, false)?);
        } else if worn {
            frames.extend(store.worn_frames(tx, row, self.actor_id)?);
        }
        Ok((skills, restored))
    }
}
