//! 对照 ReadGuildRoster / syncGuildMembers。名册只读取一次，按各租约上次选择分享两套分页。
use super::*;
use crate::town_presence::{Outbox, notification};
use dnf_protocol::player::CurrentCharacterInfo;
use std::sync::Arc;

struct Entry {
    id: i64,
    member: Member,
    out: Option<Outbox>,
}

pub(super) struct Roster {
    guild: u32,
    name: String,
    points: u32,
    entries: Vec<Entry>,
}

impl Roster {
    /// 查询时一并取出职位、角色等级和已有的转职觉醒组合字节，不引入第二份角色状态。
    pub(super) fn load(store: &Store, guild: i64) -> Result<Self> {
        let (name, points) = store.database.query_row(
            "SELECT name,COALESCE(points,0) FROM guilds LEFT JOIN guild_power USING(guild_id) WHERE guild_id=?1",
            [guild], |r| Ok((r.get(0)?,r.get(1)?)))?;
        let entries = store
            .database
            .prepare(
                "SELECT c.character_id,c.name,c.level,c.job,c.grow_type,m.grade,m.memo,
                    CASE WHEN p.logout_at>0 AND p.logout_at>=p.login_at
                         THEN UNIX_TIMESTAMP()-p.logout_at ELSE 0 END
             FROM guild_members m JOIN characters c USING(character_id)
             LEFT JOIN character_presence p USING(character_id)
             WHERE guild_id=?1 ORDER BY m.grade,c.character_id",
            )?
            .query_map([guild], |r| {
                let id = r.get(0)?;
                let route = store.world.recipient(id);
                Ok(Entry {
                    id,
                    member: Member {
                        name: r.get(1)?,
                        memo: r.get(6)?,
                        level: r.get(2)?,
                        job: r.get(3)?,
                        growth: r.get(4)?,
                        grade: r.get(5)?,
                        channel: route.as_ref().map_or(u8::MAX, |v| v.1),
                        // 419C36 读取四字节离线时长。在线、缺记录、时钟回拨均为零。
                        offline_seconds: if route.is_some() {
                            0
                        } else {
                            r.get::<_, i64>(7)?.clamp(0, i64::from(u32::MAX)) as u32
                        },
                    },
                    out: route.map(|v| v.2),
                })
            })?
            .collect::<crate::db::Result<_>>()?;
        Ok(Self {
            guild: guild.try_into()?,
            name,
            points,
            entries,
        })
    }

    /// 参考服 do-while 即使在线人数为零也下发第一页，表头总人数不随筛选变化。
    pub(super) fn pages(&self, all: bool) -> Result<Vec<Frame>> {
        let rows = self
            .entries
            .iter()
            .filter(|v| all || v.out.is_some())
            .collect::<Vec<_>>();
        let mut frames = Vec::new();
        for page in 0..rows.len().div_ceil(96).max(1) {
            let part = &rows[page * 96..rows.len().min((page + 1) * 96)];
            let mut body = vec![1];
            body.extend(self.guild.to_le_bytes());
            if page == 0 {
                wire_name(&mut body, &self.name)?;
                body.extend(self.points.to_le_bytes());
                body.extend(u16::try_from(self.entries.len())?.to_le_bytes());
            }
            body.push(part.len().try_into()?);
            for entry in part {
                let m = &entry.member;
                wire_name(&mut body, &m.name)?;
                let memo = message_bytes(&m.memo)?;
                anyhow::ensure!(memo.len() <= 20, "invalid guild member memo");
                dnf_protocol::put_string(&mut body, &memo);
                body.extend(m.level.to_le_bytes());
                body.extend([m.job, m.growth, m.channel, 0, 0, m.grade]);
                body.extend(m.offline_seconds.to_le_bytes());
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
                body,
            });
        }
        Ok(frames)
    }

    /// 公会人数、职位和在线状态单独用名册更新，不重播登录公告。续页连同首页共用同一份快照。
    pub(super) fn broadcast(&self, except: Option<i64>) -> Result<()> {
        let mut pages: [Option<Vec<Arc<Frame>>>; 2] = [None, None];
        for (id, _, out) in self.online() {
            if except == Some(id) {
                continue;
            }
            let all = out.guild_roster_all();
            let cache = &mut pages[usize::from(all)];
            if cache.is_none() {
                *cache = Some(self.pages(all)?.into_iter().map(Arc::new).collect());
            }
            for frame in cache.as_ref().unwrap() {
                out.enqueue(frame.clone(), false);
            }
        }
        Ok(())
    }

    /// 只投递给读取名册时仍有效的租约，重登后重新取得完整资料。
    pub(super) fn online(&self) -> impl Iterator<Item = (i64, u8, &Outbox)> {
        self.entries
            .iter()
            .filter_map(|r| Some((r.id, r.member.grade, r.out.as_ref()?)))
    }
}

impl Session {
    /// 将已提交的公会标识合入当前公开身份。相同内容不触发同频道 USERINFO 和 USER_STATE。
    pub(crate) fn guild_identity(&self, public: &PublicGuild) -> Result<Option<Frame>> {
        let old = self
            .town_identity
            .as_ref()
            .context("missing town identity")?;
        let body = CurrentCharacterInfo::replace_guild(&old.body, public)?;
        Ok((old.body != body).then(|| notification(dnf_protocol::USERINFO, body)))
    }

    /// 跨频道成员只转交公会的公开字段。在本人席位空闲后合并，保留刚刚修改的装备或变身。
    pub(crate) fn tick_guild(&mut self, shared: &crate::Shared) -> Result<()> {
        let Some(public) = self.outbox.as_ref().and_then(Outbox::take_guild_identity) else {
            return Ok(());
        };
        let mut store = shared.actor_store(self.channel, self.actor_id)?;
        store.parties.sync_progress(self);
        if let Some(frame) = self.guild_identity(&public)? {
            self.install_updates(&mut store, std::slice::from_ref(&frame))?;
            if let Some(out) = &self.outbox {
                out.queue(&frame);
            }
        }
        Ok(())
    }

    /// 只有完成首次城镇登记及真正撤销租约才通知同会；换区、过门、进图不产生上下线。
    pub(crate) fn guild_presence(&self, store: &Store, online: bool) -> Result<()> {
        let Some(row) = self.selected.as_ref() else {
            return Ok(());
        };
        // 同一账号的席位仍由本连接持有。首次入场保留上次下线时间，撤销租约只改下线时间。
        store.database.execute(
            if online {
                "INSERT INTO character_presence(character_id,login_at) VALUES(?1,UNIX_TIMESTAMP())
                 ON DUPLICATE KEY UPDATE login_at=VALUES(login_at)"
            } else {
                "INSERT INTO character_presence(character_id,logout_at) VALUES(?1,UNIX_TIMESTAMP())
                 ON DUPLICATE KEY UPDATE logout_at=VALUES(logout_at)"
            },
            [row.id],
        )?;
        let Some((guild, _)) = membership(&store.database, row.id)? else {
            return Ok(());
        };
        store.database.release();
        let key = store.world.guilds.key(guild);
        let _guard = key.lock().map_err(|_| anyhow::anyhow!("guild poisoned"))?;
        if !membership(&store.database, row.id)?.is_some_and(|m| m.0 == guild) {
            return Ok(());
        }
        let roster = Roster::load(store, guild)?;
        let mut body = vec![online.into(), self.channel];
        wire_name(&mut body, &row.character.name)?;
        let frame = notification(GUILD_PRESENCE, body);
        for (id, _, out) in roster.online() {
            if id != row.id {
                out.queue(&frame);
            }
        }
        roster.broadcast(None)
    }
}
