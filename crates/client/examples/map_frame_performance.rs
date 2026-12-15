//! 扫描原登记地图的窗口性能；复用现有场景、粒子、角色、HUD 和窗口消费者。
use anyhow::{Context, Result};
use dnf_client::{
    assets::Assets, canvas::Canvas, font::Font, game_ui::GameUi, scene::Scene, town::TownScene,
    window::Controller, worldmap::Selection,
};
use dnf_protocol::{Character, player::PlayerData, town::AreaState};
use dnf_pvf::{
    appearance::numbered_paths,
    town::{Map, Town, WorldMap},
};
use serde::Deserialize;
use std::{collections::BTreeMap, path::Path};

#[derive(Deserialize)]
struct Case {
    town: u8,
    area: u8,
    position: [u16; 2],
    worldmap: Option<i32>,
}

struct MapController {
    world: TownScene,
    ui: GameUi,
    character: Character,
    selection: Option<Selection>,
    pointer: [i32; 2],
}

impl MapController {
    /// 用公共对象排序和窗口管理器构建地图，重建续接与正式入口相同的时间和输入。
    fn build(&mut self, assets: &mut Assets, font: &mut Font) -> Result<Scene> {
        let mut scene = self
            .world
            .scene_with_character(assets, font, &self.character)?;
        self.ui
            .build(&mut scene, assets, font, &self.character, None)?;
        if let Some(selection) = &mut self.selection {
            selection.build(&mut scene, assets, font)?;
        }
        Ok(scene)
    }
}

impl Controller for MapController {
    /// 按真实窗口时钟推进粒子和光圈；粒子改变时重建共同场景，不用固定 tick 替代帧率。
    fn update(&mut self, scene: &mut Scene, assets: &mut Assets, font: &mut Font) -> Result<bool> {
        if self.world.advance_particles(assets, scene.elapsed_ms())? {
            let mut next = self.build(assets, font)?;
            next.inherit_animations(scene)?;
            next.inherit_window_input(scene);
            *scene = next;
        }
        self.world.update_character(scene)?;
        scene.pointer_move(Some(self.pointer), font)?;
        if let Some(selection) = &mut self.selection {
            selection.update(scene)?;
        }
        scene.drain_events();
        Ok(false)
    }
}

/// 从已登记 TWN/MAP 的移动矩形列出两个实际落点；不为测试给正式会话解锁地图。
fn list(assets: &Assets) -> Result<()> {
    let mut cases = BTreeMap::new();
    let mut first = None;
    for id in numbered_paths(&assets.pvf.read("town/town.lst")?)?.into_keys() {
        let town = u8::try_from(id)?;
        for area in Town::load(&assets.pvf, town)?.areas {
            let (path, map) = Map::load(&assets.pvf, &area)?;
            let [x, y, w, h] = *map
                .virtual_movable_area
                .first()
                .context("missing virtual area")?;
            let center: [u16; 2] = [(x + w / 2).try_into()?, (y + h / 2).try_into()?];
            let [x, y, w, h] = *map
                .virtual_movable_area
                .iter()
                .max_by_key(|[x, y, w, h]| x + w + y + h)
                .context("missing virtual area")?;
            let far: [u16; 2] = [(x + w - 1).try_into()?, (y + h - 1).try_into()?];
            first.get_or_insert((town, area.id, center));
            for (label, position) in [("center", center), ("far", far)] {
                cases.insert(
                    format!("town-{town}-{}-{label}", area.id),
                    serde_json::json!({
                    "town":town,"area":area.id,"position":position,"path":path,"worldmap":null}),
                );
            }
        }
    }
    let (town, area, position) = first.context("town register empty")?;
    for id in numbered_paths(&assets.pvf.read("worldmap/worldmap.lst")?)?.into_keys() {
        let id = i32::try_from(id)?;
        WorldMap::load(&assets.pvf, id)?;
        cases.insert(
            format!("worldmap-{id}"),
            serde_json::json!({"town":town,"area":area,"position":position,"worldmap":id}),
        );
    }
    serde_json::to_writer_pretty(std::io::stdout(), &cases)?;
    Ok(())
}

/// 使用真实隔离会话导出的角色和 USERINFO 数据，不创建新的游戏参数或素材。
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let mut assets = Assets::open(Path::new("dnf-client"))?;
    if args.first().is_some_and(|v| v == "--list") {
        return list(&assets);
    }
    let source: serde_json::Value = serde_json::from_slice(&std::fs::read(
        args.first().context("snapshot path required")?,
    )?)?;
    let case: Case =
        serde_json::from_slice(&std::fs::read(args.get(1).context("case path required")?)?)?;
    let selected = source["flow"]["selected"]
        .as_u64()
        .context("selected character missing")? as usize;
    let character: Character =
        serde_json::from_value(source["flow"]["characters"][selected].clone())?;
    let data: PlayerData = serde_json::from_value(source["game_ui"]["data"].clone())?;
    assets.load_chinese_numbered_strings()?;
    for name in [
        "town-resources.json",
        "town-object-resources.json",
        "town-area-resources.json",
        "town-player-resources.json",
    ] {
        assets.mount(name)?;
    }
    GameUi::mount(&mut assets)?;
    let mut font = Font::new(assets.font()?)?;
    let mut world = TownScene::enter(
        &mut assets,
        AreaState {
            actor_id: data.actor_id.context("actor missing")?,
            town: case.town,
            area: case.area,
            position: case.position,
            direction: source["town"]["entry"]["direction"]
                .as_u64()
                .context("direction missing")?
                .try_into()?,
        },
    )?;
    world.prepare_player(&mut assets, &character)?;
    let mut ui = GameUi::default();
    ui.bind(data);
    let mut selection = None;
    let mut pointer = [590, 10];
    if let Some(id) = case.worldmap {
        let declaration = WorldMap::load(&assets.pvf, id)?;
        // 与既有 town_area_probe 一致，完整条件集合仅用于原登记素材扫描。
        let dungeons = declaration.visible_dungeons(&assets.pvf, |_| true)?;
        let level = dungeons
            .iter()
            .map(|d| d.minimum_required_level)
            .max()
            .context("worldmap empty")?
            .try_into()?;
        let mut value = Selection::load(&assets, id, level, 0)?;
        value.dungeons = dungeons;
        value.select(0);
        pointer = value.dungeons[0].worldmap_info[1];
        selection = Some(value);
    }
    let mut controller = MapController {
        world,
        ui,
        character,
        selection,
        pointer,
    };
    let mut scene = controller.build(&mut assets, &mut font)?;
    if controller.selection.is_some() {
        scene.advance(1400);
    }
    controller.update(&mut scene, &mut assets, &mut font)?;
    let mut canvas = Canvas::new(640, 480)?;
    scene.render(&mut assets, &mut font, &mut canvas)?;
    dnf_client::window::open_controlled(
        assets,
        font,
        scene,
        canvas,
        false,
        None,
        Some(Box::new(controller)),
    )?;
    Ok(())
}
