//! RevivalHandler 与 DungeonSessionState.RevivalAllowed。共享限制和个人限制按整次挑战计。
use super::*;
use dnf_pvf::town::dungeon::Parameter;
use crate::db::OptionalExtension;

impl Combat {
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

    /// 复活币和 GM 复活共用死亡记录与团灭倒计时清理。
    pub(super) fn restore_life(&mut self, target: u16) {
        self.dead.remove(&target);
        self.revival_deadline = None;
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
