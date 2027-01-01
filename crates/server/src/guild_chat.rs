//! SocialAndMegaphoneHandlers.Handle_CHAT 的跨频道公会、师徒消息和会长解散指令。
use crate::{Session, Store, town_presence::notification};
use anyhow::{Context, Result};
use dnf_protocol::{
    Frame,
    chat::{CHAT, Chat, ChatCommand, SOCIAL_CHAT},
};
use std::sync::Arc;

impl Session {
    /// 与退会、踢出和会长移交共用公会锁。查询一次当前成员，不依赖视野和队伍。
    pub(super) fn guild_chat(
        &mut self,
        store: &mut Store,
        command: &ChatCommand<'_>,
        updates: &mut Vec<Frame>,
    ) -> Result<()> {
        if command.disband_guild() {
            let error = if self.dungeon.is_some()
                || matches!(
                    store.parties.run(self.actor_id),
                    Some(crate::party::Run::Dungeon { .. })
                ) {
                "当前状态无法解散公会。"
            } else if let Some(message) = self.disband_guild(store)? {
                message
            } else {
                return Ok(());
            };
            updates.push(notification(CHAT, Chat::system_body(error)?));
            return Ok(());
        }
        let row = self.selected.as_ref().context("no guild sender")?;
        let recipients = store.database.prepare(
            "SELECT m.character_id FROM guild_members m JOIN guild_members s USING(guild_id) WHERE s.character_id=?1"
        )?.query_map([row.id], |r| r.get::<_, i64>(0))?.collect::<crate::db::Result<Vec<_>>>()?;
        store.group_chat(command, &row.character.name, recipients)
    }

    /// Handle_CHAT 221..230 只投递给自己及直接师徒。无关系时不回送，不向公会或街道回退。
    pub(super) fn mentor_chat(&self, store: &Store, command: &ChatCommand<'_>) -> Result<()> {
        let row = self.selected.as_ref().context("no mentor sender")?;
        // 名册读取和投递在同一关系锁内完成，断绝确认后不会再投递旧关系的发言。
        let _registry = store.mentors()?;
        let mut recipients = store.mentor_ids(row.id)?;
        if recipients.is_empty() {
            return Ok(());
        }
        recipients.push(row.id);
        store.group_chat(command, &row.character.name, recipients)
    }
}

impl Store {
    /// SendToCharacters 按角色号投递通知 65；不使用另一频道可能复用的场景编号。
    fn group_chat(
        &self,
        command: &ChatCommand<'_>,
        name: &str,
        recipients: Vec<i64>,
    ) -> Result<()> {
        let notice = Arc::new(notification(SOCIAL_CHAT, command.group_body(name)?));
        for id in recipients {
            let target = if command.channel == dnf_protocol::chat::Channel::Mentor {
                self.world.social_recipient(id)
            } else {
                self.world.recipient(id)
            };
            if let Some((_, _, out)) = target {
                out.enqueue(notice.clone(), false);
            }
        }
        Ok(())
    }
}
