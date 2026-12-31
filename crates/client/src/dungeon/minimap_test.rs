/// 用真实通知 29 建立相邻房间再复用首房，核对两层的探索范围、闪烁和首领优先级。
#[test]
fn minimap_room_history() -> Result<()> {
    use super::{MapCatalog, room_fixture_test::setup};
    use dnf_protocol::dungeon::{MapCreateInfo, Notification, StartMap};
    use dnf_pvf::ui::Document;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut room, mut active) = setup(&mut assets, 0)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let first = room.combat.position;
    let layout = room.entry.layout().unwrap();
    let next = layout
        .rooms
        .iter()
        .find(|r| r.exits.contains(&first))
        .unwrap();
    let second = next.position;
    let map_index = next.maps[0];
    let mut ui = GameUi::default();
    ui.toggle_dungeon_map(&room)?;
    let handle = ui.manager.find(WINDOW).unwrap();
    let render =
        |room: &DungeonScene, active: &ActiveCharacter, assets: &mut Assets| -> Result<Scene> {
            let mut scene = Scene::from_document(
                "minimap",
                Document {
                    encoding: "utf-8-bom",
                    controls: vec![],
                },
                assets,
            )?;
            scene.enable_wide_preview();
            room.draw_minimap(&mut scene, assets, active, 50)?;
            room.draw_dungeon_map(&mut scene, assets, 50, ui.manager.window(handle)?, true)?;
            Ok(scene)
        };
    let count = |s: &Scene, prefix: &str| {
        s.document()
            .controls
            .iter()
            .filter(|c| c.name.starts_with(prefix))
            .count()
    };
    let initial = render(&room, &active, &mut assets)?;
    assert_eq!(count(&initial, "minimap-room-"), 1);
    assert_eq!(count(&initial, "dungeon-map-room-"), 2);
    assert_eq!(count(&initial, "minimap-overlay-"), 0);
    let mut data = Default::default();
    for (position, info, now) in [
        (
            second,
            MapInfo::Create(MapCreateInfo {
                map_index,
                monsters: vec![],
                items: vec![],
                hell_enabled: 0,
            }),
            500,
        ),
        (first, MapInfo::Reuse, 1000),
    ] {
        room.entry.release_loading()?;
        let start = StartMap {
            position,
            map_random_seed: 1,
            dungeon_flags: 0,
            info,
        };
        room.change_room(
            &mut assets,
            &maps,
            &Notification::StartMap(start).frame()?,
            &mut active,
            &mut data,
            now,
        )?;
        active.player.runtime.damage.clock = || 0;
        let lit = render(&room, &active, &mut assets)?;
        active.player.runtime.damage.clock = || 250;
        let dim = render(&room, &active, &mut assets)?;
        assert_eq!(room.entry.loaded_room(second).unwrap().map_index, map_index);
        assert_eq!(count(&lit, "dungeon-map-room-"), 3);
        assert_eq!(
            count(&lit, "minimap-room-"),
            1 + room
                .entry
                .layout()
                .unwrap()
                .rooms
                .iter()
                .find(|r| r.position == position)
                .unwrap()
                .exits
                .len()
        );
        let [x, y] = position.map(i32::from);
        let [left, top, _, _] = lit.control_windows.last().unwrap().rect;
        assert_eq!(
            lit.state(lit.find("dungeon-map-player")?)?.position,
            [left + 24 + x * 18, top + 22 + y * 18]
        );
        for control in &lit.document().controls {
            if !control.name.starts_with("minimap-room-") {
                continue;
            }
            let index = lit.find(&control.name)?.index();
            let Parameters::Image(a) = &lit.specs[index] else {
                panic!()
            };
            let Parameters::Image(b) = &dim.specs[index] else {
                panic!()
            };
            let delta = if control.name == "minimap-room-578-60" {
                0
            } else if b.sprite.frame == 120 {
                1
            } else {
                4
            };
            assert_eq!(a.sprite.frame, b.sprite.frame + delta);
        }
    }
    Ok(())
}

/// 以同一间洛兰房间对照桌面、16:9 和 20:9 的双层地图、窗口捕获和评分。
pub(crate) fn mobile_hud() -> Result<()> {
    use crate::{canvas::Canvas, font::Font, town::mobile};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut room, mut active) = super::room_fixture_test::setup(&mut assets, 0)?;
    for _ in 0..51 {
        room.combat.battle.score.attack(1,0,dnf_game::dungeon::score::ScoringHit {
            airborne:Some(false),back:false,counter:false,
        },false);
    }
    assets.options.game.0[12] = 1;
    let mut font = Font::new(assets.font()?)?;
    let mut ui = GameUi::default();
    ui.toggle_dungeon_map(&room)?;
    let handle = ui.manager.find(WINDOW).unwrap();
    let mut reference = Vec::new();
    for (w,h) in [(2560,1456),(1600,900),(2400,1080)] {
        let width = mobile::configure(w,h);
        let mut scene = Scene::from_document("minimap", dnf_pvf::ui::Document {
            encoding: "utf-8-bom", controls: vec![],
        }, &mut assets)?;
        scene.enable_wide_preview();
        room.draw_minimap(&mut scene, &mut assets, &active, 50)?;
        room.draw_score(&mut scene, &mut assets, &font, 100)?;
        let y = scene.state(scene.find("combo-digit-0")?)?.position[1];
        assert!(y>=crate::window::metrics::bottom(scene.hud_title_height,&font));
        room.draw_dungeon_map(&mut scene, &mut assets, 50, ui.manager.window(handle)?, true)?;
        let shift = width - crate::town::VIEW_WIDTH - mobile::inset();
        let controls = ["minimap-background","minimap-player","dungeon-map-toggle","dungeon-map-player",
            "game-window:dungeon-map:close","score-panel","score-grade","score-hits-0"];
        let [left,_,size,_] = scene.control_windows.last().unwrap().rect;
        let map_shift = left + size - 627;
        assert!(left + size < VIEW[0] + shift);
        let mut coords = Vec::new();
        for name in controls {
            let [x,y] = scene.state(scene.find(name)?)?.position;
            let dx = if matches!(name, "dungeon-map-player" | "game-window:dungeon-map:close") {
                map_shift
            } else { shift };
            coords.push([x-dx,y]);
        }
        if reference.is_empty() { reference = coords; } else { assert_eq!(coords,reference); }
        let mut c=Canvas::mobile()?;
        c.begin_frame();
        scene.render_frame(&mut assets, &mut font, &mut c)?;
        c.finish_frame();
        if let Some(dir)=std::env::var_os("DNF_WIDE_CASES") {
            c.save(&std::path::Path::new(&dir).join(format!("hud-{width}.png")))?;
        }
        let close=scene.find("game-window:dungeon-map:close")?;
        let [x,y]=scene.state(close)?.position;
        scene.pointer_move(Some([x+5,y+5]), &mut font)?;
        assert_eq!(scene.hit().map(|h| h.0),Some(close.index()));
        let toggle=scene.find("dungeon-map-toggle")?;
        let [x,y]=scene.state(toggle)?.position;
        scene.pointer_move(Some([x+5,y+5]), &mut font)?;
        assert_eq!(scene.hit().map(|h| h.0),Some(toggle.index()));
    }
    // 与截图对应的赫顿玛尔 6 号区域。使用原入口和测试角色组合完整城镇 HUD。
    if let Some(dir) = std::env::var_os("DNF_WIDE_CASES") {
        use crate::{town::TownScene,characters::CharacterFlow};
        GameUi::mount(&mut assets)?;
        let mut flow = CharacterFlow::new(&mut assets,&mut font,None)?;
        flow.state.channel=Some(dnf_protocol::channel::ChannelInfo{name:"洛兰".into(),number:1,group:0});
        let mut actor=room.view.character.clone();
        actor.name="剑士".into();
        for (town_id,area,position,name,w,h) in [
            (2,6,[337,239],"d_hendon",2400,1080),
            (3,4,[320,275],"sky_westcoast",2560,1456),
            (3,6,[535,282],"sky_westcoast2",2560,1456),
            (3,4,[320,275],"sky_westcoast",2400,1080),
            (3,6,[535,282],"sky_westcoast2",2400,1080),
        ] {
        mobile::configure(w,h);
        let mut town = TownScene::enter(&mut assets,dnf_protocol::town::AreaState {
            actor_id:active.actor_id, town:town_id, area, position, direction:5,
        })?;
        assert!(town.world.map_path.ends_with(&format!("{name}.map")));
        town.world.enable_mobile_town(&mut assets)?;
        town.prepare_player(&mut assets,&actor)?;
        let mut scene=town.scene_with_character(&mut assets,&mut font,&actor)?;
        flow.test_mobile_title(&mut scene,&mut assets,&mut font)?;
        GameUi::default().build(&mut scene,&mut assets,&mut font,&actor,Some(&active.status()))?;
        scene.update_skill_slots(&mut active.player)?;
        let mut c=Canvas::mobile()?;
        c.begin_frame();
        c.begin_text(w as usize,h as usize);
        scene.render_frame(&mut assets,&mut font,&mut c)?;
        c.finish_text();
        c.finish_frame();
        assert!(c.text_pixels().iter().any(|&p|p!=0));
        c.save_physical(&std::path::Path::new(&dir).join(format!("{name}-hud-{w}.png")))?;
        }
    }
    Ok(())
}
