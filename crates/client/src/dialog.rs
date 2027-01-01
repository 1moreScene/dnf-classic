//! 原生公共消息窗口的背景、标题、文字和短按钮组合，业务事件由调用方处理。
use crate::global::window::SetEnableControl;
use crate::{assets::Assets, font::Font, layout, scene::Scene};
use anyhow::{Context, Result};
use dnf_pvf::ui::{Control, Parameters, TextStyle, parameters::Button};

/// 在给定宽度内居中绘制原编号词条，复用公共字体和标签消费者。
pub(crate) fn centered(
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
    build(scene, assets, font, message, None, Buttons::Message)
}

/// A23580 使用 539B、539C 两个按钮，正文和裁剪与公共消息框共用。
pub fn question(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    message: &str,
    generation: u64,
) -> Result<()> {
    build(scene, assets, font, message, Some(generation), Buttons::Party)
}

/// 遗忘之契约的初始化和固定确认沿用通用问答窗，不进入组队邀请的应答流程。
pub fn lethe_question(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    message: &str,
) -> Result<()> {
    confirm_question(scene, assets, font, message, 174)
}

/// 通用交易确认与遗忘之契约共用问答按钮，来源号变化时丢弃旧按压。
pub fn confirm_question(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    message: &str,
    generation: u64,
) -> Result<()> {
    build(scene, assets, font, message, Some(generation), Buttons::Confirm)
}

#[derive(Clone, Copy, PartialEq)]
enum Buttons<'a> {
    Message,
    Party,
    Confirm,
    TradeInvitation(Option<&'a str>),
    TradeConfirm,
}

/// A23F73、9A29BD 交易邀请和最终确认均给正文额外留五行，前者按右下角定位。
pub(crate) fn trade_question(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    message: &str,
    generation: u64,
    invitation: bool,
    warning: Option<&str>,
) -> Result<()> {
    let kind = if invitation { Buttons::TradeInvitation(warning) } else { Buttons::TradeConfirm };
    build(scene, assets, font, message, Some(generation), kind)
}

/// 同一套标题、九宫格和换行算法按问题类型安装按钮。
fn build(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    message: &str,
    question: Option<u64>,
    kind: Buttons<'_>,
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
    let trade = matches!(kind, Buttons::TradeInvitation(_) | Buttons::TradeConfirm);
    let warning = match kind {
        Buttons::TradeInvitation(value) => value,
        _ => None,
    };
    // A23F5B..A23F7D 黑名单警告固定增加四行，不按警告文本的折行数重新定位。
    let extra = if warning.is_some() { 9 } else if trade { 5 } else { 4 };
    let cells = [14, i32::try_from(lines.len())? + extra];
    let [x, y, width, height] = if matches!(kind, Buttons::TradeInvitation(_)) {
        // A23F98..A23FB4 以居中界面坐标的 (631,415) 为主体右下角。
        let at = [631 - cells[0] * 12, 415 - cells[1] * 13];
        frame_at(scene, assets, font, &title, cells, at, "dialog-close")?
    } else {
        frame(scene, assets, font, &title, cells, "dialog-close")?
    };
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
    // A2320F、A232A3、A2330D 使用 144 宽、至多四行红字。
    // 990F79 设置行间距 1。A2332A 在正文行数乘以行高后，另加这一像素和 10。
    if let Some(warning) = warning {
        let top = y + 18 + i32::try_from(lines.len())? * 13 + 1 + 10;
        for (index, line) in layout::lines(font, warning, 144)?.iter().take(4).enumerate() {
            layout::text(
                scene, assets, font, &format!("dialog-warning-{index}"), line,
                [x + 10, top + index as i32 * 13, 144, 13], [255, 0, 0, 255],
            )?;
        }
    }
    if question.is_some() {
        let confirm_action = kind != Buttons::Party;
        // 991023..991096 先把可见的短按钮按每个 57 像素整体居中，再逐个增加 56+1。
        let first = (width - 2 * 57 + 1) / 2;
        let (ok, cancel) = if trade { (first, first + 57) } else { (25, 86) };
        layout::numbered_button(
            scene,
            assets,
            font,
            if confirm_action { "dialog-ok" } else { "party-yes" },
            0x539b,
            [x + ok, y + height - 23],
            12,
        )?;
        layout::numbered_button(
            scene,
            assets,
            font,
            if confirm_action { "dialog-cancel" } else { "party-no" },
            0x539c,
            [x + cancel, y + height - 23],
            12,
        )?;
    } else {
        layout::button(
            scene,
            assets,
            font,
            "dialog-ok",
            &confirm,
            [x + (width - 57 + 1) / 2, y + height - 23],
            12,
        )?;
    }
    // 同一窗口重绘后保留按压。普通消息用零，问答用非零来源 ActorId，换人时作废旧捕获。
    scene.register_window(
        scene.id(scene.modal_start)?,
        question.unwrap_or_default(),
        [x, y, width, height],
        [0; 4],
        true,
    )
}

/// 98FEC0 的零号窗口按列和行构造，标题及关闭事件由具体弹窗提供。
pub fn frame(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    title: &str,
    [columns, rows]: [i32; 2],
    close_name: &str,
) -> Result<[i32; 4]> {
    let width = columns * 12;
    let height = rows * 13;
    let x = (640 - width) / 2;
    let y = (480 - height) / 2;
    frame_at(
        scene,
        assets,
        font,
        title,
        [columns, rows],
        [x, y],
        close_name,
    )
}

/// 991360 与 98FEC0 共用的零号窗口几何，允许业务按原定位入口指定主体原点。
pub fn frame_at(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    title: &str,
    [columns, rows]: [i32; 2],
    [x, y]: [i32; 2],
    close_name: &str,
) -> Result<[i32; 4]> {
    popup_frame(
        scene,
        assets,
        font,
        title,
        [columns, rows],
        [x, y],
        close_name,
        "message",
        true,
    )
}

/// 990880 类型零的普通与模态窗口共用背景和标题，焦点叠加跟随实际窗口。
#[allow(clippy::too_many_arguments)]
pub(crate) fn popup_frame(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    title: &str,
    [columns, rows]: [i32; 2],
    [x, y]: [i32; 2],
    close_name: &str,
    name: &str,
    focused: bool,
) -> Result<[i32; 4]> {
    let width = columns * 12;
    let height = rows * 13;
    // 98FEC0 的窗口类型 0：主体 97..105，标题 94..96，分别有独立的原点。
    layout::panel(
        scene,
        assets,
        &format!("{name}-body"),
        [x - 11, y - 11, width + 22, height + 22],
        layout::COMMON,
        97,
    )?;
    layout::image(
        scene,
        assets,
        &format!("{name}-title-left"),
        layout::COMMON,
        94,
        [x - 12, y - 25],
    )?;
    for column in 0..columns - 2 {
        layout::image(
            scene,
            assets,
            &format!("{name}-title-middle-{column}"),
            layout::COMMON,
            95,
            [x + 12 + column * 12, y - 25],
        )?;
    }
    layout::image(
        scene,
        assets,
        &format!("{name}-title-right"),
        layout::COMMON,
        96,
        [x + width - 12, y - 25],
    )?;
    if focused {
        layout::additive_image(
            scene,
            assets,
            &format!("{name}-focus-left"),
            layout::COMMON,
            106,
            [x - 12, y - 25],
        )?;
        for column in 0..columns - 2 {
            layout::additive_image(
                scene,
                assets,
                &format!("{name}-focus-middle-{column}"),
                layout::COMMON,
                107,
                [x + 12 + column * 12, y - 25],
            )?;
        }
        layout::additive_image(
            scene,
            assets,
            &format!("{name}-focus-right"),
            layout::COMMON,
            108,
            [x + width - 12, y - 25],
        )?;
    }
    centered(
        scene,
        assets,
        font,
        &format!("{name}-title"),
        title,
        [x, y - 17, width, 13],
    )?;
    let close = scene.add_control(
        Control::new(
            close_name,
            [x + width - 7, y - 15],
            Parameters::Button(Button {
                path: layout::COMMON.into(),
                frames: [42, 43, 44, 45],
            }),
        )?,
        assets,
    )?;
    SetEnableControl(scene, close, true)?;
    Ok([x, y, width, height])
}
