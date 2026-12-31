//! 60 的 CNTimer。调用者传入所属对象的当前时钟，期限、使能与挂起不相互覆盖。

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct CNTimer {
    enabled: bool,
    started: bool,
    deadline: i32,
    time: Time,
}

/// 运行时保存相对时钟的偏移，挂起时只需要保存经过量。
#[derive(Clone, Copy, Debug)]
enum Time {
    Running(i32),
    Suspended(i32),
}

impl Default for Time {
    /// 未启动时偏移不参与读取，首次启动由 4106C0 写入。
    fn default() -> Self {
        Self::Running(0)
    }
}

#[allow(non_snake_case)]
impl CNTimer {
    /// A26 BC3BF0 只接受已使能且未启动的实例。第二参是初始经过量。
    pub(crate) fn Start(&mut self, deadline: i32, elapsed: i32, now: i32) {
        if self.IsEnable() && !self.IsStart() {
            self.started = true;
            self.deadline = deadline;
            self.time = if self.IsSuspend() {
                Time::Suspended(elapsed)
            } else {
                Time::Running(elapsed.wrapping_sub(now))
            };
        }
    }

    /// A27 BC3C70 清启动和挂起位。原期限和使能在下一次 Start 前保留。
    pub(crate) fn Reset(&mut self) {
        self.started = false;
        self.time = Time::default();
    }

    /// A28 BC3B60 使能和启动是独立条件。
    pub(crate) fn IsEnable(&self) -> bool {
        self.enabled
    }

    /// A29 BC3CB0 仅修改使能，关闭期间不自动暂停。
    pub(crate) fn SetEnable(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// A30 BC3B70 禁用期间也能观察到之前的启动位。
    pub(crate) fn IsStart(&self) -> bool {
        self.started
    }

    /// A31 4467F0 使用有符号比较。到期不清状态，不自动重启。
    pub(crate) fn IsTime(&self, now: i32) -> bool {
        self.Get(now) >= self.deadline
    }

    /// A32 BC3DC0 重复挂起不能覆盖先前保存的经过量。
    pub(crate) fn Suspend(&mut self, now: i32) {
        if !self.IsSuspend() {
            self.time = Time::Suspended(self.Get(now));
        }
    }

    /// BC3E40 仅对挂起实例恢复，用当前时钟反求偏移。
    pub(crate) fn resume(&mut self, now: i32) {
        if let Time::Suspended(elapsed) = self.time {
            self.time = Time::Running(elapsed.wrapping_sub(now));
        }
    }

    /// A33 BC3B80 未启动也允许挂起，起始量由随后 Start 提供。
    pub(crate) fn IsSuspend(&self) -> bool {
        matches!(self.time, Time::Suspended(_))
    }

    /// A34 BC3B90 未使能或未启动返回零，运行时按有符号毫秒回绕。
    pub(crate) fn Get(&self, now: i32) -> i32 {
        if !self.IsEnable() || !self.IsStart() {
            return 0;
        }
        match self.time {
            Time::Running(offset) => now.wrapping_add(offset),
            Time::Suspended(elapsed) => elapsed,
        }
    }
}

#[cfg(test)]
#[path = "timer_test.rs"]
mod members_test;
