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
            timer.resetInstant(0);
        }
        for sample in row["samples"].as_array().unwrap() {
            assert_eq!(
                timer.isOnEvent(sample["now"].as_i64().unwrap() as i32),
                sample["trigger"].as_bool().unwrap(),
                "{row}"
            );
            assert_eq!(
                timer.count(),
                sample["count"].as_i64().unwrap() as i32,
                "{row}"
            );
        }
        assert_eq!(timer.getEventMaxCount(), row["limit"].as_i64().unwrap() as i32);
    }
    Ok(())
}

/// 首次基准与次数耗尽相互独立，重配不复位，迟帧可以继续从旧计划点推进。
#[test]
fn reconfigure_preserves_the_last_trigger() {
    let mut timer = IntervalTimer::new(10, 0, false, true);
    assert!(!timer.isEnable() && timer.isEnd());
    assert_eq!(timer.getNextEventTime(), None);
    assert!(!timer.isOnEvent(12));
    assert!(timer.isEnable() && timer.isEnd());
    assert_eq!(timer.getNextEventTime(), Some(12));
    timer.setParameter(15, 2, false, false);
    assert_eq!(timer.getNextEventTime(), Some(17));
    assert!(timer.isOnEvent(50));
    assert_eq!(timer.getLastEventTime(), Some(17));
    timer.setParameter(15, 2, true, true);
    assert_eq!(timer.count(), 1);
    assert!(timer.isOnEvent(50));
    assert_eq!(timer.getLastEventTime(), Some(50));
    assert!(timer.isEnd());
    timer.setEventMaxCount(-1);
    assert!(!timer.isEnd());
    timer.reset();
    assert!(!timer.isEnable());
    assert!(timer.isOnEvent(i32::MAX));
    assert_eq!(timer.getNextEventTime(), Some(i32::MIN + 14));
}

/// 周期配置不清空上一次触发，首发标志只在下一次建立起点时使用。
#[test]
fn event_settings_do_not_restart() {
    let mut timer = IntervalTimer::new(9, 2, false, false);
    assert!(!timer.isOnEvent(5));
    timer.setEventTerm(6);
    timer.setEventOnStart(true);
    assert!(!timer.isOnEvent(10));
    assert!(timer.isOnEvent(11));
    timer.setEventMaxCount(1);
    assert!(!timer.isOnEvent(40));
    assert_eq!(timer.getLastEventTime(), Some(11));
    assert_eq!(timer.count(), 1);
    timer.reset();
    assert!(timer.isOnEvent(40));
    assert!(timer.isEnd());
}
