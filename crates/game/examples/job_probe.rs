//! 职业机制接口的无窗口入口；公共层不读取鬼剑士私有字段。
use anyhow::Result;
use dnf_game::jobs::{
    CharacterJob,
    swordman::{CNSwordman, SwordmanComboContext},
};
use serde::Deserialize;
use std::io::{self, Read};

#[derive(Deserialize)]
struct Case {
    context: SwordmanComboContext,
    attack_index: i32,
}
/// 输出原职业阶段帧和已检查转换数的连段窗口，供 Python 原入口比较。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let swordman = CNSwordman::new();
    let output:Result<Vec<_>>=cases.into_iter().map(|case|Ok(serde_json::json!({"jump_frames":swordman.jump_frames(),"combo_accept_frame":swordman.combo_accept_frame(case.context,case.attack_index)?}))).collect();
    println!("{}", serde_json::to_string(&output?)?);
    Ok(())
}
