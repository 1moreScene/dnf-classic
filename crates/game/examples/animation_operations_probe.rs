//! 动作定位、暂停恢复与累计时间的公共入口对照。
use anyhow::Result;
use dnf_game::animation::{AnimationClip, CNRDAnimation};
use serde::Deserialize;
use serde_json::json;
use std::{
    io::{self, Read},
    sync::Arc,
};

#[derive(Deserialize)]
struct Case {
    clip: AnimationClip,
    speed: f32,
    frame_times: Vec<i32>,
    operations: Vec<Operation>,
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Operation {
    ChangeSpeed { now_ms: i32, speed: f32 },
    Advance { now_ms: i32 },
    Pause { now_ms: i32, paused: bool },
    SeekElapsed { now_ms: i32, elapsed_ms: i32 },
    SeekFrame { now_ms: i32, frame: i32 },
    Restart { now_ms: i32 },
    ResetOnly { now_ms: i32 },
}
/// 输出每个真实公共操作后的当前帧及时间字段，不创建图形、音频或网络设备。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let mut output = Vec::new();
    for case in cases {
        let mut animation = CNRDAnimation::new(Arc::new(case.clip), 0)?;
        animation.set_speed(case.speed)?;
        let offsets: Vec<_> = case
            .frame_times
            .into_iter()
            .map(|index| animation.GetFrameStartTime(index))
            .collect();
        let mut states = Vec::new();
        for operation in case.operations {
            let entered = match operation {
                Operation::ChangeSpeed { now_ms, speed } => {
                    animation.setSpeedRate(speed, now_ms)?
                }
                Operation::Advance { now_ms } => animation.advance(now_ms)?,
                Operation::Pause { now_ms, paused } => animation.SetPause(paused, now_ms)?,
                Operation::SeekElapsed { now_ms, elapsed_ms } => {
                    animation.seek_elapsed(elapsed_ms, now_ms)?
                }
                Operation::SeekFrame { now_ms, frame } => animation.seek_to_frame(frame, now_ms)?,
                Operation::Restart { now_ms } => {
                    animation.restart(now_ms)?;
                    Vec::new()
                }
                Operation::ResetOnly { now_ms } => {
                    animation.restart(now_ms)?;
                    Vec::new()
                }
            };
            states.push(
                    json!({"speed_bits": animation.speed_percent.to_bits(), "frame":animation.frame,"finished":animation.finished,
                "loop_remaining":animation.getRangeLoopCount(),"start":animation.frame_start_ms,
                "end":animation.frame_end_ms,"entered":entered}),
            );
        }
        output.push(json!({"offsets":offsets,"states":states}));
    }
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
