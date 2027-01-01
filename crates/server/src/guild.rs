//! ServerSession.Guild、CharacterStore.Guild 与 SocialAndGuildRules 的登记、升级和公会技能。
use crate::town_presence::{Outbox, notification};
use crate::{Session, Store};
use dnf_game::jobs::constants::common::EXPERIENCE_UP;
use roster::Roster;
mod roster;
mod social;
pub(crate) mod storage;
use crate::db::{Connection, OptionalExtension, params};
use anyhow::{Context, Result};
use dnf_protocol::{Frame, Reader, guild::*, inventory::Item};

/// GuildSkillEffects.cs 在角色职业的技能表取 201。频道加载时缓存不可变的单列百分比。
pub(super) struct ExperienceRates(Vec<Vec<u32>>);
impl ExperienceRates {
    /// 从 skilllist.lst 枚举职业，缺列或负值均不能用于结算。
    pub(super) fn load(pvf: &dnf_pvf::Archive) -> Result<Self> {
        let lists = dnf_pvf::appearance::numbered_paths(&pvf.read("skill/skilllist.lst")?)?;
        let mut table = Vec::new();
        for job in 0..lists.len() {
            let data = dnf_game::skill::learning::load(pvf, job.try_into()?, EXPERIENCE_UP as u8)?;
            let [column] = data.level_info.as_slice() else {
                anyhow::bail!("invalid guild experience columns")
            };
            table.push(
                column
                    .iter()
                    .map(|&v| u32::try_from(v))
                    .collect::<Result<Vec<_>, _>>()?,
            );
        }
        Ok(Self(table))
    }
    /// 两个经验入口在入账事务读取当前成员级别和技能。组队分项和通关各项奖励不再乘一次。
    pub(super) fn bonus(&self, db: &Connection, id: i64, job: u8, base: u32) -> Result<u32> {
        let level=db.prepare_cached("SELECT skill_level FROM guild_members JOIN guild_skills USING(guild_id) WHERE character_id=?1 AND grade<>0 AND skill_id=?2")?.query_row(params![id, EXPERIENCE_UP],|r|r.get::<_,usize>(0)).optional()?;
        let Some(index) = level else { return Ok(0) };
        let rate = self
            .0
            .get(usize::from(job))
            .and_then(|v| v.get(index.checked_sub(1)?))
            .context("invalid guild experience level")?;
        Ok((u64::from(base) * u64::from(*rate) / 100).try_into()?)
    }
}

/// WorldAndPvpPackets 在角色详情和技能栏末尾附加同一份公会技能。
pub(super) fn skills(db: &Connection, id: i64) -> Result<Vec<[u8; 2]>> {
    member_skills(db, id, true)
}

/// CharacterStore.Records 排除见习会员的个人被动，公会资料 70 仍展示全部技能。
fn member_skills(db: &Connection, id: i64, personal: bool) -> Result<Vec<[u8; 2]>> {
    Ok(db
        .prepare(
            "SELECT skill_id,skill_level FROM guild_members JOIN guild_skills USING(guild_id)
    WHERE character_id=?1 AND (grade<>0 OR ?2=0) ORDER BY skill_id",
        )?
        .query_map(params![id, u8::from(personal)], |r| {
            Ok([r.get(0)?, r.get(1)?])
        })?
        .collect::<crate::db::Result<_>>()?)
}

/// 从同一会员关系取会长、经验、技能和公告，公会等级为从零开始的值。
pub(super) fn read_guild(db: &Connection, id: i64) -> Result<Option<GuildInfo>> {
    let Some(mut info)=db.query_row("SELECT name,master,level,experience,skill_points,
        (SELECT count(*) FROM guild_members WHERE guild_id=m.guild_id),
        COALESCE((SELECT power FROM guild_power WHERE guild_id=m.guild_id),0),
        EXISTS(SELECT 1 FROM guild_agit WHERE guild_id=m.guild_id),
        COALESCE((SELECT points FROM guild_power WHERE guild_id=m.guild_id),0)
        FROM guild_members m JOIN guild_state USING(guild_id) JOIN guilds USING(guild_id) WHERE character_id=?1",
        [id],|r| Ok(GuildInfo{name:r.get(0)?,master:r.get::<_,i64>(1)?==id,level:r.get(2)?,
        experience:r.get(3)?,skill_points:r.get(4)?,members:r.get(5)?,power:r.get(6)?,agit:r.get(7)?,points:r.get(8)?,..Default::default()})).optional()? else{return Ok(None);};
    info.message=db.query_row("SELECT message FROM guild_members JOIN guild_messages USING(guild_id) WHERE character_id=?1",[id],|r|r.get(0)).optional()?.unwrap_or_default();
    info.skills = member_skills(db, id, false)?;
    Ok(Some(info))
}

/// 只有公会成员才收通知 70，单独变更公告或人数时沿用专门的通知和名册。
pub(super) fn notice(db: &Connection, id: i64) -> Result<Option<Frame>> {
    read_guild(db, id)?
        .map(|info| Ok(notification(GUILD_INFO, info.body()?)))
        .transpose()
}

/// RecordGuildFatigueLocked 在每次入场时丢弃上次挑战的暂存，免疲劳地图也要执行。
pub(super) fn reset_run(db: &Connection, id: i64) -> Result<()> {
    db.execute(
        "DELETE FROM character_guild_run WHERE character_id=?1",
        [id],
    )?;
    Ok(())
}

/// 疲劳消耗与公会经验暂存使用同一事务，重进副本先废弃上一次未结算的记录。
pub(super) fn charge(
    db: &Connection,
    rules: &dnf_pvf::guild::GuildRules,
    id: i64,
    entry: bool,
) -> Result<()> {
    if entry {
        reset_run(db, id)?;
    }
    let Some((hero,guild,level))=db.query_row("SELECT c.level,m.guild_id,s.level FROM characters c JOIN guild_members m USING(character_id)
        JOIN guild_state s USING(guild_id) WHERE character_id=?1",[id],|r|Ok((r.get::<_,u32>(0)?,r.get::<_,i64>(1)?,r.get::<_,usize>(2)?))).optional()? else{return Ok(());};
    if level + 1 >= rules.levels.len() {
        return Ok(());
    }
    if let Some(&[_, _, weight]) = rules
        .weights
        .iter()
        .find(|&&[lo, hi, _]| (lo..=hi).contains(&hero))
    {
        db.execute("INSERT INTO character_guild_run(character_id,guild_id,experience) VALUES(?1,?2,?3)
            ON DUPLICATE KEY UPDATE experience=CASE WHEN guild_id=VALUES(guild_id) THEN LEAST(2147483647,experience+VALUES(experience))
            ELSE VALUES(experience) END,guild_id=VALUES(guild_id)",
            params![id,guild,weight/100])?;
    }
    Ok(())
}

/// CompleteGuildExperience 先用人数档的单精度权重，再向零截断并限制到下一级。
/// 只返回是否产生增量，所有同队成员结算后才读取最终的公会快照。
pub(super) fn settle(
    db: &Connection,
    rules: &dnf_pvf::guild::GuildRules,
    id: i64,
    eligible: bool,
) -> Result<bool> {
    let run=db.query_row("SELECT r.guild_id,r.experience,s.level,(SELECT count(*) FROM guild_members WHERE guild_id=r.guild_id)
        FROM character_guild_run r JOIN guild_members USING(character_id,guild_id) JOIN guild_state s USING(guild_id)
        WHERE character_id=?1",[id],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,u32>(1)?,r.get::<_,usize>(2)?,r.get::<_,u32>(3)?))).optional()?;
    reset_run(db, id)?;
    let Some((guild, pending, level, count)) = run.filter(|_| eligible) else {
        return Ok(false);
    };
    const WEIGHTS: &[(u32, f32)] = &[
        (5, 1.99),
        (20, 1.94),
        (40, 1.87),
        (60, 1.80),
        (80, 1.74),
        (100, 1.67),
        (120, 1.60),
        (140, 1.54),
        (160, 1.47),
        (180, 1.40),
        (200, 1.33),
        (220, 1.27),
        (240, 1.20),
        (260, 1.13),
        (280, 1.07),
        (300, 1.0),
    ];
    let w = WEIGHTS
        .iter()
        .rev()
        .find(|&&(n, _)| count >= n)
        .unwrap_or(&WEIGHTS[0])
        .1;
    let gain = (f64::from(pending) * f64::from(w)) as u32;
    add_experience(db, rules, guild, level, gain)
}

/// 公会累计值只增长到当前升级门槛。使用经验书时也不隐式升级或发 GSP。
pub(super) fn add_experience(
    db: &Connection,
    rules: &dnf_pvf::guild::GuildRules,
    guild: i64,
    level: usize,
    gain: u32,
) -> Result<bool> {
    if level + 1 >= rules.levels.len() {
        return Ok(false);
    }
    let cap = rules.levels.get(level).context("invalid guild level")?[1];
    Ok(gain > 0
        && db.execute(
            "UPDATE guild_state SET experience=LEAST(?1,experience+?2)
         WHERE guild_id=?3 AND experience<?1 AND level=?4",
            params![cap, gain, guild, level],
        )? != 0)
}

impl Session {
    /// 9E74E3 只缓存当前角色刚验证的名称，建会事务再次检查唯一性。
    pub(super) fn guild_command(
        &mut self,
        store: &mut Store,
        f: &Frame,
        updates: &mut Vec<Frame>,
    ) -> Result<Option<Vec<u8>>> {
        let Some(id) = self.item_owner(store) else {
            return Ok(Some(vec![0, 3]));
        };
        if f.opcode == OPEN_GUILD_CREATE_WINDOW {
            if f.body.is_empty() {
                self.guild_registration = Default::default();
            }
            return Ok(None);
        }
        if f.opcode == CHECK_GUILD_NAME_DOUBLE {
            self.guild_registration = None;
            let invalid = Some(vec![0, 106]);
            let mut r = Reader::new(&f.body);
            let Ok(length @ 1..=22) = r.u32() else {
                return Ok(invalid);
            };
            let Ok(raw) = r.take(length as usize) else {
                return Ok(invalid);
            };
            if r.padding().is_err() {
                return Ok(invalid);
            }
            let Ok(text) = dnf_protocol::decode_gbk(raw) else {
                return Ok(Some(vec![0, 108]));
            };
            if text.chars().any(|c| c.is_control() || c == ' ')
                || dnf_protocol::name_bytes(&text).is_err()
            {
                return Ok(Some(vec![0, 108]));
            }
            if store
                .database
                .prepare("SELECT 1 FROM guilds WHERE name=?1")?
                .exists([&text])?
            {
                return Ok(Some(vec![0, 107]));
            }
            self.guild_registration = Some((id, text));
            return Ok(Some(vec![1]));
        }
        Ok(Some(self.guild_purchase(store, f, id, updates)?))
    }

    /// 建会、升级与技能学习共用会长扣费和通知提交，任何条件不满足都会回滚。
    fn guild_purchase(
        &mut self,
        store: &mut Store,
        f: &Frame,
        id: i64,
        updates: &mut Vec<Frame>,
    ) -> Result<Vec<u8>> {
        let tx = store.database.unchecked_transaction()?;
        let mut frames = vec![];
        let mut result = vec![1];
        let (master, cost, low);
        let mut reader = Reader::new(&f.body);
        let learning = f.opcode == dnf_protocol::skill::BUY_SKILL;
        let skill = if learning { reader.u8()? } else { 0 };
        if reader.padding().is_err() {
            return Ok(vec![0, 3]);
        }
        let member=tx.query_row("SELECT guild_id,master,level,experience,skill_points,grade FROM guild_members JOIN guild_state USING(guild_id)
            WHERE character_id=?1",[id],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?,r.get::<_,u8>(2)?,r.get::<_,u32>(3)?,r.get::<_,u16>(4)?,r.get::<_,u8>(5)?))).optional()?;
        if f.opcode == CALL_GUILD_CREATE_RIGHT {
            let Some((_, name)) = self.guild_registration.as_ref().filter(|v| v.0 == id) else {
                return Ok(vec![0, 109]);
            };
            if member.is_some() {
                return Ok(vec![0, 32]);
            }
            if !tx.prepare("SELECT 1 FROM character_progress WHERE character_id=?1 AND gold BETWEEN ?2 AND 2147483647")?
                .exists(params![id, store.guild_rules.create])? {
                return Ok(vec![0,31]);
            }
            if tx.insert_if_absent("INSERT INTO guilds(name) VALUES(?1)", [name])? != 1 {
                return Ok(vec![0, 33]);
            }
            let guild = u32::try_from(tx.last_insert_id())?;
            tx.execute(
                "INSERT INTO guild_state(guild_id,master) VALUES(?1,?2)",
                params![guild, id],
            )?;
            tx.execute(
                "INSERT INTO guild_members(character_id,guild_id,grade,joined_at) VALUES(?1,?2,1,UNIX_TIMESTAMP())",
                params![id, guild],
            )?;
            let mut body = guild.to_le_bytes().to_vec();
            dnf_protocol::put_string(&mut body, &dnf_protocol::name_bytes(name)?);
            frames.push(Frame {
                kind: 0,
                opcode: GUILD_CREATED,
                body,
            });
            (master, cost, low) = (id, store.guild_rules.create, 31);
        } else {
            let Some((guild, owner, level, experience, gsp, grade)) = member else {
                return Ok(vec![0, if learning { 0x15 } else { 34 }]);
            };
            if !matches!(grade, 1 | 2) {
                return Ok(vec![0, if learning { 0x15 } else { 36 }]);
            }
            master = owner;
            if learning {
                let ch = &self
                    .selected
                    .as_ref()
                    .context("missing character")?
                    .character;
                let info = self
                    .loading_data
                    .as_ref()
                    .and_then(|d| d.skill_info.as_ref())
                    .context("missing skills")?;
                let old = info
                    .skills
                    .iter()
                    .find(|v| v[1] == skill)
                    .map_or(0, |v| v[2]);
                if skills(&tx, id)?
                    .iter()
                    .find(|v| v[0] == skill)
                    .map_or(0, |v| v[1])
                    != old
                {
                    return Ok(vec![0, 0x12]);
                }
                let Ok(data) = dnf_game::skill::learning::load(&store.archive, ch.job, skill)
                else {
                    return Ok(vec![0, 0x15]);
                };
                let purchase = match dnf_game::skill::learning::prepare_guild_skill(&data, ch, old)
                {
                    Ok(plan) => plan,
                    Err(code) => return Ok(vec![0, code]),
                };
                if u16::from(level) + 1 < purchase.required_level {
                    return Ok(vec![0, 0x5c]);
                }
                if purchase.points > gsp
                    || tx.execute(
                        "UPDATE guild_state SET skill_points=skill_points-?1
                     WHERE guild_id=?2 AND skill_points>=?1 AND master=?3 AND level=?4",
                        params![purchase.points, guild, master, level],
                    )? != 1
                {
                    return Ok(vec![0, 0x16]);
                }
                // LearnGuildSkill 在写入时复核旧等级，冲突回滚同一事务内的 GSP。
                let changed = if old == 0 {
                    tx.insert_if_absent(
                        "INSERT INTO guild_skills(guild_id,skill_id,skill_level) VALUES(?1,?2,1)",
                        params![guild, skill],
                    )?
                } else {
                    tx.execute(
                        "UPDATE guild_skills SET skill_level=skill_level+1
                         WHERE guild_id=?1 AND skill_id=?2 AND skill_level=?3",
                        params![guild, skill, old],
                    )?
                };
                if changed != 1 {
                    return Ok(vec![0, 0x15]);
                }
                result.extend(info.sp.to_le_bytes());
                result.extend([u8::MAX, skill, old + 1]);
                (cost, low) = (purchase.gold, 0x5b);
            } else {
                if usize::from(level) + 1 >= store.guild_rules.levels.len() {
                    return Ok(vec![0, 37]);
                }
                let [_, needed, price] = store.guild_rules.levels[usize::from(level)];
                if !tx.prepare("SELECT 1 FROM character_progress WHERE character_id=?1 AND gold BETWEEN ?2 AND 2147483647")?
                    .exists(params![master, price])? {
                    return Ok(vec![0,35]);
                }
                if experience < needed {
                    return Ok(vec![0, 84]);
                }
                if tx.execute(
                    "UPDATE guild_state SET level=level+1,skill_points=skill_points+1
                     WHERE guild_id=?1 AND level=?2 AND experience>=?3 AND skill_points<65535 AND master=?4",
                    params![guild,level,needed,master],
                )? != 1 {
                    return Ok(vec![0,3]);
                }
                (cost, low) = (price, 35);
            }
        }
        if tx.execute(
            "UPDATE character_progress SET gold=gold-?2 WHERE character_id=?1 AND gold>=?2",
            params![master, cost],
        )? != 1
        {
            return Ok(vec![0, low]);
        }
        if master == id {
            let balance = tx.query_row(
                "SELECT gold FROM character_progress WHERE character_id=?1",
                [id],
                |r| r.get(0),
            )?;
            frames.push(crate::avatar::changed(
                0,
                vec![Item {
                    additional: balance,
                    ..Default::default()
                }],
            )?);
        }
        let public = crate::player_store::public_guild(&tx, id)?;
        if !learning {
            frames.extend(self.guild_identity(&public)?);
        }
        frames.push(grade_notice(&tx, id)?);
        frames.extend(notice(&tx, id)?);
        tx.commit()?;
        if f.opcode == CALL_GUILD_CREATE_RIGHT {
            self.guild_registration = Default::default();
        }
        self.install_updates(store, &frames)?;
        updates.extend(frames);
        let roster = Roster::load(store, i64::from(public.id))?;
        store.publish_guild_data(&roster, id, Some(id), master != id, None, learning)?;
        roster.broadcast(None)?;
        Ok(result)
    }
}

pub(super) struct Invitation {
    pub(super) source: i64,
    pub(super) guild: i64,
    sender: Outbox,
    recipient: Outbox,
    expires: std::time::Instant,
}

/// 频道按当前租约读取成员编号和等级，离会时使用等级五撤销本地技能。
pub(super) fn grade_notice(db: &Connection, id: i64) -> Result<Frame> {
    let grade = db
        .query_row(
            "SELECT grade FROM guild_members WHERE character_id=?1",
            [id],
            |r| r.get::<_, u8>(0),
        )
        .optional()?
        .unwrap_or(5);
    Ok(crate::town_presence::notification(
        GUILD_MEMBER_GRADE,
        vec![grade],
    ))
}
/// 同一成员关系既用于权限校验，也用于查找离线目标。
pub(super) fn membership(db: &Connection, id: i64) -> Result<Option<(i64, u8)>> {
    Ok(db
        .query_row(
            "SELECT guild_id,grade FROM guild_members WHERE character_id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}
/// 邀请与接受分两次检查权限和人数，不能复用过期的资格。
fn invite_error(db: &Connection, guild: i64, source: i64, target: i64) -> Result<u8> {
    if source == target {
        return Ok(3);
    }
    let Some((current, grade)) = membership(db, source)? else {
        return Ok(34);
    };
    if guild != current {
        return Ok(34);
    }
    if !(1..=3).contains(&grade) {
        return Ok(36);
    }
    if db.query_row(
        "SELECT count(*) FROM guild_members WHERE guild_id=?1",
        [guild],
        |r| r.get::<_, usize>(0),
    )? >= 300
    {
        return Ok(38);
    }
    if membership(db, target)?.is_some() {
        return Ok(39);
    }
    if db.prepare(
        "SELECT 1 FROM account_blacklist b JOIN characters c ON c.account_id=b.account_id
         WHERE (c.character_id=?1 AND b.target_character=?2) OR (c.character_id=?2 AND b.target_character=?1)")?
        .exists(params![source,target])? {
        return Ok(77);
    }
    Ok(0)
}
/// 公会线字符串按 GBK 字节数写入。
fn wire_name(b: &mut Vec<u8>, s: &str) -> Result<()> {
    dnf_protocol::put_string(b, &dnf_protocol::name_bytes(s)?);
    Ok(())
}

impl Store {
    /// 其他成员在下条命令前接收同一组资料。复用队伍的快照、加载校验和私有通知队列。
    pub(super) fn publish_character(&mut self, id: i64, frames: Vec<Frame>) -> Result<()> {
        let Some((actor, _)) = self.parties.connected_character(id) else {
            if let Some((_, _, out)) = self.world.recipient(id) {
                out.patch(frames);
            }
            return Ok(());
        };
        if self.busy.contains(&actor) {
            if let Some((_, _, out)) = self.world.recipient(id) {
                out.patch(frames);
            }
            return Ok(());
        }
        let (row, data) = self.parties.participant(actor)?;
        let mut data = data.clone();
        for f in &frames {
            data.receive(f.opcode, &f.body)?;
        }
        self.parties
            .publish_progress(actor, row.clone(), data, &frames, &mut self.town);
        Ok(())
    }

    /// 每人分别构造会长标志和技能表。副会长消费会长资金时只向会长同步余额。
    pub(super) fn publish_guild(
        &mut self,
        id: i64,
        except: Option<i64>,
        balance: bool,
    ) -> Result<()> {
        self.publish_guild_event(id, except, balance, None)
    }

    /// 203、204、205 仅推送给同一公会的在线成员，随后仍发送各成员自己的等级和公会快照。
    pub(super) fn publish_guild_event(
        &mut self,
        id: i64,
        except: Option<i64>,
        balance: bool,
        event: Option<&Frame>,
    ) -> Result<()> {
        let Some((guild, _)) = membership(&self.database, id)? else {
            return Ok(());
        };
        let roster = Roster::load(self, guild)?;
        self.publish_guild_data(&roster, id, except, balance, event, false)
    }

    /// 同一轮只读一次公会快照。个人余额、技能槽和会长位仍按接收人构造。
    fn publish_guild_data(
        &mut self,
        roster: &Roster,
        id: i64,
        except: Option<i64>,
        balance: bool,
        event: Option<&Frame>,
        learned: bool,
    ) -> Result<()> {
        let Some(mut info) = read_guild(&self.database, id)? else {
            return Ok(());
        };
        let public = crate::player_store::public_guild(&self.database, id)?;
        for (member, grade, out) in roster.online() {
            if Some(member) == except {
                continue;
            }
            let mut frames = vec![];
            if let Some(event) = event
                // 70 只携带基地存在标志。见习也需保留 205 的阶段，转正后由过门逻辑复核资格。
                && (grade != 0 || event.opcode == GUILD_AGIT_INFO)
            {
                frames.push(event.clone());
            }
            if balance && grade == 1 {
                let gold = self.database.query_row(
                    "SELECT gold FROM character_progress WHERE character_id=?1",
                    [member],
                    |r| r.get(0),
                )?;
                frames.push(crate::avatar::changed(
                    0,
                    vec![Item {
                        additional: gold,
                        ..Default::default()
                    }],
                )?);
            }
            if learned && grade != 0 {
                frames.push(self.guild_skill_frame(member)?);
            }
            frames.push(notification(GUILD_MEMBER_GRADE, vec![grade]));
            info.master = grade == 1;
            frames.push(notification(GUILD_INFO, info.body()?));
            out.patch_guild(frames, Some(public.clone()));
        }
        Ok(())
    }
}

#[cfg(test)]
include!("guild_test.rs");
