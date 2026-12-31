use super::*;

/// 与 test_mob.py 的 925B60 输入相同，暴露误用精确除法、漏写速度或恢复的实现。
#[test]
fn mob_rates() -> Result<()> {
    let doc = MonsterDocument::parse(
        b"[level] 1 2 [attack speed] 1000 1000
        [move speed] 1000 1000 [hit recovery] 1000 1000 [stuck resistance] 10 30
        [ability category] `[ATTACK_SPEED]` `*` 150 `[MOVE_SPEED]` `+` -199
        `[HIT_RECOVERY]` `*` 50 `[STUCK]` `+` 300 [/ability category]",
    )?;
    let mut params = [1; 11];
    let rates = apply_abilities(&doc, &mut params, false)?;
    assert_eq!(rates.stuck, 13);
    let empty = MonsterDocument::parse(b"[level] 1 99")?;
    let base = apply_abilities(&empty, &mut params, false)?;
    assert_eq!([base.attack, base.movement, base.recovery], [0; 3]);
    assert_eq!(
        [rates.attack, rates.movement, rates.recovery],
        [1499, 999, 499]
    );
    Ok(())
}

/// 与 test_monster_speeds.py 使用同一套等级、覆盖行和无附表样本。
#[test]
fn goblin_difficulty_speeds() -> Result<()> {
    let pvf = crate::test_archive()?;
    let tables = MonsterTables::load(&pvf)?;
    let doc = MonsterDocument::parse(&pvf.read("monster/goblin/goblin.mob")?)?;
    let script = DungeonScript::load(&pvf, 1)?;
    let sample = |d: MonsterDifficulty, level, movement| -> Result<_> {
        let mut rates = apply_abilities(&doc, &mut tables.row(0, 1)?, false)?;
        rates.movement = movement;
        d.apply_speeds(&tables, level, &mut rates);
        Ok([rates.movement, rates.attack])
    };
    for (mode, expected) in [[300, 400], [330, 419], [350, 440], [400, 480]].into_iter().enumerate() {
        let d = MonsterDifficulty::new(&script, mode as u8)?;
        assert_eq!(sample(d, 1, 300)?, expected);
    }
    let mut d = MonsterDifficulty::new(&script, 1)?;
    assert_eq!(sample(d, -1, 300)?, [330, 419]);
    let mut row = [1.; 13];
    row[5] = 0.5;
    row[6] = 0.75;
    d.bonus = Some(row);
    assert_eq!(sample(d, 1, 300)?, [322, 209]);
    assert_eq!(sample(d, 1, 0)?, [0, 209]);
    Ok(())
}

/// 逐步核对独立运行原映像生成的中间值，防止末尾倍率掩盖基表或截断偏差。
#[test]
fn native_hp() -> Result<()> {
    let pvf = crate::test_archive()?;
    let tables = MonsterTables::load(&pvf)?;
    let paths = MonsterDocument::paths(&pvf)?;
    let samples: Vec<serde_json::Value> = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/resources/evidence/monster-health.json"
    )))?;
    for row in samples {
        let n = |key: &str| row[key].as_i64().unwrap() as i32;
        let (_, doc) = MonsterDocument::load(&pvf, &paths, n("index") as u16)?;
        let mut values = tables.row(doc.ability_table()?, n("level"))?;
        assert_eq!(values[5], n("base"));
        let kind = n("kind") as u8;
        apply_abilities(&doc, &mut values, kind == 3)?;
        assert_eq!(values[5], n("modified"));
        let dgn = if row["override"].is_null() {
            DungeonScript::load(&pvf, 1)?
        } else {
            DungeonScript::parse(&pvf.read("dungeon/impossible/goblinkingdom.dgn")?)?
        };
        let difficulty = MonsterDifficulty::new(&dgn, n("difficulty") as u8)?;
        assert_eq!(
            difficulty.bonus.map(|row| row[4]),
            row["override"].as_f64().map(|v| v as f32)
        );
        assert_eq!(difficulty.multiply(&tables, values[0], 4, values[5]), n("scaled"));
        assert_eq!(
            hp_attribute(&tables, &values, &doc.categories(), kind, Some(difficulty))?.integer(),
            n("hp")
        );
    }
    Ok(())
}
