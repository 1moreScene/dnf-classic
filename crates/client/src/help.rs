//! 原 A52420 → A41240 的公共文字提示，不创建焦点或输入命中窗口。
use crate::{
    assets::Assets,
    canvas::Canvas,
    font::Font,
    input::contains,
    scene::{ControlId, Scene},
};
use anyhow::{Result, ensure};
use dnf_pvf::ui::{Parameters, TextStyle};
use serde::Serialize;

/// A52613..A52676 的上方左、中、右三种对齐；鼠标提示每帧以当前指针为原点。
#[derive(Clone, Copy)]
pub(crate) enum HelpAnchor {
    AboveLeft([i32; 2]),
    Above([i32; 2]),
    AboveRight([i32; 2]),
    AbovePointer([i32; 2]),
    ActiveStatus,
}

#[derive(Clone)]
pub(crate) struct HelpText {
    owner: ControlId,
    rect: [i32; 4],
    anchor: HelpAnchor,
    text: String,
}

#[derive(Serialize)]
pub struct HelpReport {
    pub control: ControlId,
    pub rect: [i32; 4],
    pub text: String,
}

impl Scene {
    /// 将原悬停范围和提示锚点绑定到控件原点，父窗口拖动后不保留失效的屏幕坐标。
    pub fn register_help_text(
        &mut self,
        owner: ControlId,
        rect: [i32; 4],
        anchor: [i32; 2],
        text: String,
    ) -> Result<()> {
        self.register_help_at(owner, rect, HelpAnchor::Above(anchor), text)
    }

    /// 命中区域始终相对所属控件，提示位置可由控件或指针决定。
    pub(crate) fn register_help_at(
        &mut self,
        owner: ControlId,
        rect: [i32; 4],
        anchor: HelpAnchor,
        text: String,
    ) -> Result<()> {
        self.state(owner)?;
        ensure!(rect[2] >= 0 && rect[3] >= 0, "negative help extent");
        self.help_texts.push(HelpText {
            owner,
            rect,
            anchor,
            text,
        });
        Ok(())
    }
    /// 滚动范围只接收滚轮，不改变窗口本体点击、焦点和标题捕获。
    pub fn register_scroll_region(&mut self, owner: ControlId, relative: [i32; 4]) -> Result<()> {
        ensure!(
            matches!(self.parameters(owner)?, Parameters::VScroll(_)),
            "scroll region has no scroll owner"
        );
        ensure!(
            relative[2] >= 0 && relative[3] >= 0,
            "negative scroll extent"
        );
        self.scroll_regions.insert(owner.index(), relative);
        Ok(())
    }
    /// 原 BBA830 第四参数为悬停滑块图，独立于轨道和普通滑块，不改写 PVF 记录。
    pub fn set_scroll_thumb_hover(
        &mut self,
        owner: ControlId,
        frame: i32,
        assets: &mut Assets,
    ) -> Result<()> {
        let Parameters::VScroll(scroll) = self.parameters(owner)? else {
            anyhow::bail!("control is not a scrollbar")
        };
        let sprite = dnf_pvf::ui::parameters::SpriteRef {
            path: scroll.track.path.clone(),
            frame,
        };
        assets.sprite(&sprite.path, sprite.frame)?;
        self.scroll_thumb_hover.insert(owner.index(), sprite);
        Ok(())
    }
    /// 原 +12C 提示子控件位于所属窗口末尾；保留父窗口层级，空闲指针隐藏时也隐藏说明。
    pub(crate) fn render_help(
        &mut self,
        assets: &mut Assets,
        font: &mut Font,
        canvas: &mut Canvas,
        cursor_visible: bool,
        window: Option<(usize, usize)>,
    ) -> Result<Option<HelpReport>> {
        let Some(pointer) = self
            .pointer
            .filter(|_| self.window_focused && cursor_visible)
        else {
            return Ok(None);
        };
        let help = self.help_texts.iter().rev().find(|help| {
            let index = help.owner.index();
            let state = &self.states[index];
            let [x, y] = state.position;
            !help.text.is_empty()
                && window.map_or_else(
                    || self.control_window(index).is_none(),
                    |(first, end)| (first..end).contains(&index),
                )
                && index >= self.modal_start
                && state.alive
                && state.visible
                && !state.disabled
                && self.window_allows_hover(index, pointer)
                && contains(
                    [
                        x + help.rect[0],
                        y + help.rect[1],
                        help.rect[2],
                        help.rect[3],
                    ],
                    pointer,
                )
        });
        let Some(help) = help else { return Ok(None) };
        let [x, y] = self.states[help.owner.index()].position;
        let lines: Vec<_> = help.text.split('\n').collect();
        let width = lines
            .iter()
            .map(|line| font.width(line))
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .max()
            .unwrap_or(0);
        // A52420 使用向上取整的十二像素单元，五像素边，十三像素行；模式二为锚点上方居中。
        // A52593..A525BB 在乘法后直接写 f64 再向上取整；提前写回 f32 会少一格。
        let columns = (f64::from(width) * f64::from(1.0_f32 / 12.0)).ceil() as i32;
        let box_width = columns * 12 + 10;
        let box_height = lines.len() as i32 * 13 + 10;
        let (left, bottom) = match help.anchor {
            HelpAnchor::ActiveStatus => {
                let clip = canvas.clip(None);
                let rect = crate::game_ui::draw_active_status_popup(
                    assets,
                    font,
                    canvas,
                    [x, y],
                    &help.text,
                );
                canvas.clip(clip);
                return Ok(Some(HelpReport {
                    control: help.owner,
                    rect: rect?,
                    text: help.text.clone(),
                }));
            }
            HelpAnchor::AboveLeft([dx, dy]) => (x + dx, y + dy),
            HelpAnchor::Above([dx, dy]) => (x + dx - box_width / 2, y + dy),
            HelpAnchor::AboveRight([dx, dy]) => (x + dx - box_width, y + dy),
            HelpAnchor::AbovePointer([dx, dy]) => {
                (pointer[0] + dx - box_width / 2, pointer[1] + dy)
            }
        };
        let top = bottom - box_height;
        let previous_clip = canvas.clip(None);
        for row in 0..3 {
            for column in 0..3 {
                let xx = [left, left + 5, left + box_width - 5][column];
                let yy = [top, top + 5, top + box_height - 5][row];
                let w = [5, box_width - 10, 5][column];
                let h = [5, box_height - 10, 5][row];
                canvas.tile(
                    &assets.sprite("interface/popup.img", 63 + (row * 3 + column) as i32)?,
                    [xx, yy, w, h],
                );
            }
        }
        for (row, line) in lines.iter().enumerate() {
            font.draw(
                canvas,
                line,
                left + (box_width - width) / 2,
                top + (box_height - (font.height + 1) * lines.len() as i32) / 2
                    + 1
                    + row as i32 * (font.height + 1),
                TextStyle {
                    string_id: 0,
                    width: u16::MAX,
                    alignment: 0,
                    bold: false,
                    outline: false,
                    line_limit: 1,
                    rgba: [255; 4],
                },
            )?;
        }
        canvas.clip(previous_clip);
        Ok(Some(HelpReport {
            control: help.owner,
            rect: [left, top, box_width, box_height],
            text: help.text.clone(),
        }))
    }
}

/// 原宽字符 printf 数值子集；当前说明只使用整数、浮点、宽度和精度，未知格式明确失败。
pub fn format_numbers(template: &str, arguments: &[f64]) -> Result<String> {
    let mut chars = template.chars().peekable();
    let mut output = String::new();
    let mut argument = 0;
    while let Some(ch) = chars.next() {
        if ch != '%' {
            output.push(ch);
            continue;
        }
        if chars.peek() == Some(&'%') {
            chars.next();
            output.push('%');
            continue;
        }
        let signed = chars.peek() == Some(&'+');
        if signed {
            chars.next();
        }
        let mut width = String::new();
        while chars.peek().is_some_and(|ch| ch.is_ascii_digit()) {
            width.push(chars.next().expect("peeked digit"));
        }
        ensure!(!width.starts_with('0'), "unsupported native zero padding");
        let width: usize = if width.is_empty() { 0 } else { width.parse()? };
        let mut precision = String::new();
        if chars.peek() == Some(&'.') {
            chars.next();
            while chars.peek().is_some_and(|ch| ch.is_ascii_digit()) {
                precision.push(chars.next().expect("peeked digit"));
            }
            ensure!(!precision.is_empty(), "native precision missing");
        }
        let kind = chars
            .next()
            .ok_or_else(|| anyhow::anyhow!("unterminated native number format"))?;
        let value = *arguments
            .get(argument)
            .ok_or_else(|| anyhow::anyhow!("native number argument missing"))?;
        argument += 1;
        let text = match kind {
            'd' => {
                ensure!(precision.is_empty(), "unsupported native integer precision");
                ensure!(
                    value.fract() == 0.0
                        && value >= f64::from(i32::MIN)
                        && value <= f64::from(i32::MAX),
                    "native integer argument out of range"
                );
                if signed {
                    format!("{:+}", value as i32)
                } else {
                    (value as i32).to_string()
                }
            }
            'f' => {
                let precision: usize = if precision.is_empty() {
                    6
                } else {
                    precision.parse()?
                };
                ensure!(precision <= 16, "native precision too large");
                if signed {
                    format!("{value:+.precision$}")
                } else {
                    format!("{value:.precision$}")
                }
            }
            _ => anyhow::bail!("unsupported native number format {kind}"),
        };
        ensure!(width <= 1600, "native number width too large");
        output.push_str(&format!("{text:>width$}"));
    }
    ensure!(
        argument == arguments.len(),
        "unused native number arguments"
    );
    Ok(output)
}
