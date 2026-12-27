//! 公共说明与父窗口层级的离屏探针，所有图像和说明词条沿用原素材。
use anyhow::{Context, Result};
use dnf_client::{assets::Assets, canvas::Canvas, font::Font, layout, scene::Scene};
use dnf_pvf::ui::Document;
use std::{env, fs, path::Path};

/// 用显式夹具创建两个父窗口，确认说明与所属窗口一起排序且无独立输入命中。
fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let input: serde_json::Value =
        serde_json::from_slice(&fs::read(args.first().context("input required")?)?)?;
    if let Some(template) = input["format"].as_str() {
        let arguments = input["arguments"]
            .as_array()
            .context("number arguments required")?
            .iter()
            .map(|value| value.as_f64().context("number required"))
            .collect::<Result<Vec<_>>>()?;
        serde_json::to_writer(
            std::io::stdout(),
            &dnf_client::help::format_numbers(template, &arguments)?,
        )?;
        return Ok(());
    }
    let mut assets = Assets::open(Path::new("dnf-client"))?;
    assets.load_chinese_numbered_strings()?;
    let mut font = Font::new(assets.font()?)?;
    let mut scene = Scene::from_document(
        "help",
        Document {
            encoding: "cp949",
            controls: vec![],
        },
        &mut assets,
    )?;
    let owner = layout::image(
        &mut scene,
        &mut assets,
        "owner",
        layout::COMMON,
        28,
        [200, 250],
    )?;
    scene.set_image_tiling(owner, [160, 120])?;
    scene.register_window(owner, 1, [200, 250, 160, 120], [200, 230, 160, 20], true)?;
    let text = input["text"]
        .as_str()
        .unwrap_or(assets.strings.getStr(198)?)
        .to_owned();
    let text_width = text
        .split('\n')
        .map(|line| font.width(line))
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .max()
        .unwrap_or(0);
    scene.register_help_text(owner, [0, 0, 160, 120], [60, 0], text)?;
    if input["cover"].as_bool().unwrap_or(false) {
        let cover = layout::image(
            &mut scene,
            &mut assets,
            "cover",
            layout::COMMON,
            28,
            [250, 190],
        )?;
        scene.set_image_tiling(cover, [100, 100])?;
        scene.register_window(cover, 2, [250, 190, 100, 100], [250, 170, 100, 20], false)?;
    }
    let mut canvas = Canvas::desktop()?;
    scene.enable_wide_preview();
    if let Some(events) = input["events"].as_array() {
        dnf_client::replay::execute(&mut scene, &mut assets, &mut font, &mut canvas, events)?;
    }
    let report = scene.render(&mut assets, &mut font, &mut canvas)?;
    if let Some(path) = args.get(1) {
        canvas.save(Path::new(path))?;
    }
    let mut report = serde_json::to_value(report)?;
    report["help_text_width"] = text_width.into();
    serde_json::to_writer(std::io::stdout(), &report)?;
    Ok(())
}
