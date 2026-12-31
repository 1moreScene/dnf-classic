//! 机械战神独立拳与斗志之歌。
use super::*;

/// 核对出拳帧、打断、跨动作保留、材料和低生命召唤。
#[test]
fn gaebolg_replay() -> Result<()> {
    run(Skill::Gaebolg, include_str!("input.json"), |c, rows| {
        let fist = |r: &Value| {
            r["objects"]
                .as_array()
                .unwrap()
                .iter()
                .any(|o| o["index"] == FIST)
        };
        let punch = CharacterState::for_job(GunnerState::GaebolgPunch);
        ensure!(rows.iter().any(|r| r["state"] == format!("{punch:?}")));
        let payments = rows
            .iter()
            .flat_map(|r| r["cost"].as_array().unwrap())
            .collect::<Vec<_>>();
        ensure!(payments.len() == 1 && payments[0][2] == 5);
        let before = c
            .events
            .iter()
            .any(|&(t, e)| e == Event::ChangeRoom || (e == Event::Stop && t <= 960));
        if before {
            ensure!(!rows.iter().any(fist));
        } else {
            let first = rows.iter().find(|r| fist(r)).context("未创建独立拳")?;
            ensure!(first["frame"].as_i64().unwrap() >= 4);
            ensure!(
                rows.iter()
                    .all(|r| r["objects"].as_array().unwrap().len() <= 1)
            );
            if c.end >= 7600 {
                ensure!(rows.iter().any(|r| fist(r) && r["state"] == "Standing"));
                ensure!(!fist(rows.last().unwrap()));
            }
        }
        if c.events.iter().any(|e| e.1 == Event::LowHp) {
            let msgs = rows
                .iter()
                .flat_map(|r| r["messages"].as_array().unwrap())
                .collect::<Vec<_>>();
            ensure!(msgs.iter().any(|m| m[0] == USE_SKILL && m[1][4] == SPIRIT));
            ensure!(msgs.iter().filter(|m| m[0] == SUMMON_MONSTER).count() == 1);
        }
        Ok(())
    })
}
