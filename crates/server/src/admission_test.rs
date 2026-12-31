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
