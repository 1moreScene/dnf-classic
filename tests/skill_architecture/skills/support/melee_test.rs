//! 同版单段地面动作的主动画、附层、扣费、命中及状态确认。
use super::*;

/// 按职业和资源目录核对起手。两种踢击都不附加状态参数，普通鬼斩的两个零必须保留。
pub(super) fn check<'a>(
    c: &Case,
    rows: &'a [Value],
    state: CharacterState,
    args: &[i32],
    motion: &str,
    layers: &[&str],
    sound: &str,
) -> Result<&'a Value> {
    let skill_state = format!("{state:?}");
    let i = rows
        .iter()
        .position(|r| r["state"] == skill_state)
        .context("未进入技能状态")?;
    let cast = &rows[i];
    ensure!(cast["motion"] == motion);
    ensure!(cast["facing"] == if c.left { "Left" } else { "Right" });
    ensure!(
        cast["mp"].as_i64().context("未记录发动后的 MP")?
            < rows[0]["mp"].as_i64().context("未记录起始 MP")?
    );
    ensure!(cast["cool"].as_i64().context("未启动冷却")? > i64::from(c.end));
    ensure!(rows[i..].iter().all(|r| r["cool"] == cast["cool"]));
    ensure!(rows.iter().all(|r| r["cost"] == json!([])));
    let attached = cast["melee"]["layers"].as_array().context("未记录附层")?;
    ensure!(attached.len() == layers.len());
    for (layer, path) in attached.iter().zip(layers) {
        ensure!(layer[0] == *path && layer[2] == cast["clock"][2]);
    }
    if matches!(c.stage, Stage::Room | Stage::Action) {
        ensure!(cast["input"]["pending"] == json!([state.native_code(), args, 1, false]));
        ensure!(cast["input"]["after"] == "None");
        let uses = rows
            .iter()
            .flat_map(|r| r["messages"].as_array().unwrap())
            .filter(|m| m[0] == USE_SKILL)
            .collect::<Vec<_>>();
        ensure!(uses.len() == 1 && uses[0][1][4] == c.skill.id());
        ensure!(cast["sounds"].as_str().is_some_and(|s| s.contains(sound)));
    } else {
        ensure!(
            cast["audio"]
                .as_array()
                .unwrap()
                .iter()
                .any(|a| a["Play"]["tag"] == sound)
        );
    }
    let exit = rows[i..]
        .iter()
        .position(|r| r["state"] != skill_state)
        .context("动作未退出")?
        + i;
    ensure!(
        rows[exit..]
            .iter()
            .all(|r| r["state"] != skill_state && r["melee"]["layers"] == json!([]))
    );
    if let Some(&(when, _)) = c.events.iter().find(|(_, e)| *e == Event::Stop) {
        ensure!(rows[exit]["ms"] == when && rows[exit]["state"] == "Standing");
        ensure!(rows.iter().all(|r| r["boxes"] == json!([])));
    } else {
        ensure!(
            rows[i..exit]
                .iter()
                .any(|r| r["boxes"].as_array().is_some_and(|boxes| !boxes.is_empty()))
        );
        if c.stage != Stage::Room {
            ensure!(rows[exit]["state"] == "Standing");
        }
        if c.stage == Stage::Character {
            let target = &rows.last().unwrap()["view"]["target"];
            ensure!(
                target["hits"].as_array().unwrap().len() == 1
                    && target["hits"][0]["stuck"] == false
            );
            ensure!(
                target["hp"]["value"]
                    .as_i64()
                    .context("未记录受击后的 HP")?
                    < target["maximum_hp"]
                        .as_i64()
                        .context("未记录目标 HP 上限")?
            );
        }
    }
    Ok(cast)
}
