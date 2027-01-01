//! 两塔按本层的 NPC 和商店核对交易资格，不借用城镇或其他副本的商店。
use super::*;
use dnf_protocol::dungeon::{MapCreateInfo, Notification, SelectDungeon};
use dnf_pvf::town::WorldMap;

/// 两塔各经过选图、进层、加载、换层，验证出售入口和空货架。
#[test]
fn tower_map_shop() -> Result<()> {
    let pvf = Archive::open(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let mut maps = MapCatalog::load(&pvf)?;
    let gate = WorldMap::load(&pvf, 100)?;
    let sell = Trade::Sell {
        space: 0,
        slot: 3,
        count: 1,
    };
    let shop = ItemShop::load(&pvf, 1001)?;
    assert_eq!(shop.npc, 1001);
    assert_eq!(shop.kind, "[weapon shop]");
    assert!(shop.items.is_empty() && !shop.only_buy);
    for dungeon_index in [11000, 11001] {
        let mut entry = DungeonEntry::select(
            &pvf,
            &gate,
            60,
            SelectDungeon {
                dungeon_index,
                dungeon_difficulty: 0,
                mode: 0,
            },
        )?;
        entry.notify(&pvf, &maps, &entry.tower_info().unwrap().frame()?)?;
        assert!(!tower_shop(&pvf, &maps, &entry, sell));
        for _ in 0..2 {
            let (floor, map_index, _) = entry.next_tower_map().unwrap();
            let frame = Notification::StartDeathTowerMap {
                floor,
                map_random_seed: u32::from(map_index),
                map: MapCreateInfo {
                    map_index,
                    monsters: vec![],
                    items: vec![],
                    hell_enabled: 0,
                },
            }
            .frame()?;
            entry.notify(&pvf, &maps, &frame)?;
            assert!(!tower_shop(&pvf, &maps, &entry, sell));
            entry.release_loading()?;
            assert!(tower_shop(&pvf, &maps, &entry, sell));
            for shop in [2, 1000, 1001] {
                let buy = Trade::Buy {
                    shop,
                    id: 1016,
                    count: 1,
                };
                assert!(!tower_shop(&pvf, &maps, &entry, buy));
            }
            let map = &mut maps.maps.get_mut(&map_index).unwrap().map;
            map.kind = Some("[boss]".into());
            assert!(!tower_shop(&pvf, &maps, &entry, sell));
            let map = &mut maps.maps.get_mut(&map_index).unwrap().map;
            map.kind = Some("[normal]".into());
            map.npcs.clear();
            assert!(!tower_shop(&pvf, &maps, &entry, sell));
        }
    }
    Ok(())
}
