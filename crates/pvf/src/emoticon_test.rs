use super::*;
use crate::equipment::{Catalog, Equipment};

/// 原表第 30 行只播声音，40、41 虽无触发词仍占用编号。装扮和称号从同一个运行目录读取。
#[test]
fn title_emoticon_catalog() -> Result<()> {
    let archive = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let rows = EmoticonTypeTags::load(&archive)?.entries;
    assert_eq!(rows.len(), 43);
    assert_eq!(rows.iter().map(|v| v.tags.len()).sum::<usize>(), 97);
    assert_eq!(rows.iter().filter(|v| !v.sound.is_empty()).count(), 14);
    assert_eq!(rows[30].tags, ["라디오", "던파라디오", "라디오명예신도"]);
    assert_eq!(rows[30].sound, "R_DNFRADIO_TITLE");
    assert_eq!(rows[30].parameter, 0);
    assert!(rows[30].animation.is_empty());
    assert_eq!(rows[31].tags, ["/서현", "서현"]);
    assert_eq!(rows[39].animation, "Common/Emoticon/SosiHyoyeon.ani");
    for (entry, part) in rows[40..=41].iter().zip(["Foot", "Hand"]) {
        assert!(entry.tags.is_empty());
        assert_eq!(entry.animation, format!("Common/Emoticon/Sosi{part}.ani"));
        assert_eq!(entry.parameter, 0);
        assert!(entry.sound.is_empty());
    }
    assert_eq!(rows[42].tags, ["/웨딩", "웨딩"]);
    let catalog = Catalog::load_runtime(&archive)?;
    let mut titles = Vec::new();
    let mut avatars = 0;
    let mut sets = 0;
    for (&id, item) in &catalog.0 {
        let index = item.chat_emoticon_index();
        let full = item.required_full_set_for_chatting_emoticon();
        assert_eq!(item.special_ability(), index.map(|_| 1), "{id}");
        assert_eq!(
            full,
            index.filter(|&v| matches!(v, 29 | 42)).map(|_| 1),
            "{id}"
        );
        if let Some(i) = index {
            assert!(rows.get(usize::try_from(i)?).is_some(), "{id}");
            if item.slot == 10 {
                titles.push((id, i));
            } else {
                assert!(item.avatar.is_some());
                avatars += 1;
            }
            sets += usize::from(full.is_some());
        }
    }
    assert_eq!((avatars, sets), (147, 22));
    let mut expected = vec![(26180, 30), (26197, 30)];
    expected.extend((26212..=26220).zip(31..=39));
    assert_eq!(titles, expected);
    Ok(())
}

/// 拒绝缺少组尾、缺列或多余行，避免后续 EQU 取到错位的 ANI 和声音。
#[test]
fn title_emoticon_structure() -> Result<()> {
    for (words, info) in [
        ("`ok`", "`a.ani` 1 ``"),
        ("`$END`", "`a.ani` 1"),
        ("`$END`", "`a.ani` 1 `` `b.ani` 1 ``"),
        ("`$END` `$END`", "`a.ani` 1 ``"),
    ] {
        let raw = format!(
            "[EMOTICON TAG] {words} [/EMOTICON TAG] [emoticon animation info] {info} [/emoticon animation info]"
        );
        assert!(EmoticonTypeTags::parse(raw.as_bytes()).is_err(), "{raw}");
    }
    let head = "[equipment type] `[title name]` 1";
    for tag in [
        "[chat emoticon index]",
        "[special ability]",
        "[required full set for chatting emoticon]",
    ] {
        for data in ["", "1 1", "`1`", &format!("1 {tag} 2")] {
            let raw = format!("{head} {tag} {data}");
            assert!(
                Equipment::unregistered(String::new(), raw.as_bytes()).is_err(),
                "{raw}"
            );
        }
    }
    let raw = format!(
        "{head} [chat emoticon index] 0 [special ability] 1 [required full set for chatting emoticon] 0"
    );
    let item = Equipment::unregistered(String::new(), raw.as_bytes())?;
    assert_eq!(item.chat_emoticon_index(), Some(0));
    assert_eq!(item.required_full_set_for_chatting_emoticon(), Some(0));
    Ok(())
}
