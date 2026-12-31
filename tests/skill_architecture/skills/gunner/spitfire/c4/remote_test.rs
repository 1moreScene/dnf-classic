//! 男弹药专家 C4。女弹药用独立的职业输入，复用相同的消耗与对象断言。
use super::*;

/// 检查第一次使用、重投、失效、换房，以及实际碰撞后的长按引爆。
pub(super) fn check(c: &Case, rows: &[Value]) -> Result<()> {
    let start = rows
        .iter()
        .position(|r| r["stock"][0][0].is_number())
        .context("未装填")?;
    let payments = rows
        .iter()
        .flat_map(|r| r["cost"].as_array().unwrap())
        .collect::<Vec<_>>();
    ensure!(payments.len() == 1 && payments[0][2] == 1);
    let last = rows.last().unwrap();
    let has = |e| c.events.iter().any(|pair| pair.1 == e);
    if has(Event::ChangeRoom) {
        let t = c
            .events
            .iter()
            .find(|pair| pair.1 == Event::ChangeRoom)
            .unwrap()
            .0;
        let i = rows.iter().position(|r| r["ms"] == t).unwrap();
        ensure!(rows[i]["stock"][0][0] == rows[i - 1]["stock"][0][0]);
        ensure!(rows[i]["objects"] == json!([]) && rows[i]["preview"][1] == 0);
    }
    if has(Event::Stop) {
        ensure!(rows[start + 2]["stock"][0][0] == rows[start]["stock"][0][0]);
    }
    if has(Event::LoseTarget) || has(Event::MissingTarget) {
        ensure!(rows.iter().any(|r| r["objects"][0]["index"] == BOMB));
        ensure!(last["objects"] == json!([]));
    }
    if c.events.is_empty() && matches!(c.stage, Stage::Room | Stage::Character) {
        ensure!(rows.iter().any(|r| r["objects"][1]["index"] == BOMB));
        ensure!(rows.iter().any(|r| r["preview"][2][0] == true));
        ensure!(rows.iter().any(|r| r["state"] == "Casting"));
        ensure!(last["cool"].as_i64().unwrap() > 0 && last["objects"] == json!([]));
        if c.stage == Stage::Room {
            ensure!(
                rows.iter()
                    .any(|r| r["aura"].as_array().unwrap().len() == 4)
            );
            ensure!(last["aura"] == json!([]));
        }
    }
    if c.end > rows[start]["stock"][0][2].as_i64().unwrap() as i32 {
        ensure!(last["stock"] == json!([]) && last["cool"].as_i64().unwrap() > 0);
    }
    Ok(())
}

/// 使用男枪自己的角色资源与技能行。
#[test]
fn c4_replay() -> Result<()> {
    run(Skill::C4, include_str!("input.json"), check)
}
