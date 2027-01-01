//! QuestsHandler 612 和 CharacterGrowthAndSkillRules。与扣料、经验、完成记录共用事务。
use super::*;
use crate::Stored;
use dnf_game::skill::{learning, slots};
use dnf_protocol::skill::{SKILL_INFO, SKILL_SLOT_COUNT};
use dnf_pvf::quest::RewardType;
use crate::db::Transaction;
use std::collections::BTreeMap;

impl Store {
    /// 转职重新分配初始技能，觉醒只合并赠送技能。返回空值时由调用方回滚整笔交付。
    pub(super) fn change_career(
        &self,
        tx: &Transaction<'_>,
        row: &mut Stored,
        actor: u16,
        reward: RewardType,
        target: u8,
        expert: u8,
    ) -> Result<Option<(Vec<u8>, Vec<Frame>)>> {
        if reward == RewardType::GrowType
            && (row.character.grow_type() != 0 || !(1..=4).contains(&target))
        {
            return Ok(None);
        }
        self.apply_career(tx, row, actor, reward, target, expert)
    }

    /// 任务与本机 GM 共用 CHR 赠送、技能槽分配和整级 SP 重算。任务资格由调用方核定。
    pub(crate) fn apply_career(
        &self,
        tx: &Transaction<'_>,
        row: &mut Stored,
        actor: u16,
        reward: RewardType,
        target: u8,
        expert: u8,
    ) -> Result<Option<(Vec<u8>, Vec<Frame>)>> {
        self.apply_tree(tx, row, actor, reward, target, expert, false)
    }

    /// 遗忘之契约仍保留当前转职及已完成的觉醒。
    pub(crate) fn reset_lethe_tree(
        &self,
        tx: &Transaction<'_>,
        row: &mut Stored,
        actor: u16,
    ) -> Result<Option<(Vec<u8>, Vec<Frame>)>> {
        self.apply_tree(
            tx,
            row,
            actor,
            RewardType::GrowType,
            row.character.grow_type(),
            crate::enchant::expert(tx, row.id)?.0,
            true,
        )
    }

    /// 统一完成技能树、初始赠送、技能槽和整级 SP 结算。
    fn apply_tree(
        &self,
        tx: &Transaction<'_>,
        row: &mut Stored,
        actor: u16,
        reward: RewardType,
        target: u8,
        expert: u8,
        lethe: bool,
    ) -> Result<Option<(Vec<u8>, Vec<Frame>)>> {
        let id = row.id;
        let c = &row.character;
        let job = c.job;
        let doc = self.character_documents.get(&job).context("missing CHR")?;
        let reset = reward == RewardType::GrowType;
        let mut grants = BTreeMap::<u8, u8>::new();
        let growth = if reset {
            let grow = doc.growtypes.get(&(target + 1));
            if target != 0 && grow.is_none() {
                return Ok(None);
            }
            let base = doc
                .initial
                .as_ref()
                .and_then(|s| s.skills.as_deref())
                .unwrap_or_default();
            for entry in base.iter().chain(grow.and_then(|g| g.attributes.skills.as_ref()).into_iter().flatten()) {
                grants.insert(entry.skill.try_into()?, entry.level.try_into()?);
            }
            if lethe {
                for stage in 1..=c.awakening_type() {
                    if let Some(skills) = grow
                        .and_then(|g| g.awakenings.get(&stage))
                        .and_then(|a| a.awakening_skills.as_deref())
                    {
                        for entry in skills {
                            grants.insert(entry.skill.try_into()?, entry.level.try_into()?);
                        }
                    }
                }
            } else {
                tx.execute("DELETE FROM character_lethe WHERE character_id=?1", [id])?;
            }
            grants.retain(|_, n| *n > 0);
            if lethe { c.growth } else { target }
        } else {
            if c.grow_type() == 0 || target != c.awakening_type() + 1 || target > 2 {
                return Ok(None);
            }
            let Some(skills) = doc
                .growtypes
                .get(&(c.grow_type() + 1))
                .and_then(|s| s.awakenings.get(&target))
                .and_then(|s| s.awakening_skills.as_deref())
            else {
                return Ok(None);
            };
            for entry in skills {
                if entry.level > 0 {
                    grants.insert(entry.skill.try_into()?, entry.level.try_into()?);
                }
            }
            c.grow_type() | (target << 4)
        };
        if grants.is_empty() {
            return Ok(None);
        }
        let mut occupied = [false; SKILL_SLOT_COUNT];
        if reset {
            // ResetSkillSet 保留原有副职业技能的实际等级。
            if expert != 0 {
                let table = self.equipment.1.expert_job(expert).context("missing EXJ")?;
                let rank = table.rank(crate::enchant::expert(tx, id)?.1);
                for &(key, _) in &table.skills {
                    if lethe {
                        grants.insert(key.try_into()?,rank.try_into()?);
                    } else if let Some(n) = tx.query_row("SELECT level FROM character_skills WHERE character_id=?1 AND skill_id=?2",params![id,key],|r|r.get::<_,u8>(0)).optional()? {
                        grants.insert(key.try_into()?,n);
                    }
                }
            }
            tx.execute(
                "UPDATE character_progress SET skill_points=?1 WHERE character_id=?2",
                params![u32::from(self.progression.earned_sp(c.level)?)
                    .saturating_add(crate::experience::permanent_sp(tx, id)?).min(u16::MAX.into()), id],
            )?;
            tx.execute("DELETE FROM character_skills WHERE character_id=?1", [id])?;
        } else {
            for [slot, _, _] in self.skill_info(tx, row, doc)?.skills {
                occupied[usize::from(slot)] = true;
            }
        }
        let mut load = learning::load_batch(&self.archive, job);
        for (&skill, &level) in &grants {
            if !reset && tx.execute("UPDATE character_skills SET level=GREATEST(level,?3) WHERE character_id=?1 AND skill_id=?2",params![id,skill,level])? != 0 { continue; }
            let table = load(skill)?;
            let allocate = if reset {
                slots::allocate_slot
            } else {
                slots::allocate_panel_slot
            };
            let Ok(slot) = allocate(skill, &table, &occupied) else {
                return Ok(None);
            };
            occupied[usize::from(slot)] = true;
            tx.execute(
                "INSERT INTO character_skills(character_id,skill_id,level) VALUES(?1,?2,?3)",
                params![id, skill, level],
            )?;
            tx.execute("INSERT INTO character_skill_slots(character_id,skill_id,slot_index) VALUES(?1,?2,?3)",params![id,skill,slot])?;
        }
        if tx.execute(
            "UPDATE characters SET grow_type=?1 WHERE character_id=?2 AND grow_type=?3",
            params![growth, id, c.growth],
        )? != 1
        {
            return Ok(None);
        }
        row.character.growth = growth;
        let info = self.skill_info(tx, row, doc)?;
        let mut body = vec![reward as u8, target, grants.len().try_into()?];
        for skill in grants.keys() {
            body.extend(
                info.skills
                    .iter()
                    .find(|v| v[1] == *skill)
                    .context("missing career skill")?,
            );
        }
        // 当前角色库只持有一棵技能树，仍保留第二棵树的计数字段。
        body.push(0);
        let mut frames = self.character_frames(tx, row, actor, doc, false)?;
        frames.push(Frame {
            kind: 0,
            opcode: SKILL_INFO,
            body: info.body()?,
        });
        Ok(Some((body, frames)))
    }
}
