//! 在同一条频道会话上计时。后台测量与决斗心跳使用相同的命令和有序应答。
use super::{Client, Frame, RESPONSE_TIMEOUT, pvp};
use anyhow::Result;
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

const INTERVAL: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(super) struct Heartbeats {
    // 回包没有序号。普通决斗心跳与测量心跳共用发送顺序，不能靠回复内容猜测来源。
    pending: VecDeque<(Instant, bool)>,
    last_sent: Option<Instant>,
    sample: Option<(Instant, Duration)>,
}

impl Heartbeats {
    /// 只有实际写入成功的心跳才占一个应答位置。原有决斗心跳同样可用于测量。
    pub(super) fn sent(&mut self, at: Instant, measurement: bool) {
        self.pending.push_back((at, measurement));
        self.last_sent = Some(at);
    }

    /// 测量最多保留一条未答请求。超时仍保留其位置，避免迟到帧冒充下一次样本。
    fn due(&self, now: Instant) -> bool {
        self.pending.is_empty()
            && self
                .last_sent
                .is_none_or(|t| now.duration_since(t) >= INTERVAL)
    }

    /// 消费完整的 120 应答。只截留测量发出的回复，原决斗请求的应答照常分发。
    pub(super) fn receive(&mut self, frame: &Frame, now: Instant) -> bool {
        if (frame.kind, frame.opcode) != (1, pvp::HEART_BEAT) {
            return false;
        }
        let Some((sent, measurement)) = self.pending.pop_front() else {
            return false;
        };
        let elapsed = now.duration_since(sent);
        // 当前频道在战斗中回成功，其他状态回状态码 19。两者都由频道分派后发出。
        // 只确认应用层往返，不把非战斗状态解释为决斗成功。
        self.sample = (matches!(frame.body.as_slice(), [1] | [0, 19])
            && elapsed < RESPONSE_TIMEOUT)
            .then_some((now, elapsed));
        measurement
    }

    /// 连接停滞时撤掉旧读数，未收到应答不显示零。
    fn value(&self, now: Instant) -> Option<Duration> {
        self.sample
            .filter(|(at, _)| now.duration_since(*at) < RESPONSE_TIMEOUT)
            .map(|(_, elapsed)| elapsed)
    }
}

impl Client {
    /// 无需等待应答，接收仍由普通轮询和同步命令共用的分帧入口处理。
    pub fn poll_heartbeat(&mut self) -> Result<()> {
        if self.heartbeats.due(Instant::now()) {
            let (opcode, body) = pvp::Command::HeartBeat.body()?;
            self.send_channel(opcode, &body, true)?;
        }
        Ok(())
    }

    /// 取最近一次有效的完整频道往返时间。
    pub fn channel_rtt(&self) -> Option<Duration> {
        self.heartbeats.value(Instant::now())
    }

    /// 仅等待心跳时缩短通道队列的睡眠，避免将普通的 20 毫秒轮询间隔计入往返。
    pub fn channel_poll_interval(&self, idle: Duration) -> Duration {
        if self
            .heartbeats
            .pending
            .front()
            .is_some_and(|(sent, _)| sent.elapsed() < RESPONSE_TIMEOUT)
        {
            idle.min(Duration::from_millis(1))
        } else {
            idle
        }
    }

    /// 入口目录使用另一套包头。先收完在它之前写入的心跳，不能让应答混入目录。
    pub(super) fn drain_heartbeats(&mut self) -> Result<()> {
        while !self.heartbeats.pending.is_empty() {
            self.wait(1, pvp::HEART_BEAT)?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "channel_rtt/channel_rtt_test.rs"]
mod tests;
