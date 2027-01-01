//! 角色物品、普通装备和装扮共用库存行；换位、穿脱、解封及徽章扣除在事务中完成。
use crate::{Session, Shared, Store, Stored};
use anyhow::{Context, Result, ensure};
use dnf_protocol::{
    self as wire, Frame,
    avatar::{Cell, Command, MOVE_ITEMSPACE},
    inventory::{Item, ItemList, UPDATE_ITEM_LIST},
};
use crate::db::{Connection, OptionalExtension, params};

/// 使用持久化的 Unix 秒，重登不重置有效期。
pub(super) fn now() -> Result<i64> {
    Ok(std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs()
        .try_into()?)
}

/// 未指定实例期限时使用 EQU 的使用天数；绝对截止日始终限制最晚日期。
pub(super) fn deadline(
    values: &dnf_pvf::equipment::SortedMap<i32>,
    acquired: i64,
    expires: i64,
) -> Result<i64> {
    ensure!(expires >= 0 && acquired >= 0, "negative item timestamp");
    let mut end = expires;
    if end == 0
        && let Some(&days) = values.get("[usable period]")
    {
        end = acquired
            .checked_add(i64::from(days) * 86400)
            .context("invalid avatar period")?;
    }
    Ok(absolute_deadline(values.get("[expiration date]").copied(), end))
}

/// InventoryPackets.AvatarRemainingSeconds 供选角、交易报价与结算共用。零表示永久。
pub(super) fn remaining_seconds(end: i64, now: i64) -> u32 {
    if end == 0 { 0 } else { end.saturating_sub(now).clamp(1, i64::from(i32::MAX)) as u32 }
}

/// 绝对截止秒与实例期限取较早者，无截止日期的物品保持实例期限。
pub(super) fn absolute_deadline(limit: Option<i32>, end: i64) -> i64 {
    match limit.map(i64::from) {
        Some(t) if t > 0 && (end == 0 || t < end) => t,
        _ => end,
    }
}

/// 只发送有变化的物品槽，空槽使用客户端已识别的删除编号。
pub(super) fn changed(space: u8, items: Vec<Item>) -> Result<Frame> {
    Ok(Frame {
        kind: 0,
        opcode: UPDATE_ITEM_LIST,
        body: ItemList {
            space,
            cargo_capacity: None,
            items,
        }
        .body(false)?,
    })
}

/// 物品获得时刻起算使用期限，同时受模板日期和已有实例期限约束。
pub(super) fn stack_expiry(days:Option<i32>,start:i64,mut end:i64)->Result<i64>{
    ensure!(start>=0 && end>=0,"negative item timestamp");
    if let Some(days)=days {
        let limit=start.checked_add(i64::from(days)*86400).context("invalid STK period")?;
        if end==0 || limit<end {end=limit;}
    }
    Ok(end)
}

/// 统一验证坐标和客户端最后看到的编号，拒绝过时请求。
fn matches_cell(items: &[(u8, Item, u32)], space: u8, cell: Cell) -> bool {
    items
        .iter()
        .find(|(s, i, _)| *s == space && i.slot == cell.slot)
        .map_or(0, |(_, i, _)| i.id)
        == cell.id
}

impl Store {
    /// 物品栏、登录快照和管理发放共用 STK 期限，数量字段始终保存实际件数。
    pub(super) fn stack_deadline(&self, id: u32, start: i64, end: i64) -> Result<i64> {
        if id == wire::avatar::AVATAR_DRILL {
            return Ok(0);
        }
        let rules = &self.equipment.1;
        if let Some(jewel) = rules.jewels.get(&id) {
            return deadline(&jewel.numbers, start, end);
        }
        if let Some(item) = rules.stackables.get(&id).filter(|s| s.material.is_some() || s.consumable.is_some() || s.booster.is_some()
            || matches!(s.kind.as_str(), "[creature]" | "[feed]")
            || dnf_game::inventory::fatigue_recovery(id, s).is_some()) {
            return stack_expiry(item.period_days,start,absolute_deadline(item.expiration_date, end));
        }
        // 未指定脚本使用天数的物品也必须遵守实例本身的截止时间。
        Ok(end)
    }

    /// 到期行退出库存并释放槽位，返回下次必须刷新的时间。
    pub(super) fn expire(&self, db: &Connection, id: i64) -> Result<(i64, [Vec<Item>; 8], bool, bool)> {
        let time = now()?;
        let rows=db.prepare("SELECT rowid,space,slot,item_id,acquired_at,expires_at,creature_uid FROM character_items WHERE character_id=?1 AND space IN (0,1,2,3,7)")?
            .query_map([id],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,u8>(1)?,r.get::<_,u16>(2)?,r.get::<_,u32>(3)?,r.get(4)?,r.get(5)?,r.get::<_,i64>(6)?)))?.collect::<crate::db::Result<Vec<_>>>()?;
        let mut next = 0;
        let mut removed: [Vec<Item>; 8] = Default::default();
        let mut worn = false;
        let mut lost_creature = false;
        for (key, space, slot, item, start, end, creature_uid) in rows {
            // 旧库里已落盘的活动期限也须清除，否则同一永久堆栈无法继续合并。
            if item == wire::avatar::AVATAR_DRILL && end != 0 && matches!(space, 0 | 2) {
                db.execute("UPDATE character_items SET expires_at=0 WHERE rowid=?1 AND character_id=?2",
                    params![key, id])?;
            }
            let end = if matches!(space, 0 | 2 | 7) || (space == 3 && (19..=22).contains(&slot)) {
                self.stack_deadline(item, start, end)?
            } else {
                let Some(a) = self.equipment.get(item)?.avatar.as_ref() else {
                    continue;
                };
                deadline(&a.integers, start, end)?
            };
            if end == 0 {
                continue;
            }
            if end > time {
                if next == 0 || end < next {
                    next = end;
                }
                continue;
            }
            // PVF 的绝对到期日可能早于库中时间，已到期的行连同锁一起回收。
            db.execute("DELETE FROM character_item_locks WHERE character_id=?1 AND item_space=?2 AND slot_index=?3",
                       params![id, space, slot])?;
            db.execute(
                "DELETE FROM character_items WHERE rowid=?1 AND character_id=?2",
                params![key, id],
            )?;
            // CharacterStore.Premium 的期限回收同时删除宠物记录和绑定任务引用。
            if creature_uid != 0 {
                lost_creature = true;
                db.execute(
                    "DELETE FROM character_creatures WHERE character_id=?1 AND creature_uid=?2",
                    params![id, creature_uid],
                )?;
            }
            if space != 3 {
                removed[usize::from(space)].push(Item {
                    slot,
                    id: u32::MAX,
                    ..Default::default()
                })
            } else {
                worn = true;
            }
        }
        Ok((next, removed, worn, lost_creature))
    }

    /// 保留实例期限、孔位和选择项，透明装扮按穿戴槽记录本次换下的非透明外观。
    fn exchange(
        &self,
        db: &Connection,
        row: &Stored,
        space: u8,
        bag: Cell,
        equipped: Cell,
        items: &[(u8, Item, u32)],
    ) -> Result<bool> {
        if !matches_cell(items, space, bag) || !matches_cell(items, 3, equipped) {
            return Ok(false);
        }
        // 快捷格可以存放 STK。穿戴请求必须先证明是对应部位的 EQU，再取外观和资格。
        if bag.id != 0
            && !self
                .equipment
                .0
                .get(&bag.id)
                .is_some_and(|e| u16::from(e.slot) == equipped.slot)
        {
            return Ok(false);
        }
        let look = if bag.id != 0
            && equipped.id != 0
            && self.equipment.get(bag.id)?.clear_avatar()
            && !self.equipment.get(equipped.id)?.clear_avatar()
        {
            equipped.id
        } else {
            0
        };
        if let Some((_, item, _)) = items
            .iter()
            .find(|(s, i, _)| *s == space && i.slot == bag.slot)
        {
            let mut candidate = item.clone();
            candidate.slot = equipped.slot;
            if self
                .check_item(
                    &row.character,
                    3,
                    &candidate,
                    look,
                    crate::premium::active(db, row.id, dnf_pvf::equipment::MONARCH)?,
                )
                .is_err()
            {
                return Ok(false);
            }
            // 只查即将穿入的实例。4E2F70 不给未学技能加级，已学技能逐条限制为至少一级。
            // 事务内用本角色的学习记录判断是否非零，拒绝后不会换位或解封。
            if space == 0 {
                let equipment = self.equipment.get(item.id)?;
                let learned = |id| {
                    let level = db.query_row(
                        "SELECT level FROM character_skills WHERE character_id=?1 AND skill_id=?2",
                        params![row.id, id],
                        |r| r.get::<_, u8>(0).map(i32::from),
                    ).optional()?;
                    Ok(level)
                };
                if !dnf_game::inventory::meets_equip_requirements(equipment, item.durability, learned)?
                    || dnf_game::inventory::is_unpurified(item.enhance_type)
                {
                    return Ok(false);
                }
            }
        }
        // 5323A7..53242E 和 InventoryHandlers 在本次事务内检查实际出战物种与等级。
        if space == 7 && bag.id != 0 && (20..=22).contains(&equipped.slot) {
            let Some(pet) = self.creature(db, row.id)? else {
                return Ok(false);
            };
            let Some(rule) = dnf_pvf::equipment::CreatureSkillInfo::load(&self.archive, pet.kind.try_into()?)? else {
                return Ok(false);
            };
            if !dnf_game::inventory::allows_artifact(&self.equipment, &self.archive, &rule, pet.level, bag.id)? {
                return Ok(false);
            }
        }
        if equipped.id != 0
            && !dnf_game::inventory::destination(&self.equipment, &self.archive, equipped.id)?
                .accepts(space, bag.slot)
        {
            return Ok(false);
        }
        Self::relocate(db, row.id, [(space, bag), (3, equipped)], Some(look))?;
        // 9A9D5A..9A9D92 的确认仍发送命令 19；绑定结果与穿戴必须在同一事务内持久化。
        if matches!(space, 0 | 7)
            && bag.id != 0
            && self
                .equipment
                .item_info(&self.archive, bag.id)?
                .value("[attach type]")
                == "[sealing]"
        {
            db.execute("UPDATE character_items SET sealed=0 WHERE character_id=?1 AND space=3 AND slot=?2 AND item_id=?3",
                params![row.id, equipped.slot, bag.id])?;
        }
        Ok(true)
    }

    /// 唯一键不允许直接对调，负槽只在事务内存在。仅跨穿戴栏时重算透明装扮外观。
    pub(super) fn relocate(
        db: &Connection,
        id: i64,
        [(a, first), (b, second)]: [(u8, Cell); 2],
        look: Option<u32>,
    ) -> Result<()> {
        for (from, slot, to, dest, expected) in [
            (a, i32::from(first.slot), a, -1, first.id),
            (
                b,
                i32::from(second.slot),
                a,
                i32::from(first.slot),
                second.id,
            ),
            (a, -1, b, i32::from(second.slot), first.id),
        ] {
            let changed = db.execute("UPDATE character_items SET space=?4,slot=?5,look=coalesce(?6,look) WHERE character_id=?1 AND space=?2 AND slot=?3 AND item_id=?7",
                params![id,from,slot,to,dest,look.map(|v| if to==3{v}else{0}),expected])?;
            ensure!(changed == usize::from(expected != 0), "stale move");
        }
        Ok(())
    }

    /// 同堆叠多次使用先汇总，全部孔位及数量通过后再写库。
    fn change_sockets(
        &self,
        db: &Connection,
        row: &Stored,
        avatar: Cell,
        command: &Command,
        items: &[(u8, Item, u32)],
        remaining: &mut Vec<(u16, u32)>,
    ) -> Result<std::result::Result<(), u8>> {
        let Some((_, item, _)) = items
            .iter()
            .find(|(s, i, _)| *s == 1 && i.slot == avatar.slot && i.id == avatar.id)
        else {
            return Ok(Err(4));
        };
        let stack = |slot| {
            items
                .iter()
                .find(|(s, i, _)| *s == 0 && i.slot == slot)
                .map(|(_, i, _)| i)
        };
        use dnf_game::inventory::EmblemPlan;
        let plan = match command {
            Command::Inlay { jewels, .. } => EmblemPlan::prepare(&self.equipment, item, jewels, stack),
            Command::AddAvatarSocket { tool_slot, .. } => {
                let Some(tool) = stack(*tool_slot) else {
                    return Ok(Err(22));
                };
                if item.avatar_sockets.iter().any(|&v| v != 0) {
                    return Ok(Err(19));
                }
                if tool.id != wire::avatar::AVATAR_DRILL {
                    return Ok(Err(4));
                }
                if crate::item_attr::locked(db, row.id, 0, *tool_slot)?
                    || !self.equipment.1.stackables.get(&tool.id).is_some_and(|stk|
                        stk.meets_level_and_enabled(row.character.level.into())
                        && stk.usable_jobs.get(row.character.job as usize) == Some(&true))
                {
                    return Ok(Err(17));
                }
                EmblemPlan::drill(&self.equipment, item, tool)
            }
            _ => unreachable!(),
        };
        let Some(plan) = plan else {
            return Ok(Err(17));
        };
        let written = db.execute(
            "UPDATE character_items SET avatar_sockets=?3 WHERE character_id=?1 AND space=1 AND slot=?2 AND item_id=?4 AND avatar_sockets=?5",
            params![row.id, avatar.slot, plan.sockets, avatar.id, item.avatar_sockets],
        )?;
        if written != 1 {
            return Ok(Err(17));
        }
        for &(slot, count) in &plan.remaining {
            let original = stack(slot).context("missing emblem source")?;
            let written = if count == 0 {
                db.execute(
                    "DELETE FROM character_items WHERE character_id=?1 AND space=0 AND slot=?2 AND item_id=?3 AND additional=?4",
                    params![row.id, slot, original.id, original.additional],
                )?
            } else {
                db.execute(
                    "UPDATE character_items SET additional=?5 WHERE character_id=?1 AND space=0 AND slot=?2 AND item_id=?3 AND additional=?4",
                    params![row.id, slot, original.id, original.additional, count],
                )?
            };
            if written != 1 {
                return Ok(Err(17));
            }
        }
        *remaining = plan.remaining;
        Ok(Ok(()))
    }

    /// 只重建身份与属性记录，不重复发送经验或技能通知。
    pub(super) fn worn_frames(
        &self,
        tx: &crate::db::Transaction<'_>,
        row: &Stored,
        actor: u16,
    ) -> Result<Vec<Frame>> {
        let (_, doc) = dnf_pvf::character::Document::for_job(&self.archive, row.character.job)?;
        Ok(self
            .character_frames(tx, row, actor, &doc, false)?
            .into_iter()
            .filter(|f| f.opcode == wire::USERINFO)
            .collect())
    }
}
impl Session {
    /// 同步本人及组队快照；频道名册统一广播变化的身份，避免向同区重复投递。
    fn publish_avatar(&mut self, store: &mut Store, frames: &[Frame]) -> Result<()> {
        self.install_updates(store, frames)
    }

    /// 在空闲读循环及命令前检查到期时间，避免对半包重复解码。
    pub(super) fn check_expiry(&mut self, shared: &Shared) -> Result<()> {
        self.tick_item_locks(shared)?;
        self.sync_premiums(shared)?;
        if let Some(end) = self.outbox.as_ref().and_then(|out| out.take_pickup_expiry())
            && (self.next_expiry == 0 || end < self.next_expiry)
        {
            self.next_expiry = end;
        }
        if self.next_expiry == 0 || self.next_expiry > now()? {
            return Ok(());
        }
        let mut store = shared.actor_store(self.channel,self.actor_id)?;
        store.parties.sync_progress(self);
        let Some(row) = &self.selected else {
            return Ok(());
        };
        let tx = store.database.unchecked_transaction()?;
        let (next, removed, worn, lost_creature) = store.expire(&tx, row.id)?;
        let mut frames = Vec::new();
        // 最后一个实例过期也要发空表，避免下次复用同一槽时沿用其饱食度和名称。
        if lost_creature && self.loading_data.as_ref().is_some_and(|d| !d.creatures.is_empty()) {
            frames.push(store.creature_list(&tx, row.id)?);
        }
        for (space, removed) in removed.into_iter().enumerate() {
            if !removed.is_empty() {
                frames.push(changed(space as u8, removed)?);
            }
        }
        if worn {
            frames.extend(store.worn_frames(&tx, row, self.actor_id)?);
        }
        tx.commit()?;
        self.next_expiry = next;
        self.publish_avatar(&mut store, &frames)?;
        self.sync_item_locks(&mut store, &mut frames, false)?;
        if let Some(q) = &self.outbox {
            for f in frames {
                ensure!(q.queue(&f), "expiry queue full");
            }
        }
        Ok(())
    }

    /// 主背包、宠物栏在城镇和就绪房间共用事务，装扮与镶嵌仍限城镇。
    pub(super) fn avatar(
        &mut self,
        store: &mut Store,
        frame: &Frame,
        updates: &mut Vec<Frame>,
    ) -> Result<Vec<u8>> {
        let failure = if frame.opcode == wire::avatar::SORT_ITEM {
            vec![0, 18, frame.body.first().copied().unwrap_or(u8::MAX)]
        } else if frame.opcode == MOVE_ITEMSPACE {
            vec![
                0,
                0x15,
                frame.body.first().copied().unwrap_or_default(),
                frame.body.get(11).copied().unwrap_or_default(),
            ]
        } else {
            vec![0, 17]
        };
        let (Some(row), Ok((mut cmd, check))) =
            (&self.selected, Command::parse(frame.opcode, &frame.body))
        else {
            return Ok(failure);
        };
        let town = self.area.is_some()
            && self.selecting_dungeon.is_none()
            && self.dungeon.is_none()
            && store.parties.run(self.actor_id).is_none();
        let permitted = town || self.ready_room(store).is_some_and(|(_, combat)| {
            cmd.main_inventory() || (cmd.creature_inventory() && combat.can_use_item(self.actor_id))
        });
        if !store.leases.contains(&row.id) || !permitted {
            return Ok(failure);
        }
        // 第一次成功移动或加载时才固定掩码，拒绝请求不得污染后续连接状态。
        let mask = if let Some(value) = check {
            let data = self
                .loading_data
                .as_ref()
                .context("missing player snapshot")?;
            let mask = value ^ data.inventory_value()?;
            if mask > 0x7fff || self.loading_mask.is_some_and(|known| known != mask) {
                return Ok(failure);
            }
            Some(mask)
        } else {
            self.loading_mask
        };
        let tx = store.database.unchecked_transaction()?;
        let items = store.inventory(&tx, row, true)?;
        let mut remaining = Vec::new();
        if matches!(cmd, Command::Sort { space: 2 } | Command::Cargo { .. }) {
            let Some(area) = &self.area else {
                return Ok(failure);
            };
            let town = dnf_pvf::town::Town::load(&store.archive, area.town)?;
            let (_, map) = dnf_pvf::town::Map::load(&store.archive, town.area(area.area)?)?;
            if dnf_pvf::town::StorageNpc::find(&store.archive, &map)?.is_none() {
                return Ok(failure);
            }
        }
        let mut other = None;
        let (space, cells) = match &cmd {
            Command::Sort { space } => {
                let list = store.compact_inventory(&tx, row.id, &items, *space)?;
                updates.push(Frame {
                    kind: 0,
                    opcode: wire::inventory::ITEM_LIST,
                    body: list.body(true)?,
                });
                tx.commit()?;
                self.publish_avatar(store, updates)?;
                self.sync_item_locks(store, updates, true)?;
                return Ok(vec![1, *space]);
            }
            Command::Cargo {
                from,
                source,
                to,
                destination,
                amount,
            } => {
                let Some(slots) = store.move_cargo(
                    &tx,
                    row.id,
                    &items,
                    (*from, *source),
                    (*to, *destination),
                    *amount,
                )?
                else {
                    return Ok(failure);
                };
                if from == to {
                    (*from, vec![source.slot, destination.slot])
                } else {
                    other = Some((*to, slots));
                    (*from, vec![source.slot])
                }
            }
            Command::Equip { bag, equipped } => {
                if !store.exchange(&tx, row, 0, *bag, *equipped, &items)? {
                    return Ok(failure);
                }
                (0, vec![bag.slot])
            }
            Command::Move { bag, equipped, .. } => {
                let space = if (19..=22).contains(&equipped.slot) { 7 } else { 1 };
                if !store.exchange(&tx, row, space, *bag, *equipped, &items)? {
                    return Ok(failure);
                }
                (space, vec![bag.slot])
            }
            Command::Swap {
                space,
                destination,
                source,
            } => {
                for &(cell, target) in &[(source, destination), (destination, source)] {
                    if crate::item_attr::locked(&tx, row.id, *space, cell.slot)?
                        || !matches_cell(&items, *space, *cell)
                        || (cell.id != 0
                            && !dnf_game::inventory::destination(
                                &store.equipment,
                                &store.archive,
                                cell.id,
                            )?
                            .accepts(*space, target.slot))
                    {
                        return Ok(failure);
                    }
                }
                Store::relocate(
                    &tx,
                    row.id,
                    [(*space, *destination), (*space, *source)],
                    None,
                )?;
                (*space, vec![destination.slot, source.slot])
            }
            Command::Inlay { avatar, .. } | Command::AddAvatarSocket { avatar, .. } => {
                if crate::item_attr::locked(&tx, row.id, 1, avatar.slot)? {
                    return Ok(failure);
                }
                match store.change_sockets(&tx, row, *avatar, &cmd, &items, &mut remaining) {
                    Ok(Ok(())) => {}
                    Ok(Err(code)) if matches!(cmd, Command::AddAvatarSocket { .. }) => {
                        return Ok(vec![0, code]);
                    }
                    Ok(Err(_)) => return Ok(failure),
                    Err(error) => {
                        // MySQL 可能在已写入孔位后拒绝扣料。回滚成功才允许原连接重试。
                        tx.rollback()?;
                        server_error!("装扮孔位事务回滚 角色 {}：{error:#}", row.id);
                        return Ok(failure);
                    }
                }
                (1, vec![avatar.slot])
            }
        };
        let after = store.inventory(&tx, row, true)?;
        let lookup = |space, slot| {
            after
                .iter()
                .find(|(s, i, _)| *s == space && i.slot == slot)
                .map_or_else(
                    || Item {
                        slot,
                        id: u32::MAX,
                        ..Default::default()
                    },
                    |(_, i, _)| i.clone(),
                )
        };
        updates.push(changed(
            space,
            cells
                .into_iter()
                .map(|slot| {
                    let mut item = lookup(space, slot);
                    if space == 1 && item.id != u32::MAX && item.avatar_sockets.is_empty() {
                        item.avatar_sockets.resize(30, 0);
                    }
                    item
                })
                .collect(),
        )?);
        if let Some((target, slots)) = other {
            // 命令 19 返回实际写入的首槽，可能与请求中的空格不同。
            if let Command::Cargo { destination, .. } = &mut cmd {
                destination.slot = slots[0];
            }
            updates.push(changed(
                target,
                slots.into_iter().map(|slot| lookup(target, slot)).collect(),
            )?);
        }
        if matches!(cmd, Command::Equip { .. } | Command::Move { .. }) {
            updates.extend(store.worn_frames(&tx, row, self.actor_id)?);
            if space == 7 {
                // 188 只为新出战实例恢复自身未过期的饲料效果，普通换装不重发计时物品。
                if matches!(cmd, Command::Move { equipped: Cell { slot: 19, .. }, .. }) {
                    crate::timed_items::restore_effects(&tx, row.id, updates, true)?;
                }
                updates.push(crate::quest::available(
                    store,
                    &tx,
                    row.id,
                    row.character.level,
                )?);
            }
        }
        let body = cmd.success(&remaining);
        // 214 回传余量，219 回传需扣一件的来源槽。提交前先在快照副本上验证，避免旧校验值进入下次移动或进图。
        let inventory = if !remaining.is_empty() {
            let mut inventory = self
                .loading_data
                .as_ref()
                .context("missing player snapshot")?
                .inventory
                .clone();
            wire::avatar::Reply::read(&cmd, &body)?.apply(&mut inventory)?;
            Some(inventory)
        } else {
            None
        };
        tx.commit()?;
        if let (Some(data), Some(inventory)) = (&mut self.loading_data, inventory) {
            data.inventory = inventory;
        }
        self.loading_mask = mask;
        self.publish_avatar(store, updates)?;
        self.sync_item_locks(store, updates, false)?;
        Ok(body)
    }
}

#[cfg(test)]
#[path = "avatar_creature_test.rs"]
mod creature_test;
