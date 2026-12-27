//! 陌路者要塞原 DGN 和 MAP 的物品抽取、行号和任务迷宫。
use super::*;
use dnf_game::dungeon::buildings::Contents;
use dnf_pvf::town::dungeon_map::SpecialObjectContent;
use rand::{SeedableRng, rngs::StdRng};

/// 保留负抽取次数对应的绑定行。按通知 29 回读所有 8331，校验每行可取得的物品集合。
#[test]
fn fortress_trash_cans() -> Result<()> {
    let pvf = archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let world = WorldMap::load(&pvf, 10)?;
    let entry = DungeonEntry::select(
        &pvf,
        &world,
        60,
        SelectDungeon {
            dungeon_index: 60,
            dungeon_difficulty: 0,
            mode: 0,
        },
    )?;
    let pools = &entry.script().special_passive_object_item;
    assert_eq!(pools.len(), 1);
    assert_eq!(pools[0].value, -1);
    assert_eq!(pools[0].items, [[3230, 1700]]);
    let mut rules = RewardRules::load(&pvf)?;
    let mut rng = StdRng::seed_from_u64(3903);
    let (mut uid, mut next) = (10000, 0);
    let mut count = 0;
    for map_index in 11100..=11123 {
        let rows = &maps.maps[&map_index].map.dungeon;
        let cans = &rows.special_passive_objects;
        if !cans.iter().any(|c| c.index == 8331) {
            continue;
        }
        count += cans.len();
        let mut dropped = vec![false; cans.len()];
        let mut empty = dropped.clone();
        for seed in 0..128 {
            let mut data = MapCreateInfo {
                map_index,
                monsters: vec![],
                items: vec![],
                hell_enabled: 0,
            };
            rules.buildings(&pvf, &entry, rows, &mut data, &mut uid, &mut next, &mut rng)?;
            let start = StartMap {
                position: [0; 2],
                map_random_seed: seed,
                dungeon_flags: 0,
                info: MapInfo::Create(data),
            };
            let decoded = StartMap::parse(&Notification::StartMap(start).frame()?.body)?;
            let bound = Contents::bind(cans, &decoded, seed)?;
            assert_eq!(cans.len(), bound.len());
            for (i, b) in bound.iter().enumerate() {
                assert!(b.items.len() <= 1);
                empty[i] |= b.items.is_empty();
                for item in &b.items {
                    assert_eq!(
                        (item.script_line_num, item.item_index, item.data),
                        (i as u8, 3230, 1)
                    );
                    dropped[i] = true;
                }
            }
        }
        for (i, can) in cans.iter().enumerate() {
            assert_eq!(can.index, 8331);
            let [
                SpecialObjectContent::Entry {
                    kind,
                    parameters: [0, draws, -1, -1, -1],
                },
            ] = can.contents.as_slice()
            else {
                panic!("MAP {map_index} 8331 [{i}]")
            };
            assert_eq!(kind, "[item]");
            assert!(empty[i]);
            assert_eq!(dropped[i], *draws > 0, "MAP {map_index} 8331 [{i}]");
        }
    }
    assert_eq!(count, 29);
    Ok(())
}
