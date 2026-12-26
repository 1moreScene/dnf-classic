//! ServerSession.Guild、CharacterStore.Guild 与 SocialAndGuildRules 的登记、升级和公会技能。
use crate::{Session, Store};
use anyhow::{Context, Result};
use dnf_protocol::{Frame, Reader, guild::*, inventory::Item};
use crate::db::{Connection, OptionalExtension, params};

/// 公会技能不复制进个人技能表。角色离会后不再由成员关系查出。
pub(super) fn schema(db: &Connection) -> Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS guilds(
        guild_id INTEGER PRIMARY KEY,name TEXT UNIQUE NOT NULL,address TEXT UNIQUE NOT NULL);
        CREATE TABLE IF NOT EXISTS guild_state(
        guild_id INTEGER PRIMARY KEY REFERENCES guilds ON DELETE CASCADE,
        master INTEGER NOT NULL REFERENCES characters(character_id),
        level INTEGER NOT NULL DEFAULT 0,experience INTEGER NOT NULL DEFAULT 0,skill_points INTEGER NOT NULL DEFAULT 0);
        CREATE TABLE IF NOT EXISTS guild_power(
        guild_id INTEGER PRIMARY KEY REFERENCES guilds ON DELETE CASCADE,
        power INTEGER NOT NULL DEFAULT 0 CHECK(power BETWEEN 0 AND 4),
        points INTEGER NOT NULL DEFAULT 0 CHECK(points>=0),
        seceded_at INTEGER);
        CREATE TABLE IF NOT EXISTS guild_agit(
        guild_id INTEGER PRIMARY KEY REFERENCES guilds ON DELETE CASCADE,
        stage INTEGER NOT NULL CHECK(stage>0));
        CREATE TABLE IF NOT EXISTS guild_members(
        character_id INTEGER PRIMARY KEY REFERENCES characters ON DELETE CASCADE,
        guild_id INTEGER NOT NULL REFERENCES guilds ON DELETE CASCADE,grade INTEGER NOT NULL);
        CREATE INDEX IF NOT EXISTS guild_roster ON guild_members(guild_id);
        CREATE TABLE IF NOT EXISTS guild_messages(guild_id INTEGER PRIMARY KEY REFERENCES guilds ON DELETE CASCADE,message TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS guild_skills(
        guild_id INTEGER NOT NULL REFERENCES guilds ON DELETE CASCADE,skill_id INTEGER NOT NULL,skill_level INTEGER NOT NULL,
        PRIMARY KEY(guild_id,skill_id));
        CREATE TABLE IF NOT EXISTS character_guild_run(
        character_id INTEGER PRIMARY KEY REFERENCES characters ON DELETE CASCADE,
        guild_id INTEGER NOT NULL REFERENCES guilds ON DELETE CASCADE,experience INTEGER NOT NULL);")?;
    Ok(())
}

/// GuildSkillEffects.cs 在角色职业的技能表取 201。频道加载时缓存不可变的单列百分比。
pub(super) struct ExperienceRates(Vec<Vec<u32>>);
impl ExperienceRates {
    /// 从 skilllist.lst 枚举职业，缺列或负值均不能用于结算。
    pub(super) fn load(pvf: &dnf_pvf::Archive) -> Result<Self> {
        let lists = dnf_pvf::appearance::numbered_paths(&pvf.read("skill/skilllist.lst")?)?;
        let mut table = Vec::new();
        for job in 0..lists.len() {
            let data = dnf_game::skill::learning::load(pvf, job.try_into()?, 201)?;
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
        let level=db.prepare_cached("SELECT skill_level FROM guild_members JOIN guild_skills USING(guild_id) WHERE character_id=?1 AND grade<>0 AND skill_id=201")?.query_row([id],|r|r.get::<_,usize>(0)).optional()?;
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
    Ok(db
        .prepare(
            "SELECT skill_id,skill_level FROM guild_members JOIN guild_skills USING(guild_id)
    WHERE character_id=?1 ORDER BY skill_id",
        )?
        .query_map([id], |r| Ok([r.get(0)?, r.get(1)?]))?
        .collect::<crate::db::Result<_>>()?)
}

/// 只给公会成员构造通知，公会等级为服务器内部从零开始的值。
pub(super) fn notice(db: &Connection, id: i64) -> Result<Option<Frame>> {
    let Some(mut info)=db.query_row("SELECT name,master,level,experience,skill_points,
        (SELECT count(*) FROM guild_members WHERE guild_id=m.guild_id),
        COALESCE((SELECT power FROM guild_power WHERE guild_id=m.guild_id),0),
        EXISTS(SELECT 1 FROM guild_agit WHERE guild_id=m.guild_id),
        COALESCE((SELECT points FROM guild_power WHERE guild_id=m.guild_id),0)
        FROM guild_members m JOIN guild_state USING(guild_id) JOIN guilds USING(guild_id) WHERE character_id=?1",
        [id],|r| Ok(GuildInfo{name:r.get(0)?,master:r.get::<_,i64>(1)?==id,level:r.get(2)?,
        experience:r.get(3)?,skill_points:r.get(4)?,members:r.get(5)?,power:r.get(6)?,agit:r.get(7)?,points:r.get(8)?,..Default::default()})).optional()? else{return Ok(None);};
    info.message=db.query_row("SELECT message FROM guild_members JOIN guild_messages USING(guild_id) WHERE character_id=?1",[id],|r|r.get(0)).optional()?.unwrap_or_default();
    info.skills = skills(db, id)?;
    Ok(Some(Frame {
        kind: 0,
        opcode: GUILD_INFO,
        body: info.body()?,
    }))
}

/// 疲劳消耗与公会经验暂存使用同一事务，重进副本先废弃上一次未结算的记录。
pub(super) fn charge(
    db: &Connection,
    rules: &dnf_pvf::guild::GuildRules,
    id: i64,
    entry: bool,
) -> Result<()> {
    if entry {
        db.execute(
            "DELETE FROM character_guild_run WHERE character_id=?1",
            [id],
        )?;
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
            ON CONFLICT(character_id) DO UPDATE SET experience=CASE WHEN guild_id=excluded.guild_id THEN min(2147483647,experience+excluded.experience)
            ELSE excluded.experience END,guild_id=excluded.guild_id",
            params![id,guild,weight/100])?;
    }
    Ok(())
}

/// CompleteGuildExperience 先用人数档的单精度权重，再向零截断并限制到下一级。
pub(super) fn settle(
    db: &Connection,
    rules: &dnf_pvf::guild::GuildRules,
    id: i64,
    eligible: bool,
) -> Result<Option<Frame>> {
    let run=db.query_row("SELECT r.guild_id,r.experience,s.level,(SELECT count(*) FROM guild_members WHERE guild_id=r.guild_id)
        FROM character_guild_run r JOIN guild_members USING(character_id,guild_id) JOIN guild_state s USING(guild_id)
        WHERE character_id=?1",[id],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,u32>(1)?,r.get::<_,usize>(2)?,r.get::<_,u32>(3)?))).optional()?;
    db.execute(
        "DELETE FROM character_guild_run WHERE character_id=?1",
        [id],
    )?;
    let Some((guild, pending, level, count)) = run.filter(|_| eligible) else {
        return Ok(None);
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
    let cap = rules.levels.get(level).context("invalid guild level")?[1];
    if gain>0 && db.execute("UPDATE guild_state SET experience=min(?1,experience+?2) WHERE guild_id=?3 AND experience<?1",params![cap,gain,guild])?!=0 {
        return notice(db,id);
    }
    Ok(None)
}

impl Session {
    /// 9E74E3、9E7577 只缓存当前角色刚验证的名称和地址，建会事务再次检查唯一性。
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
            self.guild_registration = Default::default();
            return Ok(None);
        }
        if matches!(
            f.opcode,
            CHECK_GUILD_NAME_DOUBLE | CHECK_GUILD_ADDRESS_DOUBLE
        ) {
            let address = f.opcode == CHECK_GUILD_ADDRESS_DOUBLE;
            let key = &mut self.guild_registration[usize::from(address)];
            *key = None;
            let invalid = Some(vec![0, if address { 110 } else { 106 }]);
            let mut r = Reader::new(&f.body);
            let Ok(text) = r.string(if address { 12 } else { 22 }) else {
                return Ok(invalid);
            };
            if r.padding().is_err() || text.is_empty() {
                return Ok(invalid);
            }
            if address
                && (text.starts_with('_')
                    || !text.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'))
            {
                return Ok(invalid);
            }
            if !address
                && (text.chars().any(|c| c.is_control() || c == ' ')
                    || dnf_protocol::name_bytes(&text).is_err())
            {
                return Ok(Some(vec![0, 108]));
            }
            let sql = if address {
                "SELECT 1 FROM guilds WHERE address=?1"
            } else {
                "SELECT 1 FROM guilds WHERE name=?1"
            };
            if store.database.prepare(sql)?.exists([&text])? {
                return Ok(Some(vec![0, if address { 111 } else { 107 }]));
            }
            *key = Some((id, text));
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
            let [name, address] = &self.guild_registration;
            let Some((_, name)) = name.as_ref().filter(|v| v.0 == id) else {
                return Ok(vec![0, 109]);
            };
            let Some((_, address)) = address.as_ref().filter(|v| v.0 == id) else {
                return Ok(vec![0, 113]);
            };
            if member.is_some() {
                return Ok(vec![0, 32]);
            }
            if tx.execute(
                "INSERT OR IGNORE INTO guilds(name,address) VALUES(?1,?2)",
                params![name, address],
            )? != 1
            {
                return Ok(vec![0, 33]);
            }
            let guild = u32::try_from(tx.last_insert_rowid())?;
            tx.execute(
                "INSERT INTO guild_state(guild_id,master) VALUES(?1,?2)",
                params![guild, id],
            )?;
            tx.execute(
                "INSERT INTO guild_members(character_id,guild_id,grade) VALUES(?1,?2,1)",
                params![id, guild],
            )?;
            let mut body = guild.to_le_bytes().to_vec();
            dnf_protocol::put_string(&mut body, &dnf_protocol::name_bytes(name)?);
            frames.push(Frame {
                kind: 0,
                opcode: CALL_GUILD_CREATE_RIGHT,
                body,
            });
            (master, cost, low) = (id, store.guild_rules.create, 31);
        } else {
            let Some((guild, owner, level, experience, gsp, grade)) = member else {
                return Ok(vec![0, if learning { 0x15 } else { 3 }]);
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
                let Some((required, points, gold)) =
                    dnf_game::skill::learning::guild_price(&data, ch, old)
                else {
                    return Ok(vec![0, 0x15]);
                };
                if i64::from(level) + 1 < required {
                    return Ok(vec![0, 0x5c]);
                }
                if points > gsp {
                    return Ok(vec![0, 0x16]);
                }
                tx.execute(
                    "UPDATE guild_state SET skill_points=skill_points-?1 WHERE guild_id=?2",
                    params![points, guild],
                )?;
                tx.execute("INSERT INTO guild_skills VALUES(?1,?2,?3) ON CONFLICT(guild_id,skill_id) DO UPDATE SET skill_level=excluded.skill_level",params![guild,skill,old+1])?;
                result.extend(info.sp.to_le_bytes());
                result.extend([u8::MAX, skill, old + 1]);
                (cost, low) = (gold, 0x5b);
            } else {
                if usize::from(level) + 1 >= store.guild_rules.levels.len() {
                    return Ok(vec![0, 37]);
                }
                let [_, needed, price] = store.guild_rules.levels[usize::from(level)];
                if experience < needed {
                    return Ok(vec![0, 84]);
                }
                tx.execute("UPDATE guild_state SET level=level+1,skill_points=skill_points+1 WHERE guild_id=?1",[guild])?;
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
        if f.opcode == CALL_GUILD_CREATE_RIGHT {
            frames.push(grade_notice(&tx, id)?);
        }
        frames.extend(notice(&tx, id)?);
        tx.commit()?;
        self.guild_registration = Default::default();
        self.install_updates(store, &frames)?;
        updates.extend(frames);
        store.publish_guild(id, Some(id), master != id)?;
        Ok(result)
    }
}

/// 以原公会参数核对两次疲劳、跨图重置、无资格结算、重放和等级上限。
#[test]
fn common_skill_guild_experience() -> Result<()> {
    let pvf = dnf_pvf::Archive::open(
        std::path::Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../dnf-client/Script.pvf"
        )),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let rules = dnf_pvf::guild::GuildRules::load(&pvf)?;
    let db = Connection::open_in_memory()?;
    db.execute_batch(
        "CREATE TABLE characters(character_id INTEGER PRIMARY KEY, level INTEGER);
        INSERT INTO characters VALUES(1,15);",
    )?;
    schema(&db)?;
    db.execute_batch(
        "INSERT INTO guilds VALUES(1,'Citris','citris');
        INSERT INTO guild_state(guild_id,master) VALUES(1,1);
        INSERT INTO guild_members VALUES(1,1,1);",
    )?;
    let rates = ExperienceRates::load(&pvf)?;
    assert_eq!(rates.bonus(&db, 1, 0, 199)?, 0);
    db.execute_batch("INSERT INTO characters VALUES(2,15);INSERT INTO guild_members VALUES(2,1,0);INSERT INTO guild_skills VALUES(1,201,1);")?;
    for job in 0..6 {
        assert_eq!(rates.bonus(&db, 1, job, 199)?, 1);
        assert_eq!(rates.bonus(&db, 2, job, 199)?, 0);
    }
    db.execute_batch("UPDATE guild_members SET grade=4 WHERE character_id=2; UPDATE guild_skills SET skill_level=20;")?;
    assert_eq!(rates.bonus(&db, 2, 0, 199)?, 39);
    assert_eq!(rates.bonus(&db, 2, 0, u32::MAX)?, u32::MAX / 5);
    db.execute_batch("DELETE FROM guild_members WHERE character_id=2; DELETE FROM guild_skills;")?;
    assert_eq!(rates.bonus(&db, 2, 0, 199)?, 0);
    charge(&db, &rules, 1, true)?;
    charge(&db, &rules, 1, false)?;
    let frame = settle(&db, &rules, 1, true)?.context("missing guild settlement")?;
    assert_eq!(GuildInfo::parse(&frame.body)?.experience, 7);
    assert!(settle(&db, &rules, 1, true)?.is_none());
    charge(&db, &rules, 1, true)?;
    assert!(settle(&db, &rules, 1, false)?.is_none());
    assert!(settle(&db, &rules, 1, true)?.is_none());
    charge(&db, &rules, 1, true)?;
    db.execute("UPDATE characters SET level=16", [])?;
    charge(&db, &rules, 1, true)?;
    let frame = settle(&db, &rules, 1, true)?.context("missing second guild settlement")?;
    assert_eq!(GuildInfo::parse(&frame.body)?.experience, 8);
    db.execute(
        "UPDATE guild_state SET experience=?1",
        [rules.levels[0][1] - 1],
    )?;
    charge(&db, &rules, 1, true)?;
    charge(&db, &rules, 1, false)?;
    let frame = settle(&db, &rules, 1, true)?.context("missing capped settlement")?;
    assert_eq!(
        GuildInfo::parse(&frame.body)?.experience,
        rules.levels[0][1]
    );
    charge(&db, &rules, 1, true)?;
    assert!(settle(&db, &rules, 1, true)?.is_none());
    Ok(())
}

pub(super) struct Invitation {
    pub(super) source: i64,
    pub(super) guild: i64,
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
        self.publish_guild_event(id,except,balance,None)
    }

    /// 203 和 204 仅推送给同一公会的在线成员，随后仍发送各成员自己的等级和公会快照。
    pub(super) fn publish_guild_event(
        &mut self, id:i64, except:Option<i64>, balance:bool, event:Option<&Frame>,
    ) -> Result<()> {
        let Some((guild, _)) = membership(&self.database, id)? else {
            return Ok(());
        };
        let ids = self
            .database
            .prepare("SELECT character_id,grade FROM guild_members WHERE guild_id=?1")?
            .query_map([guild], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, u8>(1)?)))?
            .collect::<crate::db::Result<Vec<_>>>()?;
        for (member, grade) in ids {
            if Some(member) == except || self.world.recipient(member).is_none() {
                continue;
            }
            let mut frames = vec![];
            if let Some(event) = event && grade != 0 {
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
            frames.push(grade_notice(&self.database, member)?);
            frames.extend(notice(&self.database, member)?);
            self.publish_character(member, frames)?;
        }
        Ok(())
    }

    /// ServerSession.syncGuildMembers 依成员等级与角色编号排序，续页不重复表头。
    fn guild_pages(&self, guild: i64, all: bool) -> Result<Vec<Frame>> {
        let name =
            self.database
                .query_row("SELECT name FROM guilds WHERE guild_id=?1", [guild], |r| {
                    r.get::<_, String>(0)
                })?;
        let rows=self.database.prepare("SELECT c.character_id,name,level,job,grow_type,grade FROM guild_members m JOIN characters c USING(character_id) WHERE guild_id=?1 ORDER BY grade,c.character_id")?
            .query_map([guild],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?,r.get::<_,u16>(2)?,r.get::<_,u8>(3)?,r.get::<_,u8>(4)?,r.get::<_,u8>(5)?)))?.collect::<crate::db::Result<Vec<_>>>()?;
        let total = u16::try_from(rows.len())?;
        let rows = rows
            .into_iter()
            .filter_map(|(id, n, l, j, g, t)| {
                let channel = self.world.recipient(id).map(|v| v.1);
                (all || channel.is_some()).then_some((n, l, j, g, channel.unwrap_or(255), t))
            })
            .collect::<Vec<_>>();
        let mut frames = Vec::new();
        for (page, part) in rows.chunks(96).enumerate() {
            let mut b = vec![1];
            b.extend(u32::try_from(guild)?.to_le_bytes());
            if page == 0 {
                wire_name(&mut b, &name)?;
                b.extend(0u32.to_le_bytes());
                b.extend(total.to_le_bytes());
            }
            b.push(part.len().try_into()?);
            for (n, l, j, g, c, t) in part {
                wire_name(&mut b, n)?;
                dnf_protocol::put_string(&mut b, &[]);
                b.extend(l.to_le_bytes());
                b.extend([*j, *g, *c, 0, 0, *t]);
                b.extend([0; 4]);
            }
            let opcode = match (page == 0, all) {
                (true, false) => CALL_GUILD_MEMBERS,
                (true, true) => CALL_GUILD_ALL_MEMBERS,
                (false, false) => CALL_GUILD_MEMBERS_NEXT,
                (false, true) => CALL_GUILD_ALL_MEMBERS_NEXT,
            };
            frames.push(Frame {
                kind: 1,
                opcode,
                body: b,
            });
        }
        Ok(frames)
    }
}

impl Session {
    /// GuildRegistry 绑定邀请双方的在线租约。拒绝时只通知邀请者，接受时重新校验后入会。
    pub(super) fn guild_social(
        &mut self,
        store: &mut Store,
        f: &Frame,
        updates: &mut Vec<Frame>,
    ) -> Result<Option<Vec<u8>>> {
        let fail = |code| Ok(Some(vec![0, code]));
        let Some(id) = self.item_owner(store) else {
            return fail(3);
        };
        let db = &store.database;
        let mut r = Reader::new(&f.body);
        let now = std::time::Instant::now();
        store.world.invites.lock().unwrap().retain(|_, v| now < v.expires);
        let name = &self
            .selected
            .as_ref()
            .context("missing guild actor")?
            .character
            .name;
        if f.opcode == REPLY_GUILD_INVITE {
            let Ok(yes @ 0..=1) = r.u8() else {
                return fail(3);
            };
            if r.padding().is_err() {
                return fail(3);
            }
            let Some(inv) = store.world.invites.lock().unwrap().remove(&id) else {
                return fail(103);
            };
            // 取出后再锁定受邀公会。邀请目录不参与 SQL 等待。
            let key=store.world.guilds.key(inv.guild);
            let _guard=key.lock().map_err(|_|anyhow::anyhow!("guild poisoned"))?;
            let Some((_,_,recipient)) = store.world.recipient(inv.source) else {
                return fail(103);
            };
            let mut b = vec![yes];
            if yes == 1 {
                let tx = db.unchecked_transaction()?;
                let e = invite_error(&tx, inv.guild, inv.source, id)?;
                if e != 0 {
                    recipient.queue(
                        &crate::town_presence::notification(GUILD_INVITATION_RESULT, vec![e]),
                    );
                    return fail(e);
                }
                tx.execute(
                    "INSERT INTO guild_members VALUES(?1,?2,0)",
                    params![id, inv.guild],
                )?;
                tx.commit()?;
            }
            wire_name(&mut b, name)?;
            recipient.queue(
                &crate::town_presence::notification(GUILD_INVITATION_RESULT, b),
            );
            if yes == 0 {
                return Ok(None);
            }
            updates.push(grade_notice(db, id)?);
            updates.extend(notice(db, id)?);
            self.install_updates(store, updates)?;
            store.publish_guild(id, Some(id), false)?;
            return Ok(Some(vec![1]));
        }
        let Some((guild, grade)) = membership(db, id)? else {
            return fail(3);
        };
        if matches!(f.opcode, CALL_GUILD_MEMBERS | CALL_GUILD_ALL_MEMBERS) {
            if r.padding().is_err() {
                return fail(3);
            }
            updates.extend(store.guild_pages(guild, f.opcode == CALL_GUILD_ALL_MEMBERS)?);
            return Ok(None);
        }
        if f.opcode == NOTIFY_MESSAGE_TO_GUILD {
            if !matches!(grade, 1 | 2) {
                return fail(36);
            }
            let Ok(message) = r.string(100) else {
                return fail(108);
            };
            if message.chars().any(char::is_control) || r.padding().is_err() {
                return fail(108);
            }
            db.execute("INSERT INTO guild_messages VALUES(?1,?2) ON CONFLICT(guild_id) DO UPDATE SET message=excluded.message",params![guild,message])?;
            updates.extend(notice(db, id)?);
            self.install_updates(store, updates)?;
            store.publish_guild(id, Some(id), false)?;
            return Ok(Some(vec![1]));
        }
        let Ok(n) = r.string(29) else { return fail(3) };
        let next = if f.opcode == SET_SUB_GUILD_MASTER {
            let Ok(g) = r.u8() else { return fail(3) };
            g
        } else {
            1
        };
        if r.padding().is_err() {
            return fail(3);
        }
        let leave = f.opcode == REQUEST_GUILD_SECEDE && n.is_empty();
        let target_name = if leave { name } else { &n };
        let Some(target) = db
            .query_row(
                "SELECT character_id FROM characters WHERE name=?1",
                [target_name],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
        else {
            return fail(3);
        };
        let title = db.query_row("SELECT name FROM guilds WHERE guild_id=?1", [guild], |r| {
            r.get::<_, String>(0)
        })?;
        if f.opcode == CALL_GUILD_INVITE {
            let Some((_,_,recipient)) = store.world.recipient(target) else {
                return fail(3);
            };
            if store.world.invites.lock().unwrap().contains_key(&target) {
                return fail(35);
            }
            let error = invite_error(db, guild, id, target)?;
            if error != 0 {
                return fail(error);
            }
            let mut b = vec![];
            wire_name(&mut b, &title)?;
            wire_name(&mut b, name)?;
            let mut invites=store.world.invites.lock().unwrap();
            if invites.contains_key(&target){return fail(35);}
            if !store.world.recipient(target).is_some_and(|(_,_,out)|out.same(&recipient)){return fail(3);}
            invites.insert(
                target,
                Invitation {
                    source: id,
                    guild,
                    expires: now + std::time::Duration::from_secs(60),
                },
            );
            recipient.queue(
                &crate::town_presence::notification(GUILD_INVITATION, b),
            );
            return Ok(Some(vec![1]));
        }
        if !leave && !matches!(grade, 1 | 2) {
            return fail(36);
        }
        let tx = db.unchecked_transaction()?;
        let Some((other, old)) = membership(&tx, target)? else {
            return fail(3);
        };
        if other != guild {
            return fail(3);
        }
        let mut b = vec![1];
        let mut disband = false;
        if old == 1 {
            if !leave
                || tx.query_row(
                    "SELECT count(*) FROM guild_members WHERE guild_id=?1",
                    [guild],
                    |r| r.get::<_, usize>(0),
                )? != 1
            {
                return fail(87);
            }
            disband = true;
        } else if !leave && target == id {
            return fail(85);
        }
        if f.opcode == REQUEST_GUILD_SECEDE {
            if !leave && old == 2 && grade != 1 {
                return fail(36);
            }
            b.push(if leave { 1 } else { 2 });
            wire_name(&mut b, &title)?;
            wire_name(&mut b, target_name)?;
            if disband {
                tx.execute("DELETE FROM guilds WHERE guild_id=?1", [guild])?;
            } else {
                tx.execute("DELETE FROM guild_members WHERE character_id=?1", [target])?;
            }
            tx.execute(
                "DELETE FROM character_guild_run WHERE character_id=?1",
                [target],
            )?;
        } else {
            if f.opcode == GUILD_MASTER_DELEGATE {
                if grade != 1 {
                    return fail(36);
                }
                if old != 2 {
                    return fail(86);
                }
                tx.execute(
                    "UPDATE guild_state SET master=?1 WHERE guild_id=?2",
                    params![target, guild],
                )?;
                tx.execute(
                    "UPDATE guild_members SET grade=3 WHERE character_id=?1",
                    [id],
                )?;
            } else {
                if next > 4 || next == 1 {
                    return fail(88);
                }
                if next == old {
                    return fail(101);
                }
                if (next == 2 || old == 2) && grade != 1 {
                    return fail(102);
                }
                if next == 2
                    && tx.query_row(
                        "SELECT count(*) FROM guild_members WHERE guild_id=?1 AND grade=2",
                        [guild],
                        |r| r.get::<_, usize>(0),
                    )? >= 5
                {
                    return fail(89);
                }
                b.push(0);
                wire_name(&mut b, target_name)?;
                b.push(next);
            }
            tx.execute(
                "UPDATE guild_members SET grade=?1 WHERE character_id=?2",
                params![next, target],
            )?;
        }
        tx.commit()?;
        updates.push(grade_notice(db, id)?);
        updates.extend(notice(db, id)?);
        let removed = if f.opcode == REQUEST_GUILD_SECEDE && !leave {
            Some(grade_notice(db, target)?)
        } else {
            None
        };
        self.install_updates(store, updates)?;
        if let Some(f) = removed {
            store.publish_character(target, vec![f])?;
        }
        if !disband {
            let remaining = if leave {
                store.database.query_row(
                    "SELECT master FROM guild_state WHERE guild_id=?1",
                    [guild],
                    |r| r.get(0),
                )?
            } else {
                id
            };
            store.publish_guild(remaining, Some(id), false)?;
        }
        Ok(Some(b))
    }
}
