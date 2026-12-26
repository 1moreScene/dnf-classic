//! FreeCoinAndNpcGiftHandlers、SocialAndGuildRules 和 CharacterStore.NpcFavor。
use crate::{
    Session, Store,
    avatar::{changed, now},
    item_attr::locked,
};
use anyhow::Result;
use dnf_game::inventory::destination;
use dnf_protocol::{
    Frame,
    inventory::Material,
    npc::{Gift, GiftReply},
};
use rand::Rng;
use crate::db::{Connection, OptionalExtension, params};
use std::collections::BTreeMap;

/// 心情属于 NPC，次数、好感值及版本属于角色。
pub(super) fn schema(db: &Connection) -> Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS character_npc_favor(
    character_id INTEGER NOT NULL REFERENCES characters(character_id) ON DELETE CASCADE,
    npc_id INTEGER NOT NULL,favor INTEGER NOT NULL,gift_day INTEGER NOT NULL DEFAULT -1,
    gift_count INTEGER NOT NULL DEFAULT 0,version INTEGER NOT NULL DEFAULT 0,PRIMARY KEY(character_id,npc_id));
    CREATE TABLE IF NOT EXISTS npc_mood(npc_id INTEGER PRIMARY KEY,cycle_index INTEGER NOT NULL,deadline INTEGER NOT NULL);")?;
    Ok(())
}
/// 按原截止时刻推进，停服跨度超过一轮时直接跳过完整周期。
fn current_mood(
    db: &Connection,
    npc: u16,
    cycle: &[(u8, i64)],
    time: i64,
    advance: bool,
) -> Result<u8> {
    let saved = db
        .query_row(
            "SELECT cycle_index,deadline FROM npc_mood WHERE npc_id=?1",
            [npc],
            |r| Ok((r.get::<_, usize>(0)?, r.get::<_, i64>(1)?)),
        )
        .optional()?;
    let (mut index, mut deadline) = saved.unwrap_or((0, time + cycle[0].1));
    index %= cycle.len();
    if time >= deadline {
        let period = cycle.iter().map(|v| v.1).sum::<i64>();
        deadline += (time - deadline) / period * period;
        while time >= deadline {
            index = (index + 1) % cycle.len();
            deadline += cycle[index].1;
        }
    }
    if advance {
        index = (index + 1) % cycle.len();
        deadline = time + cycle[index].1;
    }
    if saved == Some((index, deadline)) {
        return Ok(cycle[index].0);
    }
    db.execute(
        "INSERT OR REPLACE INTO npc_mood VALUES(?1,?2,?3)",
        params![npc, index, deadline],
    )?;
    Ok(cycle[index].0)
}

/// 按整张表权重抽取，包括物品编号为零的空回礼行。
fn draw(rows: &[[u32; 3]]) -> [u32; 2] {
    let total = rows.iter().map(|r| u64::from(r[2])).sum::<u64>();
    if total > 0 {
        let mut roll = rand::rng().random_range(0..total);
        for &[id, n, w] in rows {
            if roll < u64::from(w) {
                return [id, n];
            }
            roll -= u64::from(w);
        }
    }
    [0, 0]
}

impl Session {
    /// 在同一租约和事务下复核原槽、每日次数、信赖人数及回礼空间。
    pub(super) fn give_gift(
        &mut self,
        store: &mut Store,
        frame: &Frame,
        updates: &mut Vec<Frame>,
    ) -> Result<Vec<u8>> {
        let denied = vec![0, 19];
        let Ok(g) = Gift::parse(&frame.body) else {
            return Ok(denied);
        };
        let (Some(id), Some(data), Some(row)) =
            (self.item_owner(store), &self.loading_data, &self.selected)
        else {
            return Ok(denied);
        };
        let c = &store.favor.settings;
        let Some(rule) = store.favor.rules.get(&g.npc) else {
            return Ok(vec![0, 7]);
        };
        if g.space != 0 {
            return Ok(vec![0, 7]);
        }
        if g.count == 0 || g.count > i32::MAX as u32 {
            return Ok(vec![0, 22]);
        }
        let tx = store.database.unchecked_transaction()?;
        if row.character.level<c.begin || (c.quest!=0 && !tx.prepare("SELECT 1 FROM character_completed_quests WHERE character_id=?1 AND quest_id=?2")?.exists(params![id,c.quest])?){return Ok(denied);}
        let inv = &data.inventory;
        let Some(bag) = inv.spaces.get(&0) else {
            return Ok(denied);
        };
        let Some(item) = bag.get(&g.slot).filter(|v| v.id == g.item) else {
            return Ok(denied);
        };
        if g.count > item.additional {
            return Ok(vec![0, 22]);
        }
        let Ok(route) = destination(&store.equipment, &store.archive, g.item) else {
            return Ok(denied);
        };
        if route.space != 0
            || !route.stackable
            || route.slots.start == 105
            || !route.accepts(0, g.slot)
            || locked(&tx, id, 0, g.slot)?
        {
            return Ok(denied);
        }
        let fields = store.equipment.item_info(&store.archive, g.item)?;
        let time = now()?;
        let day = crate::stamina::day(time);
        let (before,last,count)=tx.query_row("SELECT favor,gift_day,gift_count FROM character_npc_favor WHERE character_id=?1 AND npc_id=?2",params![id,g.npc],|r|Ok((r.get::<_,u16>(0)?,r.get::<_,i64>(1)?,r.get::<_,u32>(2)?))).optional()?.unwrap_or((rule.default,-1,0));
        let count = if last == day { count } else { 0 };
        let daily = count >= rule.daily;
        let mood_gift = rule.keys.get(&g.item).is_some_and(|&n| g.count >= n);
        let mood = current_mood(&tx, g.npc, &rule.cycle, time, mood_gift && !daily)?;
        let level = c.level(before);
        let (delta, short) = if mood_gift || daily {
            (0, false)
        } else {
            rule.delta(
                level,
                mood,
                g.item,
                fields.value("[item group name]"),
                g.count,
            )
        };
        let mut favor = (i32::from(before) + delta).clamp(0, i32::from(c.thresholds[3])) as u16;
        let threshold = c.thresholds[2];
        if c.maximum != 0
            && before <= threshold
            && favor > threshold
            && tx.query_row(
                "SELECT COUNT(*) FROM character_npc_favor WHERE character_id=?1 AND favor>?2",
                params![id, threshold],
                |r| r.get::<_, u32>(0),
            )? >= c.maximum
        {
            favor = threshold;
        }
        let change = if delta > 0 {
            1
        } else if delta < 0 {
            2
        } else {
            0
        };
        let level_change = if c.level(favor) > level {
            1
        } else if c.level(favor) < level {
            2
        } else {
            0
        };
        let reward = if daily || mood_gift {
            [0; 2]
        } else {
            rule.rewards
                .get(&(level, mood, change))
                .map_or([0; 2], |v| draw(v))
        };
        let reply = GiftReply {
            mood,
            remaining: item.additional - if daily { 0 } else { g.count },
            mood_gift,
            level_change,
            change,
            limit: if daily { 2 } else { short.into() },
            favor,
            reward,
        }
        .body(g);
        if daily {
            tx.commit()?;
            return Ok(reply);
        }
        let costs = [Material {
            slot: g.slot,
            id: g.item,
            amount: g.count,
        }];
        if !crate::dungeon::consume_stacks(&tx, id, data, &costs)? {
            return Ok(denied);
        }
        let mut current = bag.clone();
        let mut changes = BTreeMap::new();
        for m in Material::remaining(&costs, inv)?.items {
            if m.id == u32::MAX {
                current.remove(&m.slot);
            } else {
                current.insert(m.slot, m.clone());
            }
            changes.insert(m.slot, m);
        }
        if reward[0] != 0 {
            let Ok(target) = destination(&store.equipment, &store.archive, reward[0]) else {
                return Ok(vec![0, 1]);
            };
            if target.space != 0 || !target.stackable {
                return Ok(vec![0, 1]);
            }
            let Some(plan) = store.deliver(&tx, id, reward[0], reward[1], &mut current)? else {
                return Ok(vec![0, 7]);
            };
            for m in plan {
                changes.insert(m.slot, m);
            }
        }
        tx.execute("INSERT INTO character_npc_favor(character_id,npc_id,favor,gift_day,gift_count,version)
        VALUES(?1,?2,?3,?4,?5,1) ON CONFLICT(character_id,npc_id) DO UPDATE SET favor=excluded.favor,gift_day=excluded.gift_day,gift_count=excluded.gift_count,version=version+1",params![id,g.npc,favor,day,count+1])?;
        let f = changed(0, changes.into_values().collect())?;
        let mut preview = data.clone();
        preview.receive(f.opcode, &f.body)?;
        tx.commit()?;
        self.install_updates(store, std::slice::from_ref(&f))?;
        if let Some(data) = &mut self.loading_data {
            data.npc_favor.insert(g.npc, favor);
            data.npc_mood.insert(g.npc, mood);
        }
        updates.push(f);
        Ok(reply)
    }
}

impl Session {
    /// VendingHandlers 同事务扣除硬币并发放奖品。耗尽的来源格不用于本次奖励。
    pub(super) fn vending(&mut self, store: &mut Store, frame: &Frame,after:&mut Vec<Frame>) -> Result<Vec<u8>> {
        use dnf_protocol::{inventory::Item, npc::Vending};
        use dnf_pvf::npc::vending::VendingGroup;
        let denied = vec![0, 17];
        let Ok(req) = Vending::parse(&frame.body) else {
            return Ok(denied);
        };
        let (Some(id), Some(data)) = (self.item_owner(store), &self.loading_data) else {
            return Ok(denied);
        };
        let Ok(group) = VendingGroup::load(&store.archive, req.machine, req.group) else {
            return Ok(denied);
        };
        let Some(bag) = data.inventory.spaces.get(&0) else {
            return Ok(denied);
        };
        let Some(src) = bag.get(&req.slot).filter(|i| i.id == group.material) else {
            return Ok(denied);
        };
        let route = destination(&store.equipment, &store.archive, group.material)?;
        if !route.accepts(0, req.slot) || locked(&store.database, id, 0, req.slot)? {
            return Ok(denied);
        }
        let Some(left) = src.additional.checked_sub(group.cost) else {
            return Ok(vec![0, 22]);
        };
        let cost = [Material {
            slot: req.slot,
            id: src.id,
            amount: group.cost,
        }];
        let tx = store.database.unchecked_transaction()?;
        if !crate::dungeon::consume_stacks(&tx, id, data, &cost)? {
            return Ok(denied);
        }
        let Some([key, _, count, _]) = group.select(rand::rng().random_range(0..group.total))
        else {
            return Ok(denied);
        };
        let mut premium = None;
        let mut rewards = if let Some(contract) = store.equipment.1.premium.contract(key) {
            premium = Some(store.extend_contract(&tx, id, contract, count)?.0);
            Vec::new()
        } else if key <= 1 {
            let Some(currency) = bag.get(&(key as u16)) else {
                return Ok(denied);
            };
            let Some(balance) = currency.additional.checked_add(count) else {
                return Ok(denied);
            };
            let sql = if key == 1 {
                "UPDATE character_progress SET revival_coins=?1 WHERE character_id=?2 AND revival_coins=?3"
            } else {
                "UPDATE character_progress SET gold=?1 WHERE character_id=?2 AND gold=?3"
            };
            if tx.execute(sql, params![balance, id, currency.additional])? != 1 {
                return Ok(denied);
            }
            vec![Item {
                additional: balance,
                ..currency.clone()
            }]
        } else {
            let Ok(target) = destination(&store.equipment, &store.archive, key) else {
                return Ok(denied);
            };
            if target.space != 0 {
                return Ok(denied);
            }
            let Some(rows) = store.deliver(&tx, id, key, count, &mut bag.clone())? else {
                return Ok(vec![0, 4]);
            };
            rows
        };
        let mut changes = Material::remaining(&cost, &data.inventory)?.items;
        if left == 0 && src.additional > 1 {
            rewards.extend(changes.drain(..));
        }
        let body = req.result(left, [key, count], &rewards)?;
        changes.extend(rewards);
        let update = changed(0, changes)?;
        let mut preview = data.clone();
        preview.receive(update.opcode, &update.body)?;
        tx.commit()?;
        self.install_updates(store, &[update])?;
        if let Some(frame) = premium {
            self.install_grant(store, id, std::slice::from_ref(&frame))?;
            after.push(frame);
        }
        Ok(body)
    }
}

/// syncNpcFavor 同步当前角色好感度与所有登记 NPC 的公共心情。
pub(super) fn initial(
    db: &Connection,
    id: i64,
    c: &dnf_pvf::npc::favor::NpcFavorCatalog,
) -> Result<[Frame; 2]> {
    let time = now()?;
    let mut values = u16::try_from(c.rules.len())?.to_le_bytes().to_vec();
    let mut moods = values.clone();
    let mut query = db.prepare_cached(
        "SELECT favor FROM character_npc_favor WHERE character_id=?1 AND npc_id=?2",
    )?;
    for (&npc, rule) in &c.rules {
        let value = query
            .query_row(params![id, npc], |r| r.get::<_, u16>(0))
            .optional()?
            .unwrap_or(rule.default);
        values.extend(npc.to_le_bytes());
        values.extend(value.to_le_bytes());
        moods.extend(npc.to_le_bytes());
        moods.push(current_mood(db, npc, &rule.cycle, time, false)?);
    }
    Ok([
        crate::town_presence::notification(dnf_protocol::npc::NPC_FAVOR, values),
        crate::town_presence::notification(dnf_protocol::npc::NPC_MOOD, moods),
    ])
}

impl Session {
    /// syncNpcMoods 每两秒检查一次，未变化的 NPC 不产生网络通知。
    pub(super) fn mood_updates(&mut self, store: &Store, updates: &mut Vec<Frame>) -> Result<()> {
        let (Some(row), Some(data)) = (&self.selected, &self.loading_data) else {
            return Ok(());
        };
        let time = now()?;
        if time < self.next_mood && !data.npc_favor.is_empty() {return Ok(())}
        self.next_mood=time+2;
        if row.character.level<store.favor.settings.begin {return Ok(())}
        if data.npc_favor.is_empty() {
            let tx = store.database.unchecked_transaction()?;
            updates.extend(initial(&tx, row.id, &store.favor)?);
            tx.commit()?;
            return Ok(());
        }
        let mut body = vec![0, 0];
        let mut count = 0u16;
        let mut query = store
            .database
            .prepare_cached("SELECT npc_id,cycle_index,deadline FROM npc_mood")?;
        let mut rows = query.query([])?;
        let mut due = vec![];
        while let Some(r) = rows.next()? {
            let npc = r.get::<_, u16>(0)?;
            let Some(rule) = store.favor.rules.get(&npc) else {
                continue;
            };
            if r.get::<_, i64>(2)? <= time {
                due.push(npc);
                continue;
            }
            let mood = rule.cycle[r.get::<_, usize>(1)? % rule.cycle.len()].0;
            if data.npc_mood.get(&npc) != Some(&mood) {
                body.extend(npc.to_le_bytes());
                body.push(mood);
                count += 1;
            }
        }
        drop(rows);
        if !due.is_empty() {
            let tx = store.database.unchecked_transaction()?;
            for npc in due {
                let mood = current_mood(&tx, npc, &store.favor.rules[&npc].cycle, time, false)?;
                if data.npc_mood.get(&npc) != Some(&mood) {
                    body.extend(npc.to_le_bytes());
                    body.push(mood);
                    count += 1;
                }
            }
            tx.commit()?;
        }
        if count > 0 {
            body[..2].copy_from_slice(&count.to_le_bytes());
            updates.push(crate::town_presence::notification(
                dnf_protocol::npc::NPC_MOOD,
                body,
            ));
        }
        Ok(())
    }
}
