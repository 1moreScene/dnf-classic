//! BC2247 的整行八邻域在完全不透明单色字形下可合成一次；半透明仍保持原绘制顺序。
use super::*;
use crate::assets::Sprite;

pub(super) type Key = (String, u16, u8, bool, u16, [u8; 4], [u8; 4]);
pub(super) struct Cached {
    sprite: Sprite,
    frame: u64,
}

impl Font {
    /// 仅保留上一帧实际使用的整行缓存，聊天历史和窗口切换不会无限积累纹理。
    pub(crate) fn begin_frame(&mut self) {
        self.border_cache
            .retain(|_, cached| cached.frame == self.frame);
        self.colored_cache
            .retain(|_, cached| cached.frame == self.frame);
        self.outline_cache.retain(|_, lines| {
            lines.retain(|_, cached| cached.frame == self.frame);
            !lines.is_empty()
        });
        self.layout_cache.retain(|_, lines| {
            lines.retain(|_, cached| cached.frame == self.frame);
            !lines.is_empty()
        });
        self.frame = self.frame.wrapping_add(1);
    }

    /// 完全不透明的单色正文、描边先黑后白，重复像素是覆盖，可与九次原绘制逐点等价缓存。
    pub(crate) fn draw_text_box_border(
        &mut self,
        canvas: &mut Canvas,
        text: &str,
        position: [i32; 2],
        style: TextStyle,
        rgba: [u8; 4],
    ) -> Result<()> {
        if self.monochrome
            && self.cell_scale.is_none()
            && !style.outline
            && style.rgba[3] == 255
            && rgba[3] == 255
        {
            let key = (
                text.to_owned(),
                style.width,
                style.alignment,
                style.bold,
                style.line_limit,
                style.rgba,
                rgba,
            );
            if !self.border_cache.contains_key(&key)
                && let Some(sprite) =
                    self.build_border(text, style, rgba, [canvas.width, canvas.height])?
            {
                self.border_cache.insert(
                    key.clone(),
                    Cached {
                        sprite,
                        frame: self.frame,
                    },
                );
            }
            if let Some(cached) = self.border_cache.get_mut(&key) {
                cached.frame = self.frame;
                canvas.sprite(&cached.sprite, position[0], position[1]);
                return Ok(());
            }
        }
        for (dx, dy) in [
            (-1, 0),
            (1, 0),
            (0, -1),
            (0, 1),
            (-1, -1),
            (-1, 1),
            (1, -1),
            (1, 1),
        ] {
            self.draw(
                canvas,
                text,
                position[0] + dx,
                position[1] + dy,
                TextStyle { rgba, ..style },
            )?;
        }
        self.draw(canvas, text, position[0], position[1], style)
    }

    /// 按公共换行、对齐和字距收集不透明正文坐标；不改变裁剪、缩放或 Alpha 规则。
    fn build_border(
        &mut self,
        text: &str,
        style: TextStyle,
        rgba: [u8; 4],
        limit: [usize; 2],
    ) -> Result<Option<Sprite>> {
        let width = self.width(text)?;
        let offset = match style.alignment {
            1 if style.width == u16::MAX => -width / 2,
            1 => (i32::from(style.width) - width).max(0) / 2,
            2 => (i32::from(style.width) - width).max(0),
            _ => 0,
        };
        let lines = self.lines(text, style)?;
        let mut points = Vec::new();
        for (row, line) in lines.iter().enumerate() {
            let top = row as i32 * (self.height + 2) + self.baseline;
            for bold in 0..if style.bold { 2 } else { 1 } {
                let mut pen = offset + bold;
                for ch in line.chars().filter(|c| !matches!(c, '\r' | '\n')) {
                    let glyph = self.glyph(ch)?;
                    if let Some(image) = &glyph.image {
                        let stride = image.placement.width as usize;
                        for (i, &alpha) in image.data.iter().enumerate() {
                            if alpha == 0 {
                                continue;
                            }
                            if alpha != 255 {
                                return Ok(None);
                            }
                            points.push([
                                pen + (i % stride) as i32,
                                top - image.placement.top + (i / stride) as i32,
                            ]);
                        }
                    }
                    pen += glyph.advance;
                }
            }
        }
        if points.is_empty() {
            return Ok(None);
        }
        let left = points.iter().map(|p| p[0]).min().unwrap() - 1;
        let top = points.iter().map(|p| p[1]).min().unwrap() - 1;
        let width = (points.iter().map(|p| p[0]).max().unwrap() - left + 2) as usize;
        let height = (points.iter().map(|p| p[1]).max().unwrap() - top + 2) as usize;
        if width > limit[0] + 2 || height > limit[1] + 2 {
            return Ok(None);
        }
        let mut pixels = vec![[0; 4]; width * height];
        for p in &points {
            for (dx, dy) in [
                (-1, 0),
                (1, 0),
                (0, -1),
                (0, 1),
                (-1, -1),
                (-1, 1),
                (1, -1),
                (1, 1),
            ] {
                pixels[(p[1] - top + dy) as usize * width + (p[0] - left + dx) as usize] = rgba;
            }
        }
        for p in points {
            pixels[(p[1] - top) as usize * width + (p[0] - left) as usize] = style.rgba;
        }
        Ok(Some(Sprite {
            width,
            height,
            canvas: [width as i32, height as i32],
            trim: [left, top],
            pixels: Arc::new(pixels),
            additive: Default::default(),
            raster: Default::default(),
        }))
    }
}
