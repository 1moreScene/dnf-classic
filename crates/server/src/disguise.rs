//! CNDisguiseStackable 的城镇状态只随本次选角生存，物品冷却由 character_timed_items 保存。
use crate::{Session, Shared, Store, Stored};
use anyhow::{Context, Result};
use dnf_protocol::{Frame, player::CurrentCharacterInfo, town::Disguise};
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub(super) struct Costume {
    target: Disguise,
    expires: Instant,
    pub(super) confirmed: bool,
}

impl Costume {
    /// 47 已扣除实物，只有对应的 E0 才可公开外观。重发不能刷新时限。
    pub(super) fn used(item: dnf_pvf::equipment::DisguiseItem) -> Self {
        Self {
            target: dnf_game::inventory::disguise_target(item),
            expires: Instant::now() + Duration::from_secs(item.seconds.into()),
            confirmed: false,
        }
    }
}

impl Stored {
    /// 换装、升级和跨街道仍发送当前有效的同一个变身。
    pub(super) fn public_disguise(&self) -> Disguise {
        self.costume
            .filter(|c| c.confirmed && Instant::now() < c.expires)
            .map_or(Disguise::None, |c| c.target)
    }

    /// 沿用已确认的穿戴与副职业，重新编码本人 USERINFO0，不重新生成背包和战斗资料。
    pub(super) fn costume_identity(&self, actor: u16, current: &Frame) -> Result<Frame> {
        let mut expert = (0, 0);
        let mut users = CurrentCharacterInfo::read_users(&current.body, |id, profile| {
            if actor == id {
                expert = (profile.expert_job, profile.expert_experience);
            }
        })?;
        let (character, stamina) = users.remove(&actor).context("missing town identity")?;
        Ok(crate::town_presence::notification(
            dnf_protocol::USERINFO,
            CurrentCharacterInfo::town_body(
                actor,
                &character,
                &character.appearance,
                stamina,
                crate::SERVER_GROUP,
                expert,
                self.public_disguise(),
            )?,
        ))
    }
}

impl Session {
    /// E0、E1 不回命令包。只在确实改变外观时发送本人和观察者的身份。
    pub(super) fn set_disguise(
        &mut self,
        store: &mut Store,
        target: Disguise,
        frames: &mut Vec<Frame>,
    ) -> Result<()> {
        let Some(row) = self.selected.as_mut() else {
            return Ok(());
        };
        let Some(state) = row.costume.as_mut() else {
            return Ok(());
        };
        if target == Disguise::None {
            if !row.costume.take().is_some_and(|c| c.confirmed) {
                store.parties.refresh(self)?;
                return Ok(());
            }
        } else {
            if state.confirmed || state.target != target || Instant::now() >= state.expires {
                return Ok(());
            }
            state.confirmed = true;
        }
        let frame = row.costume_identity(
            self.actor_id,
            self.town_identity.as_ref().context("missing identity")?,
        )?;
        self.install_updates(store, std::slice::from_ref(&frame))?;
        frames.push(frame);
        Ok(())
    }

    /// 闲置连接也检查期限，先接收队长已提交的入场变更，避免过期把旧身份带回城镇。
    pub(super) fn tick_disguise(&mut self, shared: &Shared) -> Result<()> {
        let due = |s: &Self| {
            s.selected
                .as_ref()
                .and_then(|row| row.costume)
                .is_some_and(|c| Instant::now() >= c.expires)
        };
        if !due(self) {
            return Ok(());
        }
        let mut store = shared.actor_store(self.channel, self.actor_id)?;
        store.parties.sync_progress(self);
        if due(self) {
            let mut frames = Vec::new();
            self.set_disguise(&mut store, Disguise::None, &mut frames)?;
            if let Some(out) = &self.outbox {
                for frame in frames {
                    out.queue(&frame);
                }
            }
        }
        Ok(())
    }
}
