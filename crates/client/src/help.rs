//! 原 A52420 → A41240 的公共文字提示，不创建焦点或输入命中窗口。
use crate::global::draw::releaseClip;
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
    ActiveStatus { automatic: bool },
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
        if !self.window_focused {
            return Ok(None);
        }
        let pointer = self.pointer.filter(|_| cursor_visible);
        let hovered = pointer.and_then(|pointer| {
            self.help_texts.iter().rev().find(|help| {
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
                        self.hud_rect(
                            index,
                            [x + help.rect[0], y + help.rect[1], help.rect[2], help.rect[3]],
                        ),
                        pointer,
                    )
            })
        });
        // A4FAA7..A4FB09 仅在没有其他说明窗时按登记顺序显示 80h。悬停和模态窗口优先。
        let help = hovered.or_else(|| {
            if window.is_some() || self.has_floating_window() || self.modal_start != 0 {
                return None;
            }
            self.help_texts.iter().find(|help| {
                if !matches!(help.anchor, HelpAnchor::ActiveStatus { automatic: true }) {
                    return false;
                }
                let state = &self.states[help.owner.index()];
                state.alive && state.visible && !state.disabled && !help.text.is_empty()
            })
        });
        let Some(help) = help else { return Ok(None) };
        let index = help.owner.index();
        let [x, y] = self.states[index].position;
        let popup = PopupText::measure(font, &help.text, false)?;
        let [box_width, box_height] = popup.size();
        // 只变换相对于控件的锚点。指针已在屏幕坐标中，说明框也不跟随底栏缩放。
        let above = |[dx, dy]: [i32; 2], offset: i32| {
            let [left, bottom] = self.hud_point(index, [x + dx, y + dy]);
            (left - offset, bottom)
        };
        let (left, bottom) = match help.anchor {
            HelpAnchor::ActiveStatus { .. } => {
                let clip = releaseClip(canvas, None);
                let rect = crate::game_ui::draw_active_status_popup(
                    assets,
                    font,
                    canvas,
                    self.hud_point(index, [x, y]),
                    &help.text,
                );
                releaseClip(canvas, clip);
                return Ok(Some(HelpReport {
                    control: help.owner,
                    rect: rect?,
                    text: help.text.clone(),
                }));
            }
            HelpAnchor::AboveLeft(at) => above(at, 0),
            HelpAnchor::Above(at) => above(at, box_width / 2),
            HelpAnchor::AboveRight(at) => above(at, box_width),
            HelpAnchor::AbovePointer([dx, dy]) => {
                let Some(pointer) = pointer else { return Ok(None) };
                (pointer[0] + dx - box_width / 2, pointer[1] + dy)
            }
        };
        let top = bottom - box_height;
        let previous_clip = releaseClip(canvas, None);
        let result = popup.draw(assets, font, canvas, [left, top], [255; 4]);
        releaseClip(canvas, previous_clip);
        result?;
        Ok(Some(HelpReport {
            control: help.owner,
            rect: [left, top, box_width, box_height],
            text: help.text.clone(),
        }))
    }
}

/// A52420 和 A41240 共用字体度量、九宫格和行距。选中样式同时改变帧组及四边宽度。
pub(crate) struct PopupText<'a> {
    lines: Vec<&'a str>,
    width: i32,
    selected: bool,
}

impl<'a> PopupText<'a> {
    /// A52593 将字体测量结果乘单精度常量后按双精度向上取整。
    pub(crate) fn measure(font: &mut Font, text: &'a str, selected: bool) -> Result<Self> {
        let lines: Vec<_> = text.split('\n').collect();
        let mut width = 0;
        for line in &lines {
            width = width.max(font.width(line)?);
        }
        Ok(Self {
            lines,
            width,
            selected,
        })
    }

    /// A525C0 普通边五像素，选中边六像素。
    fn edge(&self) -> i32 {
        if self.selected { 6 } else { 5 }
    }

    /// 每列十二像素，每行十三像素。
    pub(crate) fn size(&self) -> [i32; 2] {
        let columns = (f64::from(self.width) * f64::from(1.0_f32 / 12.0)).ceil() as i32;
        [
            columns * 12 + self.edge() * 2,
            self.lines.len() as i32 * 13 + self.edge() * 2,
        ]
    }

    /// 在调用者的剪裁范围内绘制提示底图及居中文字。
    pub(crate) fn draw(
        &self,
        assets: &mut Assets,
        font: &mut Font,
        canvas: &mut Canvas,
        [left, top]: [i32; 2],
        rgba: [u8; 4],
    ) -> Result<()> {
        let [box_width, box_height] = self.size();
        let edge = self.edge();
        let first = if self.selected { 93 } else { 63 };
        let lines = &self.lines;
        let width = self.width;
        for row in 0..3 {
            for column in 0..3 {
                let xx = [left, left + edge, left + box_width - edge][column];
                let yy = [top, top + edge, top + box_height - edge][row];
                let w = [edge, box_width - 2 * edge, edge][column];
                let h = [edge, box_height - 2 * edge, edge][row];
                canvas.tile(
                    &assets.sprite("interface/popup.img", first + (row * 3 + column) as i32)?,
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
                    rgba,
                },
            )?;
        }
        Ok(())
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
