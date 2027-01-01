//! 突袭幽灵。持久时间归角色与原场次，ActorId 只用于当前频道广播。
use super::{PartyRegistry, notification};
use crate::{
    Store,
    avatar::now,
    db::{OptionalExtension, params},
};
use anyhow::Result;
use dnf_protocol::{Frame, Reader, guild::power::*, town};

#[derive(Clone, Copy)]
pub(super) struct Ghost {
    character: i64,
    origin: u8,
    revive_at: i64,
}

impl PartyRegistry {
    /// 角色离线只撤销当次租约。查到活跃记录时在进入街道前恢复状态 5。
    pub(crate) fn is_assault_ghost(&self, actor: u16) -> bool {
        self.ghosts.contains_key(&actor)
    }

    /// USER_STATE 在换区、258 和新角色入街可先于可见角色实例到达。
    pub(crate) fn street_state(&self, actor: u16) -> Frame {
        if self.is_assault_ghost(actor) {
            notification(
                town::USER_STATE,
                town::user_state_body(actor, ASSAULT_GHOST),
            )
        } else {
            crate::town_presence::user_state(actor)
        }
    }

    /// 先提交 157 的死亡和积分，再公布状态。只有原场次负责回收离线记录。
    pub(super) fn die_assault_player(
        &mut self,
        actor: u16,
        channel: u8,
        character: i64,
        revive_at: i64,
    ) {
        self.ghosts.insert(
            actor,
            Ghost {
                character,
                origin: channel,
                revive_at,
            },
        );
        self.ghost_expiry
            .entry(channel)
            .and_modify(|t| *t = (*t).min(revive_at))
            .or_insert(revive_at);
        self.broadcast_channel(
            channel,
            &notification(DIE_ASSAULT_NOTICE, actor.to_le_bytes().to_vec()),
        );
    }

    /// 145 以当前在线 ActorId 为准，重复 158、自然到期、判罚和停战只广播一次。
    pub(crate) fn revive_assault_player(&mut self, channel: u8, actor: u16) {
        if self.ghosts.remove(&actor).is_some() {
            self.broadcast_channel(
                channel,
                &notification(REVIVAL_ASSAULT_NOTICE, actor.to_le_bytes().to_vec()),
            );
        }
    }

    /// 停战事务已清空本场次。跨频道重登的角色由所在频道探测原记录是否仍在。
    pub(super) fn end_assault_ghosts(&mut self, channel: u8) {
        self.ghost_expiry.remove(&channel);
        let actors: Vec<_> = self
            .ghosts
            .iter()
            .filter_map(|(&a, g)| {
                (g.origin == channel && self.online.get(&a)?.channel == channel).then_some(a)
            })
            .collect();
        for actor in actors {
            self.revive_assault_player(channel, actor);
        }
    }
}

impl Store {
    /// 由角色号反查原场次，不能将当前登录频道放入过滤条件。
    fn lookup_ghost(&self, character: i64, at: i64) -> Result<Option<Ghost>> {
        Ok(self.database.query_row(
            "SELECT channel,revive_at FROM power_war_ghosts WHERE character_id=?1 AND revive_at>?2",
            params![character, at],
            |r| Ok(Ghost { character, origin: r.get(0)?, revive_at: r.get(1)? }),
        ).optional()?)
    }

    /// 即使暂时还没有城镇成员对象，所有战斗入口也按持久的截止时间判断。
    pub(crate) fn assault_ghost(&self, character: i64) -> Result<Option<i64>> {
        Ok(self.lookup_ghost(character, now()?)?.map(|g| g.revive_at))
    }

    /// 每次初次发布街道角色前重新绑定。换角和换线不复用原来的 ActorId。
    pub(crate) fn restore_assault_ghost(&mut self, actor: u16, character: i64) -> Result<()> {
        self.parties.ghosts.remove(&actor);
        if let Some(g) = self.lookup_ghost(character, now()?)? {
            if self.parties.power_rounds.contains_key(&g.origin) {
                self.parties
                    .ghost_expiry
                    .entry(g.origin)
                    .and_modify(|t| *t = (*t).min(g.revive_at))
                    .or_insert(g.revive_at);
            }
            self.parties.ghosts.insert(actor, g);
        }
        Ok(())
    }

    /// 刚启动或处理完一批到期记录后才查询最近期限。空场次无需逐秒访问数据库。
    pub(super) fn load_ghost_expiry(&mut self, channel: u8) -> Result<()> {
        let first = self.database.query_row(
            "SELECT revive_at FROM power_war_ghosts WHERE channel=?1 ORDER BY revive_at LIMIT 1",
            [channel], |r| r.get::<_,i64>(0),
        ).optional()?;
        self.parties.ghost_expiry.remove(&channel);
        if let Some(t) = first {
            self.parties.ghost_expiry.insert(channel, t);
        }
        Ok(())
    }

    /// 断线者也按原场次到期清表。提前换线的少量幽灵还要检查原频道是否已停战。
    pub(super) fn tick_assault_ghosts(&mut self, at: i64) -> Result<()> {
        let due: Vec<_> = self
            .parties
            .ghost_expiry
            .iter()
            .filter_map(|(&c, &t)| (t <= at).then_some(c))
            .collect();
        for c in due {
            self.database.execute(
                "DELETE FROM power_war_ghosts WHERE channel=?1 AND revive_at<=?2",
                params![c, at],
            )?;
            self.load_ghost_expiry(c)?;
        }
        let mut revive = Vec::new();
        for (&actor, g) in &self.parties.ghosts {
            let Some(user) = self.parties.online.get(&actor) else {
                continue;
            };
            if user.row.id == g.character
                && (g.revive_at <= at
                    || user.channel != g.origin && self.lookup_ghost(g.character, at)?.is_none())
            {
                revive.push((user.channel, actor));
            }
        }
        for (c, actor) in revive {
            self.parties.revive_assault_player(c, actor);
        }
        Ok(())
    }

    /// 41D8FA 的 0x16 只校准本机倒计时。客户端不能提交角色号、秒数或提前复活。
    pub(crate) fn revival_assault(
        &mut self,
        actor: u16,
        character: Option<i64>,
        body: &[u8],
    ) -> Result<RevivalAssaultReply> {
        let Some(m) = self
            .parties
            .online
            .get(&actor)
            .filter(|m| Some(m.row.id) == character && Reader::new(body).padding().is_ok())
        else {
            return Ok(RevivalAssaultReply::Denied {
                code: 19,
                seconds: 0,
            });
        };
        let at = now()?;
        let (id, c) = (m.row.id, m.channel);
        if let Some(g) = self.lookup_ghost(id, at)? {
            return Ok(RevivalAssaultReply::Denied {
                code: REVIVAL_DELAY,
                seconds: u32::try_from(g.revive_at - at)?,
            });
        }
        if self.parties.is_assault_ghost(actor) {
            self.database.execute(
                "DELETE FROM power_war_ghosts WHERE character_id=?1 AND revive_at<=?2",
                params![id, at],
            )?;
            self.parties.revive_assault_player(c, actor);
        }
        Ok(RevivalAssaultReply::Ready)
    }
}
