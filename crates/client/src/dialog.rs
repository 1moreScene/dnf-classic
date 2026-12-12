//! 原生公共消息窗口的背景、标题、文字和短按钮组合，业务事件由调用方处理。
use crate::{assets::Assets, font::Font, layout, scene::Scene};
use anyhow::{Context, Result};
use dnf_pvf::ui::{Control, Parameters, TextStyle, parameters::Button};

/// 在给定宽度内居中绘制原编号词条，复用公共字体和标签消费者。
fn centered(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    name: &str,
    text: &str,
    rect: [i32; 4],
) -> Result<()> {
    let id = scene.add_control(
        Control::new(
            name,
            [rect[0], rect[1]],
            Parameters::Text(TextStyle {
                string_id: 0,
                width: u16::try_from(rect[2])?,
                alignment: 1,
                bold: false,
                outline: false,
                line_limit: 1,
                rgba: [255; 4],
            }),
        )?,
        assets,
    )?;
    scene.set_text(id, text, font)?;
    Ok(())
}

/// 按 A20540/A205D0、990880 和 990FC0 创建居中的原生短消息弹窗。
pub fn message(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    message: &str,
) -> Result<()> {
    let title = assets
        .strings
        .get(&21080)
        .context("dialog title missing")?
        .clone();
    let confirm = assets
        .strings
        .get(&21400)
        .context("dialog confirm missing")?
        .clone();
    let lines = layout::lines(font, message, 144)?;
    let columns = 14;
    let width = columns * 12;
    let height = (i32::try_from(lines.len())? + 4) * 13;
    let x = (640 - width) / 2;
    let y = (480 - height) / 2;
    // 98FEC0 的窗口类型 0：主体 97..105，标题 94..96，分别有独立的原点。
    layout::panel(
        scene,
        assets,
        "message-body",
        [x - 11, y - 11, width + 22, height + 22],
        layout::COMMON,
        97,
    )?;
    layout::image(
        scene,
        assets,
        "message-title-left",
        layout::COMMON,
        94,
        [x - 12, y - 25],
    )?;
    for column in 0..columns - 2 {
        layout::image(
            scene,
            assets,
            &format!("message-title-middle-{column}"),
            layout::COMMON,
            95,
            [x + 12 + column * 12, y - 25],
        )?;
    }
    layout::image(
        scene,
        assets,
        "message-title-right",
        layout::COMMON,
        96,
        [x + width - 12, y - 25],
    )?;
    // 当前模态窗口获得焦点时，原窗口叠加 106..108 标题高亮。
    layout::additive_image(
        scene,
        assets,
        "message-focus-left",
        layout::COMMON,
        106,
        [x - 12, y - 25],
    )?;
    for column in 0..columns - 2 {
        layout::additive_image(
            scene,
            assets,
            &format!("message-focus-middle-{column}"),
            layout::COMMON,
            107,
            [x + 12 + column * 12, y - 25],
        )?;
    }
    layout::additive_image(
        scene,
        assets,
        "message-focus-right",
        layout::COMMON,
        108,
        [x + width - 12, y - 25],
    )?;
    centered(
        scene,
        assets,
        font,
        "message-title",
        &title,
        [x, y - 17, width, 13],
    )?;
    let close = scene.add_control(
        Control::new(
            "dialog-close",
            [x + width - 7, y - 15],
            Parameters::Button(Button {
                path: layout::COMMON.into(),
                frames: [42, 43, 44, 45],
            }),
        )?,
        assets,
    )?;
    scene.set_disabled(close, false)?;
    for (index, line) in lines.iter().enumerate() {
        layout::text(
            scene,
            assets,
            font,
            &format!("dialog-message-{index}"),
            line,
            [x + 10, y + 18 + index as i32 * 13, 144, 13],
            [255; 4],
        )?;
    }
    layout::button(
        scene,
        assets,
        font,
        "dialog-ok",
        &confirm,
        [x + (width - 57 + 1) / 2, y + height - 23],
        12,
    )?;
    Ok(())
}
