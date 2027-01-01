//! 通过两塔的实际入口和楼层通知复核地图挂旗与右上标题。
use super::*;
use crate::{canvas::Canvas, font::Font};
use dnf_protocol::dungeon::{MapCreateInfo, Notification, SelectDungeon};
use dnf_pvf::town::WorldMap;

/// 每层使用本层 MAP 的原始锚点，检查附层顺序、隔位零和两座塔的单房标题。
#[test]
fn tower_floor_banners() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::desktop()?;
    let (mut dungeon, active) = room_fixture_test::setup(&mut assets, 0)?;
    assert!(dungeon.title(&assets)?.ends_with(" - 普通"));
    dungeon.entry = DungeonEntry::tutorial(&assets.pvf, 1)?;
    let tutorial_name = assets.script_text(dungeon.entry.script().name.as_ref().unwrap())?;
    assert_eq!(dungeon.title(&assets)?, tutorial_name);
    let maps = MapCatalog::load(&assets.pvf)?;
    let gate = WorldMap::load(&assets.pvf, 100)?;
    let (owner, doc) = PassiveObjectDocument::load(&assets.pvf, 5108)?;
    for (dungeon_index, title, total) in [(11000, "死亡之塔", 45), (11001, "迷妄之塔", 25)]
    {
        dungeon.entry = DungeonEntry::select(
            &assets.pvf,
            &gate,
            60,
            SelectDungeon {
                dungeon_index,
                dungeon_difficulty: 0,
                mode: 0,
            },
        )?;
        let info = dungeon.entry.tower_info().unwrap().frame()?;
        dungeon.entry.notify(&assets.pvf, &maps, &info)?;
        assert_eq!(dungeon.title(&assets)?, title);
        for floor in 1..=total {
            let (expected, map_index, _) = dungeon.entry.next_tower_map().unwrap();
            assert_eq!(floor, expected);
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
            dungeon.entry.notify(&assets.pvf, &maps, &frame)?;
            dungeon.world = MapScene::load_entry(&mut assets, &maps, &mut dungeon.entry)
                .with_context(|| format!("载入 MAP {map_index}"))?;
            dungeon.entry.release_loading()?;
            let world = &dungeon.world;
            let mut objects = world.objects.iter().filter(|o| o.id == 5108);
            let banner = objects.next().context("missing CNBannerObject")?;
            assert!(objects.next().is_none());
            let [x, y, z] = banner.position;
            let layers = &banner.animations;
            assert_eq!(
                layers[0].path,
                relative(&owner, doc.basic_motion.as_ref().unwrap())?
            );
            assert_eq!(layers[0].position, [x, y, z]);
            let digits = floor.to_string();
            assert_eq!(layers.len(), 1 + digits.len());
            for (n, digit) in digits.bytes().enumerate() {
                let layer = &layers[digits.len() - n];
                assert_eq!(
                    layer.path,
                    relative(&owner, &doc.motions[usize::from(digit - b'0')])?
                );
                assert_eq!(layer.layer, layers[0].layer);
                let dx = if digits.len() == 1 { 0 } else { [-12, 12][n] };
                assert_eq!(layer.position, [x + dx, y, z]);
            }
            let mut scene = world
                .scene(&mut assets)
                .with_context(|| format!("创建 MAP {map_index} 场景"))?;
            scene.enable_wide_preview();
            dungeon.draw_minimap(&mut scene, &mut assets, &active, 0)?;
            let panel = scene.find("dungeon-title")?;
            assert_eq!(scene.visual_clips[&panel.index()][3], 23);
            assert!(scene.find("minimap-player").is_err());
            assert!(scene.find("dungeon-map-toggle").is_err());
            scene
                .render(&mut assets, &mut font, &mut canvas)
                .with_context(|| format!("绘制 MAP {map_index}"))?;
            if matches!(floor, 1 | 9 | 10) || floor == total {
                if floor == 10
                    && let Some(dir) = std::env::var_os("DNF_TOWER_HUD_PREVIEW")
                {
                    canvas.save(&std::path::PathBuf::from(dir).join(format!("{map_index}.png")))?;
                }
                let visible = canvas.pixels.clone();
                let first = world.map.animations.len()
                    + world
                        .objects
                        .iter()
                        .take_while(|o| o.id != 5108)
                        .map(|o| o.animations.len())
                        .sum::<usize>();
                for i in 1..layers.len() {
                    let digit =
                        scene.map_animations[first + i].context("missing banner animation")?;
                    scene.set_alpha(digit, 0)?;
                }
                scene.render(&mut assets, &mut font, &mut canvas)?;
                assert!(
                    visible != canvas.pixels,
                    "MAP {map_index} 隐藏层数后画面没有变化"
                );
            }
        }
        assert!(dungeon.entry.next_tower_map().is_none());
    }
    Ok(())
}
