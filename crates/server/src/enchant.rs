//! 个人附魔。配方学习、扣料、熟练度和装备实例在同一个 SQLite 事务中提交。
use crate::{Session, Store};
use anyhow::{Context, Result, ensure};
use dnf_game::inventory::{EnchantPlan, destination};
use dnf_protocol::{
    Frame,
    enchant::{EXPERT_JOB_INFO, Request, USE_STACKABLE},
    inventory::{Material, UPDATE_ITEM_LIST},
};
use rand::Rng;
use crate::db::{Connection, OptionalExtension, params};

/// 无副职业的旧角色保持原来的零值，不根据持有物品推断资格。
pub(super) fn expert(db: &Connection, id: i64) -> Result<(u8, u32)> {
    Ok(db
        .query_row(
            "SELECT job,experience FROM character_expert_jobs WHERE character_id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .unwrap_or_default())
}

/// 437D81 在职业号之前写入放弃次数，换副职业也保留。
pub(super) fn giveups(db: &Connection, id: i64) -> Result<u8> {
    Ok(db.query_row("SELECT count FROM character_expert_giveups WHERE character_id=?1",
        [id], |r| r.get(0)).optional()?.unwrap_or_default())
}

/// 437DF4 的分支一整体替换本人已学习的配方表。
pub(super) fn recipes(db: &Connection, id: i64) -> Result<Frame> {
    let learned = db
        .prepare(
            "SELECT recipe FROM character_expert_recipes WHERE character_id=?1 ORDER BY recipe",
        )?
        .query_map([id], |r| r.get::<_, u32>(0))?
        .collect::<crate::db::Result<Vec<_>>>()?;
    let mut body = vec![giveups(db,id)?, expert(db, id)?.0, learned.len().try_into()?];
    for recipe in learned {
        body.extend(recipe.to_le_bytes());
    }
    Ok(Frame {
        kind: 0,
        opcode: EXPERT_JOB_INFO,
        body,
    })
}

impl Store {
    /// QuestRewardType 20 与离线授予共用校验和初始化，任务扣料与授予必须同一事务完成。
    pub(super) fn assign_expert(&self, tx:&crate::db::Transaction<'_>,row:&crate::Stored,profession:u8)->Result<()> {
        use dnf_pvf::appearance::numbered_paths;
        let job = row.character.job;
        let doc = dnf_pvf::character::Document::for_job(&self.archive, job)?.1;
        let lists = numbered_paths(&self.archive.read("skill/skilllist.lst")?)?;
        let list = lists.get(&u32::from(job)).context("未知职业")?;
        let paths = numbered_paths(&self.archive.read(&format!("skill/{list}"))?)?;
        ensure!(expert(tx, row.id)?.0 == 0, "角色已有副职业");
        Self::initialize_progress(tx, row, &doc)?;
        let table = self.equipment.1.expert_job(profession).context("未知副职业")?;
        for &(id, level) in &table.skills {
            let path = paths.get(&id).context("缺少副职业技能")?;
            let skill = dnf_pvf::skill::SkillDocument::parse(
                &self.archive.read(&format!("skill/{path}"))?,
            )?;
            let data =
                dnf_game::skill::SkillDataTables::from_document(&skill, usize::from(job), 0)?;
            let required = data.learning.required_level.context("缺少副职业等级要求")?;
            ensure!(
                i32::from(row.character.level) >= required,
                "需要角色达到 {required} 级"
            );
            tx.execute(
                "INSERT INTO character_skills(character_id,skill_id,level) VALUES(?1,?2,?3)
                ON CONFLICT(character_id,skill_id) DO UPDATE SET level=max(level,excluded.level)",
                params![row.id, id, level],
            )?;
        }
        tx.execute(
            "INSERT INTO character_expert_jobs(character_id,job,experience) VALUES(?1,?2,0)",
            params![row.id,profession],
        )?;
        if profession == 3 {
            tx.execute("INSERT INTO character_disjoint_machines(character_id,level,endurance) VALUES(?1,1,?2)",
                params![row.id,table.machine.initial])?;
        }
        self.skill_info(tx, row, &doc)?;
        Ok(())
    }

    /// 仅供本地控制台建立副职业测试角色。验证各职业 SKL 的等级要求，再按 EXJ 授予技能。
    pub(super) fn grant_expert(&self, name: &str, profession: u8) -> Result<String> {
        let account = self.database.query_row(
            "SELECT account_id FROM characters WHERE name=?1",
            [name],
            |r| r.get::<_, i64>(0),
        )?;
        // 管理员授予副职业和玩家选角共用账号锁，避免离线检查与选角交错。
        self.database.release();
        let key = self.world.accounts.key(account);
        let _guard = key.lock().map_err(|_| anyhow::anyhow!("account poisoned"))?;
        let row = self
            .list(account)?
            .into_iter()
            .find(|r| r.character.name == name)
            .context("角色不存在")?;
        ensure!(!self.leases.contains(&row.id), "角色在线");
        let tx = self.database.unchecked_transaction()?;
        self.assign_expert(&tx,&row,profession)?;
        tx.commit()?;
        Ok(if profession == 1 {format!("enchanter={name}")} else {format!("expert={profession},{name}")})
    }
}

impl Session {
    /// 48A5CB、48A617、48A66E 检查职业、重复学习和等级。179 的材料及概率只由频道确定。
    pub(super) fn enchant(
        &mut self,
        store: &mut Store,
        frame: &Frame,
        updates: &mut Vec<Frame>,
    ) -> Result<Vec<u8>> {
        let denied = if frame.opcode == USE_STACKABLE {
            vec![0, 0x11, 0]
        } else {
            vec![0, 0x11]
        };
        let (Some(row), Some(data), Ok((request, check))) = (
            &self.selected,
            &self.loading_data,
            Request::parse(frame.opcode, &frame.body),
        ) else {
            return Ok(denied);
        };
        if self.area.is_none()
            || self.dungeon.is_some()
            || self.selecting_dungeon.is_some()
            || store.parties.run(self.actor_id).is_some()
            || !store.leases.contains(&row.id)
        {
            return Ok(denied);
        }
        let mask = if let Some(check) = check {
            let mask = check ^ data.inventory_value()?;
            if mask > 0x7fff || self.loading_mask.is_some_and(|m| m != mask) {
                return Ok(denied);
            }
            Some(mask)
        } else {
            self.loading_mask
        };
        let id = row.id;
        let tx = store.database.unchecked_transaction()?;
        let (job, exp) = expert(&tx, id)?;
        if job != 1 {
            return Ok(denied);
        }
        let table = &store.equipment.1.enchanter;
        let eligible = |recipe| {
            table.can_learn(recipe, exp)
                && table.recipes[&recipe].skills.iter().all(|&(id, level)| {
                    data.skill_info.as_ref().is_some_and(|info| {
                        info.skills.iter().any(|&[_, n, learned]| {
                            u32::from(n) == id && u32::from(learned) >= level
                        })
                    })
                })
        };
        let mut notifications = Vec::new();
        let (costs, mut result, attempt) = match request {
            Request::Learn { slot } => {
                let Some(item) = data.inventory.item(0, slot) else {
                    return Ok(denied);
                };
                if !eligible(item.id) || tx.execute(
                    "INSERT OR IGNORE INTO character_expert_recipes(character_id,recipe) VALUES(?1,?2)",
                    params![id, item.id],
                )? != 1 {
                    return Ok(denied);
                }
                notifications.push(recipes(&tx, id)?);
                let mut body = vec![1];
                body.extend(slot.to_le_bytes());
                body.push(0);
                (
                    vec![Material {
                        slot,
                        id: item.id,
                        amount: 1,
                    }],
                    body,
                    None,
                )
            }
            Request::Personal { recipe, slot } => {
                if !eligible(recipe) || !tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM character_expert_recipes WHERE character_id=?1 AND recipe=?2)",
                    params![id, recipe],
                    |r| r.get::<_, bool>(0),
                )? {
                    return Ok(denied);
                }
                let Some(target) = data.inventory.item(0, slot) else {
                    return Ok(vec![0, 0x15]);
                };
                let Some(equ) = store.equipment.0.get(&target.id) else {
                    return Ok(vec![0, 0x15]);
                };
                let Some(card) = table
                    .items
                    .get(&recipe)
                    .and_then(|v| table.cards.get(&v[1]))
                else {
                    return Ok(denied);
                };
                if !card.slots.contains(&equ.slot) {
                    return Ok(vec![0, 0x17]);
                }
                if crate::item_attr::locked(&tx, id, 0, slot)? {
                    return Ok(vec![0, 0x17]);
                }
                let Some(plan) =
                    EnchantPlan::prepare(&store.equipment, &data.inventory, recipe, slot, exp)
                else {
                    return Ok(denied);
                };
                let mut target = target.clone();
                let mut rng = rand::rng();
                let success = rng.random_range(0..100) < plan.rate[1];
                let old = target.enchant;
                if success {
                    target.enchant = plan.card;
                }
                let updated = tx.execute(
                    "UPDATE character_items SET enchant=?1 WHERE character_id=?2 AND space=0
                     AND slot=?3 AND item_id=?4 AND enchant=?5 AND additional=?6 AND attribute=?7
                     AND durability=?8 AND sealed=?9 AND enhance_type=?10 AND enhance_value=?11",
                    params![target.enchant, id, slot, target.id, old, target.additional,
                            target.attribute, target.durability, target.sealed,
                            target.enhance_type, target.enhance_value],
                )?;
                if updated != 1 {
                    return Ok(denied);
                }
                // 本项目频道规则：EXJ 后两列作熟练经验区间，成功和失败均消耗材料，失败保留原卡。
                let [_, _, lo, hi] = plan.rate;
                ensure!(0 <= lo && lo <= hi, "invalid EXJ experience range");
                let next = exp
                    .saturating_add(rng.random_range(lo..=hi) as u32)
                    .min(table.experience.last().context("empty EXJ")?.0)
                    .max(exp);
                tx.execute(
                    "UPDATE character_expert_jobs SET experience=?2 WHERE character_id=?1",
                    params![id, next],
                )?;
                let mut body = vec![1, 0, u8::from(success)];
                body.extend(next.to_le_bytes());
                body.extend(
                    data.inventory
                        .currency(0)
                        .context("missing gold")?
                        .to_le_bytes(),
                );
                (plan.materials, body, Some(target))
            }
        };
        for cost in &costs {
            let dest = destination(&store.equipment, &store.archive, cost.id)?;
            if !dest.stackable || !dest.accepts(0, cost.slot) {
                return Ok(denied);
            }
        }
        let Ok(mut changes) = Material::remaining(&costs, &data.inventory) else {
            return Ok(denied);
        };
        if !crate::dungeon::consume_stacks(&tx, id, data, &costs)? {
            return Ok(denied);
        }
        if let Some(target) = attempt {
            result.push(changes.items.len().try_into()?);
            for i in &changes.items {
                result.push(0);
                result.extend(i.slot.to_le_bytes());
                result.extend(i.additional.to_le_bytes());
            }
            changes.items.push(target);
            notifications.extend(store.worn_frames(&tx, row, self.actor_id)?);
        }
        notifications.push(Frame {
            kind: 0,
            opcode: UPDATE_ITEM_LIST,
            body: changes.body(false)?,
        });
        let mut preview = data.clone();
        for f in &notifications {
            preview.receive(f.opcode, &f.body)?;
        }
        tx.commit()?;
        self.loading_mask = mask;
        self.install_updates(store, &notifications)?;
        updates.extend(notifications);
        Ok(result)
    }
}
