//! 项目开发频道的资源上限。并发配额随作用域释放，频率记录在断线后保留。
use std::{
    collections::{BTreeMap, VecDeque},
    net::IpAddr,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

// 运维预算见 docs/resources/account.md，非 Citris 协议常量。
pub(super) const CONNECTIONS: usize = 100;
const PER_IP: usize = 16;
const PENDING: usize = 32;
const PENDING_IP: usize = 8;
const WINDOW: Duration = Duration::from_secs(60);
const ALL_REQUESTS: usize = 100;
const IP_REQUESTS: usize = 20;
const NAME_REQUESTS: usize = 8;

#[derive(Default)]
pub struct Admission {
    connections: BTreeMap<IpAddr, usize>,
    pending: BTreeMap<IpAddr, usize>,
    attempts: VecDeque<(Instant, IpAddr, Option<String>)>,
    hashing: usize,
}
pub type Limits = Arc<Mutex<Admission>>;
pub struct Permit {
    limits: Limits,
    ip: IpAddr,
    pending: bool,
}
pub struct HashPermit(Limits);

/// 在线程创建、TLS 和角色资源分配前同时保留连接与待认证名额。
pub fn acquire(limits: &Limits, ip: IpAddr) -> Option<Permit> {
    let ip = ip.to_canonical();
    let mut state = limits.lock().ok()?;
    for (counts, total, single) in [
        (&state.connections, CONNECTIONS, PER_IP),
        (&state.pending, PENDING, PENDING_IP),
    ] {
        if counts.values().sum::<usize>() >= total
            || counts.get(&ip).copied().unwrap_or_default() >= single
        {
            return None;
        }
    }
    *state.connections.entry(ip).or_default() += 1;
    *state.pending.entry(ip).or_default() += 1;
    Some(Permit {
        limits: limits.clone(),
        ip,
        pending: true,
    })
}

/// 释放最后一个名额时删除地址，不能无限保留来源。
fn release(counts: &mut BTreeMap<IpAddr, usize>, ip: IpAddr) {
    if let Some(count) = counts.get_mut(&ip) {
        *count -= 1;
        if *count == 0 {
            counts.remove(&ip);
        }
    }
}
impl Permit {
    /// 登录后只占在线名额。
    pub fn authenticated(&mut self) {
        if self.pending
            && let Ok(mut state) = self.limits.lock()
        {
            release(&mut state.pending, self.ip);
            self.pending = false;
        }
    }
}
impl Drop for Permit {
    /// 包括线程创建失败、握手失败和提前断开。
    fn drop(&mut self) {
        self.authenticated();
        if let Ok(mut state) = self.limits.lock() {
            release(&mut state.connections, self.ip);
        }
    }
}
impl Drop for HashPermit {
    /// 不论数据库或哈希处理结果如何都归还计算配额。
    fn drop(&mut self) {
        if let Ok(mut state) = self.0.lock() {
            state.hashing -= 1;
        }
    }
}

/// 注册和登录共用滑动窗口，未知账号与已有账号采用相同规则，锁不跨越口令派生。
pub fn attempt(limits: &Limits, ip: IpAddr, name: Option<&str>) -> Option<HashPermit> {
    let ip = ip.to_canonical();
    let mut state = limits.lock().ok()?;
    let now = Instant::now();
    while state
        .attempts
        .front()
        .is_some_and(|a| now.duration_since(a.0) >= WINDOW)
    {
        state.attempts.pop_front();
    }
    let recent = &state.attempts;
    if recent.len() >= ALL_REQUESTS
        || recent.iter().filter(|a| a.1 == ip).count() >= IP_REQUESTS
        || name.is_some()
            && recent.iter().filter(|a| a.2.as_deref() == name).count() >= NAME_REQUESTS
    {
        return None;
    }
    state.attempts.push_back((now, ip, name.map(str::to_owned)));
    let workers = std::thread::available_parallelism()
        .map_or(2, usize::from)
        .clamp(2, PENDING_IP);
    if state.hashing >= workers {
        return None;
    }
    state.hashing += 1;
    Some(HashPermit(limits.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 用不同地址检查账号窗口，模拟记录到期，避免依赖实际休眠。
    #[test]
    fn name_window_expires() {
        let limits = Limits::default();
        for n in 0..NAME_REQUESTS {
            let ip = IpAddr::from([127, 0, 0, n as u8]);
            assert!(attempt(&limits, ip, Some("one")).is_some());
        }
        let ip = IpAddr::from([127, 0, 1, 1]);
        assert!(attempt(&limits, ip, Some("one")).is_none());
        assert!(attempt(&limits, ip, Some("two")).is_some());
        limits.lock().unwrap().attempts.front_mut().unwrap().0 -= WINDOW;
        assert!(attempt(&limits, ip, Some("one")).is_some());
    }

    /// 待认证与已认证分别计数，名额回收不能依赖正常注销。
    #[test]
    fn global_quotas_release() {
        let limits = Limits::default();
        let mut active = Vec::new();
        for n in 0..PENDING {
            active.push(acquire(&limits, IpAddr::from([127, 0, 0, n as u8])).unwrap());
        }
        let next = IpAddr::from([127, 0, 1, 1]);
        assert!(acquire(&limits, next).is_none());
        for item in &mut active {
            item.authenticated();
        }
        for n in PENDING..CONNECTIONS {
            let mut item = acquire(&limits, IpAddr::from([127, 0, 0, n as u8])).unwrap();
            item.authenticated();
            active.push(item);
        }
        assert!(acquire(&limits, next).is_none());
        drop(active);
        assert!(acquire(&limits, next).is_some());
        let state = limits.lock().unwrap();
        assert!(state.pending.is_empty() && state.connections.is_empty());
    }

    /// 计算名额先于慢速派生获取，释放后可以再次申请，仍受全局窗口限制。
    #[test]
    fn bounded_work() {
        let limits = Limits::default();
        let mut hashing = Vec::new();
        for n in 0..ALL_REQUESTS {
            let ip = IpAddr::from([127, 0, 0, n as u8]);
            let work = attempt(&limits, ip, None);
            if n <= PENDING_IP {
                if let Some(work) = work {
                    hashing.push(work);
                }
                if n == PENDING_IP {
                    assert!((2..=PENDING_IP).contains(&hashing.len()));
                    hashing.clear();
                }
            } else {
                assert!(work.is_some());
            }
        }
        assert!(attempt(&limits, IpAddr::from([127, 0, 1, 1]), Some("last")).is_none());
    }
}
