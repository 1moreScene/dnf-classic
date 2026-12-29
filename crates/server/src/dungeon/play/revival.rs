//! RevivalHandler 与 DungeonSessionState.RevivalAllowed。共享限制和个人限制按整次挑战计。
use super::*;
use dnf_pvf::town::dungeon::Parameter;
use crate::db::OptionalExtension;

impl Combat {
    /// 旧局的到期事件、已消费的药效和新一轮用药都不能误发 241。
    pub(super) fn expire_holy_blessing(&mut self, actor: u16, until: Instant) -> Option<Frame> {
        if self.holy_blessings.get(&actor) != Some(&until) {
            return None;
        }
        self.holy_blessings.remove(&actor);
        Some(notification(REVIVAL_CHARAC_TIMEOUT, vec![]))
    }

    /// 42B4FA 对 0 和 2 分别执行死亡和自动复活。按同一房间顺序提交，期间不能插入命令 44。
    pub(super) fn resolve_death(
        &mut self, entry: &DungeonEntry, seats: [Option<u16>; 4], actor: u16,
        now: Instant, frames: &mut Vec<Frame>,
    ) {
        let [lo, hi] = actor.to_le_bytes();
        frames.push(notification(CHANGE_CHARAC_LIVE, vec![lo, hi, 0]));
        if self.holy_blessings.remove(&actor).is_some_and(|end| now < end) {
            self.restore_life(actor);
            frames.push(notification(CHANGE_CHARAC_LIVE, vec![lo, hi, 2]));
        } else {
            self.death_timeout(entry, seats);
        }
    }

    /// 仍有活跃队员时不启动团灭倒计时。
    pub(super) fn death_timeout(&mut self, entry: &DungeonEntry, seats: [Option<u16>; 4]) {
        let tower = entry.script().parameters.iter().any(|(tag, value)| {
            tag == "[dungeon type]" && matches!(value,Parameter::Text(t) if t=="tower of death")
        });
        self.revival_deadline = seats
            .into_iter()
            .flatten()
            .all(|a| self.dead.contains(&a))
            .then(|| {
                Instant::now() + std::time::Duration::from_millis(if tower { 5000 } else { 10000 })
            });
    }

    /// DungeonAdmissionAndMonsters 取最后一个同名标签，负数或未指定时不限次数。
    pub(super) fn allowed(&self, entry: &DungeonEntry, actor: u16) -> bool {
        let below = |key: &str, used: u32| {
            entry
                .script()
                .parameters
                .iter()
                .rev()
                .find_map(|(tag, value)| match value {
                    Parameter::Integer(limit) if tag == key => Some(*limit),
                    _ => None,
                })
                .is_none_or(|n| n < 0 || used < n as u32)
        };
        below("[coin limit]", self.revivals)
            && (self.hell.as_ref().is_none_or(|p| p.cleared)
                || below("[hell coin limit]", self.revivals))
            && below(
                "[character coin limit]",
                self.coins_by_actor.get(&actor).copied().unwrap_or_default(),
            )
    }

    /// 只在付款成功后解除死亡，个人次数归付款者。
    pub(super) fn revive(&mut self, actor: u16, target: u16) {
        self.restore_life(target);
        self.revivals = self.revivals.saturating_add(1);
        let n = self.coins_by_actor.entry(actor).or_default();
        *n = n.saturating_add(1);
    }

    /// 复活币、神圣祝福药水和 GM 复活共用死亡记录与团灭倒计时清理。
    pub(super) fn restore_life(&mut self, target: u16) {
        self.dead.remove(&target);
        self.revival_deadline = None;
    }
}

impl Session {
    /// 437F7D 不读角色号，只向使用者发通知。已复活、换局或重用后的旧期限不能移除新效果。
    pub(crate) fn tick_revival_timeout(&mut self, shared: &crate::Shared, until: Instant) -> Result<()> {
        let actor = self.actor_id;
        let mut store = shared.actor_store(self.channel, actor)?;
        let state = if let Some(party) = store.parties.find(actor) {
            store.parties.battle(party).map(|(_, combat)| combat)
        } else {
            self.dungeon.as_mut().map(|run| &mut run.combat)
        };
        if let Some(state) = state
            && let Some(outbox) = &self.outbox
            && let Some(frame) = state.expire_holy_blessing(actor, until)
        {
            ensure!(outbox.queue(&frame), "revival timeout queue full");
        }
        Ok(())
    }
}

/// 余额条件与扣款在一条语句内完成，返回原背包货币槽更新。
pub(super) fn consume(db: &crate::db::Connection, id: i64) -> Result<Option<Frame>> {
    let tx=db.unchecked_transaction()?;
    let balance=tx.update_value("UPDATE character_progress SET revival_coins=revival_coins-1 WHERE character_id=?1 AND revival_coins>0",[id],"SELECT revival_coins FROM character_progress WHERE character_id=?1", id, |r|r.get::<_,u32>(0)).optional()?;
    tx.commit()?;
    balance
        .map(|n| crate::cash_shop::currency(1, n))
        .transpose()
}
