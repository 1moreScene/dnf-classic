//! CharacterStore.Mentor 的徒弟经验和师父返还。只记录实际发奖或扣费事务中产生的贡献。
use super::MentorRules;
use crate::{
    Store,
    db::{Connection, OptionalExtension, params},
    world::World,
};
use anyhow::{Context, Result, ensure};

/// SettleMentorContributions 提交后交给在线师父的通知 76 数据。
#[derive(Debug, PartialEq, Eq)]
pub(super) struct MentorReward {
    pub mentor_id: i64,
    pub source: String,
    pub gold: u32,
    pub fatigue: u16,
}

impl World {
    /// 使用同一笔事务锁定学生的直接上级，查在线目录时不持有别的频道锁。
    fn online_mentor(&self, tx: &Connection, student: i64) -> Result<Option<(i64, u32)>> {
        let relation = tx
            .query_row_for_update(
                "SELECT mentor_id,experience FROM mentor_relations WHERE student_id=?1",
                [student],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        Ok(relation.filter(|&(id, _)| self.social_recipient(id).is_some()))
    }

    /// RecordMentorContributionLocked 与拾取、普通翻牌及疲劳扣除共用外层事务。
    pub(crate) fn record_mentor_contribution(
        &self,
        tx: &Connection,
        student: i64,
        gold: u32,
        fatigue: u16,
    ) -> Result<()> {
        if gold == 0 && fatigue == 0 {
            return Ok(());
        }
        let Some((mentor, _)) = self.online_mentor(tx, student)? else {
            return Ok(());
        };
        // 只允许同一对师徒累加。断绝由关系外键级联回收，残留的不匹配行不能移交新师父。
        if tx.execute(
            "UPDATE mentor_contributions SET gold=gold+?3,fatigue=fatigue+?4
             WHERE student_id=?1 AND mentor_id=?2",
            params![student, mentor, gold, fatigue],
        )? == 0
        {
            tx.execute(
                "INSERT INTO mentor_contributions(student_id,mentor_id,gold,fatigue) VALUES(?1,?2,?3,?4)",
                params![student, mentor, gold, fatigue],
            )?;
        }
        Ok(())
    }
}

/// AddExperienceWithMentor 的整数乘除。普通通关享有最少一点，击杀允许向下取整为零。
fn bonus(base: u32, grade: u8, clear: bool) -> u32 {
    let points = u64::from(base) * u64::from(grade) / 100;
    points.max(u64::from(clear && grade != 0)) as u32
}

impl Store {
    /// AwardExperience 的基数不含公会和其他分项。上限已由击杀、通关两个调用方检查。
    pub(crate) fn mentor_bonus(
        &self,
        tx: &Connection,
        student: i64,
        base: u32,
        clear: bool,
    ) -> Result<u32> {
        Ok(self
            .world
            .online_mentor(tx, student)?
            .map_or(0, |(_, exp)| {
                bonus(base, self.mentor_rules.grade(exp), clear)
            }))
    }

    /// 只在有贡献时开启写事务。上级离线时仍消费本次记录，不能留到以后上线补领。
    pub(super) fn settle_mentor(&self, character: i64) -> Result<Option<MentorReward>> {
        settle(&self.database, &self.mentor_rules, character, |id| {
            self.world.social_recipient(id).is_some()
        })
    }
}

/// 师徒等级与当前在线徒弟占比先按单精度相加，随后用双精度乘贡献量并截断。
fn ratio(grade: u8, online: usize, capacity: u8) -> Result<f64> {
    ensure!(capacity > 0, "师父当前等级没有徒弟名额");
    Ok(f64::from(
        f32::from(grade) * 0.01 + online as f32 / f32::from(capacity) * 0.05,
    ))
}

/// 同一游戏日分别累计角色和账号返还量，只按最终可减少的已用疲劳占用额度。
fn refund(
    tx: &Connection,
    rules: &MentorRules,
    mentor: i64,
    account: i64,
    requested: u32,
    used: u16,
    day: i64,
) -> Result<u16> {
    if requested == 0 || rules.character_fatigue_limit == 0 || rules.account_fatigue_limit == 0 {
        return Ok(0);
    }
    let individual: u16 = tx
        .query_row_for_update(
            "SELECT amount FROM mentor_daily_fatigue WHERE character_id=?1 AND day=?2",
            params![mentor, day],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(0);
    let shared: u16 = tx
        .query_row_for_update(
            "SELECT amount FROM mentor_account_fatigue WHERE account_id=?1 AND day=?2",
            params![account, day],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(0);
    let amount = used
        .min(requested.try_into().unwrap_or(u16::MAX))
        .min(rules.character_fatigue_limit.saturating_sub(individual))
        .min(rules.account_fatigue_limit.saturating_sub(shared));
    // 参考服在申请量非零时推进游戏日，已用疲劳为零时本日额度仍保持未消费。
    tx.execute(
        "INSERT INTO mentor_daily_fatigue(character_id,day,amount) VALUES(?1,?2,?3)
         ON DUPLICATE KEY UPDATE day=VALUES(day),amount=VALUES(amount)",
        params![mentor, day, individual + amount],
    )?;
    tx.execute(
        "INSERT INTO mentor_account_fatigue(account_id,day,amount) VALUES(?1,?2,?3)
         ON DUPLICATE KEY UPDATE day=VALUES(day),amount=VALUES(amount)",
        params![account, day, shared + amount],
    )?;
    Ok(amount)
}

/// SettleMentorContributions 先取在线快照，再锁定师父余额和贡献，交付、日限及消费同成同败。
fn settle(
    db: &Connection,
    rules: &MentorRules,
    student: i64,
    online: impl Fn(i64) -> bool,
) -> Result<Option<MentorReward>> {
    let Some(mentor) = db
        .query_row(
            "SELECT mentor_id FROM mentor_contributions WHERE student_id=?1",
            [student],
            |r| r.get::<_, i64>(0),
        )
        .optional()?
    else {
        return Ok(None);
    };
    let present = online(mentor);
    let mut count = 0;
    if present {
        let mut children =
            db.prepare_cached("SELECT student_id FROM mentor_relations WHERE mentor_id=?1")?;
        for id in children.query_map([mentor], |r| r.get(0))? {
            count += usize::from(online(id?));
        }
    }
    let tx = db.unchecked_transaction()?;
    let mut result = None;
    if present {
        // 先锁定接收者，避免不同徒弟同时结算时透支金币上限或日限。
        let (level, account, used, balance) = tx.query_row_for_update(
            "SELECT c.level,c.account_id,c.used_fatigue,p.gold FROM characters c
             JOIN character_progress p USING(character_id) WHERE c.character_id=?1",
            [mentor],
            |r| {
                Ok((
                    r.get::<_, usize>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, u16>(2)?,
                    r.get::<_, u32>(3)?,
                ))
            },
        )?;
        let Some((gold, fatigue, experience)) = tx.query_row_for_update(
            "SELECT p.gold,p.fatigue,r.experience FROM mentor_contributions p
             JOIN mentor_relations r USING(student_id,mentor_id) WHERE p.student_id=?1 AND p.mentor_id=?2",
            params![student, mentor], |r| Ok((r.get::<_,u32>(0)?,r.get::<_,u32>(1)?,r.get::<_,u32>(2)?)),
        ).optional()? else {
            return Ok(None);
        };
        let capacity = *rules.capacity.get(level).context("师父等级超出名额表")?;
        let rate = ratio(rules.grade(experience), count, capacity)?;
        let gold = ((f64::from(gold) * rate) as u32).min(
            (i32::MAX as u32)
                .checked_sub(balance)
                .context("师父金币超出上限")?,
        );
        let fatigue = refund(
            &tx,
            rules,
            mentor,
            account,
            (f64::from(fatigue) * rate) as u32,
            used,
            crate::stamina::day(crate::avatar::now()?),
        )?;
        if gold > 0 {
            ensure!(
                tx.execute(
                    "UPDATE character_progress SET gold=gold+?2 WHERE character_id=?1 AND gold=?3",
                    params![mentor, gold, balance],
                )? == 1,
                "师父金币已改变"
            );
        }
        if fatigue > 0 {
            ensure!(tx.execute(
                "UPDATE characters SET used_fatigue=used_fatigue-?2 WHERE character_id=?1 AND used_fatigue=?3",
                params![mentor, fatigue, used],
            )? == 1, "师父疲劳已改变");
        }
        if gold > 0 || fatigue > 0 {
            let source = tx.query_row(
                "SELECT name FROM characters WHERE character_id=?1",
                [student],
                |r| r.get(0),
            )?;
            result = Some(MentorReward {
                mentor_id: mentor,
                source,
                gold,
                fatigue,
            });
        }
    }
    let removed = tx.execute(
        "DELETE FROM mentor_contributions WHERE student_id=?1 AND mentor_id=?2",
        params![student, mentor],
    )?;
    ensure!(!present || removed == 1, "师徒贡献已结算");
    tx.commit()?;
    Ok(result)
}

#[cfg(test)]
#[path = "rewards_test.rs"]
mod tests;
