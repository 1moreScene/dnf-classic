//! 势力战。持久化场次和战果，不跨断线复用 ActorId、参战标记或战斗房间。
use super::notification;
use crate::{
    Session, Shared, Store,
    avatar::now,
    db::{Connection, OptionalExtension, params},
    guild,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::guild::insignia::{GUILD_RANKS, GuildRanks, LAST_GUILD_RANK};
use dnf_protocol::{Frame, Reader, guild::power::*, town::AreaState};
use rand::Rng;
use std::{collections::BTreeMap, sync::Arc, time::Duration};
use time::{OffsetDateTime, UtcOffset};

/// 审批和排期的控制台按 Unix 秒操作，原客户端 173 只显示月日及整点。
#[derive(Clone, Copy, Debug)]
pub(crate) struct Round {
    start: i64,
    end: i64,
    active: bool,
    last_minute: i64,
}
impl Round {
    /// 客户端最后一帧不能越过结束时刻，即使定时线程正在等待频道锁。
    pub(crate) fn in_progress(self, at: i64) -> bool {
        self.active && self.start <= at && at < self.end
    }

    /// 与体力日界线相同的东八区，不受宿主机时区影响。
    fn date(self) -> Result<[u8; 4]> {
        let zone = UtcOffset::from_hms(8, 0, 0)?;
        let start = OffsetDateTime::from_unix_timestamp(self.start)?.to_offset(zone);
        let end = OffsetDateTime::from_unix_timestamp(self.end)?.to_offset(zone);
        Ok([start.month() as u8, start.day(), start.hour(), end.hour()])
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Fighter {
    pub channel: u8,
    pub guild: i64,
    pub side: u8,
    pub protected_until: i64,
}

mod penalty;
pub(crate) use penalty::balance;

/// 服务器读取原 power.etc 单值参数。
pub(super) fn rule(store: &Store, tag: &str) -> Result<u32> {
    let row = store
        .power_rules
        .values
        .get(tag)
        .with_context(|| format!("缺少势力战参数 {tag}"))?;
    let [value] = row.as_slice() else {
        anyhow::bail!("无效势力战参数 {tag}")
    };
    Ok((*value).try_into()?)
}

/// 只有本机控制台能安排场次和提前批准申请，游戏命令不接受场次、名次或分数。
pub(crate) fn console(shared: &Shared, input: &str) -> Result<String> {
    if let Some(name) = input.strip_prefix("ban ") {
        return penalty::moderate(shared, name.trim(), true);
    }
    if let Some(name) = input.strip_prefix("unban ") {
        return penalty::moderate(shared, name.trim(), false);
    }
    if let Some(name) = input.strip_prefix("approve ") {
        let mut store = shared.lane(crate::channel::OPEN[0]).store.lock().unwrap();
        let (guild, master): (i64, i64) = store.database.query_row(
            "SELECT guild_id,master FROM guilds JOIN guild_state USING(guild_id) WHERE name=?1",
            [name.trim()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        store.database.release();
        let lock = store.world.guilds.key(guild);
        let _guard = lock.lock().unwrap();
        ensure!(
            store.database.execute(
                "UPDATE guild_power SET power=power-2 WHERE guild_id=?1 AND power IN (3,4)",
                [guild]
            )? == 1,
            "公会没有待批申请"
        );
        store.publish_guild(master, None, false)?;
        return Ok(format!("approved={guild}"));
    }
    let parts: Vec<_> = input.split_whitespace().collect();
    let channel: u8 = parts.get(1).context("缺少频道")?.parse()?;
    ensure!(crate::channel::OPEN.contains(&channel), "频道未开放");
    let mut store = shared.lane(channel).store.lock().unwrap();
    ensure!(!store.channels.pvp(channel), "决斗场不接受排期");
    let at = now()?;
    store.tick_power(channel, at)?;
    let (start, end) = match parts.as_slice() {
        ["start", _, minutes] => (at, at + i64::from(minutes.parse::<u16>()?) * 60),
        ["schedule", _, a, b] => (a.parse()?, b.parse()?),
        ["stop", _] => {
            let r = store.parties.power_rounds.get(&channel).context("未排期")?;
            if r.active {
                store.finish_power(channel)?;
            } else {
                store.database.execute(
                    "DELETE FROM power_war_rounds WHERE channel=?1 AND phase=0",
                    [channel],
                )?;
                store.parties.power_rounds.remove(&channel);
                store
                    .parties
                    .broadcast_channel(channel, &notification(POWER_WAR_START_TIME, vec![0; 4]));
            }
            return Ok(format!("stopped={channel}"));
        }
        ["status", _] => {
            return Ok(format!(
                "channel={channel} round={:?}",
                store.parties.power_rounds.get(&channel)
            ));
        }
        _ => anyhow::bail!("势力战参数无效，请输入 help"),
    };
    ensure!(
        !store.parties.power_rounds.contains_key(&channel),
        "当前场次尚未结束"
    );
    ensure!(start >= at && end > start, "场次时间无效");
    let round = Round {
        start,
        end,
        active: false,
        last_minute: -1,
    };
    let date = round.date()?;
    let tx = store.database.unchecked_transaction()?;
    tx.execute(
        "DELETE FROM power_war_rounds WHERE channel=?1 AND phase=2",
        [channel],
    )?;
    tx.execute(
        "INSERT INTO power_war_rounds(channel,starts_at,ends_at,phase) VALUES(?1,?2,?3,0)",
        params![channel, start, end],
    )?;
    tx.commit()?;
    store.parties.power_rounds.insert(channel, round);
    if start > at {
        store
            .parties
            .broadcast_channel(channel, &notification(POWER_WAR_START_TIME, date.to_vec()));
    }
    store.tick_power(channel, at)?;
    Ok(format!("channel={channel} start={start} end={end}"))
}

/// 启动恢复未完场次。即使没有任何玩家在线也能到时结算，已结算的场次不重发奖励。
pub(crate) fn start(shared: &Arc<Shared>) -> Result<()> {
    let (rounds, amount) = {
        let store = shared.lane(crate::channel::OPEN[0]).store.lock().unwrap();
        let rows = store
            .database
            .prepare("SELECT channel,starts_at,ends_at,phase FROM power_war_rounds WHERE phase<2")?
            .query_map([], |r| {
                Ok((
                    r.get::<_, u8>(0)?,
                    Round {
                        start: r.get(1)?,
                        end: r.get(2)?,
                        active: r.get::<_, u8>(3)? == 1,
                        last_minute: -1,
                    },
                ))
            })?
            .collect::<crate::db::Result<Vec<_>>>()?;
        store.database.release();
        (rows, penalty::amount(&store)?)
    };
    let mut last_day = penalty::day(now()?);
    penalty::daily(shared, last_day, amount)?;
    for (channel, r) in rounds {
        ensure!(
            crate::channel::OPEN.contains(&channel),
            "势力战频道不在目录中"
        );
        let mut store = shared.lane(channel).store.lock().unwrap();
        store.parties.power_rounds.insert(channel, r);
        store.load_ghost_expiry(channel)?;
        store.tick_power(channel, now()?)?;
    }
    let world = Arc::downgrade(shared);
    std::thread::Builder::new()
        .name("power-war".into())
        .spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(1));
                let Some(shared) = world.upgrade() else { break };
                if let Ok(today) = now().map(penalty::day)
                    && today > last_day
                {
                    match penalty::daily(&shared, today, amount) {
                        Ok(()) => last_day = today,
                        Err(e) => eprintln!("个人势力战点数结算失败 {e:#}"),
                    }
                }
                for lane in shared.lanes.values() {
                    let Ok(mut store) = lane.store.try_lock() else {
                        continue;
                    };
                    if let Err(e) = now().and_then(|at| store.tick_assault_ghosts(at)) {
                        eprintln!("突袭复活更新失败 {e:#}");
                    }
                    let channels: Vec<_> = store.parties.power_rounds.keys().copied().collect();
                    for c in channels {
                        if let Err(e) = now().and_then(|at| store.tick_power(c, at)) {
                            eprintln!("势力战频道 {c} 更新失败 {e:#}");
                        }
                    }
                }
            }
        })?;
    Ok(())
}

/// 46060 是势力内公会排行。同会多人的有效击杀先合计，再按阵营排名。
#[derive(Default)]
struct GuildScore {
    side: u8,
    kills: u32,
    place: u32,
}

/// 215、236、排名分和上一届勋章均取这份名次，个人名次仍按全场计算。
#[derive(Default)]
struct Scores {
    totals: [u32; 2],
    users: BTreeMap<i64, (i64, u8, u32)>,
    guilds: BTreeMap<i64, GuildScore>,
    personal_rank: BTreeMap<u32, u32>,
}

/// 一次排序形成名次表，所有玩家共享同一快照。
fn ranks(values: impl Iterator<Item = u32>) -> BTreeMap<u32, u32> {
    let mut list: Vec<_> = values.collect();
    list.sort_unstable_by(|a, b| b.cmp(a));
    let mut ranks = BTreeMap::new();
    for (i, value) in list.into_iter().enumerate() {
        if value != 0 {
            ranks.entry(value).or_insert(i as u32 + 1);
        }
    }
    ranks
}

impl Scores {
    /// 不从客户端成绩、普通决斗或退出结果读取积分。
    fn load(db: &Connection, c: u8) -> Result<Self> {
        let mut scores = Self::default();
        let mut statement = db.prepare(
            "SELECT character_id,guild_id,side,kills FROM power_war_members WHERE channel=?1",
        )?;
        let mut rows = statement.query([c])?;
        while let Some(row) = rows.next()? {
            let (id, guild, side, kills): (i64, i64, u8, u32) =
                (row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?);
            ensure!(matches!(side, 1 | 2), "无效势力");
            scores.totals[usize::from(side - 1)] += kills;
            let group = scores.guilds.entry(guild).or_default();
            group.side = side;
            group.kills += kills;
            scores.users.insert(id, (guild, side, kills));
        }
        scores.personal_rank = ranks(scores.users.values().map(|r| r.2));
        scores.rank_guilds();
        Ok(scores)
    }
    /// 两方分别按击杀数降序。同分并列，下一名跨过并列人数，零击杀不占名次。
    fn rank_guilds(&mut self) {
        for side in [1, 2] {
            let places = ranks(
                self.guilds
                    .values()
                    .filter(|g| g.side == side)
                    .map(|g| g.kills),
            );
            for group in self.guilds.values_mut().filter(|g| g.side == side) {
                group.place = places.get(&group.kills).copied().unwrap_or(0);
            }
        }
    }
    /// 通知 215 的个人分是本场分数，和可消费的累计余额分开。
    fn process(&self, id: i64) -> Frame {
        let (g, _, k) = self.users.get(&id).copied().unwrap_or_default();
        let rank = self.guilds.get(&g).map_or(0, |group| group.place);
        notification(
            POWER_WAR_PROCESS_INFO,
            words(&[
                self.totals[0],
                self.totals[1],
                k,
                rank,
                self.personal_rank.get(&k).copied().unwrap_or(0),
            ]),
        )
    }
}
/// 原分数全部为小端无符号四字节。
fn words(fields: &[u32]) -> Vec<u8> {
    fields.iter().flat_map(|v| v.to_le_bytes()).collect()
}

impl Store {
    /// 171 先重置场次。倒计时只在分钟发生变化时广播，避免逐秒刷屏。
    fn tick_power(&mut self, c: u8, at: i64) -> Result<()> {
        self.parties.expire_assaults(c, at, false)?;
        let Some(r) = self.parties.power_rounds.get_mut(&c) else {
            return Ok(());
        };
        if at < r.start {
            return Ok(());
        }
        if !r.active {
            ensure!(
                self.database.execute(
                    "UPDATE power_war_rounds SET phase=1 WHERE channel=?1 AND phase=0",
                    [c]
                )? == 1,
                "无法开战"
            );
            r.active = true;
            self.parties
                .broadcast_channel(c, &notification(POWER_WAR_START, vec![]));
        }
        let r = self.parties.power_rounds.get_mut(&c).unwrap();
        if at >= r.end {
            return self.finish_power(c);
        }
        let (start, end) = (r.start, r.end);
        let minutes = (r.end - at + 59) / 60;
        if r.last_minute != minutes {
            let previous = r.last_minute;
            r.last_minute = minutes;
            if previous >= 0
                && let Ok(m) = u8::try_from(minutes)
            {
                let s = Scores::load(&self.database, c)?;
                let mut b = vec![m];
                b.extend(words(&s.totals));
                self.parties
                    .broadcast_channel(c, &notification(POWER_WAR_END_TIME, b));
            }
        }
        self.tick_power_up(c, start, end, at)?;
        Ok(())
    }
    /// 选角补发当前赛程。没有排期的频道保留原来的登录通知顺序。
    pub(crate) fn power_announcements(&self, c: u8, out: &mut Vec<Frame>) -> Result<()> {
        // 新场预约不能覆盖上期雕像；胜方、造型及留言均以最后一次完成结算为准。
        if let Some((side, body)) = self
            .database
            .query_row(
                "SELECT winner,appearance FROM power_war_ranking WHERE channel=?1",
                [c],
                |r| Ok((r.get::<_, u8>(0)?, r.get::<_, Vec<u8>>(1)?)),
            )
            .optional()?
        {
            out.push(notification(POWER_WAR_WINNER_SIDE, vec![side]));
            out.push(notification(POWER_WAR_REWARD_CHARACTER_RANKING, body));
            self.power_messages(c, out)?;
            // 只重播该频道上一次已提交的名次，预约和开战不会提前覆盖。
            let mut places = GuildRanks::default();
            let mut query = self
                .database
                .prepare("SELECT guild_id,place FROM power_war_guild_ranks WHERE channel=?1")?;
            let mut rows = query.query([c])?;
            while let Some(row) = rows.next()? {
                places.0.insert(row.get(0)?, row.get(1)?);
            }
            out.push(notification(GUILD_RANKS, places.body()?));
            if matches!(side, 1 | 2)
                && let Some(buff) = self
                    .database
                    .query_row(
                        "SELECT kind,grade FROM power_war_bonus WHERE channel=?1",
                        [c],
                        |r| {
                            Ok(RandomBuff {
                                kind: r.get(0)?,
                                grade: r.get(1)?,
                            })
                        },
                    )
                    .optional()?
            {
                out.push(notification(
                    EVENT_INFO,
                    RandomBuff::event_body(Some(buff))?,
                ));
            }
        }
        if let Some(r) = self.parties.power_rounds.get(&c) {
            if r.active {
                out.push(notification(POWER_WAR_START, vec![]));
                out.push(notification(
                    TOTAL_POWER_WAR_POINT,
                    words(&Scores::load(&self.database, c)?.totals),
                ));
            } else {
                out.push(notification(POWER_WAR_START_TIME, r.date()?.to_vec()));
            }
        }
        Ok(())
    }

    /// 只有结算时的角色编号可编辑对应名次，公会和同名新角色都不能继承权限。
    pub(crate) fn power_statue_id(&self, channel: u8, rank: u8) -> Result<Option<i64>> {
        if !(1..=3).contains(&rank) {
            return Ok(None);
        }
        Ok(self
            .database
            .query_row(
                "SELECT first_id,second_id,third_id FROM power_war_ranking WHERE channel=?1",
                [channel],
                |r| r.get::<_, i64>(usize::from(rank - 1)),
            )
            .optional()?
            .filter(|&id| id > 0))
    }

    /// 38 和 16 只读同频道上期胜方、角色的公会势力和个人余额。入场不消耗战点。
    pub(crate) fn power_gate_error(&self, channel: u8, id: i64) -> Result<Option<u8>> {
        let (winner, side) = self.database.query_row(
            "SELECT COALESCE((SELECT winner FROM power_war_ranking WHERE channel=?1),0),
                    COALESCE((SELECT p.power FROM guild_members m JOIN guild_power p USING(guild_id)
                              WHERE m.character_id=?2),0)",
            params![channel, id],
            |row| Ok((row.get::<_, u8>(0)?, row.get::<_, u8>(1)?)),
        )?;
        Ok(dnf_game::town::power_dungeon_error(
            winner,
            side,
            balance(self, id)?,
            self.power_rules.dungeon_points,
        ))
    }

    /// 412649、4126CA 按原四个席位报告首名不符合要求的角色，空席不能重排。
    pub(crate) fn power_dungeon_denial(
        &self,
        actor: u16,
    ) -> Result<Option<dnf_protocol::dungeon::SelectDungeonReply>> {
        let seats = self
            .parties
            .find(actor)
            .map_or([Some(actor), None, None, None], |p| p.members);
        for (slot, user) in seats.into_iter().enumerate() {
            let Some(user) = user else { continue };
            let member = self
                .parties
                .online
                .get(&user)
                .context("势力战地下城缺少队员")?;
            if let Some(code) = self.power_gate_error(member.channel, member.row.id)? {
                return Ok(Some(dnf_protocol::dungeon::SelectDungeonReply::Rejected {
                    code,
                    detail: Some(slot as u8),
                }));
            }
        }
        Ok(None)
    }

    /// 作战中只允许和同阵营参战者组队。邀请与接受均复核，防止换阵营后接受旧邀请。
    pub(crate) fn power_party_allowed(&self, actor: u16, target: u16) -> bool {
        let fighters = self.world.fighters.lock().unwrap();
        let membership = |user| {
            let m = self.parties.online.get(&user)?;
            let f = fighters.get(&m.row.id)?;
            Some((f.channel, f.side))
        };
        membership(actor) == membership(target)
    }

    /// 只允许本人跨入己方出生点、按地图门换区或返回固定落点。
    pub(crate) fn power_area_allowed(
        &self,
        id: i64,
        actor: u16,
        from: &AreaState,
        to: &AreaState,
        gate: bool,
    ) -> Result<bool> {
        let f = self.world.fighters.lock().unwrap().get(&id).copied();
        if self.parties.pvp_room(actor).is_some() {
            return Ok(false);
        }
        let Some(f) = f else {
            return Ok(
                from.town == 7 && dnf_game::town::power_war_entry(actor, 0).as_ref() == Some(to)
            );
        };
        if from.town != 7 {
            return Ok(dnf_game::town::power_war_entry(actor, f.side).as_ref() == Some(to));
        }
        Ok(gate && to.town == 7 && dnf_game::town::power_war_gate(&self.archive, to.area, f.side)?)
    }
}

impl Session {
    /// 205 的成功字节后跟本次参战状态。收到 38 时再次按本人租约核实双方出生地。
    pub(crate) fn power_transfer(
        &mut self,
        store: &mut Store,
        frame: &Frame,
        frames: &mut Vec<Frame>,
    ) -> Result<Vec<u8>> {
        let Some(id) = self.item_owner(store) else {
            return Ok(vec![0, 100]);
        };
        let mut reader = Reader::new(&frame.body);
        let c = self.channel;
        if frame.opcode == POWER_WAR_INFO {
            if reader.padding().is_err() {
                return Ok(vec![0, 1]);
            }
            let info = guild::read_guild(&store.database, id)?;
            let mut state = PowerWarInfo::from_guild(info.as_ref());
            state.personal_points = balance(store, id)?;
            let date = store
                .parties
                .power_rounds
                .get(&c)
                .map(|r| r.date())
                .transpose()?
                .unwrap_or_default();
            return state.reply(date);
        }
        let Ok(join @ 0..=1) = reader.u8() else {
            return Ok(vec![0, 1]);
        };
        if reader.padding().is_err()
            || !store.parties.available(self.actor_id)
            || join != 0 && store.assault_ghost(id)?.is_some()
            || store.disjoint_shops.contains_key(&self.actor_id)
            || store.private_stores.contains(self.actor_id)
            || store.exchanges.active(self.actor_id)
        {
            return Ok(vec![0, 1]);
        }
        let at = now()?;
        store.tick_power(c, at)?;
        if store.channels.pvp(c) {
            return Ok(vec![0, 126]);
        }
        if !store.parties.power_rounds.get(&c).is_some_and(|r| r.active) {
            return Ok(vec![0, 125]);
        }
        let current = store.world.fighters.lock().unwrap().get(&id).copied();
        if current.is_some() == (join != 0) {
            return Ok(vec![0, 1]);
        }
        let mut approved = false;
        let mut assault_hp = None;
        if join != 0 {
            if self.area.as_ref().is_none_or(|a| matches!(a.town, 7 | 8)) {
                return Ok(vec![0, 1]);
            }
            let Some((guild, _)) = guild::membership(&store.database, id)? else {
                return Ok(vec![0, 100]);
            };
            if u16::from(self.selected.as_ref().unwrap().character.level) < store.power_rules.level
            {
                return Ok(vec![0, 14]);
            }
            // 本项目账号没有年龄字段，按指定规则仅跳过未知年龄的检查。
            store.database.release();
            let lock = store.world.guilds.key(guild);
            let _guard = lock.lock().unwrap();
            let tx = store.database.unchecked_transaction()?;
            // 跨频道重入与停战结算使用同一加锁次序，个人余额在公会行之前。
            tx.insert_if_absent(
                "INSERT INTO character_power(character_id) VALUES(?1)",
                [id],
            )?;
            let banned_until = penalty::settle(&tx, id, at, penalty::amount(store)?)?;
            let side=tx.query_row_for_update("SELECT power FROM guild_power JOIN guild_members USING(guild_id) WHERE character_id=?1 AND guild_id=?2",params![id,guild],|r|r.get::<_,u8>(0)).optional()?.unwrap_or(0);
            if side == 0 {
                return Ok(vec![0, 128]);
            }
            if banned_until > at {
                return Ok(vec![0, 19]);
            }
            if tx.query_row(
                "SELECT rejoin_at FROM character_power WHERE character_id=?1",
                [id],
                |r| r.get::<_, i64>(0),
            )? > at
            {
                return Ok(vec![0, 130]);
            }
            let side = if side >= 3 {
                ensure!(
                    tx.execute(
                        "UPDATE guild_power SET power=power-2 WHERE guild_id=?1 AND power IN (3,4)",
                        [guild]
                    )? == 1,
                    "转正失败"
                );
                approved = true;
                side - 2
            } else {
                side
            };
            // 公会不能在同一场次中换边后由其他成员继续累计原阵营的分数。
            if tx
                .prepare(
                    "SELECT 1 FROM power_war_members WHERE channel=?1 AND guild_id=?2 AND side<>?3",
                )?
                .exists(params![c, guild, side])?
            {
                return Ok(vec![0, 128]);
            }
            tx.insert_if_absent("INSERT INTO power_war_members(channel,character_id,guild_id,side) VALUES(?1,?2,?3,?4)",params![c,id,guild,side])?;
            if !tx.prepare("SELECT 1 FROM power_war_members WHERE channel=?1 AND character_id=?2 AND guild_id=?3 AND side=?4")?.exists(params![c,id,guild,side])? {return Ok(vec![0,128])}
            // 本次重登只恢复同频道本场的剩余 HP，不能沿用旧 ActorId。
            assault_hp = Some(tx.query_row(
                "SELECT hp_percent FROM power_war_hp WHERE channel=?1 AND character_id=?2",
                params![c, id], |row| row.get::<_, u32>(0),
            ).optional()?.unwrap_or(100));
            let protected_until = at
                + i64::from(rule(
                    store,
                    "[time assault super power state on join powerwar]",
                )?);
            tx.commit()?;
            store.world.fighters.lock().unwrap().insert(
                id,
                Fighter {
                    channel: c,
                    guild,
                    side,
                    protected_until,
                },
            );
        } else {
            // 19172、19173 明示主动退出五分钟内不可重新进入。
            store.database.execute(
                "UPDATE character_power SET rejoin_at=?2 WHERE character_id=?1",
                params![id, at + 5 * 60],
            )?;
            store.world.fighters.lock().unwrap().remove(&id);
        }
        store.parties.assault_returns.remove(&self.actor_id);
        store.parties.online.get_mut(&self.actor_id).context("参战角色未入街")?.assault_hp = assault_hp;
        store.parties.leave(self.actor_id)?;
        let public = crate::player_store::public_guild(&store.database, id)?;
        let identity = crate::player_store::update_public_profile(
            self.actor_id,
            self.town_identity.as_ref().context("缺少身份")?,
            |p| {
                p.join_power = join != 0;
                p.guild = public;
            },
        )?;
        frames.push(identity);
        if let Some(info) = guild::notice(&store.database, id)? {
            frames.push(info);
        }
        self.install_updates(store, frames)?;
        if approved {
            store.publish_guild(id, Some(id), false)?;
        }
        if join != 0 {
            frames.push(Scores::load(&store.database, c)?.process(id));
            frames.extend(store.parties.assault_hp_notice(self.actor_id)?);
        }
        store.publish_power_counts(c);
        Ok(vec![1, join])
    }
}

impl Store {
    /// 参战、主动退出及强制退场均按已提交租约重算本频道的两方人数。
    fn publish_power_counts(&self, c: u8) {
        let mut counts = [0u32; 2];
        for f in self
            .world
            .fighters
            .lock()
            .unwrap()
            .values()
            .filter(|v| v.channel == c)
        {
            counts[usize::from(f.side - 1)] += 1;
        }
        self.parties
            .broadcast_channel(c, &notification(POWER_WAR_USER_JOIN_INFO, words(&counts)));
    }
}

/// 仅有效击杀进入排名。表中的首名分逐名衰减，名次超出表界不发排名分。
fn rank_bonus(rank: u32, first: u32, limit: u32, decrease: u32) -> u32 {
    if rank == 0 || rank > limit {
        0
    } else {
        first.saturating_sub((rank - 1).saturating_mul(decrease))
    }
}

impl Scores {
    /// 通知 196 只传三个雕像位置，按名次和角色编号稳定取人。外观来自结算时的真实穿戴槽。
    fn ranking(&self, db: &Connection) -> Result<(Frame, [i64; 3])> {
        let mut ranked: Vec<_> = self
            .users
            .iter()
            .filter(|(_, (_, _, kills))| *kills != 0)
            .collect();
        ranked.sort_by_key(|(id, (_, _, n))| (std::cmp::Reverse(*n), **id));
        let mut body = vec![0];
        let mut owners = [0i64; 3];
        for (&id, &(guild, _, _)) in ranked {
            if usize::from(body[0]) == owners.len() {
                break;
            }
            let profile=db.query_row("SELECT c.name,c.level,c.job,c.grow_type,g.name FROM characters c JOIN guilds g ON g.guild_id=?2 WHERE c.character_id=?1",
                params![id,guild],|r|Ok((r.get::<_,String>(0)?,r.get::<_,u8>(1)?,r.get::<_,u8>(2)?,r.get::<_,u8>(3)?,r.get::<_,String>(4)?))).optional()?;
            let Some((name, level, job, growth, guild_name)) = profile else {
                continue;
            };
            dnf_protocol::put_string(&mut body, &dnf_protocol::name_bytes(&name)?);
            body.extend([level, job, growth]);
            dnf_protocol::put_string(&mut body, &dnf_protocol::name_bytes(&guild_name)?);
            body.extend(u32::try_from(guild)?.to_le_bytes());
            let mut equipment = [0u32; 10];
            let mut stmt=db.prepare("SELECT slot,item_id FROM character_items WHERE character_id=?1 AND space=3 AND slot BETWEEN 0 AND 9 AND (expires_at=0 OR expires_at>UNIX_TIMESTAMP())")?;
            let mut rows = stmt.query([id])?;
            while let Some(r) = rows.next()? {
                equipment[r.get::<_, usize>(0)?] = r.get(1)?;
            }
            body.extend(words(&equipment));
            owners[usize::from(body[0])] = id;
            body[0] += 1;
        }
        Ok((
            notification(POWER_WAR_REWARD_CHARACTER_RANKING, body),
            owners,
        ))
    }
}

impl Store {
    /// 通知 167、215 从同一份场次记录生成，达到击杀目标立即结算。
    pub(crate) fn publish_power_scores(&mut self, c: u8) -> Result<()> {
        let scores = Scores::load(&self.database, c)?;
        self.parties.broadcast_channel(
            c,
            &notification(TOTAL_POWER_WAR_POINT, words(&scores.totals)),
        );
        let fighters = self.world.fighters.lock().unwrap();
        for (&actor, m) in &self.parties.online {
            if m.channel == c && fighters.contains_key(&m.row.id) {
                self.parties.whisper(actor, &scores.process(m.row.id));
            }
        }
        drop(fighters);
        let target = rule(self, "[kill point to end power war]")?;
        if scores.totals.iter().any(|&v| v >= target) {
            self.finish_power(c)?;
        }
        Ok(())
    }
    /// 同一事务推进场次状态和两个账户。重启补结算、到点、控制台和击杀达标只能有一次成功。
    fn finish_power(&mut self, c: u8) -> Result<()> {
        let first = rule(self, "[first grade bonus powerwar point]")?;
        let decrease = rule(self, "[ranking bonus decrease point]")?;
        let limit = rule(self, "[ranking bonus grade]")?;
        let basic = rule(self, "[basic powerwar point]")?;
        let multiplier = rule(self, "[powerwar point multiple number]")?;
        let at = now()?;
        let amount = penalty::amount(self)?;
        let tx = self.database.unchecked_transaction()?;
        let s = Scores::load(&tx, c)?;
        let winner = match s.totals[0].cmp(&s.totals[1]) {
            std::cmp::Ordering::Greater => 1u8,
            std::cmp::Ordering::Less => 2,
            _ => 0,
        };
        ensure!(
            tx.execute(
                "UPDATE power_war_rounds SET phase=2,winner=?2 WHERE channel=?1 AND phase=1",
                params![c, winner]
            )? == 1,
            "场次已关闭"
        );
        // 同一人可能打过多个频道。按角色号锁定旧余额，再更新公会账户。
        for &id in s.users.keys() {
            penalty::settle(&tx, id, at, amount)?;
        }
        let mut results = BTreeMap::new();
        let mut paid = BTreeMap::new();
        for (&id, &(g, side, k)) in &s.users {
            let guild_score = s.guilds[&g].kills;
            let rank = s.guilds[&g].place;
            let bonus = rank_bonus(rank, first, limit, decrease);
            let victory = if winner == side && guild_score != 0 {
                basic
            } else {
                0
            };
            let personal = k.checked_mul(multiplier).context("个人分溢出")?;
            if personal != 0 {
                ensure!(tx.execute("UPDATE character_power SET points=points+?2 WHERE character_id=?1 AND points<=?3",
                    params![id,personal,u32::MAX-personal])?==1,"个人分入账失败");
            }
            if guild_score != 0 && !paid.contains_key(&g) {
                let total = guild_score
                    .checked_add(bonus)
                    .and_then(|v| v.checked_add(victory))
                    .and_then(|v| v.checked_mul(multiplier))
                    .context("公会分溢出")?;
                if let Some(master) = tx
                    .query_row(
                        "SELECT master FROM guild_state WHERE guild_id=?1",
                        [g],
                        |r| r.get::<_, i64>(0),
                    )
                    .optional()?
                {
                    ensure!(tx.execute("UPDATE guild_power SET points=points+?2 WHERE guild_id=?1 AND points<=?3",params![g,total,u32::MAX-total])?==1,"公会分入账失败");
                    paid.insert(g, master);
                }
            }
            let mut b = vec![u8::from(winner == side)];
            b.extend(words(&[
                personal,
                s.personal_rank.get(&k).copied().unwrap_or(0),
                guild_score,
                bonus,
                rank,
                victory,
            ]));
            results.insert(id, notification(POWER_WAR_RESULT, b));
        }
        let (ranking, owners) = s.ranking(&tx)?;
        // 排名和留言作为同一场的快照切换，断线重登只重播展示资料。
        tx.execute("DELETE FROM power_war_messages WHERE channel=?1", [c])?;
        tx.execute("DELETE FROM power_war_ranking WHERE channel=?1", [c])?;
        tx.execute("INSERT INTO power_war_ranking(channel,winner,first_id,second_id,third_id,appearance) VALUES(?1,?2,?3,?4,?5,?6)",
            params![c,winner,owners[0],owners[1],owners[2],&ranking.body])?;
        // 旧名次随上届排名级联撤销。只为仍存在且本场有击杀的公会颁发。
        let mut places = GuildRanks::default();
        for &guild in paid.keys() {
            let place = s.guilds[&guild].place;
            if (1..=u32::from(LAST_GUILD_RANK)).contains(&place) {
                tx.execute(
                    "INSERT INTO power_war_guild_ranks(channel,guild_id,place) VALUES(?1,?2,?3)",
                    params![c, guild, place],
                )?;
                places.0.insert(u32::try_from(guild)?, place as u8);
            }
        }
        let medals = notification(GUILD_RANKS, places.body()?);
        // 本项目按场抽取一个类型和一档等级，沿用至下次结算。平局清除，预约和开战均不重抽。
        let had_bonus = tx.execute("DELETE FROM power_war_bonus WHERE channel=?1", [c])? != 0;
        let bonus = if winner != 0 {
            ensure!(
                self.power_rules.random_buffs.len() == usize::from(RandomBuff::TYPES),
                "势力战随机增益表不完整"
            );
            let mut rng = rand::rng();
            let buff = RandomBuff {
                kind: rng.random_range(0..RandomBuff::TYPES),
                grade: rng.random_range(1..=RandomBuff::GRADES),
            };
            tx.execute(
                "INSERT INTO power_war_bonus(channel,kind,grade) VALUES(?1,?2,?3)",
                params![c, buff.kind, buff.grade],
            )?;
            Some(buff)
        } else {
            None
        };
        let event = notification(EVENT_INFO, RandomBuff::event_body(bonus)?);
        let fighters: Vec<_> = self
            .world
            .fighters
            .lock()
            .unwrap()
            .iter()
            .filter_map(|(&id, v)| (v.channel == c).then_some(id))
            .collect();
        let mut actors = Vec::new();
        for id in &fighters {
            if let Some((actor, channel)) = self.parties.connected_character(*id)
                && channel == c
            {
                actors.push((actor, *id));
                tx.execute("UPDATE character_progress SET stamina=100,stamina_updated_at=UNIX_TIMESTAMP() WHERE character_id=?1",[*id])?;
            }
        }
        tx.execute("DELETE FROM power_war_ghosts WHERE channel=?1", [c])?;
        tx.execute("DELETE FROM power_war_hp WHERE channel=?1", [c])?;
        tx.commit()?;
        self.parties.expire_assaults(c, now()?, true)?;
        self.parties.end_assault_ghosts(c);
        self.parties.clear_power_up(c);
        self.parties.power_rounds.remove(&c);
        self.world
            .fighters
            .lock()
            .unwrap()
            .retain(|_, f| f.channel != c);
        let mut end = vec![winner];
        end.extend(u16::try_from(actors.len())?.to_le_bytes());
        for &(actor, id) in &actors {
            end.extend(actor.to_le_bytes());
            self.parties.whisper(actor, &s.process(id));
            if let Some(result) = results.get(&id) {
                self.parties.whisper(actor, result);
            }
        }
        self.parties
            .broadcast_channel(c, &notification(POWER_WAR_WINNER_SIDE, vec![winner]));
        self.parties.broadcast_channel(c, &ranking);
        self.parties.broadcast_channel(c, &medals);
        self.parties
            .broadcast_channel(c, &notification(SERVER_MESSAGE_INFO, vec![0, 0]));
        self.parties
            .broadcast_channel(c, &notification(POWER_WAR_END, end));
        if bonus.is_some() || had_bonus {
            self.parties.broadcast_channel(c, &event);
        }
        // 172 后同步已经提交的参战状态和体力。其它角色下一次进区读取同一份更新后的身份。
        for &(actor, _) in &actors {
            let m = self
                .parties
                .online
                .get_mut(&actor)
                .context("参战角色已离线")?;
            let identity =
                crate::player_store::update_presence(actor, &m.identity, Some(100), |p| {
                    p.join_power = false
                })?;
            let recovery = notification(dnf_protocol::town::CITRIS_NOTIFICATION_4, vec![100]);
            m.stamina = 100;
            m.assault_hp = None;
            m.data.receive(recovery.opcode, &recovery.body)?;
            m.identity = identity.clone();
            m.expected = dnf_game::dungeon::LoadingValues::from_player(&m.data).ok();
            m.growth_pending = true;
            m.out.queue(&recovery);
            m.out.queue(&identity);
            self.town.update_identity(actor, &identity);
            self.town.send_to_area(actor, &identity);
            self.parties.leave(actor)?;
        }
        for master in paid.into_values() {
            self.publish_guild(master, None, false)?;
        }
        Ok(())
    }
}

/// 前百按名次而非行数截断。并列第 100 名都获奖，之后跳至第 102 名。
#[test]
fn power_guild_ranks() -> Result<()> {
    let mut scores = Scores::default();
    for id in 1..=103 {
        let kills = match id {
            101 => 4,
            103 => 0,
            _ => 104 - id as u32,
        };
        scores.guilds.insert(
            id,
            GuildScore {
                side: 1,
                kills,
                place: 0,
            },
        );
    }
    scores.guilds.insert(
        104,
        GuildScore {
            side: 2,
            kills: 2,
            place: 0,
        },
    );
    scores.rank_guilds();
    for (guild, place) in [
        (1, 1),
        (99, 99),
        (100, 100),
        (101, 100),
        (102, 102),
        (103, 0),
        (104, 1),
    ] {
        assert_eq!(scores.guilds[&guild].place, place);
        scores
            .users
            .insert(guild, (guild, scores.guilds[&guild].side, 1));
        let update = scores.process(guild);
        assert_eq!(&update.body[12..16], &place.to_le_bytes());
    }
    Ok(())
}
