//! 以真实 WDM 选择南部溪谷，逐个装入所有可达的 MAP、怪物行和通道。
use super::*;
use crate::{canvas::Canvas, font::Font};
use dnf_protocol::dungeon::{MapCreateInfo, MapInfo, SelectDungeon, StartMap};
use dnf_pvf::town::WorldMap;

/// DGN 同一格的替换 MAP 不能漏掉，同时核对支路、最终领主及修正表。
#[test]
fn power_dungeon_rooms() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut scene, active) = benchmark_room::setup_level(&mut assets, 0, 0, (14, 100), 27675, 20)?;
    let script = scene.entry.script();
    assert!(script.power_entry() && !script.normal_entry() && script.uses_fatigue());
    assert!(!script.gold_card_use());
    let table = script.revision_table.as_ref().context("missing revision")?;
    assert!(table.apc.is_empty() && table.monster.is_empty());
    assert_eq!(table.character.len(), 99);
    let attributes = &active.player.runtime.attributes;
    for (i, &rate) in table.character[19].iter().enumerate() {
        assert_eq!(attributes.scaling(i), f64::from(rate));
    }
    let world = WorldMap::load(&assets.pvf, 14)?;
    let select = SelectDungeon {
        dungeon_index: 100,
        dungeon_difficulty: 0,
        mode: 1,
    };
    assert!(DungeonEntry::select(&assets.pvf, &world, 20, select).is_err());
    let maps = MapCatalog::load(&assets.pvf)?;
    let mut canvas = Canvas::desktop()?;
    let mut font = Font::new(assets.font()?)?;
    let mut loaded = std::collections::BTreeSet::new();
    let layout = scene.entry.layout().context("missing layout")?;
    assert_eq!(layout.rooms.len(), 7);
    let rooms: Vec<_> = layout
        .rooms
        .iter()
        .flat_map(|r| r.maps.iter().map(|&index| (r.position, index)))
        .collect();
    for (position, map_index) in rooms {
        let (monsters, _) = maps.monster_rows(&scene.entry, map_index, 1, 10000, &[])?;
        let start = StartMap {
            position,
            map_random_seed: 0,
            dungeon_flags: 0,
            info: MapInfo::Create(MapCreateInfo {
                map_index,
                monsters,
                items: vec![],
                hell_enabled: 0,
            }),
        };
        let mut room =
            scene
                .entry
                .layout()
                .unwrap()
                .room(&assets.pvf, &maps, scene.entry.script(), start)?;
        scene.world = MapScene::load_dungeon(&mut assets, &maps, &mut room)
            .with_context(|| format!("MAP {map_index}"))?;
        scene.combat = combat::RoomCombat::load(&mut assets, &maps, &room, false, 0)
            .with_context(|| format!("monsters {map_index}"))?;
        scene
            .combat
            .battle
            .install_control(active.actor_id, None, 0);
        *scene.entry.loading_room()? = room;
        scene.bind_map_contents(&active)?;
        scene.scene(&mut assets, &mut font, &active)?.render(
            &mut assets,
            &mut font,
            &mut canvas,
        )?;
        assert!(canvas.pixels.iter().any(|&p| p != canvas.pixels[0]));
        loaded.insert(map_index);
    }
    assert_eq!(loaded, (12000..=12019).filter(|i| *i != 12009).collect());
    Ok(())
}
