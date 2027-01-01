//! 每个用例使用全新的 MySQL 测试角色，走选角快照与频道命令，不接触实际存档。
use super::*;
use dnf_game::character::experience::ExperienceLevels;
use dnf_pvf::quest::Quest;
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// 构造已进入城镇的测试会话，网络收发另由 Python TCP 用例核对。
fn session(row: crate::Stored, data: dnf_protocol::player::PlayerData) -> Session {
    Session {
        loaded_mail: Default::default(),
        town_announced: false,
        guild_registration: Default::default(),
        mentor_clock: Default::default(),
        channel: crate::channel::OPEN[0],
        ticket: Default::default(),
        actor_id: 1,
        account: Some(1),
        roster: Vec::new(),
        selected: Some(row),
        sequence: 0,
        handshake: true,
        pending_entry: None,
        area: Some(dnf_protocol::town::AreaState {
            actor_id: 1,
            town: crate::INITIAL_TOWN,
            area: 0,
            position: [0; 2],
            direction: 0,
        }),
        agit_origin: None,
        next_expiry: 0,
        daily_items: Default::default(),
        creature_clock: Default::default(),
        next_lock_sync: 0,
        area_dirty:false,
        premium_version:0,
        pending_returns:false,
        retry_returns:false,
        next_premium_sync: 0,
        premium_deadlines: Default::default(),
        next_status: 0,
        stamina_transfer: None,
        next_mood: 0,
        town_identity: None,
        outbox: None,
        selecting_dungeon: None,
        dungeon: None,
        loading_mask: None,
        pending_derived_status: None,
        loading_data: Some(data),
        address: None,
        peer_lease: None,
    }
}

/// 校验命令成功、返回原编号并收集通知。
fn submit(
    s: &mut Session,
    store: &mut Store,
    id: u16,
    opcode: u16,
    tail: &[u8],
) -> Result<(Vec<Frame>, Vec<u8>)> {
    let mut body = id.to_le_bytes().to_vec();
    body.extend(tail);
    let mut updates = vec![];
    let response = s.quest(
        store,
        &Frame {
            kind: 1,
            opcode,
            body,
        },
        &mut updates,
    )?;
    ensure!(
        response.starts_with(&[1, id as u8, (id >> 8) as u8]),
        "命令 {opcode} 返回 {response:?}"
    );
    Ok((updates, response))
}

/// 独立统计背包中的物品实数，装备的 additional 是品质种子。
fn count(store: &Store, id: u32) -> Result<u32> {
    let route = dnf_game::inventory::destination(&store.equipment, &store.archive, id)?;
    Ok(store.database.query_row("SELECT coalesce(sum(CASE WHEN ?2 THEN additional ELSE 1 END),0) FROM character_items WHERE character_id=1 AND space=?3 AND item_id=?1",params![id,store.stackables.contains(&id),route.space],|r|r.get(0))?)
}

/// 在空完成集逐步回放前置，职业由前一步奖励改变。宠物和决斗条件视为外部已满足。
fn check_chain(store: &Store, input: &Value, target: u16) -> Result<()> {
    let path = &input["path"];
    if path.is_null() {
        return Ok(());
    }
    let order: Vec<u16> = serde_json::from_value(path["order"].clone())?;
    let [job, _] = serde_json::from_value::<[u8; 2]>(path["actor"].clone())?;
    let mut actor = QuestCharacter {
        job,
        ..Default::default()
    };
    let mut done = BTreeSet::new();
    for &id in &order {
        let q = &store.quests[&id];
        let d = &q.definition;
        actor.level = actor.level.max(q.levels[0]);
        actor.creature = d.creature_kind.zip(d.creature_level.map(|v| v as u8));
        actor.pvp_grade = d.pvp_rank.unwrap_or_default() as u8;
        ensure!(
            q.available(actor, &done, |_| false),
            "前置序列在 {id} 不可接"
        );
        match d.reward_type {
            RewardType::GrowType => actor.growth = d.reward_data[0] as u8,
            RewardType::AwakeningType => actor.growth |= (d.reward_data[0] as u8) << 4,
            RewardType::ExpertJob => actor.expert = d.reward_data[0] as u8,
            _ => {}
        }
        if d.grade != Some(Grade::NormalyRepeat) {
            done.insert(id);
        }
    }
    ensure!(
        order.last() == Some(&target) && path["level"] == actor.level,
        "路径终点"
    );
    Ok(())
}

/// 独立改变一个条件，核对每个前置组的充分性、组内缺项、完成及在途互斥和重复接取。
fn check_gates(q: &Quest, actor: QuestCharacter, done: &BTreeSet<u16>) -> Result<()> {
    let d = &q.definition;
    for group in &d.prerequisites {
        let mut subset: BTreeSet<_> = group.iter().copied().collect();
        ensure!(q.available(actor, &subset, |_| false), "前置组 {group:?}");
        for id in group {
            subset.remove(id);
            let other = d
                .prerequisites
                .iter()
                .any(|g| g.iter().all(|i| subset.contains(i)));
            ensure!(
                q.available(actor, &subset, |_| false) == other,
                "缺前置 {id}"
            );
            subset.insert(*id);
        }
    }
    let mut completed = done.clone();
    for id in &d.collision {
        ensure!(!q.available(actor, done, |k| k == *id), "在途互斥 {id}");
        completed.insert(*id);
        ensure!(!q.available(actor, &completed, |_| false), "完成互斥 {id}");
        completed.remove(id);
    }
    completed.insert(q.id);
    ensure!(
        q.available(actor, &completed, |_| false) == (d.grade == Some(Grade::NormalyRepeat)),
        "重复接取"
    );
    if d.creature_kind.is_some() {
        ensure!(
            !q.available(
                QuestCharacter {
                    creature: None,
                    ..actor
                },
                done,
                |_| false
            ),
            "未出战"
        );
    }
    if d.job_change == Some(20) {
        ensure!(
            !q.available(QuestCharacter { expert: 1, ..actor }, done, |_| false),
            "已有副职业"
        );
    }
    if let Some(rank) = d.pvp_rank {
        ensure!(
            !q.available(
                QuestCharacter {
                    pvp_grade: (rank - 1) as u8,
                    ..actor
                },
                done,
                |_| false
            ),
            "决斗等级不足"
        );
    }
    Ok(())
}

/// 逐次重建角色，命令 33 发放物资后补齐狩猎或收集进度，命令 36 负责实际扣除与入账。
fn exercise(
    store: &mut Store,
    levels: &ExperienceLevels,
    q: &Quest,
    input: &Value,
    choice: usize,
    alternate: bool,
    out: &mut Value,
) -> Result<()> {
    let key = q.id;
    let [job, growth, rank] = serde_json::from_value::<[u8; 3]>(input["actor"].clone())?;
    let level = q.levels[0];
    let base = levels.required_for_level(level, 0)?;
    let mut done: BTreeSet<u16> = serde_json::from_value(input["done"].clone())?;
    if alternate {
        done.extend(
            q.definition
                .collision_reward
                .as_ref()
                .unwrap()
                .quests
                .iter()
                .copied(),
        );
    }
    let db = &store.database;
    db.execute("DELETE FROM characters WHERE character_id=1", [])?;
    db.execute("INSERT INTO characters(character_id,account_id,slot_index,name,job,grow_type,pvp_grade,level) VALUES(1,1,0,'任务核对',?1,?2,?3,?4)",params![job,growth,rank,level])?;
    for id in &done {
        db.execute("INSERT INTO character_completed_quests VALUES(1,?1)", [id])?;
    }
    if let Some(item) = input["pet"].as_u64() {
        db.execute(
            "INSERT INTO character_items(character_id,space,slot,item_id) VALUES(1,3,19,?1)",
            [item],
        )?;
        store.creature(db, 1)?.context("出战宠物")?;
        let n = q.definition.creature_level.unwrap();
        db.execute(
            "UPDATE character_creatures SET level=?1,experience=?2 WHERE character_id=1",
            params![n, store.creature_growth.thresholds[n as usize - 1]],
        )?;
    }
    let mut row = store.list(1)?.pop().context("角色")?;
    if !store.character_documents.contains_key(&job) {
        store.character_documents.insert(
            job,
            std::sync::Arc::new(dnf_pvf::character::Document::for_job(&store.archive, job)?.1),
        );
    }
    let tx = db.unchecked_transaction()?;
    Store::initialize_progress(&tx, &row, &store.character_documents[&job])?;
    tx.execute(
        "UPDATE character_progress SET experience=?1 WHERE character_id=1",
        [base],
    )?;
    if let Objective::Seeking(items) = &q.objective {
        for &(item, n) in items {
            match item {
                0 => {
                    tx.execute(
                        "UPDATE character_progress SET gold=gold+?1 WHERE character_id=1",
                        [n],
                    )?;
                }
                2 => {
                    tx.execute("UPDATE character_progress SET win_points=win_points+?1 WHERE character_id=1",[n])?;
                }
                _ => {}
            }
        }
    }
    tx.commit()?;
    let (frames, _, _, _) = store.player_frames(&mut row, 1, crate::stamina::Phase::Login)?;
    let data = crate::dungeon::snapshot(1, &frames, store.equipment_types.clone())?;
    let mut s = session(row.clone(), data);
    if choice == 0 && !alternate {
        check_chain(store, input, key)?;
        check_gates(q, context(store, &store.database, 1, level)?.0, &done)?;
        // 仅改变接取所读的选角等级，逐级验证实际命令。接取后移除测试进度以隔离下一次。
        let mut accepted = vec![];
        for n in 1u8..=60 {
            if n == level {
                continue;
            }
            s.selected.as_mut().unwrap().character.level = n;
            let response = s.quest(
                store,
                &Frame {
                    kind: 1,
                    opcode: ACCEPT_QUEST,
                    body: key.to_le_bytes().to_vec(),
                },
                &mut vec![],
            )?;
            if response.first() == Some(&1) {
                accepted.push(n);
                ensure!(
                    store.database.execute(
                        "DELETE FROM character_quests WHERE character_id=1 AND quest_id=?1",
                        [key]
                    )? == 1,
                    "接取进度行"
                );
            } else {
                ensure!(!has_active(&store.database, 1)?, "拒绝后残留任务");
            }
        }
        s.selected.as_mut().unwrap().character.level = level;
        accepted.push(level);
        accepted.sort_unstable();
        out["levels"] = json!(accepted);
    }
    let list = available(store, &store.database, 1, level)?;
    if alternate && q.definition.collision.iter().any(|id| done.contains(id)) {
        ensure!(
            !list.body[3..]
                .chunks_exact(2)
                .any(|v| v == key.to_le_bytes()),
            "互斥仍可接"
        );
        let denied = s.quest(
            store,
            &Frame {
                kind: 1,
                opcode: ACCEPT_QUEST,
                body: key.to_le_bytes().to_vec(),
            },
            &mut vec![],
        )?;
        ensure!(
            denied.first() == Some(&0) && !has_active(&store.database, 1)?,
            "互斥未拒绝"
        );
        out["collision"] = json!(true);
        return Ok(());
    }
    ensure!(
        list.body[3..]
            .chunks_exact(2)
            .any(|v| v == key.to_le_bytes()),
        "通知 21 缺任务"
    );
    submit(&mut s, store, key, ACCEPT_QUEST, &[])?;
    out["accepted"] = json!(true);
    for &[id, n] in &q.definition.acceptance {
        ensure!(count(store, id)? >= n, "缺物资 {id}");
    }
    if let Objective::Seeking(items) = &q.objective {
        for &(item, n) in items {
            if matches!(item, 0 | 2) {
                continue;
            }
            let need = n.saturating_sub(count(store, item)?);
            if need > 0 {
                let tx = store.database.unchecked_transaction()?;
                let frame = store
                    .store_item(&tx, &row, item, need, 0, 0)?
                    .with_context(|| format!("准备材料 {item} × {need}"))?;
                tx.commit()?;
                s.install_updates(store, &[frame])?;
            }
        }
    }
    if matches!(
        q.objective,
        Objective::Meet(_) | Objective::Seeking(_) | Objective::PvpRank(_)
    ) {
        submit(&mut s, store, key, SET_QUEST_TRIGGER, &[0])?;
    } else {
        ensure!(
            store.database.execute(
                "UPDATE character_quests SET progress=0 WHERE character_id=1 AND quest_id=?1",
                [key]
            )? == 1,
            "进度行"
        );
    }
    let mut prizes = q.items(&done);
    if let Some(item) = q.definition.choices.get(choice) {
        prizes.push(*item);
    }
    let mut balances = BTreeMap::new();
    for &[id, n] in &prizes {
        if id != 0 {
            *balances.entry(id).or_insert(count(store, id)?) += n;
        }
    }
    if let Objective::Seeking(items) = &q.objective {
        for &(id, n) in items {
            if !matches!(id, 0 | 2) {
                *balances.entry(id).or_insert(count(store, id)?) -= n;
            }
        }
    }
    let (updates, response) = submit(&mut s, store, key, FINISH_QUEST, &[choice as u8, 0, 1, 0])?;
    out["response"] = json!(response);
    ensure!(
        updates
            .last()
            .is_some_and(|f| f.opcode == ACCEPTABLE_QUEST_LIST),
        "缺交付通知 21"
    );
    let db = &store.database;
    ensure!(
        !has_active(db, 1)?
            && completed(db, 1)?.contains(&key)
                == (q.definition.grade != Some(Grade::NormalyRepeat)),
        "错误完成记录"
    );
    for (id, n) in balances {
        ensure!(
            count(store, id)? == n,
            "物品 {id} 实际 {} 预期 {n}",
            count(store, id)?
        );
    }
    let (xp, gold, points): (u32, u32, u32) = db.query_row(
        "SELECT experience,gold,win_points FROM character_progress WHERE character_id=1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    ensure!(points == 0, "未扣胜点");
    let actor = context(store, db, 1, level)?.0;
    let reward = &q.definition.reward_data;
    match q.definition.reward_type {
        RewardType::GrowType => ensure!(actor.growth == reward[0] as u8, "转职"),
        RewardType::AwakeningType => {
            ensure!(actor.growth == growth | ((reward[0] as u8) << 4), "觉醒")
        }
        RewardType::CreatureEvolution => {
            ensure!(actor.creature.map(|p| p.0) == Some(reward[0]), "宠物进化")
        }
        RewardType::ExpertJob => ensure!(actor.expert == reward[0] as u8, "副职业"),
        _ => {}
    }
    if q.definition.mail_time.is_some() {
        ensure!(
            db.prepare("SELECT 1 FROM quest_letters WHERE quest_id=?1")?
                .exists([key])?,
            "任务邮件"
        );
    }
    out["exp"] = json!(xp - base);
    out["gold"] = json!(gold);
    out["items"] = json!(prizes);
    Ok(())
}

/// 枚举固定、各个自选项以及满足替代条件的奖励分支。
#[test]
#[ignore = "由 tools/quest_audit.py 提供全量角色用例"]
fn quest_catalog_audit() -> Result<()> {
    let root =
        std::path::PathBuf::from(std::env::var_os("DNF_QUEST_AUDIT").context("缺少输出路径")?);
    let cases: Value = serde_json::from_slice(&std::fs::read(root.join("cases.json"))?)?;
    let fixture = crate::db::TestDatabase::new()?;
    let mut store = Store::open(
        &fixture.path,
        &crate::Resources::Files(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client/Script.pvf"),
        ),
    )?;
    store
        .database
        .execute("INSERT INTO accounts(account_id,account_name,password) VALUES(1,'audit','')", [])?;
    store.leases.insert(1);
    let levels = ExperienceLevels::load(&store.archive)?;
    let mut output = BTreeMap::new();
    for (id, q) in Quest::catalog(&store.archive)? {
        let mut results = vec![];
        let alt = q
            .definition
            .collision_reward
            .as_ref()
            .is_some_and(|r| !r.quests.is_empty());
        for alternate in [false, true].into_iter().take(1 + usize::from(alt)) {
            for choice in 0..q.definition.choices.len().max(1) {
                let mut out = json!({"choice":choice,"alt":alternate});
                if let Err(e) = exercise(
                    &mut store,
                    &levels,
                    &q,
                    &cases[id.to_string()],
                    choice,
                    alternate,
                    &mut out,
                ) {
                    out["error"] = json!(format!("{e:#}"));
                }
                results.push(out);
            }
        }
        output.insert(id, results);
    }
    std::fs::write(root.join("server.json"), serde_json::to_vec(&output)?)?;
    Ok(())
}
