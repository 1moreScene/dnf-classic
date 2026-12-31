//! 对照 4C5CD0、579E40、6ECC33、4FC5B0 和 4FD040 保留的原指令输入输出。
use super::super::{
    WEB,
    tests::{actor, archive},
};
use super::*;
use serde_json::json;

/// 分别对照每次通行检查、位置写入结果、登记次数、退出期限和 05 出队。状态由上轮回包给出。
#[test]
fn fighter_brawler_strikes_concurrent_web_callbacks() -> anyhow::Result<()> {
    let (pvf, report) = archive()?;
    let a = actor(&pvf, false)?;
    let delay = a.runtime.skills.skills[&WEB].static_data(0, None);
    for (name, rows) in report["multi_web"].as_object().unwrap() {
        let mut target = Target::default();
        let mut pos = [600, 220, 0];
        let sources = [0, 1].map(|_| Rc::new(Cell::new(Web::new(10))));
        let mut order = [0usize, 1];
        if name == "reverse" {
            order.reverse();
        }
        for row in rows.as_array().unwrap() {
            let now = row["now"].as_i64().unwrap() as i32;
            let down = row["state"] == 9;
            for i in order {
                let source = &sources[i];
                let (attach, exit) = match (name.as_str(), i) {
                    ("late" | "pending", 0) => (0, Some(20)),
                    ("late", _) => (10, Some(40 + delay)),
                    ("pending", _) => continue,
                    ("staggered", _) => (50 * i as i32, None),
                    _ => (0, Some(if i == 0 { 120 } else { 170 })),
                };
                if now == attach {
                    target.attach_web(source.clone(), [[450, 230], [350, 230]][i], now, true);
                }
                let mut clock = Web {
                    frame: row["frame"].as_u64().unwrap() as usize,
                    elapsed: row["elapsed"].as_i64().unwrap() as i32,
                    end: 200,
                    ..source.get()
                };
                if let Some(end) = exit.filter(|&end| now >= end) {
                    clock = clock.exit(end, delay);
                    clock.lost = name == "pending";
                }
                source.set(clock);
            }
            let mut points = vec![];
            let blocked = row["blocked"].as_array().unwrap();
            if let Some(point) = target.advance_checked(now, pos, true, false, down, true, |p| {
                points.push(p);
                !blocked.iter().any(|x| *x == p[0])
            }) {
                pos[..2].copy_from_slice(&point);
            }
            assert_eq!(json!(points), row["points"], "{name} {now}");
            assert_eq!(json!(&pos[..2]), row["xy"], "{name} {now}");
            let mut holds = 0;
            for (i, source) in sources.iter().enumerate() {
                let count = target
                    .web
                    .iter()
                    .filter(|b| Rc::ptr_eq(&b.source, source))
                    .map(|b| b.records)
                    .sum::<usize>();
                if source.get().release.is_some() {
                    holds += count;
                } else {
                    assert_eq!(row["records"][i], count, "{name} {now}");
                }
            }
            assert_eq!(row["holds"], holds, "{name} {now}");
            let mut queue = StateRequestQueue::new(0x211);
            if let Some(prior) = row["previous"][0].as_i64() {
                queue.addSetStatePacket(
                    CharacterState::from_native(prior as i32),
                    vec![],
                    row["previous"][1].as_i64().unwrap() as i32,
                    true,
                    false,
                );
            }
            target.request_state(&mut queue, down, name != "observer");
            let writes = row["writes"].as_array().unwrap();
            assert_eq!(queue.unsent().is_some(), !writes.is_empty(), "{name} {now}");
            if let Some(request) = queue.unsent() {
                assert_eq!(writes[3][0], request.state.native_code(), "{name} {now}");
                assert!(request.arguments.is_empty());
                if row["previous"][0].is_null() {
                    assert_eq!(row["requests"][0][1], request.priority);
                }
                queue.mark_sent();
                assert!(queue.unsent().is_none());
            }
            assert!(!target.take_release_request());
        }
    }
    Ok(())
}
