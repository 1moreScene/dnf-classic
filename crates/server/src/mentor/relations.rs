//! CharacterStore.Mentor 的双向关系读取、登记、断绝和亲密度推进。
use super::MentorRules;
use crate::{
    Store, avatar,
    db::{Connection, OptionalExtension, params},
    stamina,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::mentor::{Member, Notice, OFFLINE};

#[derive(Copy, Clone)]
pub(super) struct Participant {
    pub id: i64,
    pub account: i64,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) struct Join {
    pub master: i64,
    pub levels: [u8; 2],
}

/// JoinMentors 请求时只预检，接受时用同一流程重读双方等级、账号、冷却、名额和祖先链。
pub(super) fn join(
    db: &Connection,
    rules: &MentorRules,
    participants: [Participant; 2],
    commit: bool,
    now: i64,
) -> Result<std::result::Result<Join, u8>> {
    let [first, second] = participants;
    if first.id <= 0 || second.id <= 0 || first.id == second.id {
        return Ok(Err(49));
    }
    let tx = db.unchecked_transaction()?;
    // 固定角色锁顺序，避免反向邀请与升级并发时形成相反的锁序。
    let mut levels = [0; 2];
    let indexes = if first.id < second.id { [0, 1] } else { [1, 0] };
    for i in indexes {
        let p = participants[i];
        let Some((level,gm))=tx.query_row_for_update(
            "SELECT c.level,a.gm_enabled FROM characters c JOIN accounts a ON a.account_id=c.account_id
             WHERE c.character_id=?1 AND c.account_id=?2",
            [p.id,p.account], |row|Ok((row.get::<_,u8>(0)?,row.get::<_,bool>(1)?))
        ).optional()? else {return Ok(Err(49))};
        if i == 1 && gm {
            return Ok(Err(90));
        }
        levels[i] = level;
    }
    if levels[0] == levels[1] {
        return Ok(Err(44));
    }
    let upper = usize::from(levels[1] > levels[0]);
    if levels[upper] < 18 {
        return Ok(Err(46));
    }
    let Some(&limit) = rules.capacity.get(usize::from(levels[upper])) else {
        return Ok(Err(3));
    };
    let master = participants[upper].id;
    let student = participants[1 - upper].id;
    // 参考服用本游戏日起点及其前两天的起点判定；沿用全项目东八区六点分界。
    let boundary = stamina::next_day(now) - 86400;
    if tx
        .prepare(
            "SELECT 1 FROM mentor_activity WHERE character_id IN (?1,?2)
         AND (registered_at>=?3 OR deleted_at>=?4)",
        )?
        .exists([master, student, boundary, boundary - 2 * 86400])?
    {
        return Ok(Err(55));
    }
    if tx
        .prepare("SELECT 1 FROM mentor_relations WHERE student_id=?1")?
        .exists([student])?
    {
        return Ok(Err(if upper == 0 { 43 } else { 53 }));
    }
    let count = tx.query_row(
        "SELECT count(*) FROM mentor_relations WHERE mentor_id=?1",
        [master],
        |row| row.get::<_, usize>(0),
    )?;
    if count >= usize::from(limit) {
        return Ok(Err(if upper == 0 { 52 } else { 42 }));
    }
    // 亲密度关系不随双方升级自动反转；从新师父往上检查完整链，UNION 还可终止异常旧环。
    if tx
        .prepare(
            "WITH RECURSIVE parents(id) AS (
           SELECT character_id FROM characters WHERE character_id=?1
           UNION SELECT r.mentor_id FROM mentor_relations r JOIN parents p ON r.student_id=p.id
         ) SELECT 1 FROM parents WHERE id=?2",
        )?
        .exists([master, student])?
    {
        return Ok(Err(50));
    }
    if commit {
        tx.execute(
            "INSERT INTO mentor_relations(student_id,mentor_id,joined_at) VALUES(?1,?2,?3)",
            [student, master, now],
        )?;
        for p in participants {
            tx.execute("INSERT INTO mentor_activity(character_id,registered_at) VALUES(?1,?2)
                        ON DUPLICATE KEY UPDATE registered_at=VALUES(registered_at)",[p.id,now])?;
        }
        tx.commit()?;
    }
    Ok(Ok(Join { master, levels }))
}

/// RemoveMentor 支持离线对象；只为主动断绝者记录冷却，关系外键负责取消待结算贡献。
pub(super) fn remove(db: &Connection, owner: Participant, name: &str) -> Result<Option<i64>> {
    let tx = db.unchecked_transaction()?;
    let peer = tx
        .query_row(
            "SELECT p.character_id FROM characters c JOIN characters p ON p.name=?3
         JOIN mentor_relations r ON (r.student_id=c.character_id AND r.mentor_id=p.character_id)
         OR (r.mentor_id=c.character_id AND r.student_id=p.character_id)
         WHERE c.account_id=?1 AND c.character_id=?2",
            params![owner.account, owner.id, name],
            |r| r.get::<_, i64>(0),
        )
        .optional()?;
    let Some(id) = peer else { return Ok(None) };
    ensure!(
        tx.execute(
            "DELETE FROM mentor_relations WHERE (student_id=?1 AND mentor_id=?2)
                        OR (student_id=?2 AND mentor_id=?1)",
            [owner.id, id]
        )? == 1,
        "师徒关系已变更"
    );
    tx.execute(
        "INSERT INTO mentor_activity(character_id,deleted_at) VALUES(?1,?2)
                ON DUPLICATE KEY UPDATE deleted_at=VALUES(deleted_at)",
        [owner.id, avatar::now()?],
    )?;
    tx.commit()?;
    Ok(Some(id))
}

/// ReadMentors 的直接上下级。发言、脉搏和上下线均不扩散到同门或隔代关系。
pub(super) fn peers(db: &Connection, owner: i64) -> Result<Vec<(i64, bool)>> {
    db.prepare(
        "SELECT mentor_id,1 FROM mentor_relations WHERE student_id=?1
         UNION ALL SELECT student_id,0 FROM mentor_relations WHERE mentor_id=?1",
    )?
    .query_map([owner], |row| Ok((row.get(0)?, row.get(1)?)))?
    .collect()
}

impl Store {
    /// Handle_CHAT 类别 8 由调用方在有关系时另加本人。
    pub(crate) fn mentor_ids(&self, owner: i64) -> Result<Vec<i64>> {
        Ok(peers(&self.database, owner)?
            .into_iter()
            .map(|(id, _)| id)
            .collect())
    }

    /// ListForCharacter 固定留一个师父位，徒弟按角色号排列。进度是当前级已积累量与级差。
    pub(super) fn mentor_list(&self, owner: i64) -> Result<Notice> {
        let rules = &self.mentor_rules;
        let mut master = None;
        let mut students = Vec::new();
        let mut rows = self
            .database
            .prepare(
                "SELECT c.character_id,c.name,c.level,r.student_id=?1,r.experience
             FROM mentor_relations r JOIN characters c ON c.character_id=
             CASE WHEN r.student_id=?1 THEN r.mentor_id ELSE r.student_id END
             WHERE r.student_id=?1 OR r.mentor_id=?1 ORDER BY r.student_id=?1 DESC,c.character_id",
            )?
            .query([owner])?;
        while let Some(r) = rows.next()? {
            let id = r.get(0)?;
            let exp = r.get::<_, u32>(4)?;
            let intimacy = rules.grade(exp);
            let base = rules.experience[usize::from(intimacy) - 1];
            let end = rules.experience[usize::from(intimacy)];
            let member = Member {
                name: r.get(1)?,
                level: r.get(2)?,
                channel: self
                    .world
                    .social_recipient(id)
                    .map_or(OFFLINE, |(_, channel, _)| channel),
                blocks_owner: false,
                intimacy,
                experience: exp.min(end) - base,
                required: end - base,
            };
            if r.get::<_, bool>(3)? {
                master = Some(member);
            } else {
                students.push(member);
            }
        }
        Ok(Notice::List { master, students })
    }

    /// 每个在线角色独立推进一次双方均在线的直接关系，参考 Pulse 不额外推送名册。
    pub(super) fn pulse_mentor(&self, owner: i64) -> Result<()> {
        let online = self
            .mentor_ids(owner)?
            .into_iter()
            .filter(|&id| self.world.social_recipient(id).is_some())
            .collect::<Vec<_>>();
        if online.is_empty() || self.world.social_recipient(owner).is_none() {
            return Ok(());
        }
        let maximum = self
            .mentor_rules
            .experience
            .last()
            .context("师徒经验表为空")?;
        let tx = self.database.unchecked_transaction()?;
        for peer in online {
            tx.execute(
                "UPDATE mentor_relations SET experience=LEAST(experience+1,?3)
                        WHERE (student_id=?1 AND mentor_id=?2) OR (student_id=?2 AND mentor_id=?1)",
                params![owner, peer, maximum],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}
