//! QuestsHandler 与 QuestRules.BuildItemQuestReward。所有材料和技能由频道从任务定义生成。
use crate::{Session, Store};
use anyhow::{Context, Result, ensure};
use dnf_protocol::{
    Frame,
    inventory::{Item, ItemList, Material},
    quest::*,
};
mod career;
#[cfg(all(debug_assertions, not(feature = "packaged")))]
mod gm;
mod letters;
#[cfg(test)]
#[path = "quest/audit_test.rs"]
mod audit;
use dnf_pvf::quest::{Grade, Objective, QuestCharacter};
use dnf_pvf::quest::{QuestEvent, RewardType};
use rand::Rng;
use crate::db::{Connection, OptionalExtension, params};
use std::collections::BTreeSet;

/// 满级角色没有击杀经验时仍需处理任务，按角色主键前缀查找。
pub(crate) fn has_active(db: &Connection, id: i64) -> Result<bool> {
    Ok(db
        .prepare_cached("SELECT 1 FROM character_quests WHERE character_id=?1 LIMIT 1")?
        .exists([id])?)
}

impl Store {
    /// 与本次击杀、结算共用事务。只检查角色的已接任务，物品通知仅发给获得者。
    pub(crate) fn advance_quests(
        &self,
        tx: &crate::db::Transaction,
        row: &crate::Stored,
        event: QuestEvent,
        frames: &mut Vec<Frame>,
    ) -> Result<()> {
        let active=tx.prepare_cached("SELECT quest_id,progress FROM character_quests WHERE character_id=?1 ORDER BY rowid")?
            .query_map([row.id],|r|Ok((r.get::<_,u16>(0)?,r.get::<_,u32>(1)?)))?.collect::<crate::db::Result<Vec<_>>>()?;
        let mut rng = rand::rng();
        for (id, progress) in active {
            let Some(q) = self.quests.get(&id) else {
                continue;
            };
            if q.definition.creature_kind.is_some() {
                let Some(pet) = self.creature(tx, row.id)? else {
                    continue;
                };
                if !q.creature_matches(Some((pet.kind, pet.level))) || !pet.bound(tx, row.id, id)? {
                    continue;
                }
            }
            let mut drops = event.drops(&q.definition);
            let clear = matches!(event, QuestEvent::Cleared(_));
            while !drops.is_empty() {
                // 通关顺序遍历，击杀先均匀抽行。抽到已达持有上限的行才重抽。
                let index = if clear {
                    0
                } else {
                    rng.random_range(0..drops.len())
                };
                let [key, trials, chance, limit] = drops.remove(index);
                let key = u32::try_from(key)?;
                let route = dnf_game::inventory::destination(&self.equipment, &self.archive, key)?;
                let trials = if clear && !route.stackable { 1 } else { trials };
                let mut count = u32::try_from(
                    (0..trials)
                        .filter(|_| {
                            let roll = rng.random_range(0..100);
                            if clear { roll <= chance } else { roll < chance }
                        })
                        .count(),
                )?;
                if count == 0 {
                    if clear { continue } else { break }
                }
                if limit >= 0 {
                    let held=tx.query_row("SELECT COALESCE(SUM(additional),0) FROM character_items WHERE character_id=?1 AND space=?2 AND item_id=?3",
                        params![row.id,route.space,key],|r|r.get::<_,u64>(0))?;
                    count = count.min(u32::try_from(u64::try_from(limit)?.saturating_sub(held))?);
                    if count == 0 {
                        continue;
                    }
                }
                let seed = if route.stackable {
                    0
                } else {
                    crate::item_attr::new_equipment_quality_seed(&mut rng)
                };
                if let Some(frame) = self.store_item(tx, row, key, count, seed, 0)? {
                    frames.push(frame)
                }
                if !clear {
                    break;
                }
            }
            let next = event.advance(&q.objective, progress);
            if next != progress {
                ensure!(tx.execute("UPDATE character_quests SET progress=?1 WHERE character_id=?2 AND quest_id=?3 AND progress=?4",
                    params![next,row.id,id,progress])?==1,"quest changed during settlement");
            }
        }
        Ok(())
    }
}

/// 已接任务另表存放，避免未交付的进度误入已完成位图。
pub(super) fn schema(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS character_quests(
    character_id INTEGER NOT NULL REFERENCES characters ON DELETE CASCADE,
    quest_id INTEGER NOT NULL,progress INTEGER NOT NULL,PRIMARY KEY(character_id,quest_id));
    CREATE TABLE IF NOT EXISTS quest_letters(
    mail_id INTEGER PRIMARY KEY REFERENCES character_mail(id) ON DELETE CASCADE,
    quest_id INTEGER NOT NULL,title TEXT NOT NULL,attachment INTEGER NOT NULL,amount INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS character_daily_refresh(
    character_id INTEGER PRIMARY KEY REFERENCES characters ON DELETE CASCADE,quest_day INTEGER NOT NULL);",
    )?;
    // 重复任务不写选角完成位，仅为本机批量命令保留一次发奖记录。
    #[cfg(all(debug_assertions, not(feature = "packaged")))]
    db.execute_batch("CREATE TABLE IF NOT EXISTS gm_repeat_rewards(
        character_id INTEGER NOT NULL REFERENCES characters ON DELETE CASCADE,
        quest_id INTEGER NOT NULL,PRIMARY KEY(character_id,quest_id));")?;
    Ok(())
}

/// CharacterStore.RefreshDailyQuests 首次只登记日期。跨日清理日常完成位，保留进行中任务。
pub(super) fn refresh_daily(store: &Store, db: &Connection, id: i64) -> Result<()> {
    let day = crate::stamina::day(crate::avatar::now()?);
    let previous = db
        .prepare_cached("SELECT quest_day FROM character_daily_refresh WHERE character_id=?1")?
        .query_row([id], |r| r.get::<_, i64>(0))
        .optional()?;
    if previous.is_some_and(|old| old >= day) {
        return Ok(());
    }
    if previous.is_some() {
        let mut remove = db.prepare_cached(
            "DELETE FROM character_completed_quests WHERE character_id=?1 AND quest_id=?2",
        )?;
        for q in store
            .quests
            .values()
            .filter(|q| q.definition.grade == Some(Grade::Daily))
        {
            remove.execute(params![id, q.id])?;
        }
    }
    db.execute("INSERT INTO character_daily_refresh VALUES(?1,?2) ON CONFLICT(character_id) DO UPDATE SET quest_day=excluded.quest_day",params![id,day])?;
    Ok(())
}

/// RequestPackets 在已完成位图前发送十组编号和进度。
pub(super) fn selection(db: &Connection, id: i64, out: &mut Vec<u8>) -> Result<()> {
    let rows = db
        .prepare(
            "SELECT quest_id,progress FROM character_quests WHERE character_id=?1 ORDER BY rowid",
        )?
        .query_map([id], |r| Ok((r.get::<_, u16>(0)?, r.get::<_, u32>(1)?)))?
        .collect::<crate::db::Result<Vec<_>>>()?;
    ensure!(rows.len() <= 10, "quest list overflow");
    for &(key, progress) in &rows {
        out.extend(key.to_le_bytes());
        out.extend(progress.to_le_bytes());
    }
    for _ in rows.len()..10 {
        out.extend([255, 255, 255, 255, 0, 0]);
    }
    Ok(())
}

/// 先按已完成记录选择替代组，再追加玩家指定的一件可选奖励。
fn reward_items(q: &dnf_pvf::quest::Quest, done: &BTreeSet<u16>, choice: usize) -> Option<Vec<[u32; 2]>> {
    let mut items = q.items(done);
    if !q.definition.choices.is_empty() {
        items.push(*q.definition.choices.get(choice)?);
    }
    Some(items)
}

/// 完成邮件、在途任务及其宠物绑定、完成记录与奖励共同提交。
fn record_completion(store: &Store, db: &Connection, id: i64, q: &dnf_pvf::quest::Quest) -> Result<()> {
    store.post_quest_mail(db, id, &q.definition)?;
    db.prepare_cached("DELETE FROM character_quests WHERE character_id=?1 AND quest_id=?2")?
        .execute(params![id, q.id])?;
    if q.definition.grade != Some(Grade::NormalyRepeat) {
        db.prepare_cached("INSERT INTO character_completed_quests VALUES(?1,?2)")?
            .execute(params![id, q.id])?;
    }
    Ok(())
}

/// 读取已完成记录供接取、提交和刷新可接取列表共用。
fn completed(db: &Connection, id: i64) -> Result<BTreeSet<u16>> {
    Ok(db
        .prepare("SELECT quest_id FROM character_completed_quests WHERE character_id=?1")?
        .query_map([id], |r| r.get(0))?
        .collect::<crate::db::Result<_>>()?)
}

/// 通知和命令均读取同一事务内的职业、成长、决斗等级与活动任务。
fn context(
    store: &Store,
    db: &Connection,
    id: i64,
    level: u8,
) -> Result<(QuestCharacter, BTreeSet<u16>)> {
    let expert = crate::enchant::expert(db, id)?.0;
    let creature = store.creature(db, id)?.map(|p| (p.kind, p.level));
    let actor = db.query_row(
        "SELECT job,grow_type,pvp_grade FROM characters WHERE character_id=?1",
        [id],
        |row| {
            Ok(QuestCharacter {
                level,
                expert,
                job: row.get(0)?,
                growth: row.get(1)?,
                pvp_grade: row.get(2)?,
                creature,
            })
        },
    )?;
    let active = db
        .prepare("SELECT quest_id FROM character_quests WHERE character_id=?1")?
        .query_map([id], |r| r.get(0))?
        .collect::<crate::db::Result<_>>()?;
    Ok((actor, active))
}

/// WorldAndPvpPackets.BuildAcceptableQuests 使用一字节等级、两字节数量和编号。
pub(super) fn available(store: &Store, db: &Connection, id: i64, level: u8) -> Result<Frame> {
    let done = completed(db, id)?;
    let (actor, active) = context(store, db, id, level)?;
    let keys = store
        .quests
        .values()
        .filter(|q| q.available(actor, &done, |k| active.contains(&k)) && !active.contains(&q.id))
        .map(|q| q.id)
        .collect::<Vec<_>>();
    let mut body = vec![level];
    body.extend(u16::try_from(keys.len())?.to_le_bytes());
    for k in keys {
        body.extend(k.to_le_bytes());
    }
    Ok(Frame {
        kind: 0,
        opcode: ACCEPTABLE_QUEST_LIST,
        body,
    })
}

impl Session {
    /// QuestsHandler 343..398 分别核对当前地图清场和整场地下城通关。
    /// 评分还需达到 SettlementHandler 保存的队长结算分。此入口不承担交付或库存写入。
    fn confirm_clear_metric(
        &self,
        store: &Store,
        key: u16,
        objective: &Objective,
        request: Request,
    ) -> Result<Option<u32>> {
        let Some(row) = &self.selected else {
            return Ok(None);
        };
        if !store.leases.contains(&row.id) || !self.room_ready(store) {
            return Ok(None);
        }
        let (entry, combat) = match store.parties.run(self.actor_id) {
            Some(crate::party::Run::Dungeon { entry, combat, .. }) => {
                (entry.as_ref(), combat.as_ref())
            }
            _ => {
                let Some(instance) = &self.dungeon else {
                    return Ok(None);
                };
                (&instance.entry, &instance.combat)
            }
        };
        if let Request::Building(_, bit) = request {
            let Some(layout) = entry.layout() else {
                return Ok(None);
            };
            let Some(progress) = store
                .database
                .query_row(
                    "SELECT progress FROM character_quests WHERE character_id=?1 AND quest_id=?2",
                    params![row.id, key],
                    |r| r.get::<_, u32>(0),
                )
                .optional()?
            else {
                return Ok(None);
            };
            let next = objective.building_progress(
                progress,
                layout.info.dungeon_index,
                entry.difficulty(),
                bit,
            );
            if next == progress {
                return Ok(None);
            }
            return Ok((store.database.execute("UPDATE character_quests SET progress=?1 WHERE character_id=?2 AND quest_id=?3 AND progress=?4",params![next,row.id,key,progress])?==1).then_some(next));
        }
        match *objective {
            Objective::ClearMap { map, escort } => {
                if escort.is_some_and(|template| {
                    combat
                        .map_apcs
                        .values()
                        .filter(|&&n| u32::from(n) == template)
                        .count()
                        != 1
                }) || combat.has_required_monsters()
                    || entry.room().is_none_or(|r| u32::from(r.map_index) != map)
                {
                    return Ok(None);
                }
            }
            Objective::ConditionUnderClear {
                dungeon,
                difficulty,
                condition,
            } if objective.client_metric() => {
                let Some(layout) = entry.layout() else {
                    return Ok(None);
                };
                let index = i32::from(layout.info.dungeon_index);
                if !combat.cleared()
                    || index == 0
                    || (dungeon != -1 && dungeon != index)
                    || difficulty > i32::from(entry.difficulty())
                {
                    return Ok(None);
                }
                if let dnf_pvf::quest::ClearCondition::Rank(n) = condition
                    && combat.quest_score.is_none_or(|score| u32::from(score) < n)
                {
                    return Ok(None);
                }
            }
            _ => return Ok(None),
        }
        Ok((store.database.execute(
            "UPDATE character_quests SET progress=0 WHERE character_id=?1 AND quest_id=?2",
            params![row.id, key],
        )? == 1)
            .then_some(0))
    }

    /// 任务进度为零才允许交付。收集任务在触发和完成时各校验一次未锁定库存。
    pub(super) fn quest(
        &mut self,
        store: &mut Store,
        frame: &Frame,
        updates: &mut Vec<Frame>,
    ) -> Result<Vec<u8>> {
        let deny = vec![
            0,
            match frame.opcode {
                ACCEPT_QUEST => 0x12,
                GIVEUP_QUEST => 0x13,
                _ => 0x16,
            },
        ];
        let Ok(request) = Request::parse(frame.opcode, &frame.body) else {
            return Ok(deny);
        };
        self.quest_request(store,request,updates,deny,false)
    }

    /// 普通请求和本机 GM 使用同一事务结算职业、物品、经验及完成记录。
    fn quest_request(&mut self, store:&mut Store, request:Request, updates:&mut Vec<Frame>, deny:Vec<u8>, gm:bool) -> Result<Vec<u8>> {
        let key = request.id();
        let Some(q) = store.quests.get(&key) else {
            return Ok(deny);
        };
        let Some(id) = self.item_owner(store) else {
            if matches!(request, Request::Trigger(_, true) | Request::Building(..))
                && let Some(progress) =
                    self.confirm_clear_metric(store, key, &q.objective, request)?
            {
                let mut body = vec![1];
                body.extend(key.to_le_bytes());
                body.extend(progress.to_le_bytes());
                return Ok(body);
            }
            return Ok(deny);
        };
        if matches!(request, Request::Building(..)) {
            return Ok(deny);
        }
        let mut row = self.selected.clone().context("missing quest character")?;
        let data = self
            .loading_data
            .as_ref()
            .context("missing quest inventory")?;
        let tx = store.database.unchecked_transaction()?;
        let mut frames = Vec::new();
        let result = self.prepare_quest(store, &tx, &mut row, request, &mut frames, deny.clone(), gm)
            .and_then(|body| {
                if body.first() == Some(&1) && !frames.is_empty() {
                    let mut preview = data.clone();
                    for f in &frames {
                        preview.receive(f.opcode, &f.body)?;
                    }
                }
                Ok(body)
            });
        let body = match result {
            Ok(body) if body.first() == Some(&1) => body,
            Ok(rejected) => return Ok(rejected),
            Err(error) => {
                // 只对明确回滚的请求回复任务失败。提交结果不明或提交后同步失败不能伪报拒绝。
                tx.rollback()?;
                server_error!("任务事务回滚 角色 {id} 请求 {request:?}：{error:#}");
                return Ok(deny);
            }
        };
        tx.commit().with_context(|| format!("提交任务 {key} 失败"))?;
        self.selected = Some(row);
        self.install_updates(store, &frames)?;
        // 接取任务的补给已随命令回复下发，只在服务端同步背包。
        if !matches!(request, Request::Accept(_)) {
            updates.extend(frames);
        }
        Ok(body)
    }

    /// 在一次事务内准备应答和通知，成功提交前不替换在线角色或发送任何奖励。
    fn prepare_quest(
        &self,
        store: &Store,
        tx: &crate::db::Transaction<'_>,
        row: &mut crate::Stored,
        request: Request,
        frames: &mut Vec<Frame>,
        deny: Vec<u8>,
        gm: bool,
    ) -> Result<Vec<u8>> {
        let key = request.id();
        let q = &store.quests[&key];
        let id = row.id;
        let data = self.loading_data.as_ref().context("missing quest inventory")?;
        refresh_daily(store, tx, id)?;
        let progress = tx
            .query_row(
                "SELECT progress FROM character_quests WHERE character_id=?1 AND quest_id=?2",
                params![id, key],
                |r| r.get::<_, u32>(0),
            )
            .optional()?;
        let mut body = vec![1];
        body.extend(key.to_le_bytes());
        let (actor, active) = context(store, tx, id, row.character.level)?;
        let done = completed(tx, id)?;
        if matches!(request, Request::GiveUp(_)) {
            if q.definition.cant_giveup == Some(true) || progress == Some(0) {
                return Ok(deny);
            }
            if tx.execute(
                "DELETE FROM character_quests WHERE character_id=?1 AND quest_id=?2",
                params![id, key],
            )? != 1
            {
                return Ok(deny);
            }
            frames.push(available(store, tx, id, row.character.level)?);
        } else {
            if matches!(request, Request::Accept(_)) {
                if !q.available(actor, &done, |k| active.contains(&k)) {
                    return Ok(deny);
                }
                if progress.is_some() {
                    return Ok(deny);
                }
                if active.len() >= 10 {
                    return Ok(vec![0, 0x17]);
                }
                let initial = q.objective.initial_progress();
                tx.execute(
                    "INSERT INTO character_quests VALUES(?1,?2,?3)",
                    params![id, key, initial],
                )?;
                if q.definition.creature_kind.is_some() {
                    let Some(pet) = store.creature(tx, id)? else {
                        return Ok(deny);
                    };
                    tx.execute(
                        "INSERT INTO creature_quests VALUES(?1,?2,?3)",
                        params![id, key, pet.uid],
                    )?;
                }
                body.extend(initial.to_le_bytes());
                // CharacterStore.AcceptQuest 逐种补足缺口，放弃重接不重复赠送。
                let mut supplies = std::collections::BTreeMap::<u32, u32>::new();
                for &[item, count] in &q.definition.acceptance {
                    let sum = supplies.entry(item).or_default();
                    *sum = sum.checked_add(count).context("quest supply overflow")?;
                }
                let mut slots = std::collections::BTreeMap::new();
                for (item, count) in supplies {
                    let held=tx.query_row("SELECT COALESCE(SUM(additional),0) FROM character_items WHERE character_id=?1 AND space=0 AND slot>=3 AND item_id=?2",params![id,item],|r|r.get::<_,u64>(0))?;
                    let missing = u64::from(count).saturating_sub(held);
                    if missing == 0 {
                        continue;
                    }
                    let Ok(route) =
                        dnf_game::inventory::destination(&store.equipment, &store.archive, item)
                    else {
                        return Ok(deny);
                    };
                    if route.space != 0 || !route.stackable {
                        return Ok(deny);
                    }
                    let Some(frame) =
                        store.store_item(tx, row, item, missing.try_into()?, 0, 0)?
                    else {
                        return Ok(deny);
                    };
                    for m in ItemList::parse(&frame.body, false)?.items {
                        slots.insert(m.slot, m);
                    }
                    frames.push(frame);
                }
                body.push(slots.len().try_into()?);
                for m in slots.into_values() {
                    body.extend(m.slot.to_le_bytes());
                    body.extend(m.id.to_le_bytes());
                    body.extend(m.additional.to_le_bytes());
                }
                return Ok(body);
            }
            if gm && done.contains(&key) { return Ok(deny); }
            let Some(progress) = (if gm {Some(0)} else {progress}) else {
                return Ok(deny);
            };
            let creature = if q.definition.creature_kind.is_some() {
                let Some(pet) = store.creature(tx, id)? else {
                    return Ok(deny);
                };
                if !q.creature_matches(actor.creature) || !pet.bound(tx, id, key)? {
                    return Ok(deny);
                }
                Some(pet)
            } else {
                None
            };
            let (choice, times) = match request {
                Request::Finish(_, choice, times) => {
                    if creature.is_some() && times != 1 {
                        return Ok(deny);
                    }
                    if times != 1
                        && (q.definition.grade != Some(Grade::NormalyRepeat)
                            || !matches!(q.objective, Objective::Seeking(_)))
                    {
                        return Ok(deny);
                    }
                    (usize::from(choice), u32::from(times))
                }
                _ => (0, 1),
            };
            let mut costs = vec![];
            let mut equipment_costs = Vec::new();
            let mut currency_costs = Vec::new();
            let mut ready = match &q.objective {
                // 5536B3 另行比较交付人，命令 35 本身不携带 NPC 编号。
                Objective::Meet(_) => true,
                Objective::PvpRank(rank) => actor.pvp_grade >= *rank,
                Objective::Seeking(_) => true,
                _ => progress == 0,
            };
            if !gm && let Objective::Seeking(items) = &q.objective {
                let Some(bag) = data.inventory.spaces.get(&0) else {
                    return Ok(deny);
                };
                let mut totals = std::collections::BTreeMap::<u32, u32>::new();
                for &(item, count) in items {
                    let n = totals.entry(item).or_default();
                    let Some(total) = count.checked_mul(times).and_then(|v| n.checked_add(v))
                    else {
                        return Ok(deny);
                    };
                    *n = total;
                }
                for (item, count) in totals {
                    if matches!(item, 0 | 2) {
                        let slot = u16::try_from(item)?;
                        ready &= data
                            .inventory
                            .currency(slot)
                            .is_some_and(|value| value >= count);
                        currency_costs.push(Material {
                            slot,
                            id: item,
                            amount: count,
                        });
                        continue;
                    }
                    // 416DFD..416E96 对装备移除整个槽，只有堆叠物品按数量扣减。
                    if store.equipment.0.contains_key(&item) {
                        let route = dnf_game::inventory::destination(&store.equipment, &store.archive, item)?;
                        let mut left = count;
                        for m in bag.values().filter(|m| m.id == item && route.accepts(0, m.slot)) {
                            if crate::item_attr::locked(tx, id, 0, m.slot)? {
                                continue;
                            }
                            equipment_costs.push(m);
                            left -= 1;
                            if left == 0 {
                                break;
                            }
                        }
                        ready &= left == 0;
                    } else if let Some(rows) = store.material_costs(tx, id, item, count, bag.values())? {
                        costs.extend(rows);
                    } else {
                        ready = false;
                        break;
                    }
                }
            }
            if let Request::Trigger(_, value) = request {
                // 击杀和通关的位域只允许由战斗事务更新，不能被客户端的布尔标志覆盖。
                if matches!(
                    q.objective,
                    Objective::Hunt(_)
                        | Objective::ConditionUnderClear { .. }
                        | Objective::ClearMap { .. }
                ) {
                    if !value || progress != 0 {
                        return Ok(deny);
                    }
                    body.extend(progress.to_le_bytes());
                    return Ok(body);
                }
                if ready != value {
                    return Ok(deny);
                }
                let next = u32::from(!value);
                tx.execute(
                    "UPDATE character_quests SET progress=?3 WHERE character_id=?1 AND quest_id=?2",
                    params![id, key, next],
                )?;
                body.extend(next.to_le_bytes());
                return Ok(body);
            }
            if (!gm && (!ready || progress != 0)) || (q.definition.job_change == Some(20) && actor.expert != 0)
            {
                return Ok(deny);
            }
            let Some(mut rewards) = reward_items(q, &done, choice) else {
                return Ok(deny);
            };
            let (experience, gold) = q.basic_reward(actor.level, &rewards)?;
            let Some(gold) = gold.checked_mul(times) else {
                return Ok(deny);
            };
            for [_, count] in &mut rewards {
                let Some(total) = count.checked_mul(times) else {
                    return Ok(deny);
                };
                *count = total;
            }
            if !crate::dungeon::consume_stacks(tx, id, data, &costs)? {
                return Ok(deny);
            }
            let mut changed = Material::remaining(&costs, &data.inventory)?.items;
            for m in equipment_costs {
                if !crate::item_attr::remove_equipment(tx, id, 0, m)? {
                    return Ok(deny);
                }
                costs.push(Material { slot: m.slot, id: m.id, amount: 1 });
                changed.push(Item { slot: m.slot, id: u32::MAX, ..Default::default() });
            }
            if gold != 0 || !currency_costs.is_empty() {
                let (Some(old_gold), Some(old_win)) =
                    (data.inventory.currency(0), data.inventory.currency(2))
                else {
                    return Ok(deny);
                };
                let (mut balance, mut win) = (old_gold, old_win);
                for m in &currency_costs {
                    let value = if m.slot == 0 { &mut balance } else { &mut win };
                    let Some(next) = value.checked_sub(m.amount) else {
                        return Ok(deny);
                    };
                    *value = next;
                }
                let Some(balance) = balance.checked_add(gold) else {
                    return Ok(deny);
                };
                if tx.execute("UPDATE character_progress SET gold=?1,win_points=?2 WHERE character_id=?3 AND gold=?4 AND win_points=?5",
                    params![balance,win,id,old_gold,old_win])?!=1{return Ok(deny)}
                for (slot, additional, old) in [(0, balance, old_gold), (2, win, old_win)] {
                    if additional != old {
                        changed.push(Item {
                            additional,
                            ..data.inventory.spaces[&0][&slot].clone()
                        });
                    }
                }
                costs.extend(currency_costs);
            }
            let (award, mut progress_frames) =
                store.stage_experience(tx, row, self.actor_id, experience, 0, None)?;
            let seeking = matches!(q.objective, Objective::Seeking(_));
            body.push(q.definition.kind.context("missing quest type")? as u8);
            // 416EDA、A222D3 和 QuestRules.BuildItemQuestReward，地狱挑战横幅占用经验行。
            let display_exp = if q.definition.reward_type == RewardType::HellChallenge {
                0
            } else {
                award.gained
            };
            body.extend(display_exp.to_le_bytes());
            if seeking {
                body.push(costs.len().try_into()?);
                for c in costs {
                    body.push(0);
                    body.extend(c.slot.to_le_bytes());
                    body.extend(c.amount.to_le_bytes());
                }
            }
            if matches!(
                q.definition.reward_type,
                RewardType::GrowType | RewardType::AwakeningType
            ) {
                let Some((payload, updates)) = store.change_career(
                    tx,
                    row,
                    self.actor_id,
                    q.definition.reward_type,
                    q.definition.reward_data[0].try_into()?,
                    actor.expert,
                )?
                else {
                    return Ok(deny);
                };
                body.extend(payload);
                progress_frames.retain(|f| f.opcode == dnf_protocol::town::CITRIS_NOTIFICATION_4);
                progress_frames.extend(updates);
            } else if q.definition.reward_type == RewardType::CreatureEvolution {
                let Some(pet) = creature else { return Ok(deny) };
                if !store.evolve(tx, id, pet, q.definition.reward_data[0])? {
                    return Ok(deny);
                }
                body.push(10);
                progress_frames.extend(store.worn_frames(tx, row, self.actor_id)?);
            } else if let Some(job) = q.profession {
                store.assign_expert(tx, row, job)?;
                let doc = store
                    .character_documents
                    .get(&row.character.job)
                    .context("missing CHR")?;
                let info = store.skill_info(tx, row, doc)?;
                let table = store.equipment.1.expert_job(job).context("missing EXJ")?;
                body.extend([20, job, table.skills.len().try_into()?]);
                for &(skill, _) in &table.skills {
                    body.extend(
                        info.skills
                            .iter()
                            .find(|v| u32::from(v[1]) == skill)
                            .context("missing quest skill")?,
                    );
                }
                body.push(0);
                frames.extend(
                    store
                        .character_frames(tx, row, self.actor_id, doc, false)?
                        .into_iter()
                        .filter(|f| {
                            f.opcode == dnf_protocol::USERINFO && f.body.first() == Some(&0)
                        }),
                );
                frames.push(Frame {
                    kind: 0,
                    opcode: dnf_protocol::skill::SKILL_INFO,
                    body: info.body()?,
                });
                frames.push(if job == 3 {
                    crate::production::machine_info(tx, id)?
                } else {
                    crate::enchant::recipes(tx, id)?
                });
            } else {
                // 扣料后使用事务内的实际槽位分配奖励，包括被消耗腾出的栏位。
                let mut grants = std::collections::BTreeMap::new();
                if !changed.is_empty() {
                    frames.push(crate::avatar::changed(0, std::mem::take(&mut changed))?);
                }
                for [key, count] in rewards {
                    if key == 0 || count == 0 {
                        continue;
                    }
                    let Ok(route) =
                        dnf_game::inventory::destination(&store.equipment, &store.archive, key)
                    else {
                        return Ok(deny);
                    };
                    // 416FE5 通过 483B40 从物品类型取空间，宠物装备走空间 7。
                    let seed = if route.stackable {
                        0
                    } else {
                        crate::item_attr::new_equipment_quality_seed(&mut rand::rng())
                    };
                    let Some(update) = store.store_item(tx, row, key, count, seed, 0)? else {
                        return Ok(deny);
                    };
                    let list = ItemList::parse(&update.body, false)?;
                    for item in list.items {
                        grants.insert((list.space, item.slot), item);
                    }
                    frames.push(update);
                }
                body.extend([0, u8::try_from(grants.len() + usize::from(gold != 0))?]);
                if gold != 0 {
                    body.extend([0; 6]);
                    body.extend(gold.to_le_bytes());
                    body.extend([0; 3]);
                }
                for item in grants.into_values() {
                    body.extend(item.slot.to_le_bytes());
                    body.extend(item.id.to_le_bytes());
                    body.extend(item.additional.to_le_bytes());
                    body.push(item.enhance_type);
                    body.extend(item.enhance_value.to_le_bytes());
                }
            }
            record_completion(store, tx, id, q)?;
            if !changed.is_empty() {
                frames.push(crate::avatar::changed(0, changed)?);
            }
            frames.extend(progress_frames);
            frames.push(available(store, tx, id, row.character.level)?);
        }
        Ok(body)
    }
}
