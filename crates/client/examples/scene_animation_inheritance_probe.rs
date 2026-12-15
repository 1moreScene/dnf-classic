//! 通过生产场景重建接口检查重复名称实例及时间轴所有者，不创建窗口。
use anyhow::Result;
use dnf_client::{
    assets::Assets,
    canvas::Canvas,
    font::Font,
    scene::{ControlId, Scene},
};
use dnf_pvf::ui::{Control, Document, Parameters};
use serde::Deserialize;
use serde_json::json;
use std::{
    io::{self, Read},
    path::Path,
};

#[derive(Deserialize)]
struct Entry {
    name: String,
    path: String,
    game_clock: bool,
    frame: usize,
    paused: bool,
}
#[derive(Deserialize)]
struct Case {
    old: Vec<Entry>,
    new: Vec<Entry>,
    elapsed_ms: u64,
    after_ms: u64,
    removed: Vec<usize>,
    #[serde(default)]
    removed_new: Vec<usize>,
}

/// 名称允许重复，返回每次创建的独立稳定句柄，防止验证自身也借名称合并实例。
fn create(entries: &[Entry], assets: &mut Assets) -> Result<(Scene, Vec<ControlId>)> {
    let mut scene = Scene::from_document(
        "inheritance",
        Document {
            encoding: "programmatic",
            controls: Vec::new(),
        },
        assets,
    )?;
    let mut ids = Vec::new();
    for entry in entries {
        let id = scene.add_control(
            Control::new(
                &entry.name,
                [0, 0],
                Parameters::Animation {
                    path: entry.path.clone(),
                },
            )?,
            assets,
        )?;
        scene.set_visible(id, false)?;
        if entry.game_clock {
            scene.use_game_animation(id, assets, false)?;
        }
        ids.push(id);
    }
    Ok((scene, ids))
}

/// 先保存旧场景的实际状态，再重建并推进新场景，Python 独立核对实例对应关系。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let cases: Vec<Case> = serde_json::from_str(&raw)?;
    let mut output = Vec::new();
    for case in cases {
        let mut assets = Assets::open(Path::new("dnf-client"))?;
        let mut font = Font::new(assets.font()?)?;
        let mut canvas = Canvas::new(4, 4)?;
        let (mut old, old_ids) = create(&case.old, &mut assets)?;
        old.advance(case.elapsed_ms);
        old.render(&mut assets, &mut font, &mut canvas)?;
        for (entry, id) in case.old.iter().zip(&old_ids) {
            old.seek_animation(*id, entry.frame)?;
            old.play_animation(*id, !entry.paused, false)?;
        }
        for index in case.removed {
            old.destroy(old_ids[index])?;
        }
        let before = old.render(&mut assets, &mut font, &mut canvas)?.states;
        let (mut next, new_ids) = create(&case.new, &mut assets)?;
        for index in case.removed_new {
            next.destroy(new_ids[index])?;
        }
        next.inherit_animations(&old)?;
        let inherited = next.render(&mut assets, &mut font, &mut canvas)?.states;
        next.advance(case.after_ms);
        let after = next.render(&mut assets, &mut font, &mut canvas)?.states;
        output.push(json!({"before":before,"inherited":inherited,"after":after}));
    }
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
