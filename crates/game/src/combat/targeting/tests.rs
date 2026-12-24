use super::*;

/// 完整原 50EAE0 的 2560 组世界门、负分、同分顺序、模式保留与 setter/变化通知输出。
#[test]
fn noirpera_targeting_original_winners() -> anyhow::Result<()> {
    let data: serde_json::Value = serde_json::from_slice(&std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/monster-targeting.json"
    ))?)?;
    for row in data["original_winners"].as_array().unwrap() {
        let blocked = row["blocked"].as_str().unwrap();
        let has = |name: &str, i: usize| i == 1 && (blocked == name || blocked == "all");
        let candidates = row["scores"].as_array().unwrap().iter().enumerate().map(|(i,score)|TargetingCandidate {
            active: !has("inactive",i), enemy: !has("friendly",i), hidden: has("hidden",i),
            visible: !has("invisible",i), excluded: has("excluded",i),
            out_of_targetting: has("out_of_targetting",i), score: score.as_i64().unwrap() as i32,
        }).collect::<Vec<_>>();
        let selected = select_candidate(row["mode"].as_i64().unwrap() as i32,
            row["gate"] == "normal", row["old"].as_u64().map(|v|v as usize), &candidates);
        assert_eq!(selected.index, row["selected"].as_u64().map(|v|v as usize), "{row}");
        assert_eq!(selected.assigned, row["setters"] == 1, "{row}");
        assert_eq!(selected.changed, row["changed"] == 1, "{row}");
        assert_eq!(if selected.assigned {1234} else {55}, row["target_time"].as_i64().unwrap(), "{row}");
    }
    Ok(())
}

/// 336 组原 501820 的真实分支覆盖失效对象、视野、负值/零间隔、控制门及同一毫秒边界。
#[test]
fn noirpera_targeting_original_cadence() -> anyhow::Result<()> {
    let data: serde_json::Value = serde_json::from_slice(&std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/monster-targeting.json"
    ))?)?;
    for row in data["original_cadence"].as_array().unwrap() {
        let flag = |key: &str| row[key].as_bool().unwrap();
        let value = |key: &str| row[key].as_i64().unwrap() as i32;
        let selected = flag("controlled") && !flag("excluded") && needs_reselection(
            flag("present"), flag("registered"), flag("visible"),
            value("now"), value("last"), value("term"),
        );
        assert_eq!(selected, flag("selected"), "{row}");
    }
    Ok(())
}

/// 492 组固定 EXE 完整函数输出覆盖每个标志、模式、插值边界及组合，不用 Rust 公式生成期望值。
#[test]
fn noirpera_targeting_original_scores() -> anyhow::Result<()> {
    let data: serde_json::Value = serde_json::from_slice(&std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/monster-targeting.json"
    ))?)?;
    let integer = |v: &serde_json::Value| v.as_i64().unwrap() as i32;
    let numbers = |v: &serde_json::Value| {
        v.as_array()
            .unwrap()
            .iter()
            .map(integer)
            .collect::<Vec<_>>()
    };
    for row in data["original_scores"].as_array().unwrap() {
        let mut parameters = Targeting::default();
        for field in row["fields"].as_array().unwrap() {
            let offset = integer(&field[0]);
            let value = integer(&field[1]);
            match offset {
                0x2594..=0x259C => parameters.extrema[(offset - 0x2594) as usize / 4] = value,
                0x25A0..=0x25AC => parameters.primary[(offset - 0x25A0) as usize / 4] = value,
                0x2575 => parameters.speed = value != 0,
                0x258D => parameters.appendage = value == 1,
                0x258E => parameters.downed = value != 0,
                0x2576..=0x2579 => parameters.elements[(offset - 0x2576) as usize] = value != 0,
                0x257A..=0x258B => parameters.statuses[(offset - 0x257A) as usize] = value != 0,
                _ => unreachable!(),
            }
        }
        let input = TargetingInput {
            distance: integer(&row["distance"]),
            sight: integer(&row["sight"]),
            source_x: 500,
            target_x: integer(&row["target_x"]),
            right: integer(&row["right"]) != 0,
            y_distance: integer(&row["y_distance"]),
            last_attacker: row["last_attacker"].as_bool().unwrap(),
            damage_from_target: integer(&row["damage_from_target"]),
            extrema: row["extrema"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_bool().unwrap())
                .collect::<Vec<_>>()
                .try_into()
                .unwrap(),
            primary: numbers(&row["primary"]).try_into().unwrap(),
            target_primary: numbers(&row["target_primary"]).try_into().unwrap(),
            speed: integer(&row["speed"]),
            target_speed: integer(&row["target_speed"]),
            elements: numbers(&row["elements"]).try_into().unwrap(),
            state: integer(&row["state"]),
            statuses: row["statuses"].as_u64().unwrap() as u32,
            has_appendage: row["targeting_appendage"].as_bool().unwrap(),
        };
        assert_eq!(parameters.score(&input), integer(&row["score"]), "{row}");
    }
    Ok(())
}

/// 三个原极值生产者实际遍历六个对象及同队目标，交叉验证同值覆盖和空候选。
#[test]
fn noirpera_targeting_original_extrema() -> anyhow::Result<()> {
    let data: serde_json::Value = serde_json::from_slice(&std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/monster-targeting.json"
    ))?)?;
    for row in data["original_extrema"].as_array().unwrap() {
        let excluded = row["excluded"].as_u64().unwrap() as usize;
        let assignments = row["assignments"].as_array().unwrap();
        let mut values = Vec::new();
        let mut identities = Vec::new();
        for i in 1..=3 {
            if excluded == 4 || excluded == i {
                continue;
            }
            values.push([
                [0, 5, 10, 10][i],
                [0, 100, 50, 50][i],
                assignments
                    .iter()
                    .filter(|target| target.as_u64() == Some(i as u64))
                    .count() as i32,
            ]);
            identities.push(i);
        }
        let axis = match row["kind"].as_str().unwrap() {
            "level" => 0,
            "hp" => 1,
            "targeted" => 2,
            _ => unreachable!(),
        };
        let selected = extrema_indices(&values)[axis].map(|index| index.map(|i| identities[i]));
        assert_eq!(
            selected[0],
            row["low"].as_u64().map(|v| v as usize),
            "{row}"
        );
        assert_eq!(
            selected[1],
            row["high"].as_u64().map(|v| v as usize),
            "{row}"
        );
    }
    Ok(())
}
