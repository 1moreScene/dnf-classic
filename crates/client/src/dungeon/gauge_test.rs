use super::*;
use dnf_game::{
    dungeon::{
        MapCatalog, Room,
        battle::MonsterDifficulty,
    },
    world::CNRDMap,
};
use dnf_protocol::dungeon::{MapCreateInfo, MapInfo, MapMonster, StartMap};
use dnf_pvf::{town::dungeon::DungeonScript, ui::Document};
use std::path::Path;

/// 对照原指令记录的逻辑宽度、半血时的取整、裁剪右边界与首尾两张 IMG。
#[test]
fn native_frames() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let assets = Assets::open(&root)?;
    let tables = dnf_pvf::monster::MonsterTables::load(&assets.pvf)?;
    let rows: Vec<serde_json::Value> = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/resources/evidence/monster-health.json"
    )))?;
    for row in rows {
        let n = |key: &str| row[key].as_i64().unwrap() as i32;
        let hp = n("hp");
        let total = extent(hp, tables.row(0, n("basis"))?[5]);
        let width = total.min(WIDTH);
        assert_eq!(
            row["gauge"],
            serde_json::json!([total, width, interpolate(total, hp / 2, hp)])
        );
        let f = Frame::for_type(n("kind") as u8);
        let right = f.x + width;
        assert_eq!(
            row["frame"],
            serde_json::json!([[0, 0, right, 480], f.back, [right, f.cap[0], f.cap[1]]])
        );
    }
    Ok(())
}

/// 以真实 MOB、中文表及打包的 IMG 离屏绘制四类目标，逐次检查受击、回血和注销显示。
#[test]
fn render_monsters() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    assets.mount("town-player-resources.json")?;
    assets.mount("dungeon-monster-hud.json")?;
    let mut font = Font::new(assets.font()?)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    let map_index = 3;
    let entry = &maps.maps[&map_index];
    let mut room = Room {
        shadow_type: Default::default(),
        monster_difficulty: MonsterDifficulty::new(&DungeonScript::load(&assets.pvf, 1)?, 0)?,
        map_index,
        gates: vec![],
        start_area: None,
        collision: CNRDMap::load(&assets.pvf, &entry.path, &entry.map)?,
        start: StartMap {
            position: [0; 2],
            map_random_seed: 0,
            dungeon_flags: 0,
            info: MapInfo::Create(MapCreateInfo {
                map_index,
                items: vec![],
                hell_enabled: 0,
                monsters: (0..4)
                    .map(|kind| MapMonster {
                        prefix: 0,
                        list_index: 0,
                        monster_unique_id: 10000 + u16::from(kind),
                        monster_index: entry.map.dungeon.placement(0).unwrap().index as u16,
                        monster_level: if kind == 3 { 4 } else { 1 },
                        monster_type: kind,
                        is_box_monster: 0,
                        box_index: 0,
                    })
                    .collect(),
            }),
        },
    };
    let mut world = crate::town::MapScene::load_dungeon(&mut assets, &maps, &mut room)?;
    let combat = RoomCombat::load(&mut assets, &maps, &room, false, 0)?;
    let battle = &combat.battle;
    let mut labels = std::collections::BTreeSet::new();
    for (index, m) in battle.monsters.iter().enumerate() {
        let mut g = MonsterGauge::new(&assets, m, m.hp, battle.gauge_reference_hp, 0)?;
        assert!(labels.insert(g.label.clone()));
        assert!(g.face.is_some() && !g.icons.is_empty());
        assert!(g.advance(m.hp * 3 / 4, 0));
        assert!(g.advance(m.hp / 2, 150));
        assert_eq!(g.history.trails.len(), 2);
        if g.kind == 3 {
            assert!(g.layers() > 1);
        }
        crate::town::mobile::configure(16, 9);
        let mut scene = Scene::from_document(
            "monster_hp",
            Document {
                encoding: "utf-8-bom",
                controls: vec![],
            },
            &mut assets,
        )?;
        scene.enable_wide_preview();
        // 同一 MOB 的四个实例在首次命中之前就按通知类型决定头顶姓名。
        let [x, y] = world.screen_position(m.position(), dnf_pvf::town::Layer::Normal);
        world.camera[0] += x - 320;
        world.camera[1] += y - 320;
        combat.draw(&mut scene, &mut assets, &world, &mut font, index, 0, &[])?;
        let [kind, uid] = m.identity();
        let names = scene.find_all(&format!("mob-{kind}-{uid}-name"));
        assert_eq!(names.len(), usize::from(g.kind != 0));
        if let Some(&id) = names.first() {
            let state = scene.state(id)?;
            let height = assets.animation(m.idle_body())?.frames[0].bounds(&mut assets, 1.)?.top;
            let [x, _] = world.screen_position(m.position(), dnf_pvf::town::Layer::Normal);
            assert_eq!(state.position, [x - 75, 290 - height]);
            let name = state.text.as_deref().unwrap();
            if g.kind == 3 {
                assert_eq!(name, assets.strings.getStr(873)?.replace("%s", &assets.script_text(&m.display().name)?));
            }
            assert_eq!(g.label, format!("Lv{} {name}", m.info.monster_level));
        }
        g.draw(&mut scene, &mut assets, &mut font, None)?;
        let mut canvas = crate::canvas::Canvas::mobile()?;
        scene.render(&mut assets, &mut font, &mut canvas)?;
        if let Some(&id) = names.first() {
            let [x, y] = scene.state(id)?.position;
            let left = (x + canvas.ime_origin_x()) as usize;
            let y = y as usize;
            let color = if g.kind == 1 { 0xb36bff } else { 0xff00f0 };
            assert!(canvas.pixels.chunks_exact(canvas.width).skip(y).take(font.height as usize)
                .any(|row| row[left..left + 180].contains(&color)));
            let properties = scene.find_all(&format!("mob-{kind}-{uid}-name-property-0"));
            assert_eq!(properties.len(), usize::from(matches!(g.kind, 1 | 2)));
            if let Some(&line) = properties.first() {
                let state = scene.state(line)?;
                assert_eq!(state.text.as_deref(), Some(assets.strings.getStr(1590)?));
                assert_eq!(state.position, [x, y as i32 - 15]);
                assert!(canvas.pixels.chunks_exact(canvas.width).skip(y - 15).take(font.height as usize)
                    .any(|row| row[left..left + 180].contains(&0xffffff)));
            }
        }
        assert_ne!(canvas.pixels[57 * canvas.width + 50], canvas.pixels[0]);
        if let Some(output) = std::env::var_os("DNF_MONSTER_HUD_OUTPUT") {
            let path = Path::new(&output).join(format!("gauge-{}.png", g.kind));
            if !path.exists() {
                canvas.save(&path)?;
            }
        }
        // 对比整组控件，包含头像、描边文字、分类图标、拖尾和多层计数。
        for (w,h) in [(2560,1456),(2400,1080)] {
            use crate::town::mobile;
            mobile::configure(w,h);
            let mut wide=Scene::from_document("monster_hp", Document {
                encoding:"utf-8-bom",controls:vec![],
            }, &mut assets)?;
            wide.enable_wide_preview();
            g.draw(&mut wide,&mut assets,&mut font,None)?;
            let first=scene.find("monster_hp_back")?.index();
            assert_eq!(wide.states.len(), scene.states.len()-first);
            for (a,b) in wide.states.iter().zip(&scene.states[first..]) {
                assert_eq!(
                    [a.position[0]+mobile::inset(),a.position[1]],
                    [b.position[0]+canvas.ime_origin_x(),b.position[1]]
                );
            }
            let mut c=crate::canvas::Canvas::mobile()?;
            c.begin_frame();
            wide.render_frame(&mut assets,&mut font,&mut c)?;
            c.finish_frame();
            assert_ne!(c.pixels[57*c.width+50],c.pixels[0]);
            if let Some(folder)=std::env::var_os("DNF_WIDE_CASES") {
                c.save(&Path::new(&folder).join(format!("hp-{}-{w}.png",g.kind)))?;
            }
        }
        assert!(g.advance(m.hp, 200));
        assert!(g.history.trails.is_empty());
        assert!(g.advance(0, 300));
        assert!(g.advance(0, 1299));
        assert!(!g.advance(0, 7000));
    }
    Ok(())
}
