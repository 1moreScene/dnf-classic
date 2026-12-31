//! 以固定 60 映像执行得到的结果检查 9 条 CNTimer 登记和独立恢复入口。
use super::*;

/// 逐次比较四个原生布尔返回值及经过量，保留负偏移、回绕和禁用分支。
#[test]
fn original_timer_sequences() -> anyhow::Result<()> {
    let fixture = include_str!("../../../docs/skill-architecture/timer-samples.json");
    let samples: serde_json::Value = serde_json::from_str(fixture)?;
    for series in samples["series"].as_array().unwrap() {
        let mut timer = CNTimer::default();
        for sample in series.as_array().unwrap() {
            let now = sample["now"].as_i64().unwrap() as i32;
            let arg = |i: usize| sample["args"][i].as_i64().unwrap() as i32;
            match sample["operation"].as_str().unwrap() {
                "Start" => timer.Start(arg(0), arg(1), now),
                "Reset" => timer.Reset(),
                "SetEnable" => timer.SetEnable(arg(0) != 0),
                "Suspend" => timer.Suspend(now),
                "resume" => timer.resume(now),
                "sample" => {}
                _ => panic!("未知计时器操作 {sample}"),
            }
            let flags = &sample["flags"];
            assert_eq!(flags["IsEnable"], timer.IsEnable(), "{sample}");
            assert_eq!(flags["IsStart"], timer.IsStart(), "{sample}");
            assert_eq!(flags["IsSuspend"], timer.IsSuspend(), "{sample}");
            assert_eq!(flags["IsTime"], timer.IsTime(now), "{sample}");
            assert_eq!(sample["elapsed"], timer.Get(now), "{sample}");
        }
    }
    Ok(())
}
