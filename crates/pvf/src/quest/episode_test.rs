/// 核对完整原始表和第一章跨编号的任务顺序。
#[test]
fn epic_quest_list() -> Result<()> {
    let archive = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let episodes = Episode::load(&archive)?;
    assert_eq!(episodes.len(), 106);
    assert_eq!(episodes.iter().map(|e| e.quests.len()).sum::<usize>(), 624);
    let (first, index) = Episode::find(&episodes, 102).unwrap();
    assert_eq!((first.levels, index, first.quests.len()), ([1, 5], 2, 10));
    assert_eq!(Episode::find(&episodes, 104).unwrap().1, 5);
    Ok(())
}
