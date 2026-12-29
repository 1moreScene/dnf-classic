//! B2FA40、B2FA60、B2FA70、B2FAA0 的公共周期计时器，每次检查最多触发一次。

#[derive(Clone, Debug)]
pub(crate) struct IntervalTimer {
    interval: i32,
    limit: i32,
    reset_from_check: bool,
    immediate: bool,
    previous: Option<i32>,
    count: i32,
}
impl IntervalTimer {
    /// B2FA40 只保存四个原声明参数；首次检查或显式开始才建立起点。
    pub(crate) fn new(interval: i32, limit: i32, reset_from_check: bool, immediate: bool) -> Self {
        Self {
            interval,
            limit,
            reset_from_check,
            immediate,
            previous: None,
            count: 0,
        }
    }
    /// B2FA40 更新已构造的实例时不改 +A 的启动标记、+C 的上次时刻和 +10 的次数。
    pub(crate) fn configure(
        &mut self,
        interval: i32,
        limit: i32,
        reset_from_check: bool,
        immediate: bool,
    ) {
        self.interval = interval;
        self.limit = limit;
        self.reset_from_check = reset_from_check;
        self.immediate = immediate;
    }

    /// B2FA60 清启动位与已触发次数，保留原间隔、上限和两个计时标志。
    pub(crate) fn reset(&mut self) {
        self.previous = None;
        self.count = 0;
    }
    /// B2FA70 按立即标志决定首个期限，起点允许使用对象自身冻结的时钟。
    pub(crate) fn start(&mut self, now: i32) {
        self.previous = Some(if self.immediate {
            now.wrapping_sub(self.interval)
        } else {
            now
        });
        self.count = 0;
    }
    /// B2FAA0 不补跑遗漏的全部周期；从实际检查或原计划时刻前进，由 +8 标志决定。
    pub(crate) fn check(&mut self, now: i32) -> bool {
        if self.previous.is_none() {
            self.start(now);
        }
        if self.limit != -1 && self.count >= self.limit {
            return false;
        }
        let due = self.previous.unwrap().wrapping_add(self.interval);
        if now < due {
            return false;
        }
        self.previous = Some(if self.reset_from_check { now } else { due });
        self.count = self.count.wrapping_add(1);
        true
    }
    /// 原 +10 的触发数由各 caller 判断末轮，不另替 caller 推导结束时机。
    pub(crate) fn count(&self) -> i32 {
        self.count
    }
    /// 73B961 从 +C 取最后一次触发的时间。使用计划周期的计时器不会被迟到帧推迟。
    pub(crate) fn previous(&self) -> Option<i32> {
        self.previous
    }
    /// 70EF3E 仅更新 +4 次数上限，保持间隔、先前的发射时刻与计数。
    pub(crate) fn set_limit(&mut self, limit: i32) {
        self.limit = limit;
    }

    /// 原 +4 的次数上限保留 -1 无限语义，供动作末轮判断。
    pub(crate) fn limit(&self) -> i32 {
        self.limit
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 四种计时标志、显式开始与首检开始均逐次对照完整原函数输出。
    #[test]
    fn noirpera_fighter_interval_timer_original() -> anyhow::Result<()> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/pvf-script/evidence/interval-timer.json");
        let evidence: serde_json::Value = serde_json::from_slice(&std::fs::read(path)?)?;
        for row in evidence["rows"].as_array().unwrap() {
            let mut timer = IntervalTimer::new(
                row["interval"].as_i64().unwrap() as i32,
                row["limit"].as_i64().unwrap() as i32,
                row["reset_from_check"].as_bool().unwrap(),
                row["immediate"].as_bool().unwrap(),
            );
            timer.reset();
            if row["explicit"].as_bool().unwrap() {
                timer.start(0);
            }
            for sample in row["samples"].as_array().unwrap() {
                assert_eq!(
                    timer.check(sample["now"].as_i64().unwrap() as i32),
                    sample["trigger"].as_bool().unwrap(),
                    "{row}"
                );
                assert_eq!(
                    timer.count(),
                    sample["count"].as_i64().unwrap() as i32,
                    "{row}"
                );
            }
            assert_eq!(timer.limit(), row["limit"].as_i64().unwrap() as i32);
        }
        Ok(())
    }
}
