use super::*;

/// 原队列完整执行包含对象登记查询；未登记对象的到期项被消费，但不进入对象 +4。
#[test]
fn noirpera_original_timed_events() -> anyhow::Result<()> {
    let data: serde_json::Value = serde_json::from_slice(&std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/noirpera-ador.json"
    ))?)?;
    for row in data["original_timed_events"].as_array().unwrap() {
        let mut queue = TimedEvents::default();
        for event in row["declared"].as_array().unwrap() {
            let values = event
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_i64().unwrap() as i32)
                .collect::<Vec<_>>();
            queue.schedule(
                1000,
                values[0],
                [values[1], 0, 0x12345678, values[2], values[3]],
            );
        }
        let ready = queue.drain_ready(row["now"].as_i64().unwrap() as i32);
        let callbacks = if row["active"].as_bool().unwrap() {
            ready
        } else {
            vec![]
        };
        assert_eq!(serde_json::to_value(callbacks)?, row["messages"], "{row}");
        assert_eq!(
            queue.pending.len() * 8,
            row["after"].as_array().unwrap().len(),
            "{row}"
        );
        let retained = queue.drain_all().collect::<Vec<_>>();
        let raw = row["after"].as_array().unwrap();
        for (i, event) in retained.iter().enumerate() {
            assert_eq!(
                [event[2], event[0], event[3], event[4]],
                std::array::from_fn(|column| raw[i * 8 + 4 + column].as_i64().unwrap() as i32)
            );
        }
    }
    Ok(())
}

/// 处理中的零延迟重入留在下一批。跨越计时回卷后仍按原入队次序投递，取消后不再到期。
#[test]
fn timed_events_reentry_and_cancel() {
    let mut queue = TimedEvents::default();
    let start = i32::MAX;
    queue.schedule(start, 2, "later");
    queue.schedule(start, 1, "first");
    queue.schedule(start, 1, "second");
    let now = start.wrapping_add(1);
    let ready = queue.drain_ready(now);
    assert_eq!(ready, ["first", "second"]);
    for event in ready {
        queue.schedule(now, 0, event);
    }
    assert_eq!(queue.drain_ready(now), ["first", "second"]);
    assert_eq!(queue.drain_all().collect::<Vec<_>>(), ["later"]);
    assert!(queue.drain_ready(now.wrapping_add(1)).is_empty());
}
