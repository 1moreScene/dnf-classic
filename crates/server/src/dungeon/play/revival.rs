//! RevivalHandler 与 DungeonSessionState.RevivalAllowed。共享限制和个人限制按整次挑战计。
use super::*;
use crate::db::{OptionalExtension, params};
use std::time::Duration;

impl Combat {
    /// 药水事务提交后保存本局唯一一次祝福，同一截止时刻交给使用者的连接处理。
    pub(crate) fn schedule_holy_blessing(
        &mut self,
        actor: u16,
        until: Instant,
        outbox: Option<&crate::town_presence::Outbox>,
    ) {
        self.holy_blessings.insert(actor, until);
        if let Some(outbox) = outbox {
            outbox.schedule_revival_timeout(until);
        }
    }

    /// 旧局的到期事件、已消费的药效和新一轮用药都不能误发 241。
    pub(crate) fn expire_holy_blessing(&mut self, actor: u16, until: Instant) -> Option<Frame> {
        if self.holy_blessings.get(&actor) != Some(&until) {
            return None;
        }
        self.holy_blessings.remove(&actor);
        Some(notification(REVIVAL_CHARAC_TIMEOUT, vec![]))
    }

    /// 42B4FA 对 0 和 2 分别执行死亡和自动复活。按同一房间顺序提交，期间不能插入命令 44。
    pub(super) fn resolve_death(
        &mut self,
        entry: &DungeonEntry,
        seats: [Option<u16>; 4],
        actor: u16,
        now: Instant,
        frames: &mut Vec<Frame>,
    ) -> Option<Instant> {
        let [lo, hi] = actor.to_le_bytes();
        frames.push(notification(CHANGE_CHARAC_LIVE, vec![lo, hi, 0]));
        if self.use_blessing(actor, now) {
            frames.push(notification(CHANGE_CHARAC_LIVE, vec![lo, hi, 2]));
        }
        self.death_settlement(entry, seats, now)
    }

    /// 只在本次死亡消费有效药效，普通地下城和战场分别发送原有的生命通知。
    pub(crate) fn use_blessing(&mut self, actor: u16, now: Instant) -> bool {
        if self.holy_blessings.remove(&actor).is_some_and(|end| now < end) {
            self.restore_life(actor);
            return true;
        }
        false
    }

    /// RevivalHandler 和 PartyRun.leavePartyRun 在最后一名活人死亡或离场时启动同一倒计时。
    /// 已开始的倒计时不能因死者退出而延长。塔仍由 TowerSettlementHandler 处理成绩和奖励。
    pub(crate) fn death_settlement(
        &mut self,
        entry: &DungeonEntry,
        seats: [Option<u16>; 4],
        now: Instant,
    ) -> Option<Instant> {
        if self.cleared()
            || seats.iter().all(Option::is_none)
            || seats
                .iter()
                .flatten()
                .any(|actor| !self.dead.contains(actor))
        {
            return None;
        }
        let at = *self.revival_deadline.get_or_insert_with(|| {
            now + Duration::from_millis(entry.script().revival_timeout_ms())
        });
        if entry.tower_floor().is_some() {
            self.tower_deadline(entry, seats, now)
        } else {
            Some(at)
        }
    }

    /// 86A638 保护失败与两塔均没有复活币入口。其余上限按整次挑战统计。
    pub(super) fn allowed(&self, entry: &DungeonEntry, actor: u16) -> bool {
        let pending = self.hell.as_ref().is_some_and(|p| !p.cleared);
        !self.cold_heart_destroyed && self.coins_allowed(entry.script(), pending, actor)
    }

    /// 个人上限按付款者累计，活动公共次数按本场累计。
    pub(crate) fn coins_allowed(
        &self, script: &dnf_pvf::town::dungeon::DungeonScript, pending: bool, actor: u16,
    ) -> bool {
        let paid = self.coins_by_actor.get(&actor).copied().unwrap_or_default();
        script.remaining_coins(pending, self.revivals, paid) != Some(0)
    }

    /// 44 和倒计时购买使用相同的目标生死、通关和全灭期限，过期的最后一毫秒不再收款。
    pub(super) fn revivable(&self, target: u16, now: Instant) -> bool {
        !self.cleared()
            && self.dead.contains(&target)
            && self.revival_deadline.is_none_or(|deadline| now < deadline)
    }

    /// 只在付款成功后解除死亡，个人次数归付款者。
    pub(crate) fn revive(&mut self, actor: u16, target: u16) {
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
    /// PermanentItemHandlers 与 4C7448 在副本内仍允许存活者补充余额，按塔内 STK 限制筛选。
    pub(crate) fn can_use_revival_item(&self, store: &crate::Store, item_id: u32) -> bool {
        self.ready_room(store).is_some_and(|(entry, combat)| {
            combat.can_use_item(self.actor_id)
                && dnf_pvf::equipment::meets_tower_item_limit(
                    item_id,
                    entry.script().tower_consumables_only(),
                )
        })
    }

    /// CashShopHandlers 仅在购买者本人阵亡时开放倒计时单枚购买，空余额在商城事务内核对。
    pub(crate) fn can_buy_revival_coin(&self, store: &crate::Store) -> bool {
        let actor = self.actor_id;
        if let Some(allowed) = store.parties.war_coin_offer(actor, Instant::now()) {
            return allowed;
        }
        self.ready_room(store).is_some_and(|(entry, combat)| {
            combat.revivable(actor, Instant::now()) && combat.allowed(entry, actor)
        })
    }

    /// 437F7D 不读角色号，只向使用者发通知。已复活、换局或重用后的旧期限不能移除新效果。
    pub(crate) fn tick_revival_timeout(
        &mut self,
        shared: &crate::Shared,
        until: Instant,
    ) -> Result<()> {
        let actor = self.actor_id;
        let mut store = shared.actor_store(self.channel, actor)?;
        let Some(outbox) = &self.outbox else {
            return Ok(());
        };
        let frame = if store.parties.war_room(actor).is_some() {
            store.parties.expire_war_blessing(actor, until)
        } else {
            let state = if let Some(party) = store.parties.find(actor) {
                store.parties.battle(party).map(|(_, combat)| combat)
            } else {
                self.dungeon.as_mut().map(|run| &mut run.combat)
            };
            state.and_then(|state| state.expire_holy_blessing(actor, until))
        };
        if let Some(frame) = frame {
            ensure!(outbox.queue(&frame), "revival timeout queue full");
        }
        Ok(())
    }
}

/// 余额条件与扣款在一条语句内完成，返回原背包货币槽更新。
pub(crate) fn consume(db: &crate::db::Connection, account: i64, id: i64) -> Result<Option<Frame>> {
    let tx = db.unchecked_transaction()?;
    let balance = tx
        .update_value(
            "UPDATE character_progress SET revival_coins=revival_coins-1
         WHERE character_id=?1 AND revival_coins>0
         AND EXISTS(SELECT 1 FROM characters WHERE character_id=?1 AND account_id=?2)",
            params![id, account],
            "SELECT revival_coins FROM character_progress WHERE character_id=?1",
            id,
            |r| r.get::<_, u32>(0),
        )
        .optional()?
        .map(|n| crate::cash_shop::currency(1, n))
        .transpose()?;
    tx.commit()?;
    Ok(balance)
}
