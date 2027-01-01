//! 首次入塔和后续换层都要从当前 MAP 实例化死神。
use super::*;
use crate::{
    canvas::Canvas,
    font::Font,
    game_ui::GameUi,
    scene::{EventKind, UiEvent},
};
use dnf_game::global::animation::{GetAniFrameNumber, GetAnimationFrameIndex, GetFrameStartTime};
use dnf_protocol::dungeon::{MapCreateInfo, Notification, SelectDungeon};
use dnf_pvf::town::WorldMap;

/// 只保留本层 MAP 和固定对象，使 NPC 的首帧与动画能单独复核。
fn floor_frame(floor: u16, map_index: u16) -> Result<dnf_protocol::Frame> {
    Ok(Notification::StartDeathTowerMap {
        floor,
        map_random_seed: u32::from(map_index),
        map: MapCreateInfo {
            map_index,
            monsters: vec![],
            items: vec![],
            hell_enabled: 0,
        },
    }
    .frame()?)
}

/// 连续走完两塔，检查位置、朝向、重建的动画时钟、实际可见像素和结算去重。
#[test]
fn tower_map_npcs() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::desktop()?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let gate = WorldMap::load(&assets.pvf, 100)?;
    for (dungeon_index, total) in [(11000, 45), (11001, 25)] {
        let (base, mut active) =
            benchmark_room::setup_level(&mut assets, 0, 0, benchmark_room::LORIEN, 27675, 60)?;
        let mut entry = DungeonEntry::select(
            &assets.pvf,
            &gate,
            60,
            SelectDungeon {
                dungeon_index,
                dungeon_difficulty: 0,
                mode: 0,
            },
        )?;
        entry.notify(&assets.pvf, &maps, &entry.tower_info().unwrap().frame()?)?;
        let (floor, mut map_index, _) = entry.next_tower_map().unwrap();
        assert_eq!(floor, 1);
        entry.notify(&assets.pvf, &maps, &floor_frame(floor, map_index)?)?;
        let mut room = DungeonScene::load(
            &mut assets,
            entry,
            &maps,
            &mut active,
            base.view.character.clone(),
            0,
            0,
        )?;
        let mut data = Default::default();
        for n in 1..=total {
            let now = i32::from(n - 1) * 2000;
            if n > 1 {
                let (next, index, _) = room.entry.next_tower_map().unwrap();
                assert_eq!(next, n);
                map_index = index;
                room.change_room(
                    &mut assets,
                    &maps,
                    &floor_frame(n, index)?,
                    &mut active,
                    &mut data,
                    now,
                )?;
            }
            room.entry.release_loading()?;
            room.advance_npcs(now)?;
            let map = &maps.maps[&map_index].map;
            assert_eq!(map.kind.as_deref(), Some("[normal]"));
            assert_eq!(map.npcs.len(), 1);
            assert_eq!(room.npcs.len(), 1, "MAP {map_index}");
            let npc = &room.npcs[0];
            assert!(npc.from_map && !npc.right);
            assert_eq!(npc.position, map.npcs[0].position);
            assert_eq!((npc.index, npc.uid, npc.alpha), (1001, 0, 255));
            assert_eq!(GetAniFrameNumber(&npc.clock), 8);
            assert_eq!(GetAnimationFrameIndex(&npc.clock), Some(0));
            let next = GetFrameStartTime(&npc.clock, 1);
            let mut scene = room.scene(&mut assets, &mut font, &active)?;
            scene.enable_wide_preview();
            let id = scene.find("map-npc-0")?;
            assert!(
                scene
                    .town_npcs
                    .iter()
                    .any(|target| target.control == id && target.index == Some(1001))
            );
            scene.render(&mut assets, &mut font, &mut canvas)?;
            if (n == 1 || n == total)
                && let Some(dir) = std::env::var_os("DNF_TOWER_NPC_PREVIEW")
            {
                canvas.save(&std::path::PathBuf::from(dir).join(format!("{map_index}.png")))?;
            }
            if n == 1 {
                // 点击只打开服务菜单，不能替角色决定修理或出售。
                let mut ui = GameUi::default();
                let click = UiEvent {
                    control: id,
                    name: "map-npc-0".into(),
                    kind: EventKind::Clicked,
                    window_generation: None,
                };
                let (handled, repair) =
                    ui.npc_events(&mut assets, &mut scene, &[click], &active, &mut None)?;
                assert!(handled && repair.is_none() && !ui.shop_open());
                assert_eq!(ui.selected_npc(), Some(1001));
            }
            let visible = canvas.pixels.clone();
            scene.set_alpha(id, 0)?;
            scene.render(&mut assets, &mut font, &mut canvas)?;
            assert!(visible != canvas.pixels, "MAP {map_index} 死神不可见");
            room.advance_npcs(now + next + 1)?;
            assert_eq!(GetAnimationFrameIndex(&room.npcs[0].clock), Some(1));
        }
        assert!(room.entry.next_tower_map().is_none());
        room.place_result_npcs(&assets.pvf, &active, 100000)?;
        assert_eq!(room.npcs.len(), 1);
    }
    Ok(())
}

/// 复用一套已加载的角色和地形，仅替换实图 NPC 声明，普通剧情人物和决斗场不接收商店点击。
#[test]
fn dungeon_map_npc_scope() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let mut font = Font::new(assets.font()?)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let (mut room, active) = room_fixture_test::setup(&mut assets, 0)?;
    let arena = DungeonEntry::pvp(
        50035,
        room.world.collision_map().clone(),
        [0; 4],
        1,
        room.world.shadow_type,
    );
    for index in [
        16, 1614, 2828, 6220, 45000, 45001, 45002, 61000, 50025, 50035, 50036, 13,
    ] {
        let map = &maps.maps[&index].map;
        room.world.map.npcs.clone_from(&map.npcs);
        room.world.map.kind.clone_from(&map.kind);
        room.npcs = map_npcs(&assets.pvf, &room.world, 0)?;
        if index == 13 {
            assert!(room.npcs.is_empty());
            room.place_result_npcs(&assets.pvf, &active, 0)?;
            assert_eq!(room.npcs.len(), 1);
            assert_eq!(room.npcs[0].index, 1000);
            continue;
        }
        let entry = if matches!(index, 50025 | 50035 | 50036) {
            &arena
        } else {
            &room.entry
        };
        assert!(!room.npcs.is_empty(), "MAP {index}");
        assert_eq!(room.npcs.len(), map.npcs.len());
        let mut scene = room.world.scene(&mut assets)?;
        for npc in &room.npcs {
            npc.draw(&mut scene, &mut assets, &room.world, entry, &mut font)?;
            let id = scene.find(&format!("map-npc-{}", npc.uid))?;
            assert!(!scene.town_npcs.iter().any(|target| target.control == id));
        }
    }
    Ok(())
}
