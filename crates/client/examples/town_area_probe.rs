//! Python 验证入口。只读登记表，使用生产场景和选择逻辑，不连接游戏账号。
use anyhow::{Context, Result, ensure};
use dnf_client::{
    assets::Assets, canvas::Canvas, font::Font, town::TownScene, worldmap::Selection,
};
use dnf_game::town::{Destination, destination, gate_at};
use dnf_protocol::town::AreaState;
use dnf_pvf::{
    appearance::numbered_paths,
    town::{Map, Town, WorldMap},
};
use serde_json::json;
use std::path::PathBuf;

/// 遍历所有区域，分别记录网络坐标、通行修正、门边界及首尾镜头的绘制结果。
fn main() -> Result<()> {
    let folder = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .context("output directory required")?,
    );
    std::fs::create_dir_all(folder.join("info"))?;
    let mut assets = Assets::open(std::path::Path::new("dnf-client"))?;
    for name in [
        "town-resources.json",
        "town-object-resources.json",
        "town-area-resources.json",
    ] {
        assets.mount(name)?;
    }
    assets.load_chinese_numbered_strings()?;
    let mut canvas = Canvas::desktop()?;
    let mut font = Font::new(assets.font()?)?;
    let mut areas = Vec::new();
    let mut worldmaps = Vec::new();
    for id in numbered_paths(&assets.pvf.read("town/town.lst")?)?.into_keys() {
        let town = u8::try_from(id)?;
        for area in Town::load(&assets.pvf, town)?.areas {
            let (path, map) = Map::load(&assets.pvf, &area)?;
            let [x, y, w, h] = *map
                .virtual_movable_area
                .first()
                .context("missing virtual area")?;
            let entry = AreaState {
                actor_id: 1,
                town,
                area: area.id,
                position: [(x + w / 2).try_into()?, (y + h / 2).try_into()?],
                direction: 5,
            };
            let mut scene = TownScene::enter(&mut assets, entry.clone())?;
            let mut gates = Vec::new();
            for gate in &map.town_movable_area {
                let [x, y, w, h, _, _] = *gate;
                let hits = [[x, y], [x + w - 1, y + h - 1], [x + w, y], [x, y + h]]
                    .map(|p| gate_at(&map, p));
                // 全通关只用于遍历反向门；生产会话独立验证未通关、任务及公会限制。
                let target = match destination(&assets.pvf, &entry, *gate, |_| true)? {
                    Destination::Area(target) => {
                        let (_, reverse) = Map::load(
                            &assets.pvf,
                            Town::load(&assets.pvf, target.town)?.area(target.area)?,
                        )?;
                        let collision = dnf_game::world::CNRDMap {
                            original_gate_cells: Default::default(),
                            tiles: vec![],
                            extended_tiles: vec![],
                            virtual_movable_area: reverse.virtual_movable_area,
                            passive_objects: vec![],
                        };
                        let adjusted =
                            collision.town_entry_position(target.position.map(i32::from));
                        json!({"entry":target,"adjusted":adjusted})
                    }
                    Destination::WorldMap(id) => json!({"worldmap":id}),
                    Destination::MissingReturnGate => json!({"missing_return":true}),
                    Destination::GuildAgit => json!({"guild":true}),
                    Destination::RequiresClear { .. } => unreachable!(),
                };
                gates.push(json!({"target":target,"hits":hits}));
            }
            let mut view = scene.scene(&mut assets)?;
            view.render(&mut assets, &mut font, &mut canvas)?;
            ensure!(
                canvas.pixels.iter().any(|p| *p != canvas.pixels[0]),
                "empty {path}"
            );
            canvas.save(&folder.join(format!("{town}-{}.png", area.id)))?;
            if area.kind == "[dungeon gate]" {
                let id = area.parameters[0];
                if !worldmaps.iter().any(|m: &serde_json::Value| m["id"] == id) {
                    let wd = WorldMap::load(&assets.pvf, id)?;
                    let all = wd.visible_dungeons(&assets.pvf, |_| true)?;
                    for d in &all {
                        for frame in 0..=7 {
                            assets.sprite(&d.image, frame)?;
                        }
                    }
                    let level = all
                        .iter()
                        .map(|d| d.minimum_required_level)
                        .max()
                        .context("empty WDM")?
                        .try_into()?;
                    // 预览所有登记入口，包括有任务条件的入口。
                    let mut select = Selection::load(&assets, id, level, 0, |_| true)?;
                    for i in 0..select.dungeons.len() {
                        select.select(i);
                        let mut overlay = scene.scene(&mut assets)?;
                        select.build(&mut overlay, &mut assets, &mut font)?;
                        overlay.advance(1400);
                        select.update(&mut overlay)?;
                        overlay.render(&mut assets, &mut font, &mut canvas)?;
                        if i == 0 {
                            canvas.save(&folder.join(format!("worldmap-{id}.png")))?;
                        }
                        let [x, y] = select.dungeons[i].worldmap_info[1];
                        overlay.pointer_move(Some([x, y]), &mut font)?;
                        select.update(&mut overlay)?;
                        overlay.render(&mut assets, &mut font, &mut canvas)?;
                        canvas.save(
                            &folder
                                .join("info")
                                .join(format!("{}.png", select.dungeons[i].id)),
                        )?;
                    }
                    worldmaps.push(json!(select));
                }
            }
            scene.follow([u16::MAX; 2]);
            let mut view = scene.scene(&mut assets)?;
            view.advance(500);
            view.render(&mut assets, &mut font, &mut canvas)?;
            areas.push(json!({"town":town,"area":area.id,"path":path,"gates":gates,"end_camera":scene.camera,"rows":scene.collision_map().extension_rows()}));
        }
    }
    serde_json::to_writer(
        std::io::stdout(),
        &json!({"areas":areas,"worldmaps":worldmaps}),
    )?;
    Ok(())
}
