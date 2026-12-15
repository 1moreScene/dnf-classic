//! 离屏核对各 TWN 的跨城过场，直接安装测试落点，不改变正式入口的通关和公会限制。
use anyhow::{Context, Result, ensure};
use dnf_client::{assets::Assets, canvas::Canvas, font::Font, town::TownScene};
use dnf_protocol::town::AreaState;
use dnf_pvf::{
    appearance::numbered_paths,
    town::{Map, Town},
};
use serde_json::json;
use std::path::{Path, PathBuf};

/// 为全部登记区域构造落点，每次跨城都使用实际换区和场景绘制入口。
fn main() -> Result<()> {
    let out = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .context("missing output directory")?,
    );
    std::fs::create_dir_all(&out)?;
    let mut assets = Assets::open(Path::new("dnf-client"))?;
    for name in ["town", "town-object", "town-area"] {
        assets.mount(&format!("{name}-resources.json"))?;
    }
    let mut canvas = Canvas::new(640, 480)?;
    let mut font = Font::new(assets.font()?)?;
    let mut entries = Vec::new();
    for number in numbered_paths(&assets.pvf.read("town/town.lst")?)?.into_keys() {
        let town = number.try_into()?;
        for area in Town::load(&assets.pvf, town)?.areas {
            let (_, map) = Map::load(&assets.pvf, &area)?;
            let [x, y, w, h] = *map
                .virtual_movable_area
                .first()
                .context("no movable area")?;
            entries.push(AreaState {
                actor_id: 1,
                town,
                area: area.id,
                position: [(x + w / 2).try_into()?, (y + h / 2).try_into()?],
                direction: 5,
            });
        }
    }
    let mut results = Vec::new();
    let mut saved = std::collections::BTreeSet::new();
    for target in &entries {
        let from = entries
            .iter()
            .find(|e| e.town != target.town)
            .context("no other town")?;
        let mut town = TownScene::enter(&mut assets, from.clone())?;
        ensure!(!town.showing_cutscene(), "no source area on login");
        town.change_area(&mut assets, target.clone())?;
        let mut picture = town
            .cutscene_scene(&mut assets)?
            .context("missing cross-town cutscene")?;
        picture.render(&mut assets, &mut font, &mut canvas)?;
        let path = out.join(format!("{}.png", target.town));
        if saved.insert(target.town) {
            canvas.save(&path)?;
        }
        let cut = serde_json::to_value(&town)?["cutscene"].take();
        ensure!(
            town.advance_cutscene(2100) && !town.showing_cutscene(),
            "cutscene end"
        );
        town.change_area(&mut assets, target.clone())?;
        ensure!(!town.showing_cutscene(), "duplicate area");
        // 同城安装新地图后，街景标题从已播放的 2100 毫秒处继续，不会跟随新地图重新计时。
        ensure!(!town.advance_cutscene(2999), "early title end");
        ensure!(
            town.advance_cutscene(3000) == cut["title"].is_string(),
            "title lifetime"
        );
        town.change_area(&mut assets, from.clone())?;
        ensure!(town.showing_cutscene(), "return across towns");
        results.push(json!({"town":target.town, "area":target.area, "cutscene":cut}));
    }
    serde_json::to_writer(std::io::stdout(), &results)?;
    Ok(())
}
