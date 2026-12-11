//! 公共字体缓存与文字样式；原 GDI 字形与跨平台光栅化的差异见字体调研文档。
use crate::canvas::Canvas;
use anyhow::{Context, Result, ensure};
use dnf_pvf::ui::TextStyle;
use std::collections::BTreeMap;
use swash::{
    FontRef,
    scale::{
        Render, ScaleContext, Source, StrikeWith,
        image::{Content, Image},
    },
};

struct Glyph {
    image: Option<Image>,
    advance: i32,
}
pub struct Font {
    raw: Vec<u8>,
    cache: BTreeMap<char, Glyph>,
    scale: ScaleContext,
    pub height: i32,
}

impl Font {
    /// 从已打包的默认字体构建 11 像素预览，原 GDI 字体选择差异见调研文档。
    pub fn new(raw: Vec<u8>) -> Result<Self> {
        let font = FontRef::from_index(&raw, 0).context("invalid default TTF")?;
        let height = (font.metrics(&[]).scale(11.0).ascent - font.metrics(&[]).scale(11.0).descent)
            .ceil() as i32;
        Ok(Self {
            raw,
            cache: BTreeMap::new(),
            scale: ScaleContext::new(),
            height,
        })
    }

    /// 优先读取 11 像素内嵌位图，其次缩放轮廓；缺字时明确返回错误。
    fn glyph(&mut self, ch: char) -> Result<&Glyph> {
        if !self.cache.contains_key(&ch) {
            let font = FontRef::from_index(&self.raw, 0).context("invalid TTF")?;
            let id = font.charmap().map(ch);
            ensure!(
                id != 0 || ch == '\0',
                "default font lacks U+{:04X}",
                ch as u32
            );
            let mut scaler = self.scale.builder(font).size(11.0).hint(true).build();
            let image = Render::new(&[Source::Bitmap(StrikeWith::ExactSize), Source::Outline])
                .render(&mut scaler, id);
            if let Some(image) = &image {
                ensure!(
                    image.content == Content::Mask,
                    "unsupported glyph bitmap content"
                );
            }
            // 原客户端从实际字形横向边界计算字距，再加 1；数字 1 额外加 2。
            let advance = if let Some(image) = image.as_ref().filter(|i| i.placement.width > 0) {
                image.placement.width as i32 + 1 + if ch == '1' { 2 } else { 0 }
            } else {
                // 原 GDI 的空字形宽度依赖缓存格；跨平台暂用字体自身字距，差异明确记录。
                font.glyph_metrics(&[])
                    .scale(11.0)
                    .advance_width(id)
                    .round() as i32
            };
            self.cache.insert(ch, Glyph { image, advance });
        }
        Ok(&self.cache[&ch])
    }

    /// 计算原始文字中单行宽度，不将描边或重复绘制造成的宽度加入字距。
    pub fn width(&mut self, text: &str) -> Result<i32> {
        let mut width = 0;
        for ch in text.chars().take_while(|c| !matches!(c, '\r' | '\n')) {
            width += self.glyph(ch)?.advance;
        }
        Ok(width)
    }

    /// 按字符换行并处理行数为 1 时的省略号，参数来自公共文字样式。
    fn lines(&mut self, text: &str, style: TextStyle) -> Result<Vec<String>> {
        let limit = i32::from(style.width);
        if style.line_limit == 1 {
            if self.width(text)? <= limit + 5 {
                return Ok(vec![text.to_owned()]);
            }
            let mut line = String::new();
            let mut width = 0;
            let reserve = self.width("...")?;
            for ch in text.chars().filter(|c| !matches!(c, '\r' | '\n')) {
                let advance = self.glyph(ch)?.advance;
                if width + advance > limit - reserve {
                    break;
                }
                width += advance;
                line.push(ch);
            }
            line.push_str("...");
            return Ok(vec![line]);
        }
        let mut lines = vec![String::new()];
        let mut width = 0;
        for ch in text.chars() {
            if ch == '\r' {
                continue;
            }
            if ch == '\n' {
                lines.push(String::new());
                width = 0;
                continue;
            }
            let advance = self.glyph(ch)?.advance;
            if width + advance > limit && !lines.last().is_none_or(|s| s.is_empty()) {
                lines.push(String::new());
                width = 0;
            }
            if style.line_limit > 0 && lines.len() > style.line_limit as usize {
                lines.pop();
                break;
            }
            lines.last_mut().expect("one line always exists").push(ch);
            width += advance;
        }
        Ok(lines)
    }

    /// 绘制一行字形：八邻域黑色 Alpha 200 描边、中心字形、x+1 重复加粗。
    fn line(
        &mut self,
        canvas: &mut Canvas,
        text: &str,
        x: i32,
        y: i32,
        style: TextStyle,
    ) -> Result<()> {
        let draws = if style.bold { 2 } else { 1 };
        // 原公共绘制器重复整行，避免后续字形的描边覆盖前一字形的第二次正文。
        for bold in 0..draws {
            let mut pen = x + bold;
            for ch in text.chars().filter(|c| !matches!(c, '\r' | '\n')) {
                let glyph = self.glyph(ch)?;
                if let Some(image) = &glyph.image {
                    let p = image.placement;
                    let left = pen;
                    let top = y + 11 - p.top;
                    if style.outline {
                        for (dx, dy) in [
                            (-1, -1),
                            (0, -1),
                            (1, -1),
                            (-1, 0),
                            (1, 0),
                            (-1, 1),
                            (0, 1),
                            (1, 1),
                        ] {
                            for (i, alpha) in image.data.iter().enumerate() {
                                canvas.blend(
                                    left + (i % p.width as usize) as i32 + dx,
                                    top + (i / p.width as usize) as i32 + dy,
                                    [0, 0, 0, ((*alpha as u32 * 200 + 127) / 255) as u8],
                                );
                            }
                        }
                    }
                    for (i, alpha) in image.data.iter().enumerate() {
                        let mut rgba = style.rgba;
                        rgba[3] = ((*alpha as u32 * rgba[3] as u32 + 127) / 255) as u8;
                        canvas.blend(
                            left + (i % p.width as usize) as i32,
                            top + (i / p.width as usize) as i32,
                            rgba,
                        );
                    }
                }
                pen += glyph.advance;
            }
        }
        Ok(())
    }

    /// 复用按钮的四态文字颜色和独立阴影；按下时正文及阴影整体偏移一个像素。
    pub fn button_label(
        &mut self,
        canvas: &mut Canvas,
        text: &str,
        rect: [i32; 4],
        state: usize,
    ) -> Result<()> {
        let pressed = i32::from(state == 2);
        let x = rect[0] + (rect[2] - self.width(text)?).max(0) / 2 + 1 + pressed;
        let y = rect[1] + (rect[3] - self.height).max(0) / 2 + pressed;
        let style = TextStyle {
            string_id: 0,
            width: u16::MAX,
            alignment: 0,
            bold: false,
            outline: false,
            line_limit: 1,
            rgba: [0, 0, 0, 255],
        };
        self.line(canvas, text, x, y + 1, style)?;
        let rgba = match state {
            0 => [221, 197, 141, 255],
            1 | 2 => [255, 255, 184, 255],
            _ => [140, 140, 140, 255],
        };
        self.line(canvas, text, x, y, TextStyle { rgba, ..style })
    }

    /// 按已核实的左、中、右对齐和字体高度加 2 的行距绘制文字。
    pub fn draw(
        &mut self,
        canvas: &mut Canvas,
        text: &str,
        x: i32,
        y: i32,
        style: TextStyle,
    ) -> Result<()> {
        let original_width = self.width(text)?;
        let offset = match style.alignment {
            1 if style.width == u16::MAX => -original_width / 2,
            1 => (i32::from(style.width) - original_width).max(0) / 2,
            2 => (i32::from(style.width) - original_width).max(0),
            _ => 0,
        };
        for (line, text) in self.lines(text, style)?.iter().enumerate() {
            self.line(
                canvas,
                text,
                x + offset,
                y + line as i32 * (self.height + 2),
                style,
            )?;
        }
        Ok(())
    }
}
