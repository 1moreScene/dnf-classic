//! 天帷禁地的组 0 指定表与组 1 普通表在同一套建房掉落逻辑下分别抽取。
use super::*;
use dnf_game::dungeon::buildings::Contents;
use rand::{SeedableRng, rngs::StdRng};

/// 实际读取 DGN 27、两只箱子的 6010 和一只特殊罐的 6015，按通知 29 解码并回绑。
#[test]
fn vehemos_items() -> Result<()> {
    let pvf = archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let world = WorldMap::load(&pvf, 4)?;
    let entry = DungeonEntry::select(
        &pvf,
        &world,
        39,
        SelectDungeon {
            dungeon_index: 27,
            dungeon_difficulty: 0,
            mode: 0,
        },
    )?;
    let pools = &entry.script().special_passive_object_item;
    assert_eq!(entry.script().basis_level, Some(39));
    assert_eq!(pools.len(), 2);
    assert_eq!(
        pools[0].items,
        [
            [1068, 1000],
            [1069, 1500],
            [1070, 500],
            [1071, 500],
            [1072, 3000]
        ]
    );
    assert!(pools[1].items.is_empty() && pools.iter().all(|p| p.value == -1));
    let mut rules = RewardRules::load(&pvf)?;
    let mut rng = StdRng::seed_from_u64(27);
    let (mut uid, mut next) = (10000, 0);
    let mut counts = [BTreeSet::new(), BTreeSet::new()];
    let mut specific = BTreeSet::new();
    let mut common = BTreeSet::new();
    for (map_index, position, trials) in [(6010, [2, 3], 128), (6015, [0, 2], 10000)] {
        let rows = &maps.maps[&map_index].map.dungeon;
        for seed in 0..trials {
            let mut data = MapCreateInfo {
                map_index,
                monsters: vec![],
                items: vec![],
                hell_enabled: 0,
            };
            let old = next;
            rules.buildings(&pvf, &entry, rows, &mut data, &mut uid, &mut next, &mut rng)?;
            assert_eq!(next - old, data.items.len() as u16);
            let start = StartMap {
                position,
                map_random_seed: seed,
                dungeon_flags: 0,
                info: MapInfo::Create(data),
            };
            let decoded = StartMap::parse(&Notification::StartMap(start).frame()?.body)?;
            let bound = Contents::bind(&rows.special_passive_objects, &decoded, seed)?;
            assert_eq!(bound.len(), if map_index == 6010 { 2 } else { 1 });
            for (i, b) in bound.iter().enumerate() {
                assert!(b.trap.is_none() && b.monsters.is_empty());
                if map_index == 6010 {
                    counts[i].insert(b.items.len());
                }
                for item in &b.items {
                    assert_eq!(item.script_line_num, i as u8);
                    assert!(item.item_unique_id > old && item.item_unique_id <= next);
                    if map_index == 6010 {
                        specific.insert(item.item_index);
                        assert_eq!(item.data, 1);
                    } else {
                        common.insert(item.item_index == 0);
                        if item.item_index != 0 {
                            let equipment = numbered_paths(&pvf.read("equipment/equipment.lst")?)?;
                            assert!(equipment.contains_key(&item.item_index));
                        }
                    }
                }
            }
            if map_index == 6015 && common.len() == 2 {
                break;
            }
        }
    }
    assert_eq!(
        counts,
        [BTreeSet::from([0, 1, 2]), BTreeSet::from([0, 1, 2])]
    );
    assert_eq!(specific, BTreeSet::from([1068, 1069, 1070, 1071, 1072]));
    assert_eq!(common, BTreeSet::from([true, false]));
    Ok(())
}
