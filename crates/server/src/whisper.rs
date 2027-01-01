//! Handle_CHAT 在普通发言分派前处理私聊。发言不进入街道、房间或队伍广播队列。
use crate::{Session, Store, blacklist, town_presence::notification};
use anyhow::{Context, Result};
use dnf_protocol::{
    Frame,
    chat::{SOCIAL_CHAT, Whisper},
};
use std::sync::Arc;

impl Session {
    /// 先定位当前角色，再查两边的账号黑名单。等待 SQL 时不持有连接目录锁。
    pub(super) fn private_chat(
        &self,
        store: &Store,
        message: &Whisper<'_>,
        updates: &mut Vec<Frame>,
    ) -> Result<()> {
        let sender = self
            .selected
            .as_ref()
            .context("missing private chat sender")?;
        let target = store
            .world
            .private_recipient(&message.name, self.channel, message.actor);
        let mut error = 1;
        let mut recipient = message.name.as_str();
        if let Some((id, uid, name)) = &target {
            recipient = name;
            if blacklist::private_chat_blocked(&store.database, sender.id, *id)? {
                error = 77;
            } else if let Some((actor, channel, out)) = store.world.social_recipient(*id)
                && actor == *uid
                && (!message.name.is_empty() || channel == self.channel)
                && out.enqueue(
                    Arc::new(notification(
                        SOCIAL_CHAT,
                        message.notification(0, &sender.character.name)?,
                    )),
                    false,
                )
            {
                // 发送端 A634CA 自行入队，成功后不回送第二条。
                return Ok(());
            }
        }
        updates.push(notification(
            SOCIAL_CHAT,
            message.notification(error, recipient)?,
        ));
        Ok(())
    }
}
