//! 公共原设备绑定与单次按下、修饰、松键抑制的无窗口接口。
use anyhow::Result;
use dnf_game::character::input::CharacterInputBindings;
use dnf_game::input::{BindingInputContext, KEYBOARD_SCAN_CODES, KeyBinding, keyboard_index};
use serde::Deserialize;
use std::io::{self, Read};

#[derive(Deserialize)]
struct Case {
    binding: KeyBinding,
    frames: Vec<BindingInputContext>,
}
/// 每个用例保留绑定抑制位，跨帧比较原设备输入；同时输出原完整扫描码表和常用命名适配。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let traces:Vec<_>=cases.into_iter().map(|mut case| {
        case.frames.iter().map(|devices| {
            let pressed=devices.pressed(&mut case.binding);
            serde_json::json!({"pressed":pressed,"suppressed":case.binding.suppressed_until_release})
        }).collect::<Vec<_>>()
    }).collect();
    let names: [&str; 15] = [
        "ArrowLeft",
        "ArrowRight",
        "ArrowUp",
        "ArrowDown",
        "KeyZ",
        "KeyX",
        "KeyC",
        "Space",
        "ControlLeft",
        "AltLeft",
        "ShiftLeft",
        "Digit0",
        "Numpad0",
        "F1",
        "F12",
    ];
    println!(
        "{}",
        serde_json::json!({"traces":traces,"scan_codes":KEYBOARD_SCAN_CODES.to_vec(),
        "names":names.into_iter().map(|name|(name,keyboard_index(name))).collect::<Vec<_>>(),
        "bindings":CharacterInputBindings::fixed().keys})
    );
    Ok(())
}
