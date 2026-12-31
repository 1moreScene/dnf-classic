//! CNRDCharacterDeleteConfirmWindow（46）：原词条确认、鼠标定位与公共窗口、CNEdit 组合。
use crate::global::window::SetEnableControl;
use crate::{assets::Assets, dialog, font::Font, layout, scene::Scene};
use anyhow::{Context, Result};
use dnf_pvf::ui::{Control, Parameters, parameters::EditBox};

/// 9A337C/9A36B3 用同一编号词条校验与标红确认词，不把用户输入当成角色姓名。
pub(super) fn confirmation(assets: &Assets) -> Result<&str> {
    assets
        .strings
        .get(&0x1dc5)
        .map(String::as_str)
        .context("delete confirmation missing")
}

/// 41104C…41115A 的 DELETE_CHARACTER 应答：2、21 仅记录错误，其余已核实分支显示原词条。
pub(super) fn failure(code: u8) -> Option<i32> {
    match code {
        19 => Some(0x2b2),
        22 => Some(0x2b4),
        40 => Some(0x2b5),
        36 => Some(0x61ad),
        116 => Some(0x1d7e),
        132 => Some(0x32d2),
        _ => None,
    }
}

/// 按 9A3610、9A30F0 读取正文、尺寸、原图及输入位置，关闭或取消都不发送请求。
pub(super) fn build(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    index: usize,
    name: &str,
    anchor: [i32; 2],
    pending: bool,
) -> Result<()> {
    let warning = assets
        .strings
        .get(&0x395)
        .context("delete warning missing")?;
    let instructions = assets
        .strings
        .get(&0x1dc4)
        .context("delete instructions missing")?;
    let lines = layout::highlighted_lines(
        font,
        &format!("{warning}\n\n{instructions}"),
        200,
        confirmation(assets)?,
    )?;
    let rows = i32::try_from(lines.len())? + 6;
    let width = 18 * 12;
    let height = rows * 13;
    // 9A36DE…9A3737 以鼠标为锚，限制主体原点；标题和边框保留原相对偏移。
    let x = (anchor[0] - 125).clamp(0, 640 - width);
    let y = (anchor[1] + 31 - height).clamp(0, 480 - height);
    let title = assets
        .strings
        .get(&0x5258)
        .context("delete title missing")?
        .clone();
    dialog::frame_at(
        scene,
        assets,
        font,
        &title,
        [18, rows],
        [x, y],
        "dialog-close",
    )?;
    let first = scene.id(scene.modal_start)?;
    let close = scene.find("dialog-close")?;
    SetEnableControl(scene, close, !(pending))?;
    layout::styled_text(
        scene,
        assets,
        font,
        "delete-character-name",
        name,
        [x, y + 13],
        dnf_pvf::ui::TextStyle {
            string_id: 0,
            width: u16::try_from(width)?,
            alignment: 1,
            bold: false,
            outline: false,
            line_limit: 1,
            rgba: [255, 227, 171, 255],
        },
    )?;
    for (row, runs) in lines.iter().enumerate() {
        let mut pen = x + 18;
        for (run, (text, marked)) in runs.iter().enumerate() {
            let advance = font.width(text)?;
            layout::text(
                scene,
                assets,
                font,
                &format!("delete-message-{row}-{run}"),
                text,
                [pen, y + 23 + i32::try_from(row)? * 13, advance, 13],
                if *marked { [255, 0, 0, 255] } else { [255; 4] },
            )?;
            pen += advance;
        }
    }
    // 9A310E…9A3199 使用 Popup02 第 79 帧，CNEdit 位于底图内缩五像素处。
    let background = assets.sprite("interface/popup02.img", 79)?;
    let input_x = x + (width - background.canvas[0]) / 2;
    let input_y = y + 23 + (font.height + 1) * i32::try_from(lines.len())? + 10;
    layout::image(
        scene,
        assets,
        "delete-input-background",
        "interface/popup02.img",
        79,
        [input_x, input_y],
    )?;
    let edit = scene.add_control(
        Control::new(
            "delete-confirmation",
            [input_x + 5, input_y + 5],
            Parameters::EditBox(EditBox {
                background: None,
                size: [124, font.height],
                max_units: 10,
                text_width_limit: 124,
                string_id: 0,
            }),
        )?,
        assets,
    )?;
    scene.set_text(edit, "", font)?;
    scene.set_edit_color(edit, [255, 227, 171, 255])?;
    SetEnableControl(scene, edit, !(pending))?;
    if !pending {
        scene.focus(Some(edit))?;
    }
    let ok = layout::numbered_button(
        scene,
        assets,
        font,
        "dialog-ok",
        0x5398,
        [x + (width - 2 * 57 + 1) / 2, y + height - 23],
        12,
    )?;
    SetEnableControl(scene, ok, false)?;
    let cancel = layout::numbered_button(
        scene,
        assets,
        font,
        "dialog-cancel",
        0x5399,
        [x + (width - 2 * 57 + 1) / 2 + 57, y + height - 23],
        12,
    )?;
    SetEnableControl(scene, cancel, !(pending))?;
    scene.register_window(
        first,
        u64::try_from(index)? + 1,
        [x, y, width, height],
        [0; 4],
        true,
    )
}

/// 9A3370…9A33AC 每帧按完整已提交正文更新按钮，输入法预编辑不提前允许删除。
pub(super) fn sync(scene: &mut Scene, expected: &str, pending: bool) -> Result<()> {
    let edit = scene.find("delete-confirmation")?;
    let enabled = !pending
        && scene
            .state(edit)?
            .editor
            .as_ref()
            .is_some_and(|editor| editor.text == expected && editor.preedit.is_empty());
    let ok = scene.find("dialog-ok")?;
    SetEnableControl(scene, ok, !(!enabled))
}
