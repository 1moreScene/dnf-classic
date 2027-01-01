//! ServerSession.tickMentor 的两个独立时钟。师父连接按最新存档补发余额，不重放贡献增量。
use crate::{
    Frame, Session, Shared, Store, avatar, stamina,
    town_presence::{Outbox, notification},
};
use anyhow::{Context, Result};
use dnf_protocol::{inventory::Item, town};
use std::time::{Duration, Instant};

const INTERVAL: Duration = Duration::from_secs(600);

pub(crate) struct Clock {
    pulse: Instant,
    settlement: Instant,
    refresh: bool,
}

/// 对应 600000 + Random.Next(300) * 1000 毫秒；每次结算重抽，避免全频道同秒写库。
fn settlement_after(now: Instant) -> Instant {
    now + INTERVAL + Duration::from_secs(rand::random_range(0..300))
}

impl Default for Clock {
    /// 选角时重新计时，旧角色的挂起资产通知不能进入新席位。
    fn default() -> Self {
        let now = Instant::now();
        Self {
            pulse: now + INTERVAL,
            settlement: settlement_after(now),
            refresh: false,
        }
    }
}

impl Clock {
    /// 每次到期只推进一次，长时间暂停不倒推或补领不确定的共同在线时长。
    pub(super) fn due(&mut self, now: Instant) -> (bool, bool) {
        let settle = now >= self.settlement;
        let pulse = now >= self.pulse;
        if settle {
            self.settlement = settlement_after(now);
        }
        if pulse {
            self.pulse = now + INTERVAL;
        }
        (settle, pulse)
    }
}

impl Store {
    /// 同时到期先结算再推进亲密度。师父的余额无论跨多少频道都按本人命令顺序从一致快照读取。
    pub(super) fn mentor_updates(
        &self,
        id: i64,
        settle: bool,
        pulse: bool,
        refresh: bool,
    ) -> Result<Vec<Frame>> {
        if settle || pulse {
            let registry = self.mentors()?;
            if settle {
                registry.settle(self, id)?;
            }
            if pulse {
                self.pulse_mentor(id)?;
            }
        }
        if !refresh {
            return Ok(Vec::new());
        }
        let tx = self.database.unchecked_transaction()?;
        let balance = tx.query_row(
            "SELECT gold FROM character_progress WHERE character_id=?1",
            [id],
            |r| r.get(0),
        )?;
        let fatigue = stamina::fatigue(&tx, id)?;
        tx.commit()?;
        Ok(vec![
            avatar::changed(
                0,
                vec![Item {
                    additional: balance,
                    ..Default::default()
                }],
            )?,
            notification(town::FATIGUE, fatigue.body()),
        ])
    }
}

impl Session {
    /// 在本人连接合并资产，绕开跨频道互锁；加载校验冻结期间暂缓物品通知，解冻后读最终值。
    pub(crate) fn tick_mentor(&mut self, shared: &Shared, out: &Outbox) -> Result<()> {
        self.mentor_clock.refresh |= out.take_mentor_reward();
        let (settle, pulse) = self.mentor_clock.due(Instant::now());
        if !settle && !pulse && !self.mentor_clock.refresh {
            return Ok(());
        }
        let id = self.selected.as_ref().context("师徒时钟缺少选角")?.id;
        let mut store = shared.actor_store(self.channel, self.actor_id)?;
        store.parties.sync_progress(self);
        let refresh = self.mentor_clock.refresh && !self.loading_frozen(&store);
        if !settle && !pulse && !refresh {
            return Ok(());
        }
        let frames;
        let worker = store.detached();
        (store, _, frames) = self.outside(
            shared,
            store,
            &[self.actor_id],
            worker,
            "mentor",
            |_, db| db.mentor_updates(id, settle, pulse, refresh),
        )?;
        if refresh {
            store.parties.apply_patches(self.actor_id)?;
            store.parties.sync_progress(self);
            self.install_updates(&mut store, &frames)?;
            for frame in frames {
                out.queue(&frame);
            }
            self.mentor_clock.refresh = false;
        }
        Ok(())
    }
}

/// 两个时钟同时到期只执行一轮；每轮重新取结算窗口，脉搏始终按 600 秒。
#[test]
fn mentor_tick_boundaries() {
    let now = Instant::now();
    let mut clock = Clock::default();
    for _ in 0..100 {
        let delay = settlement_after(now).duration_since(now);
        assert!((600..900).contains(&delay.as_secs()));
        assert_eq!(delay.subsec_nanos(), 0);
    }
    clock.pulse = now + INTERVAL;
    clock.settlement = now + Duration::from_secs(899);
    assert_eq!(clock.due(now + Duration::from_secs(599)), (false, false));
    assert_eq!(clock.due(now + INTERVAL), (false, true));
    assert_eq!(clock.due(now + Duration::from_secs(899)), (true, false));
    let resume = now + Duration::from_secs(3600);
    assert_eq!(clock.due(resume), (true, true));
    assert_eq!(clock.due(resume), (false, false));
    assert_eq!(clock.pulse, resume + INTERVAL);
}
