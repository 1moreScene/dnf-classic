//! 确定性离屏输入回放；所有命令调用公开控件接口，不控制桌面或实际剪贴板。
use crate::global::window::{SetEnableControl, SetVisibleControl};
use crate::{
    assets::Assets,
    canvas::Canvas,
    edit::EditSkin,
    font::Font,
    scene::{ControlId, Item, Scene},
};
use anyhow::{Context, Result, bail};
use serde_json::Value;

/// 从序号或原控件名称取得稳定句柄，重复名称不静默选择。
fn target(scene: &Scene, event: &Value) -> Result<ControlId> {
    if let Some(name) = event["control"].as_str() {
        scene.find(name)
    } else {
        scene.id(usize::try_from(
            event["control"].as_u64().context("event control missing")?,
        )?)
    }
}
/// 读取有符号参数并验证 i32 范围。
fn integer(event: &Value, key: &str) -> Result<i32> {
    Ok(i32::try_from(
        event[key]
            .as_i64()
            .with_context(|| format!("event {key} missing"))?,
    )?)
}
/// 读取必须给出的文本参数，不把 null 隐式转为空字符串。
fn string<'a>(event: &'a Value, key: &str) -> Result<&'a str> {
    event[key]
        .as_str()
        .with_context(|| format!("event {key} missing"))
}
/// 按输入顺序调用相同状态机，每一步重建绘制和命中区域。
pub fn execute(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    canvas: &mut Canvas,
    commands: &[Value],
) -> Result<String> {
    let mut clipboard = String::new();
    scene.render(assets, font, canvas)?;
    for event in commands {
        match string(event, "type")? {
            "pointer" => {
                scene.pointer_move(Some([integer(event, "x")?, integer(event, "y")?]), font)?
            }
            "pointer_leave" => scene.pointer_move(None, font)?,
            "mouse" => {
                scene.mouse(event["down"].as_bool().context("event down missing")?, font)?;
            }
            "right_mouse" => {
                scene.right_mouse(event["down"].as_bool().context("event down missing")?);
            }
            "wheel" => scene.wheel(integer(event, "lines")?)?,
            "tick" => scene.advance(
                event["milliseconds"]
                    .as_u64()
                    .context("event milliseconds missing")?,
            ),
            "focus" => {
                let id = if event["control"].is_null() {
                    None
                } else {
                    Some(target(scene, event)?)
                };
                scene.focus(id)?;
            }
            "window_focus" => {
                scene.window_focus(event["value"].as_bool().context("event value missing")?)
            }
            "text" | "commit" => scene.text_input(string(event, "text")?, font)?,
            "preedit" => {
                let cursor = if event["cursor"].is_null() {
                    None
                } else {
                    Some((
                        usize::try_from(
                            event["cursor"][0]
                                .as_u64()
                                .context("preedit cursor start missing")?,
                        )?,
                        usize::try_from(
                            event["cursor"][1]
                                .as_u64()
                                .context("preedit cursor end missing")?,
                        )?,
                    ))
                };
                scene.ime_preedit(string(event, "text")?.into(), cursor, font);
            }
            "key" => scene.key(
                string(event, "key")?,
                event["shift"].as_bool().unwrap_or(false),
                event["control_key"].as_bool().unwrap_or(false),
            )?,
            "copy" | "cut" => {
                if let Some(text) = scene.copy_selection(event["type"] == "cut") {
                    clipboard = text;
                }
            }
            "paste" => scene.text_input(&clipboard, font)?,
            "clipboard" => clipboard = string(event, "text")?.into(),
            "disabled" | "visible" | "checked" => {
                let id = target(scene, event)?;
                let value = event["value"].as_bool().context("event value missing")?;
                match string(event, "type")? {
                    "disabled" => SetEnableControl(scene, id, !(value))?,
                    "visible" => SetVisibleControl(scene, id, value)?,
                    _ => scene.set_checked(id, value)?,
                }
            }
            "position" => scene.set_position(
                target(scene, event)?,
                [integer(event, "x")?, integer(event, "y")?],
            )?,
            "size" => scene.set_size(
                target(scene, event)?,
                [integer(event, "width")?, integer(event, "height")?],
            )?,
            "select" => scene.set_selection(target(scene, event)?, integer(event, "value")?)?,
            "value" => scene.set_value(target(scene, event)?, integer(event, "value")?)?,
            "range" => scene.set_range(
                target(scene, event)?,
                u32::try_from(event["value"].as_u64().context("event value missing")?)?,
            )?,
            "alpha" => scene.set_alpha(
                target(scene, event)?,
                u8::try_from(event["value"].as_u64().context("event value missing")?)?,
            )?,
            "time" => scene.set_time(
                target(scene, event)?,
                [
                    integer(event, "hours")?,
                    integer(event, "minutes")?,
                    integer(event, "seconds")?,
                ],
            )?,
            "set_text" => scene.set_text(target(scene, event)?, string(event, "text")?, font)?,
            "image" => scene.set_image(
                target(scene, event)?,
                dnf_pvf::ui::parameters::SpriteRef {
                    path: string(event, "path")?.into(),
                    frame: integer(event, "frame")?,
                },
            )?,
            "edit_mode" => scene.set_edit_mode(
                target(scene, event)?,
                event["read_only"].as_bool().unwrap_or(false),
                event["password"].as_bool().unwrap_or(false),
            )?,
            "edit_skin" => scene.set_edit_skin(
                target(scene, event)?,
                serde_json::from_value::<Option<EditSkin>>(event["skin"].clone())?,
                assets,
            )?,
            "items" => {
                let items = event["items"]
                    .as_array()
                    .context("event items missing")?
                    .iter()
                    .enumerate()
                    .map(|(i, item)| {
                        Ok(Item {
                            text: item
                                .as_str()
                                .or_else(|| item["text"].as_str())
                                .context("item text missing")?
                                .into(),
                            value: item["value"].as_i64().unwrap_or(i as i64),
                            enabled: item["enabled"].as_bool().unwrap_or(true),
                        })
                    })
                    .collect::<Result<Vec<_>>>()?;
                scene.set_items(target(scene, event)?, items)?;
            }
            "play" => scene.play_animation(
                target(scene, event)?,
                event["playing"].as_bool().unwrap_or(true),
                event["restart"].as_bool().unwrap_or(false),
            )?,
            "seek" => scene.seek_animation(
                target(scene, event)?,
                usize::try_from(event["frame"].as_u64().context("event frame missing")?)?,
            )?,
            "destroy" => scene.destroy(target(scene, event)?)?,
            "tab_group" => {
                let tabs = event["tabs"]
                    .as_array()
                    .context("tabs missing")?
                    .iter()
                    .map(|tab| {
                        let button = target(scene, &serde_json::json!({"control": tab["button"]}))?;
                        let controls = tab["controls"]
                            .as_array()
                            .context("tab controls missing")?
                            .iter()
                            .map(|value| target(scene, &serde_json::json!({"control": value})))
                            .collect::<Result<Vec<_>>>()?;
                        Ok(crate::tabs::Tab { button, controls })
                    })
                    .collect::<Result<Vec<_>>>()?;
                scene.add_tab_group(tabs)?;
            }
            "tab_select" | "tab_visible" | "tab_move" | "tab_destroy" => {
                let group = scene.tab_group_id(usize::try_from(
                    event["group"].as_u64().context("group missing")?,
                )?)?;
                match string(event, "type")? {
                    "tab_select" => scene.select_tab(
                        group,
                        usize::try_from(event["value"].as_u64().context("tab selection missing")?)?,
                    )?,
                    "tab_visible" => scene.set_tab_group_visible(
                        group,
                        event["value"].as_bool().context("tab visibility missing")?,
                    )?,
                    "tab_move" => {
                        scene.move_tab_group(group, [integer(event, "x")?, integer(event, "y")?])?
                    }
                    _ => scene.destroy_tab_group(group)?,
                }
            }
            "add" => {
                let raw = [
                    b"\xef\xbb\xbf".as_slice(),
                    string(event, "script")?.as_bytes(),
                ]
                .concat();
                for control in dnf_pvf::ui::Document::parse(&raw)?.controls {
                    scene.add_control(control, assets)?;
                }
            }
            "drain_events" => {
                scene.drain_events();
            }
            other => bail!("unknown offline input event {other}"),
        }
        scene.render(assets, font, canvas)?;
    }
    Ok(clipboard)
}
