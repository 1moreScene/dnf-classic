//! CompoundHandlers 和 CommerceHandlers 的物品生产与 NPC 分解。
use crate::{Session, Store, item_attr::locked};
use anyhow::{Context, Result};
use dnf_game::inventory::destination;
use dnf_protocol::{
    Frame,
    inventory::{Item, Material},
    production::Production,
};
use dnf_pvf::recipe::CompoundRecipe;
use rand::Rng;
use rusqlite::params;
use std::collections::BTreeMap;

/// NPC 与玩家分解商店在扣除装备前共用禁用内容和绑定类型检查。
pub(super) fn can_disjoint(store:&Store,m:&Item,space:u8)->Result<bool>{
                let f = store.equipment.item_info(&store.archive, m.id)?;
                if !matches!(
                    f.value("[attach type]"),
                    "" | "[free]" | "[trade]" | "[sealing]" | "[sealing trade]"
                ) || f.value("[equipment type]").is_empty()
                    || f.args("[impossible contents]")
                        .iter()
                        .any(|x| matches!(&**x, "disjoint" | "[disjoint]"))
                {
                    return Ok(false);
                }

    Ok(space!=7||matches!(f.value("[equipment type]"),"[artifact red]"|"[artifact blue]"|"[artifact green]"))
}
impl Session {
    /// ExpertManagementHandlers。机器与学习列表互斥，放弃次数独立于可删除的职业记录。
    pub(super) fn manage_expert(
        &mut self,
        store: &mut Store,
        frame: &Frame,
        updates: &mut Vec<Frame>,
    ) -> Result<Vec<u8>> {
        use dnf_protocol::production::{GIVEUP_EXPERT_JOB, UPGRADE_DISJOINT_MACHINE};
        let denied = vec![0, 19];
        if store.disjoint_shops.contains_key(&self.actor_id){return Ok(denied)}
        if !matches!(frame.body.len(), 0 | 16) || frame.body.iter().any(|&v| v != 0) {
            return Ok(denied);
        }
        let (Some(id), Some(data), Some(stored)) =
            (self.item_owner(store), &self.loading_data, &self.selected)
        else {
            return Ok(denied);
        };
        let Some(money) = data.inventory.item(0, 0) else {
            return Ok(denied);
        };
        let gold = money.additional;
        let tx = store.database.unchecked_transaction()?;
        let (job, exp) = crate::enchant::expert(&tx, id)?;
        let Some(table) = store.equipment.1.expert_job(job) else {
            return Ok(denied);
        };
        let giveup = frame.opcode == GIVEUP_EXPERT_JOB;
        let mut body = vec![1];
        let notice;
        let balance;
        if giveup {
            let count = crate::enchant::giveups(&tx, id)?;
            let Some(&fee) = table.giveup_cost.get(usize::from(count)) else {
                return Ok(denied);
            };
            let Some(left) = gold.checked_sub(fee) else {
                return Ok(vec![0, 10]);
            };
            balance = left;
            let next = count
                .saturating_add(1)
                .min((table.giveup_cost.len() - 1).try_into()?);
            tx.execute("INSERT INTO character_expert_giveups(character_id,count) VALUES(?1,?2) ON CONFLICT(character_id) DO UPDATE SET count=excluded.count",params![id,next])?;
            for &(skill, _) in &table.skills {
                tx.execute(
                    "DELETE FROM character_skills WHERE character_id=?1 AND skill_id=?2",
                    params![id, skill],
                )?;
            }
            for &quest in &table.quests {
                tx.execute(
                    "DELETE FROM character_completed_quests WHERE character_id=?1 AND quest_id=?2",
                    params![id, quest],
                )?;
            }
            tx.execute(
                "DELETE FROM character_expert_jobs WHERE character_id=?1",
                [id],
            )?;
            body.extend(balance.to_le_bytes());
            body.push(next);
            notice = Frame {
                kind: 0,
                opcode: dnf_protocol::enchant::EXPERT_JOB_INFO,
                body: vec![next, 0],
            };
        } else {
            if job != 3 {
                return Ok(denied);
            }
            let Some([level, endurance]) = data.expert_machine else {
                return Ok(denied);
            };
            let upgrade = frame.opcode == UPGRADE_DISJOINT_MACHINE;
            let (fee, new_level, new_endurance) =
                match table.plan_machine(exp, level, endurance, gold, upgrade) {
                    Ok(v) => v,
                    Err(code) => return Ok(vec![0, code]),
                };
            balance = gold - fee;
            if tx.execute("UPDATE character_disjoint_machines SET level=?1,endurance=?2 WHERE character_id=?3 AND level=?4 AND endurance=?5",params![new_level,new_endurance,id,level,endurance])?!=1{return Ok(denied);}
            body.extend(balance.to_le_bytes());
            body.extend(if upgrade { new_level } else { new_endurance }.to_le_bytes());
            notice = machine_info(&tx, id)?;
        }
        if tx.execute(
            "UPDATE character_progress SET gold=?1 WHERE character_id=?2 AND gold=?3",
            params![balance, id, gold],
        )? != 1
        {
            return Ok(denied);
        }
        let doc = store
            .character_documents
            .get(&stored.character.job)
            .context("missing CHR")?;
        let mut frames = store
            .character_frames(&tx, stored, self.actor_id, doc, false)?
            .into_iter()
            .filter(|f| f.opcode == dnf_protocol::USERINFO && f.body.first() == Some(&0))
            .collect::<Vec<_>>();
        frames.push(notice);
        if giveup {
            frames.push(Frame {
                kind: 0,
                opcode: dnf_protocol::skill::SKILL_INFO,
                body: store.skill_info(&tx, stored, doc)?.body()?,
            });
        }
        frames.push(crate::avatar::changed(
            0,
            vec![Item {
                additional: balance,
                ..money.clone()
            }],
        )?);
        tx.commit()?;
        self.install_updates(store, &frames)?;
        updates.extend(frames);
        Ok(body)
    }

    /// 先在频道库存中按实际持有的图纸或 NPC 生产表确定配方，再在同一事务中扣料发放。
    pub(super) fn produce(
        &mut self,
        store: &mut Store,
        frame: &Frame,
        updates: &mut Vec<Frame>,
    ) -> Result<Vec<u8>> {
        let denied = vec![0, 17];
        let Ok(req) = Production::parse(frame.opcode, &frame.body) else {
            return Ok(denied);
        };
        let (Some(id), Some(data)) = (self.item_owner(store), &self.loading_data) else {
            return Ok(denied);
        };
        let inv = &data.inventory;
        let Some(bag) = inv.spaces.get(&0) else {
            return Ok(denied);
        };
        let mut current = bag.clone();
        let tx = store.database.unchecked_transaction()?;
        let mut body = vec![1];
        let mut changes = BTreeMap::new();
        let mut frames = vec![];
        // 489A16、9F81B1。只接受当前副职业 EXJ 登记的配方，已学配方不再扣图纸。
        let mut successes = None;
        let mut source = req;
        if let Production::Learn { recipe, .. } | Production::Expert { recipe, .. } = req {
            let (job, exp) = crate::enchant::expert(&tx, id)?;
            let Some(table) = store.equipment.1.expert_job(job) else {
                return Ok(denied);
            };
            let Some(&[_, product, level]) = table.items.get(&recipe) else {
                return Ok(denied);
            };
            let rank = table.rank(exp);
            if level as usize > rank + 2 {
                return Ok(vec![0, 14]);
            }
            let Ok(plan) =
                CompoundRecipe::expert(&store.equipment.item_info(&store.archive, recipe)?)
            else {
                return Ok(denied);
            };
            if !plan.products.iter().any(|&(item, _)| item == product) {
                return Ok(denied);
            }
            let known:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM character_expert_recipes WHERE character_id=?1 AND recipe=?2)",params![id,recipe],|r| r.get(0))?;
            if let Production::Learn { slot, .. } = req {
                if known
                    || locked(&tx, id, 0, slot)?
                    || !destination(&store.equipment, &store.archive, recipe)?.accepts(0, slot)
                    || !bag
                        .get(&slot)
                        .is_some_and(|m| m.id == recipe && m.additional > 0)
                {
                    return Ok(denied);
                }
                let costs = [Material {
                    slot,
                    id: recipe,
                    amount: 1,
                }];
                if !crate::dungeon::consume_stacks(&tx, id, data, &costs)? {
                    return Ok(denied);
                }
                tx.execute(
                    "INSERT INTO character_expert_recipes(character_id,recipe) VALUES(?1,?2)",
                    params![id, recipe],
                )?;
                frames.push(crate::enchant::recipes(&tx, id)?);
                frames.push(crate::avatar::changed(
                    0,
                    Material::remaining(&costs, inv)?.items,
                )?);
                body.extend(slot.to_le_bytes());
                tx.commit()?;
                self.install_updates(store, &frames)?;
                updates.extend(frames);
                return Ok(body);
            }
            let Production::Expert { count, .. } = req else {
                unreachable!()
            };
            if !known {
                return Ok(denied);
            }
            let [_, percent, lo, hi] = *table.compound_rate(recipe, exp)?;
            let mut rng = rand::rng();
            let mut next = exp;
            let mut good = 0u32;
            for _ in 0..count {
                if rng.random_range(0..100) < percent {
                    good += 1;
                    next = next.saturating_add(rng.random_range(lo..=hi) as u32);
                }
            }
            next = next.min(table.experience.last().context("empty EXJ")?.0);
            body.push(plan.products.len().try_into()?);
            for &(key, amount) in &plan.products {
                if count > 1 && !destination(&store.equipment, &store.archive, key)?.stackable {
                    return Ok(denied);
                }
                body.extend(key.to_le_bytes());
                body.extend(amount.to_le_bytes());
            }
            body.extend(good.to_le_bytes());
            body.extend((u32::from(count) - good).to_le_bytes());
            successes = Some(good);
            source = Production::Compound {
                source: recipe,
                npc: false,
                count: count.into(),
            };
            if tx.execute("UPDATE character_expert_jobs SET experience=?1 WHERE character_id=?2 AND job=?3 AND experience=?4",params![next,id,job,exp])?!=1 { return Ok(denied); }
            let stored = self.selected.as_ref().context("missing expert")?;
            let doc = store
                .character_documents
                .get(&stored.character.job)
                .context("missing CHR")?;
            if rank != table.rank(next) {
                for &(skill, _) in &table.skills {
                    if tx.execute("UPDATE character_skills SET level=?1 WHERE character_id=?2 AND skill_id=?3",params![table.rank(next),id,skill])?!=1 {return Ok(denied);}
                }
            }
            // syncExpertProgress 先更新经验，再刷新配方，升阶时最后同步技能。
            frames.extend(
                store
                    .character_frames(&tx, stored, self.actor_id, doc, false)?
                    .into_iter()
                    .filter(|f| {
                        f.opcode == dnf_protocol::USERINFO && f.body.first() == Some(&0)
                    }),
            );
            frames.push(crate::enchant::recipes(&tx, id)?);
            if rank != table.rank(next) {
                frames.push(Frame {
                    kind: 0,
                    opcode: dnf_protocol::skill::SKILL_INFO,
                    body: store.skill_info(&tx, stored, doc)?.body()?,
                });
            }
        }
        let products = match source {
            Production::Learn { .. } | Production::Expert { .. } => unreachable!(),
            Production::Compound { source, npc, count } => {
                let count = u32::from(count);
                let mut costs = vec![];
                let key = if successes.is_some() {
                    source
                } else if npc {
                    if !store.npc_recipes.contains(&source) {
                        return Ok(denied);
                    }
                    source
                } else {
                    let Ok(slot) = u16::try_from(source) else {
                        return Ok(denied);
                    };
                    let Some(item) = bag.get(&slot) else {
                        return Ok(denied);
                    };
                    if !store.equipment.1.stackables.contains_key(&item.id)
                        || locked(&tx, id, 0, slot)?
                        || item.additional < count
                        || !destination(&store.equipment, &store.archive, item.id)?.accepts(0, slot)
                    {
                        return Ok(denied);
                    }
                    costs.push(Material {
                        slot,
                        id: item.id,
                        amount: count,
                    });
                    item.id
                };
                if successes.is_none()
                    && (1..=4).any(|job| {
                        store
                            .equipment
                            .1
                            .expert_job(job)
                            .is_some_and(|table| table.items.contains_key(&key))
                    })
                {
                    return Ok(denied);
                }
                let fields = store.equipment.item_info(&store.archive, key)?;
                let Ok(recipe) = (if successes.is_some() {
                    CompoundRecipe::expert(&fields)
                } else {
                    CompoundRecipe::parse(&fields)
                }) else {
                    return Ok(denied);
                };
                for (skill, level) in recipe.skills {
                    if !data.skill_info.as_ref().is_some_and(|info| {
                        info.skills
                            .iter()
                            .any(|&[_, n, v]| u32::from(n) == skill && u32::from(v) >= level)
                    }) {
                        return Ok(denied);
                    }
                }
                let mut needs = BTreeMap::<u32, u32>::new();
                for (key, n) in recipe.materials {
                    let sum = needs.entry(key).or_default();
                    let Some(total) = n.checked_mul(count).and_then(|v| v.checked_add(*sum)) else {
                        return Ok(denied);
                    };
                    *sum = total;
                }
                for (material, mut left) in needs {
                    let Ok(route) = destination(&store.equipment, &store.archive, material) else {
                        return Ok(denied);
                    };
                    if !route.stackable || route.space != 0 {
                        return Ok(denied);
                    }
                    for m in bag.values().filter(|m| {
                        m.id == material && m.additional > 0 && route.accepts(0, m.slot)
                    }) {
                        if locked(&tx, id, 0, m.slot)? || costs.iter().any(|c| c.slot == m.slot) {
                            continue;
                        }
                        let amount = m.additional.min(left);
                        costs.push(Material {
                            slot: m.slot,
                            id: m.id,
                            amount,
                        });
                        left -= amount;
                        if left == 0 {
                            break;
                        }
                    }
                    if left != 0 {
                        return Ok(denied);
                    }
                }
                let Some(gold) = recipe.gold.checked_mul(count) else {
                    return Ok(denied);
                };
                body.push((costs.len() + usize::from(gold != 0)).try_into()?);
                if gold > 0 {
                    let Some(balance) = inv.currency(0).and_then(|n| n.checked_sub(gold)) else {
                        return Ok(vec![0, 10]);
                    };
                    if tx.execute(
                        "UPDATE character_progress SET gold=?1 WHERE character_id=?2 AND gold=?3",
                        params![balance, id, balance + gold],
                    )? != 1
                    {
                        return Ok(denied);
                    }
                    changes.insert(
                        0,
                        Item {
                            additional: balance,
                            ..bag[&0].clone()
                        },
                    );
                    body.extend([0, 0, 0]);
                    body.extend(gold.to_le_bytes());
                }
                if !crate::dungeon::consume_stacks(&tx, id, data, &costs)? {
                    return Ok(denied);
                }
                for c in &costs {
                    body.push(0);
                    body.extend(c.slot.to_le_bytes());
                    body.extend(c.amount.to_le_bytes());
                }
                for m in Material::remaining(&costs, inv)?.items {
                    if m.id == u32::MAX {
                        current.remove(&m.slot);
                    } else {
                        current.insert(m.slot, m.clone());
                    }
                    changes.insert(m.slot, m);
                }
                let mut results = vec![];
                let count = successes.unwrap_or(count);
                for (key, n) in recipe.products {
                    if count == 0 {
                        continue;
                    }
                    let Some(amount) = n.checked_mul(count) else {
                        return Ok(denied);
                    };
                    results.push((key, amount));
                }
                results
            }
            Production::Disjoint { space, slot } => {
                let Some(m) = inv.item(space, slot) else {
                    return Ok(denied);
                };
                let Ok(route) = destination(&store.equipment, &store.archive, m.id) else {
                    return Ok(denied);
                };
                if route.stackable
                    || !matches!(space, 0 | 7)
                    || !route.accepts(space, slot)
                    || locked(&tx, id, space, slot)?
                {
                    return Ok(denied);
                }
                if !can_disjoint(store,m,space)? {return Ok(vec![0,23])}
                let Ok(products) = crate::upgrade::disjoint(store, m, &mut rand::rng()) else {
                    return Ok(denied);
                };
                if tx.execute("DELETE FROM character_items WHERE character_id=?1 AND space=?2 AND slot=?3 AND item_id=?4 AND additional=?5 AND durability=?6 AND attribute=?7 AND enhance_type=?8 AND enhance_value=?9 AND sealed=?10 AND enchant=?11 AND (expires_at=0 OR expires_at>unixepoch())",params![id,space,slot,m.id,m.additional,m.durability,m.attribute,m.enhance_type,m.enhance_value,m.sealed,m.enchant])?!=1{return Ok(denied);}
                let deleted = Item {
                    slot,
                    id: u32::MAX,
                    ..Default::default()
                };
                if space == 0 {
                    changes.insert(slot, deleted);
                    current.remove(&slot);
                } else {
                    frames.push(crate::avatar::changed(space, vec![deleted])?);
                }
                body.extend(slot.to_le_bytes());
                body.push(space);
                products
            }
        };
        let mut delivered = vec![];
        for (key, n) in products {
            let Ok(route) = destination(&store.equipment, &store.archive, key) else {
                return Ok(denied);
            };
            if route.space != 0 {
                return Ok(denied);
            }
            let Some(plan) = store.deliver(&tx, id, key, n, &mut current)? else {
                return Ok(vec![0, 4]);
            };
            delivered.extend(plan);
        }
        let expert = successes.is_some();
        body.push(if expert {
            u8::from(!delivered.is_empty())
        } else {
            delivered.len().try_into()?
        });
        for (i, row) in delivered.into_iter().enumerate() {
            if expert && i > 0 {
                changes.insert(row.slot, row);
                continue;
            }
            body.extend(row.slot.to_le_bytes());
            body.extend(row.id.to_le_bytes());
            body.extend(row.additional.to_le_bytes());
            if expert {
                body.push(row.attribute);
                body.extend(row.durability.to_le_bytes());
                body.push(row.enhance_type);
                body.extend(row.enhance_value.to_le_bytes());
            } else if matches!(req, Production::Compound { .. }) {
                body.push(row.enhance_type);
                body.extend(row.enhance_value.to_le_bytes());
                body.extend([0, 0, 0]);
            }
            changes.insert(row.slot, row);
        }
        // ExpertJobHandlers 先同步本次消耗和产物，随后发经验、配方和技能。
        frames.insert(0, crate::avatar::changed(0, changes.into_values().collect())?);
        let mut preview = data.clone();
        for u in &frames {
            preview.receive(u.opcode, &u.body)?;
        }
        tx.commit()?;
        self.install_updates(store, &frames)?;
        updates.extend(frames);
        Ok(body)
    }
}

/// 437DE4 的分解师分支。机器与配方通知互斥，耐久是实例当前值。
pub(super) fn machine_info(db: &rusqlite::Connection, id: i64) -> Result<Frame> {
    let (level, endurance): (u32, u32) = db.query_row(
        "SELECT level,endurance FROM character_disjoint_machines WHERE character_id=?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let mut body = vec![crate::enchant::giveups(db, id)?, 3];
    body.extend(level.to_le_bytes());
    body.extend(endurance.to_le_bytes());
    Ok(Frame {
        kind: 0,
        opcode: dnf_protocol::enchant::EXPERT_JOB_INFO,
        body,
    })
}
