//! 本机批量交付。复用正式任务目录、奖励、成长、库存和选角完成位，不模拟逐条点击。
use super::*;
use dnf_game::{character::experience::CHARACTER_LEVEL_LIMIT, inventory};
use dnf_protocol::dungeon::{DUNGEON_PERMISSIONS, MAX_DIFFICULTY, permissions_body};
use dnf_pvf::{appearance::numbered_paths, quest::Quest, town::WorldMap};
use crate::db::Transaction;

/// 转职前几步可能只有基础职业限制。由实际转职、副职业奖励向前追溯，不能据编号猜分支。
fn chosen_branches(store: &Store, actor: QuestCharacter) -> BTreeSet<u16> {
    let growth = actor.growth & 15;
    let mut pending = Vec::new();
    for q in store.quests.values() {
        let d = &q.definition;
        let selected = match d.reward_type {
            RewardType::GrowType => {
                growth != 0
                    && d.reward_data[0] == i32::from(growth)
                    && q.matches_character(QuestCharacter { growth: 0, ..actor })
            }
            RewardType::ExpertJob => actor.expert != 0 && q.profession == Some(actor.expert),
            _ => false,
        };
        if selected {
            pending.push(q.id);
        }
    }
    let mut chosen = BTreeSet::new();
    while let Some(key) = pending.pop() {
        if let Some(q) = store.quests.get(&key)
            && matches!(q.definition.job_change, Some(1 | 20))
            && chosen.insert(key)
        {
            pending.extend(q.definition.prerequisites.iter().flatten().copied());
        }
    }
    chosen
}

/// 已选职业只补对应历史，觉醒按转职后、觉醒前的身份核对。宠物仍须匹配出战实例。
fn belongs(q: &Quest, actor: QuestCharacter, branches: &BTreeSet<u16>) -> bool {
    match q.definition.job_change {
        Some(1 | 20) => branches.contains(&q.id),
        Some(2) => {
            actor.growth & 15 != 0
                && q.matches_character(QuestCharacter {
                    growth: actor.growth & 15,
                    ..actor
                })
        }
        _ => q.matches_character(actor) && q.creature_matches(actor.creature),
    }
}

/// 先排前置和单向互斥。例如新链需在旧链之前提交，旧链才会取到替代奖励。
/// GM 可跨过目录外的隐藏前置，但不会写入隐藏任务，也不能跨到其他职业的前置链。
fn delivery_order(
    store: &Store,
    actor: QuestCharacter,
    done: &BTreeSet<u16>,
    active: &BTreeSet<u16>,
    repeats: &BTreeSet<u16>,
    unbound: &BTreeSet<u16>,
) -> Result<Vec<u16>> {
    let branches = chosen_branches(store, actor);
    let mut pending = BTreeSet::new();
    for q in store.quests.values() {
        if done.contains(&q.id)
            || (repeats.contains(&q.id)
                && !active.contains(&q.id)
                && q.definition.reward_type != RewardType::CreatureEvolution)
            || unbound.contains(&q.id)
            || !belongs(q, actor, &branches)
            || (!active.contains(&q.id)
                && q.definition
                    .collision
                    .iter()
                    .any(|k| done.contains(k) || active.contains(k)))
        {
            continue;
        }
        pending.insert((q.levels[0], q.id));
    }
    // 先排除没有本职业前置的分支，避免它们的单向互斥反过来阻塞可交付任务。
    let mut possible = done.clone();
    loop {
        let before = possible.len();
        for &(_, key) in &pending {
            let q = &store.quests[&key];
            if active.contains(&key)
                || q.prerequisites_met(|k| possible.contains(&k) || !store.quests.contains_key(&k))
            {
                possible.insert(key);
            }
        }
        if before == possible.len() {
            break;
        }
    }
    pending.retain(|(_, key)| possible.contains(key));
    let mut earlier = BTreeMap::<u16, Vec<u16>>::new();
    for &(_, key) in &pending {
        for &other in &store.quests[&key].definition.collision {
            if other != key {
                earlier.entry(other).or_default().push(key);
            }
        }
    }
    let mut ready = done.clone();
    let mut result = Vec::new();
    while !pending.is_empty() {
        let before = pending.len();
        pending.retain(|&(_, key)| {
            let q = &store.quests[&key];
            // 有完整可用的前置组时优先等它完成，不能因另一组含隐藏任务提前交付。
            let missing = !q.prerequisites_met(|k| possible.contains(&k));
            if earlier
                .get(&key)
                .is_some_and(|list| list.iter().any(|k| !ready.contains(k)))
                || (!active.contains(&key)
                    && !q.prerequisites_met(|k| {
                        ready.contains(&k) || (missing && !store.quests.contains_key(&k))
                    }))
            {
                return true;
            }
            result.push(key);
            ready.insert(key);
            false
        });
        ensure!(pending.len() < before, "任务前置或互斥形成循环 {pending:?}");
    }
    Ok(result)
}

/// 遍历完整选图表，保留一图多条件的任选语义。深渊资格由任务记录提供，不免除门票。
fn unlock_worlds(
    store: &Store,
    tx: &Transaction<'_>,
    id: i64,
    done: &BTreeSet<u16>,
) -> Result<Frame> {
    let mut permissions = BTreeSet::new();
    let satisfied = |key: i32| u16::try_from(key).is_ok_and(|k| done.contains(&k));
    for index in numbered_paths(&store.archive.read("worldmap/worldmap.lst")?)?.into_keys() {
        let world = WorldMap::load(&store.archive, index.try_into()?)?;
        ensure!(
            world.hell_quest.iter().copied().all(satisfied),
            "未完成世界地图 {index} 的深渊任务"
        );
        let all = world.dungeons.iter().map(|v| v[0]).collect::<BTreeSet<_>>();
        let visible = world
            .dungeons
            .iter()
            .filter(|v| v[1] == -1 || satisfied(v[1]))
            .map(|v| v[0])
            .collect::<BTreeSet<_>>();
        ensure!(all == visible, "世界地图 {index} 仍有未完成的入场任务");
        for key in visible {
            permissions.insert((key.try_into()?, MAX_DIFFICULTY));
        }
    }
    for &(key, difficulty) in &permissions {
        crate::experience::unlock_difficulty(tx, id, key, difficulty)?;
    }
    Ok(notification(
        DUNGEON_PERMISSIONS,
        permissions_body(&permissions.into_iter().collect::<Vec<_>>())?,
    ))
}

/// 同种堆叠物品合并后按上限分发，装备逐件生成品质。容量不足时原物品随信保留。
fn grant_items(
    store: &Store,
    tx: &Transaction<'_>,
    row: &Stored,
    totals: BTreeMap<u32, u32>,
    frames: &mut Vec<Frame>,
) -> Result<()> {
    let mut changes = BTreeMap::<u8, BTreeMap<u16, Item>>::new();
    let mut random = rand::rng();
    for (key, mut remaining) in totals {
        let dest = inventory::destination(&store.equipment, &store.archive, key)?;
        while remaining > 0 {
            let amount = remaining.min(dest.stack_limit);
            let seed = if dest.stackable {
                0
            } else {
                crate::item_attr::new_equipment_quality_seed(&mut random)
            };
            let (_, mut item) =
                inventory::template(&store.equipment, &store.archive, key, seed, 0)?;
            if let Some(update) = store.store_template_until(tx, row, item.clone(), amount, 0)? {
                let list = ItemList::parse(&update.body, false)?;
                let slots = changes.entry(list.space).or_default();
                for m in list.items {
                    slots.insert(m.slot, m);
                }
            } else {
                if dest.stackable {
                    item.additional = amount;
                }
                crate::mail::post(tx, row.id, &row.character.name, "", 0, &item)?;
            }
            remaining -= amount;
        }
    }
    for (space, slots) in changes {
        frames.push(crate::avatar::changed(
            space,
            slots.into_values().collect(),
        )?);
    }
    Ok(())
}

impl Session {
    /// 单笔事务结算本人全部适用的任务，成功后才替换在线角色、组队快照和任务手册。
    pub(crate) fn gm_complete_quests(
        &mut self,
        store: &mut Store,
        out: &mut Vec<Frame>,
    ) -> Result<()> {
        let mut row = self.selected.clone().context("missing character")?;
        let id = row.id;
        let tx = store.database.unchecked_transaction()?;
        ensure!(!Store::read_growth(&tx, &mut row)?, "stale character");
        refresh_daily(store, &tx, id)?;
        let (actor, active) = context(store, &tx, id, row.character.level)?;
        let mut done = completed(&tx, id)?;
        let repeats = tx
            .prepare("SELECT quest_id FROM gm_repeat_rewards WHERE character_id=?1")?
            .query_map([id], |r| r.get(0))?
            .collect::<crate::db::Result<_>>()?;
        let pet = store.creature(&tx, id)?;
        let mut unbound = BTreeSet::new();
        for &key in &active {
            if store
                .quests
                .get(&key)
                .is_some_and(|q| q.definition.creature_kind.is_some())
                && let Some(pet) = pet
                && !pet.bound(&tx, id, key)?
            {
                unbound.insert(key);
            }
        }
        let order = delivery_order(store, actor, &done, &active, &repeats, &unbound)?;
        let (initial, old_gold, cera): (u32,u32,u32) = tx.query_row(
            "SELECT experience,gold,cera FROM character_progress JOIN characters USING(character_id)
             JOIN account_currency USING(account_id) WHERE character_id=?1", [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        let (mut level, mut total, mut gold) = (actor.level, initial, old_gold);
        let mut items = BTreeMap::<u32, u32>::new();
        let mut awakening = None;
        let mut evolved = false;
        for key in order {
            let q = &store.quests[&key];
            let rewards = reward_items(q, &done, 0).context("missing reward choice")?;
            let (exp, money) = q.basic_reward(level, &rewards)?;
            (level, total) = store.progression.preview(level, total, exp);
            gold = gold
                .checked_add(money)
                .filter(|&v| v <= i32::MAX as u32)
                .context("gold overflow")?;
            for [item, amount] in rewards {
                if item != 0 && amount != 0 {
                    let count = items.entry(item).or_default();
                    *count = count.checked_add(amount).context("item overflow")?;
                }
            }
            match q.definition.reward_type {
                RewardType::AwakeningType => {
                    let target = u8::try_from(q.definition.reward_data[0])?;
                    if target > row.character.awakening_type() {
                        awakening = Some(target);
                    }
                }
                RewardType::CreatureEvolution => {
                    ensure!(
                        store.evolve(
                            &tx,
                            id,
                            pet.context("missing creature")?,
                            q.definition.reward_data[0]
                        )?,
                        "宠物任务 {key} 进化失败"
                    );
                    evolved = true;
                }
                _ => {}
            }
            record_completion(store, &tx, id, q).with_context(|| format!("任务 {key}"))?;
            if q.definition.grade == Some(Grade::NormalyRepeat) {
                tx.prepare_cached("INSERT OR IGNORE INTO gm_repeat_rewards VALUES(?1,?2)")?
                    .execute(params![id, key])?;
            } else {
                done.insert(key);
            }
        }

        let mut frames = Vec::new();
        if gold != old_gold {
            ensure!(
                tx.execute(
                    "UPDATE character_progress SET gold=?2 WHERE character_id=?1 AND gold=?3",
                    params![id, gold, old_gold]
                )? == 1,
                "stale gold"
            );
            frames.push(crate::cash_shop::currency(0, gold)?);
        }
        let delta = total - initial
            + store
                .progression
                .required_for_level(CHARACTER_LEVEL_LIMIT, total)?;
        let (_, mut progress) =
            store.stage_experience(&tx, &mut row, self.actor_id, delta, 0, None)?;
        if let Some(target) = awakening {
            let (_, updates) = store
                .change_career(
                    &tx,
                    &mut row,
                    self.actor_id,
                    RewardType::AwakeningType,
                    target,
                    actor.expert,
                )?
                .context("觉醒技能发放失败")?;
            progress.retain(|f| f.opcode == dnf_protocol::town::CITRIS_NOTIFICATION_4);
            progress.extend(updates);
        } else if evolved && row.character.level == actor.level {
            progress.extend(store.worn_frames(&tx, &row, self.actor_id)?);
        }
        grant_items(store, &tx, &row, items, &mut frames)?;
        frames.extend(progress);
        frames.push(unlock_worlds(store, &tx, id, &done)?);
        frames.push(available(store, &tx, id, row.character.level)?);
        let expires = tx.query_row(
            "SELECT coalesce(max(expires_at),0) FROM account_premiums
            WHERE account_id=?1 AND service_id=256",
            [self.account],
            |r| r.get(0),
        )?;
        let (body, _, _) = self.selection_body(
            store,
            id,
            store.character_town(id)?,
            cera,
            &crate::stamina::fatigue(&tx, id)?,
            expires,
        )?;
        dnf_protocol::town::Selection::parse(&body)?;
        let mut preview = self.loading_data.clone().context("missing player data")?;
        for frame in &frames {
            preview.receive(frame.opcode, &frame.body)?;
        }
        tx.commit()?;
        self.selected = Some(row);
        self.install_grant(store, id, &frames)?;
        out.push(Frame {
            kind: 1,
            opcode: dnf_protocol::SELECT,
            body,
        });
        out.extend(frames);
        Ok(())
    }
}
