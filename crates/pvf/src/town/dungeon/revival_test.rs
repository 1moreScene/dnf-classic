use super::*;
use crate::appearance::numbered_paths;
use crate::town::Reader;

/// 遍历原登记表而非只抽取能从普通 WDM 进入的副本，区分塔内禁用和 DGN 显式上限。
#[test]
fn revival_dungeon_catalog() -> anyhow::Result<()> {
    let archive = crate::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let dungeons = numbered_paths(&archive.read("dungeon/dungeon.lst")?)?;
    assert_eq!(dungeons.len(), 64);
    for id in dungeons.into_keys() {
        let dgn = DungeonScript::load(&archive, id)?;
        let cap = match id {
            33 | 1500..=1502 | 2000..=2002 | 3000..=3002 => Some(3u32),
            62..=64 => Some(8),
            _ => None,
        };
        let tower = matches!(id, 11000 | 11001);
        assert_eq!(dgn.coin_limit(false), cap, "{id}");
        assert_eq!(dgn.coin_limit(true), cap, "{id}");
        assert_eq!(dgn.character_coin_limit(), None, "{id}");
        assert_eq!(dgn.revival_timeout_ms(), if tower { 5000 } else { 10000 });
        for used in 0..=9 {
            let expected = if tower {
                Some(0)
            } else {
                cap.map(|v| v.saturating_sub(used))
            };
            assert_eq!(dgn.remaining_coins(false, used, used), expected, "{id}");
        }
    }
    Ok(())
}

/// 补测原登记表没有声明的深渊和个人上限，以及同名覆盖、清场与非法负数。
#[test]
fn revival_combined_limits() -> anyhow::Result<()> {
    let mut dgn = DungeonScript::default();
    for (tag, field) in [
        ("[coin limit]", "0"),
        ("[coin limit]", "8"),
        ("[hell coin limit]", "3"),
        ("[character coin limit]", "2"),
    ] {
        dgn.read(tag, &mut Reader::new(field.as_bytes())?)?;
    }
    assert_eq!(dgn.remaining_coins(true, 2, 0), Some(1));
    assert_eq!(dgn.remaining_coins(true, 3, 0), Some(0));
    assert_eq!(dgn.remaining_coins(false, 3, 0), Some(2));
    assert_eq!(dgn.remaining_coins(false, 3, 2), Some(0));
    assert_eq!(dgn.remaining_coins(false, 8, 0), Some(0));
    for tag in [
        "[coin limit]",
        "[hell coin limit]",
        "[character coin limit]",
    ] {
        dgn.read(tag, &mut Reader::new(b"-1")?)?;
        assert!(dgn.read(tag, &mut Reader::new(b"-2")?).is_err());
    }
    assert_eq!(dgn.remaining_coins(true, u32::MAX, u32::MAX), None);
    Ok(())
}
