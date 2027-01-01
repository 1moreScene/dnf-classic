//! Citris60 的师徒登记与直接上下级通知。角色、邀请和账本均跨频道，网络只交给各连接自己的队列。
use crate::{Frame, Session, Store, avatar, db::Connection, town_presence::Outbox};
use anyhow::{Context, Result};
use dnf_protocol::mentor::{MemberInfo, Notice, Request};
use relations::{Join, Participant};
use std::{collections::BTreeMap, sync::MutexGuard};

mod clock;
mod relations;
mod rewards;
mod rules;
pub(super) use clock::Clock;
pub(super) use rules::MentorRules;

/// 检查五张表的必需列，避免玩家首次入城后才发现增量脚本缺失。
pub(super) fn check_schema(db: &Connection) -> Result<()> {
    for query in [
        "SELECT character_id,registered_at,deleted_at FROM mentor_activity LIMIT 0",
        "SELECT student_id,mentor_id,experience,joined_at FROM mentor_relations LIMIT 0",
        "SELECT student_id,mentor_id,gold,fatigue FROM mentor_contributions LIMIT 0",
        "SELECT character_id,day,amount FROM mentor_daily_fatigue LIMIT 0",
        "SELECT account_id,day,amount FROM mentor_account_fatigue LIMIT 0",
    ] {
        db.prepare(query)?.exists([])?;
    }
    Ok(())
}

struct Invitation {
    source: Participant,
    source_name: String,
    from: Outbox,
    to: Outbox,
}

#[derive(Default)]
pub(crate) struct MentorRegistry {
    invitations: BTreeMap<i64, Invitation>,
}

impl Store {
    /// 请求、应答、离线和亲密度更新按参考服串行处理。等待期间不占用池连接或其他频道的席位。
    pub(crate) fn mentors(&self) -> Result<MutexGuard<'_, MentorRegistry>> {
        self.database.release();
        self.world
            .mentors
            .lock()
            .map_err(|_| anyhow::anyhow!("师徒注册表不可用"))
    }

    /// 两次校验共用同一事务入口；操作失败使用原登记错误 3，不把无效登记当作成功请求。
    fn join_mentors(
        &self,
        first: Participant,
        second: Participant,
        commit: bool,
    ) -> std::result::Result<Join, u8> {
        let result = avatar::now().and_then(|now| {
            relations::join(
                &self.database,
                &self.mentor_rules,
                [first, second],
                commit,
                now,
            )
        });
        result.unwrap_or_else(|error| {
            server_error!("师徒关系登记失败 {error:#}");
            Err(3)
        })
    }
}

impl MentorRegistry {
    /// 同一个被邀请人只能有一项未答复申请。跨频道共用选角队列，离线时删除两端的挂起邀请。
    pub(crate) fn forget(&mut self, id: i64) {
        self.invitations
            .retain(|&target, inv| target != id && inv.source.id != id);
    }

    /// MentorRegistry.Request 先向接收者投递 73；队列不可写时不得保留幽灵邀请。
    fn request(
        &mut self,
        store: &Store,
        source: Participant,
        source_name: &str,
        from: &Outbox,
        name: &str,
    ) -> Result<u8> {
        let Some((id, account, to)) = store.world.mentor_target(name) else {
            return Ok(49);
        };
        if self.invitations.contains_key(&id)
            || self
                .invitations
                .get(&source.id)
                .is_some_and(|inv| inv.source.id == id)
        {
            return Ok(41);
        }
        let result = match store.join_mentors(source, Participant { id, account }, false) {
            Ok(join) => join,
            Err(code) => return Ok(code),
        };
        if !to.queue(
            &Notice::Invited {
                name: source_name.to_owned(),
                level: result.levels[0].into(),
            }
            .frame()?,
        ) {
            return Ok(49);
        }
        self.invitations.insert(
            id,
            Invitation {
                source,
                source_name: source_name.to_owned(),
                from: from.clone(),
                to,
            },
        );
        Ok(0)
    }

    /// 0/1 同为接受；2..4 只有发起方收到 74。新选角即使角色号相同也不能接手旧邀请。
    fn reply(
        &mut self,
        store: &Store,
        owner: Participant,
        name: &str,
        out: &Outbox,
        decision: u8,
    ) -> Result<()> {
        let Some(inv) = self.invitations.remove(&owner.id).filter(|i| {
            i.to.same(out)
                && store
                    .world
                    .social_recipient(i.source.id)
                    .is_some_and(|(_, _, o)| o.same(&i.from))
        }) else {
            out.queue(&Notice::Reply(None).frame()?);
            return Ok(());
        };
        if decision > 1 {
            let level = store.database.query_row(
                "SELECT level FROM characters WHERE character_id=?1 AND account_id=?2",
                [owner.id, owner.account],
                |row| row.get(0),
            )?;
            inv.from.queue(
                &Notice::Decision {
                    decision,
                    role: 0,
                    level,
                    name: name.to_owned(),
                }
                .frame()?,
            );
            return Ok(());
        }
        let result = match store.join_mentors(inv.source, owner, true) {
            Ok(join) => join,
            Err(error) => {
                out.queue(&Notice::Reply(None).frame()?);
                inv.from.queue(
                    &Notice::Requested {
                        name: name.to_owned(),
                        error,
                    }
                    .frame()?,
                );
                return Ok(());
            }
        };
        inv.from.queue(
            &Notice::Decision {
                decision: 1,
                role: if result.master == owner.id { 1 } else { 2 },
                level: result.levels[1],
                name: name.to_owned(),
            }
            .frame()?,
        );
        out.queue(
            &Notice::Reply(Some(MemberInfo {
                role: if result.master == inv.source.id { 1 } else { 2 },
                level: result.levels[0],
                name: inv.source_name,
            }))
            .frame()?,
        );
        inv.from.queue(&store.mentor_list(inv.source.id)?.frame()?);
        out.queue(&store.mentor_list(owner.id)?.frame()?);
        Ok(())
    }

    /// 主动方先得 81，对端在线才发 77。随后推送各自的完整 82，包括断绝后只剩空师父的情况。
    fn secede(
        &mut self,
        store: &Store,
        owner: Participant,
        owner_name: &str,
        out: &Outbox,
        name: String,
    ) -> Result<()> {
        let Some(peer) = relations::remove(&store.database, owner, &name)? else {
            out.queue(&Notice::Seceded(None).frame()?);
            return Ok(());
        };
        out.queue(&Notice::Seceded(Some(name)).frame()?);
        self.invitations.remove(&owner.id);
        self.invitations.remove(&peer);
        if let Some((_, _, other)) = store.world.social_recipient(peer) {
            other.queue(&Notice::Removed(owner_name.to_owned()).frame()?);
            other.queue(&store.mentor_list(peer)?.frame()?);
        }
        out.queue(&store.mentor_list(owner.id)?.frame()?);
        Ok(())
    }

    /// Presence 以接收方为参照写相对身份。副本、跨区和过门都沿用首次入城登记。
    fn presence(
        &self,
        store: &Store,
        owner: i64,
        name: &str,
        channel: u8,
        online: bool,
    ) -> Result<()> {
        for (peer, upper) in relations::peers(&store.database, owner)? {
            if let Some((_, _, out)) = store.world.social_recipient(peer) {
                out.queue(
                    &Notice::Presence {
                        online,
                        channel,
                        role: if upper { 2 } else { 1 },
                        name: name.to_owned(),
                    }
                    .frame()?,
                );
            }
        }
        Ok(())
    }

    /// 先在同一事务结清贡献，再向在线师父提示；余额和疲劳快照由师父连接按最新库值刷新。
    fn settle(&self, store: &Store, owner: i64) -> Result<()> {
        if let Some(reward) = store.settle_mentor(owner)?
            && let Some((_, _, out)) = store.world.social_recipient(reward.mentor_id)
        {
            out.mentor_reward(
                &Notice::Reward {
                    gold: reward.gold,
                    fatigue: reward.fatigue,
                    name: reward.source,
                }
                .frame()?,
            );
        }
        Ok(())
    }
}

impl Session {
    /// Handle_MENTOR 忽略无租约或错误正文。82 也允许在已选角、尚未首次入城时查询。
    pub(super) fn mentor_command(
        &self,
        store: &Store,
        frame: &Frame,
        direct: &mut Vec<Frame>,
    ) -> Result<()> {
        let (Some(account), Some(row)) = (self.account, &self.selected) else {
            return Ok(());
        };
        if !store.leases.contains(&row.id) {
            return Ok(());
        }
        let Ok(command) = Request::parse(frame.opcode, &frame.body) else {
            return Ok(());
        };
        let owner = Participant {
            id: row.id,
            account,
        };
        let mut registry = store.mentors()?;
        let Some(out) = self.outbox.as_ref().filter(|out| {
            store
                .world
                .social_recipient(row.id)
                .is_some_and(|(_, _, o)| o.same(out))
        }) else {
            match command {
                Request::List => direct.push(store.mentor_list(row.id)?.frame()?),
                Request::Enter(name) => direct.push(Notice::Requested { name, error: 49 }.frame()?),
                _ => {}
            }
            return Ok(());
        };
        // 与对端的推送共用队列，避免另一频道提交的旧名册落在本次直接应答之后。
        match command {
            Request::List => {
                out.queue(&store.mentor_list(row.id)?.frame()?);
            }
            Request::Enter(name) => {
                let error = registry.request(store, owner, &row.character.name, out, &name)?;
                out.queue(&Notice::Requested { name, error }.frame()?);
            }
            Request::Reply(decision) => {
                registry.reply(store, owner, &row.character.name, out, decision)?
            }
            Request::Secede(name) => {
                registry.secede(store, owner, &row.character.name, out, name)?
            }
        }
        Ok(())
    }

    /// 社交路由可查询后公告首次上线，连续的区域切换不会触发本函数。
    pub(super) fn mentor_online(&self, store: &Store) -> Result<()> {
        let row = self.selected.as_ref().context("师徒上线缺少选角")?;
        store
            .mentors()?
            .presence(store, row.id, &row.character.name, self.channel, true)
    }

    /// 先按在线状态结算并发下线，再使邀请失效、撤销路由。师徒和公会分开清理。
    pub(super) fn mentor_depart(&self, store: &Store) -> Result<bool> {
        let row = self.selected.as_ref().context("师徒离线缺少选角")?;
        let mut registry = store.mentors()?;
        let settled = registry.settle(store, row.id);
        let presence = if store.world.social_recipient(row.id).is_some() {
            registry.presence(store, row.id, &row.character.name, self.channel, false)
        } else {
            Ok(())
        };
        registry.forget(row.id);
        let removed = store.world.unregister(row.id);
        // 先释放师徒锁再获取公会锁。即使师徒结算回滚，也要登记离线时间并通知同会成员。
        drop(registry);
        let guild = removed.then(|| self.guild_presence(store, false));
        settled?;
        presence?;
        guild.transpose()?;
        Ok(removed)
    }
}

#[cfg(test)]
mod tests;
