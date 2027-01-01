//! CreatureRuntime.tickCreature 用会话单调时钟结算在线时间。换宠或切换场景不沿用另一实例的消耗期。
use super::{command::state, *};
use crate::{Session, Shared, Stored, town_presence::notification};
use dnf_protocol::{Frame, creature::*, player::PlayerData};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(crate) struct Clock {
    last: Option<Instant>,
    active: Option<u32>,
    spending: bool,
}

impl Clock {
    /// 整段时间由上一刻所属场景决定。仅对同一只出战宠物记副本消耗。
    fn sample(&mut self, now: Instant, uid: Option<u32>, spending: bool) -> (Duration, bool) {
        let elapsed = self
            .last
            .replace(now)
            .map_or(Duration::ZERO, |old| now.saturating_duration_since(old));
        let spend = self.active == uid && self.spending;
        self.active = uid;
        self.spending = spending;
        (elapsed, spend)
    }
}

impl Store {
    /// 一次读取有效实例。满饱食度的休息宠物不写库，通知只在整数点数或生死变化时发出。
    fn advance_creatures(
        &self,
        row: &Stored,
        actor: u16,
        data: &PlayerData,
        elapsed: Duration,
        spend: bool,
        dungeon: bool,
    ) -> Result<Vec<Frame>> {
        let id = row.id;
        let active = data.active_creature_uid();
        let rules = &self.creature_growth;
        let max = f64::from(rules.maximum_fill);
        let tx = self.database.unchecked_transaction()?;
        let mut frames = Vec::new();
        let mut changed_life = false;
        let rows=tx.prepare_cached("SELECT c.creature_uid,c.stomach,c.no_charge,i.space
            FROM character_items i JOIN character_creatures c ON i.creature_uid=c.creature_uid
            AND i.character_id=c.character_id AND i.item_id=c.item_key
            WHERE i.character_id=?1 AND ((i.space=7 AND i.slot BETWEEN 0 AND 139) OR (i.space=3 AND i.slot=19))
            AND (i.expires_at=0 OR i.expires_at>UNIX_TIMESTAMP())")?
            .query_map([id],|r|Ok((r.get::<_,u32>(0)?,r.get::<_,f64>(1)?,r.get::<_,bool>(2)?,r.get::<_,u8>(3)?)))?
            .collect::<crate::db::Result<Vec<_>>>()?;
        for (uid, before, free, space) in rows {
            let equipped = space == 3 && Some(uid) == active;
            let delta = if equipped && spend {
                -elapsed.as_secs_f64() / f64::from(rules.spend_seconds)
            } else {
                elapsed.as_secs_f64() / f64::from(rules.charge_seconds)
            };
            let mut after = if free {
                max
            } else {
                (before + delta).clamp(0., max)
            };
            if equipped && !dungeon && after < 1. {
                after = 1.
            }
            if after != before {
                ensure!(tx.execute("UPDATE character_creatures SET stomach=?1 WHERE character_id=?2 AND creature_uid=?3 AND stomach=?4",params![after,id,uid,before])?==1,"creature stomach changed");
            }
            let Some(saved) = data.creatures.get(&uid) else {
                continue;
            };
            if saved.stomach != after as u8 {
                frames.push(state(uid, after as u8))
            }
            if equipped && saved.alive() != (after >= 1. || free) {
                changed_life = true;
                let op = if after >= 1. || free {
                    CREATURE_REVIVAL
                } else {
                    CREATURE_DIE
                };
                frames.push(notification(op, actor.to_le_bytes().to_vec()));
            }
        }
        if changed_life {
            frames.extend(self.worn_frames(&tx, row, actor)?)
        }
        tx.commit()?;
        Ok(frames)
    }
}

impl Session {
    /// 本机库存变化后把新 UID 补进 105。仅检查发生变化的宠物槽，普通物品发放不额外访问数据库。
    pub(crate) fn sync_new_creatures(
        &mut self,
        store: &mut Store,
        before: &mut Vec<Frame>,
        after: &[Frame],
    ) -> Result<()> {
        let (Some(data), Some(row)) = (&self.loading_data, &self.selected) else {
            return Ok(());
        };
        if before
            .iter()
            .chain(after)
            .any(|f| f.opcode == CREATURE_ITEM_LIST)
        {
            return Ok(());
        }
        for frame in before.iter().chain(after) {
            if frame.opcode != dnf_protocol::inventory::UPDATE_ITEM_LIST
                || frame.body.first() != Some(&7)
            {
                continue;
            }
            let list = dnf_protocol::inventory::ItemList::parse(&frame.body, false)?;
            if list.items.iter().any(|i| {
                i.slot < 140
                    && !data.creatures.contains_key(&i.additional)
                    && store
                        .equipment
                        .0
                        .get(&i.id)
                        .and_then(|e| e.parameters.as_ref())
                        .and_then(|p| p.sub_type)
                        == Some(0)
            }) {
                let list = store.creature_list(&store.database, row.id)?;
                self.install_updates(store, std::slice::from_ref(&list))?;
                before.insert(0, list);
                break;
            }
        }
        Ok(())
    }

    /// 空闲连接与命令入口共用一秒心跳。未持有宠物的角色不抢占频道锁。
    pub(crate) fn tick_creatures(&mut self, shared: &Shared, force: bool) -> Result<()> {
        let now = Instant::now();
        let Some(data) = &self.loading_data else {
            return Ok(());
        };
        if data.creatures.is_empty() {
            self.creature_clock = Clock::default();
            return Ok(());
        }
        if !force
            && self
                .creature_clock
                .last
                .is_some_and(|t| now.duration_since(t) < Duration::from_secs(1))
        {
            return Ok(());
        }
        let mut store = shared.actor_store(self.channel, self.actor_id)?;
        store.parties.sync_progress(self);
        let (Some(data), Some(row)) = (&self.loading_data, &self.selected) else {
            return Ok(());
        };
        let active = data.active_creature_uid();
        let dungeon = self.dungeon.is_some()
            || matches!(
                store.parties.run(self.actor_id),
                Some(crate::party::Run::Dungeon { .. })
            );
        let (elapsed, spend) = self.creature_clock.sample(now, active, dungeon);
        let max = store.creature_growth.maximum_fill;
        if !spend && data.creatures.values().all(|r| r.stomach == max) {
            return Ok(());
        }
        let frames = store.advance_creatures(row, self.actor_id, data, elapsed, spend, dungeon)?;
        self.install_updates(&mut store, &frames)?;
        if let Some(q) = &self.outbox {
            for frame in frames {
                ensure!(q.queue(&frame), "creature queue full")
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "clock_test.rs"]
mod tests;
