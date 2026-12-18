//! 服务端负责经验、升级、SP 与体力结算。控制台只提交增量，不进入玩家协议。
use crate::{
    Session, Shared, Store, Stored,
    town_presence::{identity, notification},
};
use anyhow::{Context, Result, ensure};
use dnf_game::character::experience::{ExperienceLevels, SkillPointTable};
use dnf_protocol::{
    Frame,
    inventory::{PROGRESS, Progress},
    town::CITRIS_NOTIFICATION_4,
};
use rusqlite::{Transaction, params};
use std::sync::mpsc;

pub(super) struct Progression {
    levels: ExperienceLevels,
    points: SkillPointTable,
}

pub(super) struct Award {
    progress: Progress,
    pub(super) gained: u32,
    points: u16,
    recovered: bool,
    leveled: bool,
}

impl Progression {
    /// 普通经验入账与转职重置必须共用同一条 SP 曲线。
    pub(super) fn earned_sp(&self, total: u32) -> Result<u16> {
        self.points.at_experience(&self.levels, total)
    }
    /// 只把目标等级换算成原表经验，不直接覆盖角色等级或已发 SP 记录。
    #[cfg(feature = "gm-api")]
    pub(super) fn required_for_level(&self, level: u8, total: u32) -> Result<u32> {
        self.levels.required_for_level(level, total)
    }
    /// 与 GameServices 一致，优先读取 PVF 的 SP 表。当前 Citris 使用外部配置。
    pub fn load(archive: &dnf_pvf::Archive) -> Result<Self> {
        let points = match archive.find("etc/sptable.etc") {
            Ok(entry) => SkillPointTable::parse(&archive.read_entry(entry)?)?,
            Err(_) => SkillPointTable::parse(include_bytes!("../../../config/sp_table.etc"))?,
        };
        Ok(Self {
            levels: ExperienceLevels::load(archive)?,
            points,
        })
    }

    /// 调用者在同一事务中读取角色等级并构造通知。经验、余额或成长任何一项失败都回滚。
    pub fn add_experience(
        &self,
        tx: &Transaction<'_>,
        row: &mut Stored,
        delta: u32,
    ) -> Result<Award> {
        let (total, balance, stamina, win_points, awarded) = tx.prepare_cached(
            "SELECT experience,skill_points,stamina,win_points,sp_awarded_level FROM character_progress WHERE character_id=?1"
        )?.query_row([row.id], |r| Ok((r.get::<_, u32>(0)?, r.get::<_, u16>(1)?,
            r.get::<_, u8>(2)?, r.get::<_, u32>(3)?, r.get::<_, u8>(4)?)))?;
        let old = row.character.level;
        let (level, experience) = self.levels.add_experience(old, total, delta);
        // CharacterStore.Experience 139 对累计值作差，避免多次小额奖励丢失取整余数。
        // 旧库选角时只补发记录落后的整级，不能再次发放已领的点数。
        let previous = self.levels.add_experience(old, total, 0).0;
        let start = old.max(awarded).min(level);
        let restored = self.points.award(start, previous.max(start), balance)?;
        let skill_points = restored
            .checked_add(self.earned_sp(experience)? - self.earned_sp(total)?)
            .context("SP overflow")?;
        let recovered = level > old && stamina < 100;
        if experience != total || level > awarded || recovered {
            ensure!(tx.prepare_cached(
                "UPDATE character_progress SET experience=?2,skill_points=?3,stamina=?4,sp_awarded_level=?5 WHERE character_id=?1"
            )?.execute(params![row.id, experience, skill_points, if recovered { 100 } else { stamina }, awarded.max(level)])? == 1,
                "missing character progress");
        }
        if level > old {
            ensure!(
                tx.execute(
                    "UPDATE characters SET level=?2 WHERE character_id=?1 AND level=?3",
                    params![row.id, level, old]
                )? == 1,
                "stale character level"
            );
            row.character.level = level;
        }
        Ok(Award {
            progress: Progress::new(level, experience, skill_points, win_points),
            gained: experience - total,
            points: skill_points - balance,
            recovered,
            leveled: level > old,
        })
    }
}

impl Store {
    /// 在线结算只向本人发送 37，升级时再按 sendUpdatedStats 补齐身份和详情。
    pub(super) fn award_experience(
        &self,
        row: &mut Stored,
        actor: u16,
        delta: u32,
    ) -> Result<(Award, Vec<Frame>)> {
        let tx = self.database.unchecked_transaction()?;
        let result = self.stage_experience(&tx, row, actor, delta, 0, None)?;
        tx.commit()?;
        Ok(result)
    }
    /// 将首次普通通关记录与本次经验、升级放在一个事务中。
    pub(super) fn stage_experience(
        &self,
        tx: &Transaction<'_>,
        row: &mut Stored,
        actor: u16,
        delta: u32,
        party_bonus: u32,
        clear: Option<(u16, u8)>,
    ) -> Result<(Award, Vec<Frame>)> {
        ensure!(self.leases.contains(&row.id), "角色租约失效");
        ensure!(
            !Self::read_growth(tx, row)?,
            "角色资料正在变更，请先完成同步"
        );
        let mut award = self.progression.add_experience(tx, row, delta)?;
        award.progress.party_experience = party_bonus.min(award.gained);
        let mut frames = Vec::new();
        if award.gained != 0 || award.leveled {
            frames.push(notification(PROGRESS, award.progress.body()));
        }
        if award.recovered {
            frames.push(notification(CITRIS_NOTIFICATION_4, vec![100]));
        }
        if award.leveled {
            let document = self
                .character_documents
                .get(&row.character.job)
                .context("missing selected CHR")?;
            frames.extend(
                self.character_frames(tx, row, actor, document, false)?
                    .into_iter()
                    .filter(|f| f.opcode != PROGRESS),
            );
        }
        if let Some((index,difficulty)) = clear && difficulty>0 && tx.execute(
            "INSERT INTO dungeon_permissions(character_id,dungeon_id,difficulty) VALUES(?1,?2,?3)
             ON CONFLICT(character_id,dungeon_id) DO UPDATE SET difficulty=?3 WHERE difficulty<?3",
            params![row.id,index,difficulty],
        )? != 0 {
            frames.push(notification(
                dnf_protocol::dungeon::DUNGEON_PERMISSIONS,
                dnf_protocol::dungeon::permissions_body(&[(index,difficulty)])?,
            ));
        }
        Ok((award, frames))
    }
}

impl Session {
    /// 同步连接自身、街道和队伍的快照，供下一次入场和选图校验使用。
    pub(super) fn install_updates(&mut self, store: &mut Store, updates: &[Frame]) -> Result<()> {
        if updates.is_empty() {
            return Ok(());
        }
        let data = self.loading_data.as_mut().context("missing player data")?;
        for update in updates {
            data.receive(update.opcode, &update.body)?;
        }
        if let [frame] = updates
            && frame.opcode == PROGRESS
        {
            store.parties.update_experience(self.actor_id, data);
            return Ok(());
        }
        if let Some(identity) = identity(updates) {
            self.town_identity = Some(identity.clone());
            store.town.update_identity(self.actor_id, identity);
        }
        store.parties.refresh(self)
    }

    /// 仅允许对城镇角色操作，选图与加载期间不改写已冻结的校验资料。
    pub(super) fn award_experience(&mut self, shared: &Shared, amount: u32) -> Result<String> {
        let mut store = shared
            .store
            .lock()
            .map_err(|_| anyhow::anyhow!("频道状态不可用"))?;
        ensure!(
            self.area.is_some()
                && self.selecting_dungeon.is_none()
                && self.dungeon.is_none()
                && store.parties.run(self.actor_id).is_none(),
            "角色不在城镇"
        );
        let mut row = self.selected.clone().context("未选中角色")?;
        let (award, frames) = store.award_experience(&mut row, self.actor_id, amount)?;
        self.selected = Some(row);
        self.install_updates(&mut store, &frames)?;
        let out = self.outbox.as_ref().context("角色队列已关闭")?;
        let queued = frames.iter().all(|frame| out.queue(frame));
        Ok(format!(
            "gained={} experience={} level={} sp_gained={} sp={} queued={queued}",
            award.gained,
            award.progress.experience,
            award.progress.level,
            award.points,
            award.progress.skill_points
        ))
    }
}

pub(super) struct Request {
    amount: u32,
    reply: mpsc::Sender<Result<String>>,
    #[cfg(feature = "gm-api")]
    gm: Option<(i64, dnf_gm_api::model::Action)>,
}

impl Request {
    /// GM 和控制台共用连接队列；角色主键必须在消费时再次核对。
    #[cfg(feature = "gm-api")]
    pub(super) fn gm(
        id: i64,
        action: dnf_gm_api::model::Action,
        reply: mpsc::Sender<Result<String>>,
    ) -> Self {
        Self {
            amount: 0,
            reply,
            gm: Some((id, action)),
        }
    }
    /// 玩家连接线程串行提交奖励，控制台错误不终止游戏会话。
    pub(super) fn complete(self, session: &mut Session, shared: &Shared) {
        #[cfg(feature = "gm-api")]
        if let Some((id, action)) = self.gm {
            let _ = self.reply.send(session.gm_apply(shared, id, action));
            return;
        }
        let _ = self
            .reply
            .send(session.award_experience(shared, self.amount));
    }
}

/// 锁内只定位并投递一次，释放频道锁后等待结算结果，不给相同名字的新连接重试。
pub(super) fn request(shared: &Shared, name: &str, amount: u32) -> Result<String> {
    let (reply, result) = mpsc::channel();
    shared
        .store
        .lock()
        .map_err(|_| anyhow::anyhow!("频道状态不可用"))?
        .parties
        .request_experience(
            name,
            Request {
                amount,
                reply,
                #[cfg(feature = "gm-api")]
                gm: None,
            },
        )?;
    result.recv().context("角色已离线，未收到结算结果")?
}
