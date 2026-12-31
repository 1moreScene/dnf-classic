//! 原时间轴隔离比较入口，测试不依赖窗口或墙钟。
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
    times: Vec<i32>,
}
/// 批量返回每次推进后的原时间字段、当前帧、重复数和结束标记。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let mut output = Vec::new();
    for case in cases {
        let mut animation = CNRDAnimation::new(Arc::new(case.clip), 0)?;
        animation.set_speed(case.speed)?;
        let mut states = Vec::new();
        for time in case.times {
            let entered = animation.advance(time)?;
            states.push(
                json!({"frame": animation.frame, "finished": animation.finished,
                "loop_remaining": animation.getRangeLoopCount(), "start": animation.frame_start_ms,
                "end": animation.frame_end_ms, "entered": entered}),
            );
        }
        output.push(states);
    }
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
