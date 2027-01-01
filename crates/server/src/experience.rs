//! 服务端负责经验、升级、SP 与体力结算。控制台只提交增量，不进入玩家协议。
use crate::{
    Session, Shared, Store, Stored,
    town_presence::{identity, notification},
};
use anyhow::{Context, Result, ensure};
use dnf_game::character::experience::{ExperienceLevels, SkillPointTable};
use dnf_protocol::{
    Frame,
    inventory::{IncreaseEffect, IncreaseStatus, Material, PROGRESS, Progress, main_slot},
    town::CITRIS_NOTIFICATION_4,
};
use crate::db::{Transaction, params};
use std::sync::mpsc;

pub(super) struct Progression {
    levels: ExperienceLevels,
    points: SkillPointTable,
}

pub(super) struct Award {
    progress: Progress,
    pub(super) gained: u32,
    pub(super) points: u16,
    recovered: bool,
    leveled: bool,
}

/// 洗点和遗忘快照分别记录已用 SP 书的累计面值，与升级发放记录互不覆盖。
pub(super) fn permanent_sp(db: &crate::db::Connection, id: i64) -> Result<u32> {
    Ok(db.prepare_cached("SELECT coalesce(sum(amount*used_count),0) FROM character_permanent_items
        WHERE character_id=?1 AND effect=0")?.query_row([id], |r| r.get(0))?)
}

/// 每次构造 USERINFO1 都从原等级记录出发叠加石头，不能重复累加旧快照。
pub(super) fn install_stones(db: &crate::db::Connection, id: i64, stats: &mut dnf_protocol::player::CharacterStats) -> Result<()> {
    let mut stmt = db.prepare_cached("SELECT effect,sum(amount*used_count) FROM character_permanent_items
        WHERE character_id=?1 AND effect BETWEEN 2 AND 9 GROUP BY effect")?;
    let mut rows = stmt.query([id])?;
    while let Some(row) = rows.next()? {
        IncreaseEffect::try_from(row.get::<_,u8>(0)?)?.restore_stones(stats, row.get(1)?)?;
    }
    Ok(())
}

/// 礼包、补充道具和倒计时购买共用余额的条件更新，失败时由调用者撤销整笔扣料或支付。
pub(super) fn grant_coins(tx: &Transaction<'_>, owner: i64, old: u32, amount: u32) -> Result<dnf_protocol::inventory::Item> {
    let additional = old.checked_add(amount).context("revival balance overflow")?;
    ensure!(additional <= i32::MAX as u32, "revival coin limit");
    ensure!(tx.execute(
        "UPDATE character_progress SET revival_coins=?1 WHERE character_id=?2 AND revival_coins=?3",
        params![additional, owner, old],
    )? == 1, "stale revival balance");
    Ok(dnf_protocol::inventory::Item { slot: 1, id: 1, additional, ..Default::default() })
}

/// ConsumePermanentItem 校验角色余额和表中面值，任一字段超界都撤销整笔消耗。
fn record_permanent(tx: &Transaction<'_>, id: i64, result: IncreaseStatus, data: &dnf_protocol::player::PlayerData) -> Result<()> {
    if result.effect == IncreaseEffect::SkillPoints {
        let sp = data.skill_info.as_ref().context("missing skill info")?.sp;
        ensure!(tx.execute("UPDATE character_progress SET skill_points=skill_points+?2
            WHERE character_id=?1 AND skill_points=?3 AND skill_points+?2<=65535",
            params![id, result.gained, sp])? == 1, "SP overflow or stale balance");
    } else {
        let mut stats = data.local_details().context("missing stats")?.stats.clone();
        result.effect.add_to_stats(&mut stats, result.gained)?;
    }
    if tx.execute("UPDATE character_permanent_items SET used_count=used_count+1
        WHERE character_id=?1 AND item_id=?2 AND effect=?3 AND amount=?4 AND used_count<2147483647",
        params![id, result.source.id, result.effect as u8, result.gained])? == 0 {
        tx.execute("INSERT INTO character_permanent_items(character_id,item_id,effect,amount,used_count)
            VALUES(?1,?2,?3,?4,1)",params![id,result.source.id,result.effect as u8,result.gained])?;
    }
    Ok(())
}

impl Progression {
    /// 转职重置只累计已经达到的等级，与普通升级共用整级发放规则。
    pub(super) fn earned_sp(&self, level: u8) -> Result<u16> {
        self.points.award(1, level, 0)
    }
    /// 只把目标等级换算成原表经验，不直接覆盖角色等级或已发 SP 记录。
    #[cfg(all(debug_assertions, not(feature = "packaged")))]
    pub(super) fn required_for_level(&self, level: u8, total: u32) -> Result<u32> {
        self.levels.required_for_level(level, total)
    }
    /// 批量交付时按每次已获得的经验预览下一项奖励的等级衰减，最后一次性结算。
    #[cfg(all(debug_assertions, not(feature = "packaged")))]
    pub(super) fn preview(&self, level: u8, total: u32, delta: u32) -> (u8, u32) {
        self.levels.add_experience(level, total, delta)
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
        // 在同一主键查询里核对租约快照的等级、转职和本轮发放前的余额。
        let (total, balance, stamina, win_points, awarded) = tx.prepare_cached(
            "SELECT experience,skill_points,stamina,win_points,sp_awarded_level FROM character_progress
             JOIN characters USING(character_id) WHERE character_id=?1 AND level=?2 AND grow_type=?3"
        )?.query_row(params![row.id,row.character.level,row.character.growth], |r| Ok((r.get::<_, u32>(0)?, r.get::<_, u16>(1)?,
            r.get::<_, u8>(2)?, r.get::<_, u32>(3)?, r.get::<_, u8>(4)?))).context("角色资料正在变更，请先完成同步")?;
        let old = row.character.level;
        let (level, experience) = self.levels.add_experience(old, total, delta);
        // 只发放新达到且未领过的整级 SP，回退等级或消费余额都不重置已发记录。
        let skill_points = self
            .points
            .award(old.max(awarded).min(level), level, balance)?;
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

/// 通关和本机 GM 共用最高难度写入逻辑，低难度不能覆盖已有记录。
pub(super) fn unlock_difficulty(tx: &Transaction<'_>, id: i64, index: u16, difficulty: u8) -> Result<bool> {
    if difficulty==0 { return Ok(false); }
    // 先尝试插入，避免对不存在的主键加间隙锁后多队并发插入时互相等待。
    if tx.insert_if_absent("INSERT INTO dungeon_permissions(character_id,dungeon_id,difficulty)
        VALUES(?1,?2,?3)", params![id,index,difficulty])? != 0 {
        return Ok(true);
    }
    Ok(tx.execute("UPDATE dungeon_permissions SET difficulty=?3
        WHERE character_id=?1 AND dungeon_id=?2 AND difficulty<?3",params![id,index,difficulty])? != 0)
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
        let result = self.stage_experience(&tx, row, actor, delta, [0; 2], None)?;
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
        kill_bonuses: [u32; 2],
        clear: Option<(u16, u8)>,
    ) -> Result<(Award, Vec<Frame>)> {
        let (award, mut frames) = self.stage_progress(tx, row, actor, delta, kill_bonuses, false)?;
        if let Some((index,difficulty)) = clear && unlock_difficulty(tx, row.id, index, difficulty)? {
            frames.push(notification(
                dnf_protocol::dungeon::DUNGEON_PERMISSIONS,
                dnf_protocol::dungeon::permissions_body(&[(index,difficulty)])?,
            ));
        }
        Ok((award, frames))
    }

    /// 普通经验仅在升级时刷新属性，Handle_INCREASE_STATUS 每次成功都同步完整进度和属性。
    fn stage_progress(
        &self,
        tx: &Transaction<'_>,
        row: &mut Stored,
        actor: u16,
        delta: u32,
        kill_bonuses: [u32; 2],
        full: bool,
    ) -> Result<(Award, Vec<Frame>)> {
        ensure!(self.leases.contains(&row.id), "角色租约失效");
        let mut award = self.progression.add_experience(tx, row, delta)?;
        // MonsterExperienceHandler 141..143 回填封顶前的击杀分项。42C71C 另从累计经验得出实增量。
        [award.progress.party_experience, award.progress.master_apprentice_experience] = kill_bonuses;
        let mut frames = Vec::new();
        if full || award.gained != 0 || award.leveled {
            frames.push(notification(PROGRESS, award.progress.body()));
        }
        if award.recovered {
            frames.push(notification(CITRIS_NOTIFICATION_4, vec![100]));
        }
        if full || award.leveled {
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
        Ok((award, frames))
    }
}

impl Session {
    /// 5AACD0 限城镇，489129 可在已载入的地下城补充复活币。失败不发布库存或成长快照。
    pub(super) fn increase_status(
        &mut self,
        store: &mut Store,
        body: &[u8],
        updates: &mut Vec<Frame>,
    ) -> Result<Vec<u8>> {
        let (row, result, frames) = match self.consume_permanent_item(store, body) {
            Ok(committed) => committed,
            Err(error) => {
                server_error!("拒绝使用永久增长道具：{error:#}");
                return Ok(vec![0, 19]);
            }
        };
        if self.pending_returns && updates.iter().any(|f| f.opcode==dnf_protocol::inventory::UPDATE_ITEM_LIST) {
            self.retry_returns=true;
            self.next_premium_sync=0;
        }
        let data = self.loading_data.as_mut().context("missing player data")?;
        result.consume(&mut data.inventory)?;
        result.install_growth(data)?;
        store.parties.slots_changed(self.actor_id, data);
        self.selected = Some(row);
        self.install_updates(store, &frames)?;
        updates.extend(frames);
        Ok(result.body())
    }

    /// 5AAD0F 以主背包首堆为来源。只用数据库中当前所属公会结算，不接受客户端提供的增量。
    pub(super) fn guild_experience_book(
        &mut self, store: &mut Store, body: &[u8], updates: &mut Vec<Frame>,
    ) -> Result<Vec<u8>> {
        let denied = vec![0, 19];
        let (Some(id), Some(data), Ok(slot)) = (self.item_owner(store), &self.loading_data, main_slot(body))
        else { return Ok(denied) };
        let Some(item) = data.inventory.item(0, slot) else { return Ok(denied) };
        let Some(stk) = store.equipment.1.stackables.get(&item.id).filter(|s| s.kind == "[etc]") else {
            return Ok(denied);
        };
        let Some(source) = dnf_game::inventory::permanent_item_source(data, item.id, stk)
            .filter(|s| s.slot == slot) else { return Ok(denied) };
        let Some(value) = store.guild_rules.book_experience(item.id) else { return Ok(denied) };
        let tx = store.database.unchecked_transaction()?;
        let Some((guild, _)) = crate::guild::membership(&tx, id)? else { return Ok(denied) };
        if crate::item_attr::locked(&tx, id, 0, slot)? { return Ok(denied); }
        let (level, previous): (usize, u32) = tx.query_row_for_update(
            "SELECT level,experience FROM guild_state WHERE guild_id=?1",
            [guild], |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let cost = Material { slot, id: item.id, amount: 1 };
        if !crate::guild::add_experience(&tx, &store.guild_rules, guild, level, value)?
            || !crate::dungeon::consume_stacks(&tx, id, data, std::slice::from_ref(&cost))?
        {
            return Ok(denied);
        }
        let info = crate::guild::read_guild(&tx, id)?.context("missing book recipient")?;
        let result = IncreaseStatus {
            source, effect: IncreaseEffect::GUILD_POINTS,
            gained: info.experience.checked_sub(previous).context("invalid guild experience")?,
        };
        let changed = Material::remaining(&[cost], &data.inventory)?;
        let frames = [
            crate::avatar::changed(0, changed.items)?,
            notification(dnf_protocol::guild::GUILD_INFO, info.body()?),
        ];
        tx.commit()?;
        self.install_updates(store, &frames)?;
        if store.guild_rules.upgrade_ready(info.level, info.experience) {
            store.publish_guild(id, Some(id), false)?;
        }
        updates.extend(frames);
        Ok(result.body())
    }

    /// ConsumePermanentItem 在同一事务内比对来源堆、扣除一本、结算成长并生成任务清单。
    fn consume_permanent_item(
        &self,
        store: &Store,
        body: &[u8],
    ) -> Result<(Stored, IncreaseStatus, Vec<Frame>)> {
        use dnf_game::inventory::{increase_status_source, permanent_growth};
        let slot = main_slot(body)?;
        let data = self.loading_data.as_ref().context("missing player data")?;
        let id = data.inventory.item(0, slot).context("empty slot")?.id;
        let stk = store.equipment.1.stackables.get(&id).context("not a stackable")?;
        let (effect, amount) = permanent_growth(id, stk).context("unsupported permanent item")?;
        let source = increase_status_source(data, id, stk, slot)
            .filter(|cell| cell.slot == slot)
            .context("invalid permanent item source")?;
        let mut row = self.selected.clone().context("missing character")?;
        let owner = row.id;
        ensure!(self.item_owner(store) == Some(owner)
            || (effect.is_revival_coin() && store.leases.contains(&owner)
                && self.can_use_revival_item(store, id)), "permanent item unavailable");
        let tx = store.database.unchecked_transaction()?;
        let cost = Material { slot, id, amount: 1 };
        ensure!(
            !crate::item_attr::locked(&tx, owner, 0, slot)?
                && crate::dungeon::consume_stacks(&tx, owner, data, &[cost])?,
            "locked, expired or stale stack"
        );
        let mut result = IncreaseStatus { source, effect, gained: amount };
        let frames = if effect == IncreaseEffect::Experience {
            let (award, mut frames) = store.stage_progress(&tx, &mut row, self.actor_id, amount, [0; 2], true)?;
            frames.push(crate::quest::available(store, &tx, owner, row.character.level)?);
            result.gained = award.gained;
            frames
        } else if effect == IncreaseEffect::SkillReset {
            ensure!(!Store::read_growth(&tx, &mut row)?, "stale character level");
            let (_, mut frames) = store.reset_lethe_tree(&tx, &mut row, self.actor_id)?
                .context("cannot reset skills")?;
            // ResetCharacterSkillsLocked 在单次道具成功时一并清除旧快照，不改变契约期限。
            tx.execute("DELETE FROM character_lethe WHERE character_id=?1", [owner])?;
            frames.retain(|f| f.opcode == dnf_protocol::skill::SKILL_INFO);
            ensure!(frames.len() == 1, "missing reset skill list");
            frames
        } else if effect.is_revival_coin() {
            let old = data.inventory.currency(1).context("no revival balance")?;
            let coin = grant_coins(&tx, owner, old, amount)?;
            vec![crate::avatar::changed(0, vec![coin])?]
        } else {
            ensure!(!Store::read_growth(&tx, &mut row)?, "stale character level");
            record_permanent(&tx, owner, result, data)?;
            Vec::new()
        };
        tx.commit()?;
        Ok((row, result, frames))
    }

    /// 同步连接自身、街道和队伍的快照，供下一次入场和选图校验使用。
    pub(super) fn install_updates(&mut self, store: &mut Store, updates: &[Frame]) -> Result<()> {
        if updates.is_empty() {
            return Ok(());
        }
        if self.pending_returns && updates.iter().any(|f| f.opcode==dnf_protocol::inventory::UPDATE_ITEM_LIST) {
            self.retry_returns=true;
            self.next_premium_sync=0;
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
        } else if crate::private_store::premium_changed(updates)
            && let Some(identity) = &mut self.town_identity
        {
            // ServerSession.CofTimedAndPremium 的 refreshTownPresence(true)。
            // 本人通过 66 倒计时，其他角色由 refresh 在公开身份实际变化时收到 2 和 3。
            let enabled = crate::private_store::active_in(data);
            *identity = crate::player_store::update_public_profile(self.actor_id, identity, |p| {
                p.private_store_enabled = enabled;
            })?;
            store.town.update_identity(self.actor_id, identity);
        }
        store.parties.refresh(self)
    }

    /// 仅允许对城镇角色操作，选图与加载期间不改写已冻结的校验资料。
    pub(super) fn award_experience(&mut self, shared: &Shared, amount: u32) -> Result<String> {
        let mut store = shared.actor_store(self.channel,self.actor_id)?;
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
}

impl Request {
    /// 玩家连接线程串行提交奖励，控制台错误不终止游戏会话。
    pub(super) fn complete(self, session: &mut Session, shared: &Shared) {
        let _ = self
            .reply
            .send(session.award_experience(shared, self.amount));
    }
}

/// 锁内只定位并投递一次，释放频道锁后等待结算结果，不给相同名字的新连接重试。
pub(super) fn request(shared: &Shared, name: &str, amount: u32) -> Result<String> {
    let (reply, result) = mpsc::channel();
    shared.lane(shared.world.locate(name)?)
        .store
        .lock()
        .map_err(|_| anyhow::anyhow!("频道状态不可用"))?
        .parties
        .request_experience(name, Request { amount, reply })?;
    result.recv().context("角色已离线，未收到结算结果")?
}
