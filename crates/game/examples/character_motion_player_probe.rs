//! 实际职业 CHR 主体实例池的无窗口验证；JSON 只存在于此探针入口。
use anyhow::Result;
use dnf_game::character::{
    action_entry::ActionMotion,
    motion_player::{BodyMotion, CharacterMotionPlayer},
};
use dnf_pvf::{Archive, KeyMaterial};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    io::{self, Read},
    path::Path,
};
#[derive(Deserialize)]
struct Selection {
    action: ActionMotion,
    index: usize,
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Operation {
    Select { motion: Option<Selection> },
    Advance { now_ms: i32 },
    Pause { now_ms: i32, paused: bool },
    ChangeSpeed { now_ms: i32, speed: f32 },
    SeekFrame { now_ms: i32, frame: i32 },
    Restart { now_ms: i32 },
}
#[derive(Deserialize)]
struct Case {
    character_path: String,
    operations: Vec<Operation>,
}
/// 每步读取真实持有的实例，选择动作时不新建或替换其计时状态。
fn snapshot(player: &CharacterMotionPlayer, entered: Vec<usize>) -> Value {
    let state=player.getCurrentAnimation().map(|(_,animation)|json!({"speed_bits":animation.speed_percent.to_bits(),"frame":animation.frame,
        "finished":animation.finished,"loop_remaining":animation.getRangeLoopCount(),"start":animation.frame_start_ms,"end":animation.frame_end_ms,"entered":entered}));
    json!({"path":player.current_path(),"state":state,"frame_data":player.current_frame()})
}
/// 主体来自实际运行用 PVF，所有帧定位与速度变更都使用生产实例池。
fn main() -> Result<()> {
    let archive = Archive::open(Path::new("dnf-client/Script.pvf"), &KeyMaterial::default())?;
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let mut output = Vec::new();
    for case in cases {
        let mut player = CharacterMotionPlayer::load(&archive, &case.character_path, 0)?;
        let bodies: Vec<_> = player
            .body_motions()
            .map(|(key, path)| json!({"action":key.action,"index":key.index,"path":path}))
            .collect();
        let mut trace = Vec::new();
        for operation in case.operations {
            let entered = match operation {
                Operation::Select { motion } => {
                    player.setCurrentAnimation(motion.map(|motion| BodyMotion {
                        action: motion.action,
                        index: motion.index,
                    }))?;
                    Vec::new()
                }
                Operation::Advance { now_ms } => player.advance(now_ms)?,
                Operation::Pause { now_ms, paused } => player.set_paused(paused, now_ms)?,
                Operation::ChangeSpeed { now_ms, speed } => player.change_speed(speed, now_ms)?,
                Operation::SeekFrame { now_ms, frame } => player.seek_frame(frame, now_ms)?,
                Operation::Restart { now_ms } => {
                    player.restart(now_ms)?;
                    Vec::new()
                }
            };
            trace.push(snapshot(&player, entered));
        }
        output.push(json!({"bodies":bodies,"trace":trace}));
    }
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
