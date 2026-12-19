//! 552293 → 914BFA 读取 EpicQuest.lst。章节和其中的任务均按声明顺序保存。
use super::{Archive, Reader, TextValue, TokenKind};
use anyhow::{Result, ensure};

#[derive(Clone, Debug)]
pub struct Episode {
    pub levels: [u16; 2],
    pub name: TextValue,
    pub quests: Vec<u16>,
    pub complete: TextValue,
}
impl Episode {
    /// 章节上限为零时只显示下限。未开放的任务也占用原序号。
    pub fn load(archive: &Archive) -> Result<Vec<Self>> {
        let mut r = Reader::new(&archive.read("quest/epicquest.lst")?)?;
        let mut rows = Vec::new();
        while r.more() {
            ensure!(r.exact_tag()? == "[episode]", "expected episode");
            let levels = [r.integer()?.try_into()?, r.integer()?.try_into()?];
            ensure!(r.exact_tag()? == "[episode_name]", "expected episode_name");
            let name = r.text()?;
            ensure!(r.exact_tag()? == "[epic_index]", "expected epic_index");
            let mut quests = Vec::new();
            while r.peek().is_some_and(|v| v.kind == TokenKind::Atom) {
                quests.push(r.integer()?.try_into()?);
            }
            ensure!(
                !quests.is_empty() && r.exact_tag()? == "[/epic_index]",
                "invalid epic_index"
            );
            ensure!(
                r.exact_tag()? == "[complete_text]",
                "expected complete_text"
            );
            let complete = r.text()?;
            ensure!(r.exact_tag()? == "[/episode]", "expected /episode");
            rows.push(Self {
                levels,
                name,
                quests,
                complete,
            });
        }
        Ok(rows)
    }

    /// 554940 对所有章节取首次命中，从 1 开始计算，包括中间的阶段奖励。
    pub fn find(rows: &[Self], id: u16) -> Option<(&Self, usize)> {
        rows.iter()
            .find_map(|ep| ep.quests.iter().position(|&v| v == id).map(|i| (ep, i + 1)))
    }
}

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
