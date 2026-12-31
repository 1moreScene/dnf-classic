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
#[allow(non_snake_case)]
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
    pub(crate) fn setParameter(
        &mut self,
        interval: i32,
        limit: i32,
        reset_from_check: bool,
        immediate: bool,
    ) {
        self.setEventTerm(interval);
        self.setEventMaxCount(limit);
        self.setRelaxedCheck(reset_from_check);
        self.setEventOnStart(immediate);
    }

    /// A37 B2FA49 改变下一次计划点的间隔，保留前次触发时刻。
    fn setEventTerm(&mut self, interval: i32) {
        self.interval = interval;
    }

    /// A38 B2FA57 即时触发只影响下次建立基准，不能改变正在等待的周期。
    fn setEventOnStart(&mut self, immediate: bool) {
        self.immediate = immediate;
    }

    /// A40 B2FA54 改变迟到后的基准选择，不调整上次触发点。
    fn setRelaxedCheck(&mut self, relaxed: bool) {
        self.reset_from_check = relaxed;
    }

    /// A44 B2FADE 读取下一次检查使用的间隔，零间隔保留原值。
    fn getEventTerm(&self) -> i32 {
        self.interval
    }

    /// A46 B2FAE7 为真时使用检查时刻，为假时仍使用原计划点。
    fn isRelaxedCheck(&self) -> bool {
        self.reset_from_check
    }

    /// B2FA60 清启动位与已触发次数，保留原间隔、上限和两个计时标志。
    pub(crate) fn reset(&mut self) {
        self.previous = None;
        self.count = 0;
    }
    /// B2FA70 按立即标志决定首个期限，起点允许使用对象自身冻结的时钟。
    pub(crate) fn resetInstant(&mut self, now: i32) {
        self.previous = Some(if self.immediate {
            now.wrapping_sub(self.getEventTerm())
        } else {
            now
        });
        self.count = 0;
    }
    /// A50 B2FAA3 已建立计时基准。零次上限也会在第一次检查时建立基准。
    fn isEnable(&self) -> bool {
        self.previous.is_some()
    }

    /// A47 B2FAD1 次数达到上限时结束，负一始终允许下一轮。
    pub(crate) fn isEnd(&self) -> bool {
        self.getEventMaxCount() != -1 && self.count >= self.getEventMaxCount()
    }

    /// A49 B2FAE0 只计算计划时刻，不启动计时器，也不改写尚未消费的迟帧。
    fn getNextEventTime(&self) -> Option<i32> {
        self.getLastEventTime().map(|last| last.wrapping_add(self.getEventTerm()))
    }

    /// B2FAA0 不补跑遗漏的全部周期；从实际检查或原计划时刻前进，由 +8 标志决定。
    pub(crate) fn isOnEvent(&mut self, now: i32) -> bool {
        if !self.isEnable() {
            self.resetInstant(now);
        }
        if self.isEnd() {
            return false;
        }
        let due = self.getNextEventTime().expect("timer started above");
        if now < due {
            return false;
        }
        self.previous = Some(if self.isRelaxedCheck() { now } else { due });
        self.count = self.count.wrapping_add(1);
        true
    }
    /// 原 +10 的触发数由各 caller 判断末轮，不另替 caller 推导结束时机。
    pub(crate) fn count(&self) -> i32 {
        self.count
    }
    /// 73B961 从 +C 取最后一次触发的时间。使用计划周期的计时器不会被迟到帧推迟。
    pub(crate) fn getLastEventTime(&self) -> Option<i32> {
        self.previous
    }
    /// A39 B2FA4E、70EF3E 仅更新 +4 次数上限，保持间隔、先前的发射时刻与计数。
    pub(crate) fn setEventMaxCount(&mut self, limit: i32) {
        self.limit = limit;
    }

    /// 原 +4 的次数上限保留 -1 无限语义，供动作末轮判断。
    pub(crate) fn getEventMaxCount(&self) -> i32 {
        self.limit
    }
}

#[cfg(test)]
#[path = "interval_timer_test.rs"]
mod tests;
