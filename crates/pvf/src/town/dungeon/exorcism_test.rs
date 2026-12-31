/// 核对异界登记表、四个难度与临界点。Python 另送入原指令输出的单精度位模式。
#[test]
fn exorcism_dungeon_multiplier() -> anyhow::Result<()> {
    use super::Reader;
    let archive = crate::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    assert!(DungeonScript::load(&archive, 1)?.exorcism().is_none());
    let mut script = DungeonScript::load(&archive, 62)?;
    let rule = script.exorcism().unwrap();
    for id in [63, 64] {
        assert_eq!(DungeonScript::load(&archive, id)?.exorcism(), Some(rule));
    }
    assert_eq!(rule.required, [80, 130, 180, 230]);
    assert_eq!(rule.multiplier(4, 500), 1.);
    for difficulty in 0..4 {
        let threshold = rule.required(difficulty);
        assert_eq!(rule.multiplier(difficulty, 0), rule.minimum);
        assert_eq!(rule.multiplier(difficulty, threshold / 2), 0.5);
        assert_eq!(rule.multiplier(difficulty, threshold), 1.);
        assert_eq!(rule.multiplier(difficulty, threshold * 2), rule.maximum);
    }
    // 后写覆盖前写，但仍通过脚本中相同的定长整数读取器。
    for tag in ["[evil]", "[evil rate]"] {
        assert!(script.read(tag, &mut Reader::new(b"1 2 3")?).is_err());
    }
    if let Ok(rows) = std::env::var("DNF_EXORCISM_CASES") {
        for row in rows.lines() {
            let fields = row.split_whitespace().collect::<Vec<_>>();
            let rates = fields[..4].join(" ");
            script.read("[evil rate]", &mut Reader::new(rates.as_bytes())?)?;
            let value = script
                .exorcism()
                .unwrap()
                .multiplier(fields[4].parse()?, fields[5].parse()?);
            assert_eq!(value.to_bits(), fields[6].parse::<u32>()?, "{row}");
        }
    }
    script.read("[evil]", &mut Reader::new(b"80 0 0 230")?)?;
    assert_eq!(script.exorcism().unwrap().multiplier(1, 0), 1.);
    Ok(())
}
