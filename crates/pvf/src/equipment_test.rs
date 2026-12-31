/// 单件和套装共用技能资料读取器。仅相邻、同段、六项相同的男女枪误拼配对可以校正。
#[test]
fn equipment_completion_skill_data_pair() -> Result<()> {
    let mut ability = Ability::default();
    let mut r = Reader::new(br#"
        `[gunner]` 8 `[dungeon]` `[level]` 2 `%` 17
        `[gt unner]` 8 `[dungeon]` `[level]` 2 `%` 17
        `[gunner]` 8 `[dungeon]` `[level]` 2 `%` 17
        `[gt unner]` 8 `[dungeon]` `[level]` 2 `%` 18
        `[gunner]` 8 `[dungeon]` `[level]` 2 `%` 17
        `[common]` 8 `[dungeon]` `[level]` 2 `%` 17
        `[gunner]` 8 `[dungeon]` `[level]` 2 `%` 17
        [/skill data up]
        `[gt unner]` 8 `[dungeon]` `[level]` 2 `%` 17
        [/skill data up]"#)?;
    for _ in 0..2 {
        ability.read(&mut r, "[skill data up]")?;
    }
    assert_eq!(ability.skill_data_up.iter().map(|row| row.job).collect::<Vec<_>>(),
        [2, 5, 2, 6, 2, 6, 2, 6]);
    assert!(!r.more());
    Ok(())
}
