//! C4 同版输入与行为断言。
use super::*;

/// 从独立输入文件建立基线。
#[test]
fn at_c4_replay() -> Result<()> {
    run(Skill::C4, include_str!("input.json"), super::c4::check)
}
