//! 使用明确输入数据离屏渲染游戏窗口，供 Python 与官方客户区截图比较。
use anyhow::{Context, Result};
use dnf_client::{assets::Assets, canvas::Canvas, font::Font, game_ui::GameUi, scene::Scene};
use dnf_pvf::ui::Document;
use std::{env, fs, path::Path};

/// 从调用方提供的原生数据快照创建公共窗口，不连接或修改来源客户端。
fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let input = args.first().context("snapshot JSON path required")?;
    let source: serde_json::Value = serde_json::from_slice(&fs::read(input)?)?;
    let character: dnf_protocol::Character = serde_json::from_value(source["character"].clone())?;
    let mut assets = Assets::open(Path::new("dnf-client"))?;
    assets.load_chinese_numbered_strings()?;
    assets.mount("town-player-resources.json")?;
    GameUi::mount(&mut assets)?;
    assets.equipment()?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::desktop()?;
    let mut ui = GameUi::default();
    ui.options.install(&assets)?;
    if !source["player_data"].is_null() {
        ui.bind(serde_json::from_value(source["player_data"].clone())?);
    }
    if let Some(keys) = source["keys"].as_array() {
        for key in keys {
            ui.key(key.as_str().context("key must be string")?)?;
        }
    }
    let mut scene = build(&ui, &mut assets, &mut font, &character)?;
    scene.render(&mut assets, &mut font, &mut canvas)?;
    let mut steps = Vec::new();
    if let Some(actions) = source["actions"].as_array() {
        for action in actions {
            let mut changed = false;
            match action["op"].as_str().context("action name required")? {
                "pointer" => scene.pointer_move(
                    serde_json::from_value(action["position"].clone())?,
                    &mut font,
                )?,
                "mouse" => {
                    scene.mouse(
                        action["down"].as_bool().context("mouse down required")?,
                        &mut font,
                    )?;
                }
                "right_mouse" => {
                    scene.right_mouse(action["down"].as_bool().context("mouse down required")?)
                }
                "wheel" => scene.wheel(
                    action["lines"]
                        .as_i64()
                        .context("wheel lines required")?
                        .try_into()?,
                )?,
                "tick" => scene.advance(
                    action["milliseconds"]
                        .as_u64()
                        .context("tick milliseconds required")?,
                ),
                "key" => {
                    changed = ui.key(action["key"].as_str().context("key required")?)?;
                }
                "window_focus" => scene.window_focus(
                    action["focused"]
                        .as_bool()
                        .context("focus state required")?,
                ),
                _ => anyhow::bail!("unknown replay action"),
            }
            let events = scene.drain_events();
            changed |= ui.cancel_cursor(&mut scene)?;
            changed |= ui.events(&events, &scene, &assets)?;
            assets.options = ui.options.preview();
            if changed {
                let mut next = build(&ui, &mut assets, &mut font, &character)?;
                next.inherit_animations(&scene)?;
                next.inherit_window_input(&scene);
                scene = next;
            }
            ui.options.update_labels(&mut scene);
            let report = scene.render(&mut assets, &mut font, &mut canvas)?;
            steps.push(serde_json::json!({"game_ui":ui,"ui":report,"names":scene.document().controls.iter().map(|control|&control.name).collect::<Vec<_>>()}));
        }
    }
    let report = scene.render(&mut assets, &mut font, &mut canvas)?;
    if let Some(path) = args.get(1) {
        canvas.save(Path::new(path))?;
    }
    serde_json::to_writer(
        std::io::stdout(),
        &serde_json::json!({"game_ui":ui,"ui":report,"steps":steps,"names":scene.document().controls.iter().map(|control|&control.name).collect::<Vec<_>>()}),
    )?;
    Ok(())
}

/// 重建与实际游戏窗口相同的公共控件树，输入续接由 Scene 的窗口代际机制处理。
fn build(
    ui: &GameUi,
    assets: &mut Assets,
    font: &mut Font,
    character: &dnf_protocol::Character,
) -> Result<Scene> {
    let mut scene = Scene::from_document(
        "game/ui",
        Document {
            encoding: "cp949",
            controls: Vec::new(),
        },
        assets,
    )?;
    scene.enable_wide_preview();
    ui.build(&mut scene, assets, font, character, None)?;
    scene.drain_events();
    Ok(scene)
}
