//! 独立管理 API 到频道所有者的适配。HTTP 不创建第二个数据库连接，也不伪造玩家管理命令。
use crate::{Session, Shared, Store, Stored, experience, town_presence::notification};
use anyhow::{Context, Result, ensure};
use dnf_gm_api::{
    Backend,
    model::{Account, Action, Award, Character, PAGE_SIZE, Page, Search},
};
use dnf_protocol::{
    self as wire, Frame,
    inventory::{Item, ItemList, PROGRESS, Progress, UPDATE_ITEM_LIST},
};
use rusqlite::{OptionalExtension, Transaction, params};
use std::{collections::BTreeMap, sync::mpsc};

/// 查询与发放均通过频道当前锁，不暴露密码、盐值或本机数据库路径。
impl Backend for Shared {
    /// 按账号名称或编号搜索，并保留没有角色的账号。
    fn accounts(&self, search: &Search) -> Result<Page<Account>> {
        let store = self
            .store
            .lock()
            .map_err(|_| anyhow::anyhow!("频道状态不可用"))?;
        let offset = page_offset(search)?;
        let filter =
            "instr(lower(account_name),lower(?1))>0 OR instr(CAST(account_id AS TEXT),?1)>0";
        let total = store.database.query_row(
            &format!("SELECT count(*) FROM accounts WHERE {filter}"),
            [&search.q],
            |r| r.get(0),
        )?;
        let rows = store.database.prepare(&format!("SELECT account_id,account_name,(SELECT count(*) FROM characters c WHERE c.account_id=accounts.account_id) FROM accounts WHERE {filter} ORDER BY account_id LIMIT ?2 OFFSET ?3"))?
            .query_map(params![search.q, PAGE_SIZE as i64, offset], |r| Ok(Account { id: r.get(0)?, name: r.get(1)?, characters: r.get(2)? }))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Page::new(rows, total, search.page))
    }

    /// 返回实际持久化进度和选角租约，不把连接在线误认为角色已经进入城镇。
    fn characters(&self, search: &Search) -> Result<Page<Character>> {
        let store = self
            .store
            .lock()
            .map_err(|_| anyhow::anyhow!("频道状态不可用"))?;
        let offset = page_offset(search)?;
        let from = "FROM characters c JOIN accounts a USING(account_id) LEFT JOIN character_progress p USING(character_id) WHERE (?1 IS NULL OR c.account_id=?1) AND (instr(lower(c.name),lower(?2))>0 OR instr(lower(a.account_name),lower(?2))>0 OR instr(CAST(c.character_id AS TEXT),?2)>0)";
        let total = store.database.query_row(
            &format!("SELECT count(*) {from}"),
            params![search.account_id, search.q],
            |r| r.get(0),
        )?;
        let rows = store.database.prepare(&format!("SELECT c.character_id,c.account_id,a.account_name,c.name,c.job,c.grow_type,c.level,coalesce(p.experience,0),coalesce(p.skill_points,0) {from} ORDER BY c.character_id LIMIT ?3 OFFSET ?4"))?
            .query_map(params![search.account_id, search.q, PAGE_SIZE as i64, offset], |r| { let id = r.get(0)?; Ok(Character {
                id, account_id: r.get(1)?, account: r.get(2)?, name: r.get(3)?, job: r.get(4)?, growth: r.get(5)?, level: r.get(6)?,
                experience: r.get(7)?, skill_points: r.get(8)?, online: store.leases.contains(&id),
            }) })?.collect::<rusqlite::Result<_>>()?;
        Ok(Page::new(rows, total, search.page))
    }

    /// 在同一锁下区分离线与租约，排队后绝不向同名重连角色自动重试。
    fn award(&self, award: Award) -> Result<String> {
        let mut store = self
            .store
            .lock()
            .map_err(|_| anyhow::anyhow!("频道状态不可用"))?;
        let mut row = store.gm_character(award.character_id)?;
        if !store.leases.contains(&row.id) {
            return store.gm_offline(&mut row, &award.action);
        }
        let (reply, result) = mpsc::channel();
        store.parties.request_experience(
            &row.character.name,
            experience::Request::gm(row.id, award.action, reply),
        )?;
        drop(store);
        result.recv().context("角色已离线，未收到结算结果")?
    }

    /// 详情与游戏会话共用库存读取、到期过滤和装扮实例校验。
    fn viewer(&self, id: i64) -> Result<(wire::Character, Vec<Item>)> {
        let store = self
            .store
            .lock()
            .map_err(|_| anyhow::anyhow!("频道状态不可用"))?;
        let row = store.gm_character(id)?;
        let items = store
            .inventory(&store.database, &row, false)?
            .into_iter()
            .map(|(_, i, _)| i)
            .collect();
        Ok((row.character, items))
    }
}

/// 分页与搜索输入限制只属于本地管理接口，不修改游戏字段宽度。
fn page_offset(search: &Search) -> Result<i64> {
    ensure!(search.q.len() <= 1024, "搜索条件过长");
    Ok(search
        .page
        .checked_mul(PAGE_SIZE)
        .context("分页溢出")?
        .try_into()?)
}

impl Store {
    /// 管理请求始终以主键绑定角色，避免把同名删除重建视为同一对象。
    fn gm_character(&self, id: i64) -> Result<Stored> {
        self.database.query_row("SELECT character_id,slot_index,name,job,grow_type,level,pvp_grade FROM characters WHERE character_id=?1", [id], |r| Ok(Stored {
            id: r.get(0)?, character: wire::Character { slot: r.get(1)?, name: r.get(2)?, job: r.get(3)?, growth: r.get(4)?, level: r.get(5)?, pvp_grade: r.get(6)?, appearance: Vec::new() },
        })).optional()?.context("角色不存在")
    }

    /// 离线经验与等级共用原表和 SP 已发等级；初始化、变更及失败都在一个事务内。
    fn gm_offline(&mut self, row: &mut Stored, action: &Action) -> Result<String> {
        let job = row.character.job;
        if let std::collections::btree_map::Entry::Vacant(entry) =
            self.character_documents.entry(job)
        {
            entry.insert(dnf_pvf::character::Document::for_job(&self.archive, job)?.1);
        }
        let tx = self.database.unchecked_transaction()?;
        Self::initialize_progress(&tx, row, &self.character_documents[&job])?;
        match action {
            Action::Experience { .. } | Action::Level { .. } => {
                let amount = self.gm_experience(&tx, row, action)?;
                self.progression.add_experience(&tx, row, amount)?;
            }
            _ => {
                self.gm_change(&tx, row, action)?;
            }
        }
        tx.commit()?;
        Ok("已完成".into())
    }

    /// 提升 Lv 只允许向上，目标经验读取同一个 ExpTable.tbl；不重置已有的 SP。
    fn gm_experience(
        &self,
        tx: &rusqlite::Connection,
        row: &Stored,
        action: &Action,
    ) -> Result<u32> {
        match *action {
            Action::Experience { amount } => {
                ensure!(amount > 0, "经验值必须大于零");
                Ok(amount)
            }
            Action::Level { level } => {
                ensure!(level > row.character.level, "目标 Lv 必须高于当前 Lv");
                let total = tx.query_row(
                    "SELECT experience FROM character_progress WHERE character_id=?1",
                    [row.id],
                    |r| r.get(0),
                )?;
                self.progression.required_for_level(level, total)
            }
            _ => anyhow::bail!("不是经验或等级请求"),
        }
    }

    /// SP 溢出、未知物品、属性非法或容量不足时，整个事务保持不变。
    fn gm_change(&self, tx: &Transaction<'_>, row: &Stored, action: &Action) -> Result<Vec<Frame>> {
        match *action {
            Action::SkillPoints { amount } => {
                ensure!(amount > 0, "SP 必须大于零");
                let (total, points, win) = tx.query_row("SELECT experience,skill_points,win_points FROM character_progress WHERE character_id=?1", [row.id], |r| Ok((r.get::<_,u32>(0)?, r.get::<_,u16>(1)?, r.get::<_,u32>(2)?)))?;
                let points = points.checked_add(amount).context("SP overflow")?;
                ensure!(
                    tx.execute(
                        "UPDATE character_progress SET skill_points=?2 WHERE character_id=?1",
                        params![row.id, points]
                    )? == 1,
                    "missing progress"
                );
                Ok(vec![notification(
                    PROGRESS,
                    Progress::new(row.character.level, total, points, win).body(),
                )])
            }
            Action::Item {
                id,
                amount,
                seed,
                selection,
            } => {
                let dest = dnf_game::inventory::destination(&self.equipment, &self.archive, id)?;
                let (space, template) = dnf_game::inventory::template(
                    &self.equipment,
                    &self.archive,
                    id,
                    seed,
                    selection,
                )?;
                ensure!(space == dest.space, "物品类型和库存空间不一致");
                let acquired = crate::avatar::now()?;
                let expires = if let Some(avatar) =
                    self.equipment.0.get(&id).and_then(|e| e.avatar.as_ref())
                {
                    crate::avatar::deadline(&avatar.integers, acquired, 0)?
                } else if let Some(jewel) = self.equipment.1.jewels.get(&id) {
                    crate::avatar::deadline(&jewel.numbers, acquired, 0)?
                } else {
                    0
                };
                ensure!(
                    expires == 0 || expires > acquired,
                    "物品已超过原脚本截止日期"
                );
                // 即使到期行暂未被会话清理，也必须保留其物理槽位；不能借隐藏行覆盖旧物品。
                let rows = tx.prepare("SELECT slot,expires_at FROM character_items WHERE character_id=?1 AND space=?2")?
                    .query_map(params![row.id, space], |r| Ok((r.get::<_,u16>(0)?, r.get::<_,i64>(1)?)))?
                    .collect::<rusqlite::Result<BTreeMap<_,_>>>()?;
                let mut current: BTreeMap<_, _> = rows
                    .keys()
                    .map(|&slot| {
                        (
                            slot,
                            Item {
                                slot,
                                id: u32::MAX,
                                ..Default::default()
                            },
                        )
                    })
                    .collect();
                for (s, item, _) in self.inventory(tx, row, true)? {
                    if s == space && rows.get(&item.slot) == Some(&expires) {
                        current.insert(item.slot, item);
                    }
                }
                let plan = dnf_game::inventory::plan(&dest, &template, amount, &current)?;
                for item in &plan {
                    self.check_item(&row.character, space, item, 0)?;
                    tx.execute("INSERT INTO character_items(character_id,space,slot,item_id,additional,durability,sealed,avatar_sockets,acquired_at,expires_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10) ON CONFLICT(character_id,space,slot) DO UPDATE SET additional=excluded.additional", params![row.id, space, item.slot, item.id, item.additional, item.durability, item.sealed, item.avatar_sockets, acquired, expires])?;
                }
                let items = self
                    .inventory(tx, row, true)?
                    .into_iter()
                    .filter(|(s, i, _)| *s == space && plan.iter().any(|p| p.slot == i.slot))
                    .map(|(_, i, _)| i)
                    .collect();
                Ok(vec![notification(
                    UPDATE_ITEM_LIST,
                    ItemList {
                        space,
                        cargo_capacity: None,
                        items,
                    }
                    .body(false)?,
                )])
            }
            _ => anyhow::bail!("不是 SP 或物品请求"),
        }
    }
}

impl Session {
    /// 由角色线程消费管理请求，串行刷新本人、城镇和队伍的校验快照。
    pub(super) fn gm_apply(&mut self, shared: &Shared, id: i64, action: Action) -> Result<String> {
        let mut store = shared
            .store
            .lock()
            .map_err(|_| anyhow::anyhow!("频道状态不可用"))?;
        let row = self.selected.as_ref().context("未选中角色")?;
        ensure!(row.id == id && store.leases.contains(&id), "角色租约失效");
        ensure!(
            self.area.is_some()
                && self.selecting_dungeon.is_none()
                && self.dungeon.is_none()
                && store.parties.run(self.actor_id).is_none(),
            "角色不在城镇"
        );
        if matches!(action, Action::Experience { .. } | Action::Level { .. }) {
            let amount = store.gm_experience(&store.database, row, &action)?;
            drop(store);
            return self.award_experience(shared, amount);
        }
        let tx = store.database.unchecked_transaction()?;
        let mut checked = row.clone();
        ensure!(
            !Store::read_growth(&tx, &mut checked)?,
            "角色资料正在变更，请先完成同步"
        );
        let frames = store.gm_change(&tx, row, &action)?;
        tx.commit()?;
        self.install_updates(&mut store, &frames)?;
        store.parties.slots_changed(
            self.actor_id,
            self.loading_data.as_ref().context("missing player data")?,
        );
        // 这里只查询下次截止日，不静默删除尚未向客户端发出移除通知的旧行。
        let next = store.database.query_row("SELECT coalesce(min(expires_at),0) FROM character_items WHERE character_id=?1 AND expires_at>0", [id], |r| r.get::<_,i64>(0))?;
        if next != 0 && (self.next_expiry == 0 || next < self.next_expiry) {
            self.next_expiry = next;
        }
        let out = self.outbox.as_ref().context("角色队列已关闭")?;
        let queued = frames.iter().all(|f| out.queue(f));
        Ok(format!("已完成 queued={queued}"))
    }
}
