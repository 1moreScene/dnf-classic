//! 窗口和离屏导出共享的软件像素合成，逻辑坐标独立于系统 DPI。
use crate::assets::Sprite;
use anyhow::{Result, ensure};
use std::{fs::OpenOptions, io::BufWriter, path::Path};

pub struct Canvas {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
    clip: Option<[i32; 4]>,
}

#[derive(Clone, Copy, Debug)]
pub struct SpriteStyle {
    pub rgba: [u8; 4],
    pub effect: i16,
    pub scale: [f32; 2],
    pub rotation: f32,
    pub flip: i16,
    pub effect_rgb: Option<[u8; 3]>,
}
impl Default for SpriteStyle {
    /// 默认图像不改变颜色、比例、角度或方向。
    fn default() -> Self {
        Self {
            rgba: [255; 4],
            effect: 0,
            scale: [1.0; 2],
            rotation: 0.0,
            flip: 0,
            effect_rgb: None,
        }
    }
}

impl Canvas {
    /// 创建有界的 RGB 画布，窗口和自动化验证使用相同像素路径。
    pub fn new(width: usize, height: usize) -> Result<Self> {
        ensure!(
            width > 0 && height > 0 && width <= 4096 && height <= 4096,
            "canvas size outside 1..4096"
        );
        Ok(Self {
            width,
            height,
            pixels: vec![0; width * height],
            clip: None,
        })
    }

    /// 使用固定背景清空当前帧。
    pub fn clear(&mut self, color: u32) {
        self.rect(
            0,
            0,
            self.width as i32,
            self.height as i32,
            [(color >> 16) as u8, (color >> 8) as u8, color as u8, 255],
        );
    }

    /// 对画布范围内的像素执行直通 Alpha 混合，负坐标安全裁剪。
    pub fn blend(&mut self, x: i32, y: i32, rgba: [u8; 4]) {
        if self.clip.is_some_and(|[l, t, w, h]| {
            x < l || y < t || x >= l.saturating_add(w) || y >= t.saturating_add(h)
        }) {
            return;
        }
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return;
        }
        let old = &mut self.pixels[y as usize * self.width + x as usize];
        let a = u32::from(rgba[3]);
        let channels = [16, 8, 0].map(|shift| (*old >> shift) & 255);
        *old = (0..3).fold(0, |color, i| {
            color
                | ((u32::from(rgba[i]) * a + channels[i] * (255 - a) + 127) / 255) << [16, 8, 0][i]
        });
    }

    /// 设置绘制裁剪区域并返回旧区域，容器子控件绘制后恢复旧区域。
    pub fn clip(&mut self, clip: Option<[i32; 4]>) -> Option<[i32; 4]> {
        std::mem::replace(&mut self.clip, clip)
    }

    /// 根据原 D3D 源与目标颜色因子执行公共图像效果，文字仍使用普通 Alpha 路径。
    fn effect(&mut self, x: i32, y: i32, rgba: [u8; 4], mode: i16) {
        if rgba[3] == 0 {
            return;
        }
        if mode == 0 || mode == 5 {
            self.blend(x, y, rgba);
            return;
        }
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return;
        }
        let old = self.pixels[y as usize * self.width + x as usize];
        let dst = [(old >> 16) as u8, (old >> 8) as u8, old as u8];
        let a = u32::from(rgba[3]);
        let mut result = [0, 0, 0, 255];
        for i in 0..3 {
            let (s, d) = (u32::from(rgba[i]), u32::from(dst[i]));
            result[i] = (match mode {
                1 => (s * d + d * a + 127) / 255,
                2 => (s * a + 127) / 255 + d,
                3 => (s * (255 - s) + d * (255 - a) + 127) / 255,
                4 => (s * (255 - d) + 127) / 255,
                _ => s,
            })
            .min(255) as u8;
        }
        self.blend(x, y, result);
    }

    /// 按逻辑画布原点缩放、翻转及旋转裁剪图像，迭代范围限制在目标画布内。
    pub fn sprite_styled(&mut self, sprite: &Sprite, position: [i32; 2], style: SpriteStyle) {
        if sprite.pixels.is_empty()
            || style.scale.contains(&0.0)
            || !style.scale.iter().all(|v| v.is_finite())
            || !style.rotation.is_finite()
        {
            return;
        }
        let [x, y] = position;
        let [sx, sy] = style.scale.map(f64::from);
        let angle = f64::from(style.rotation).to_radians();
        let (sin, cos) = angle.sin_cos();
        let (flip_x, flip_y) = (matches!(style.flip, 1 | 3), matches!(style.flip, 2 | 3));
        let (l, t) = (f64::from(sprite.trim[0]), f64::from(sprite.trim[1]));
        let corners = [
            (l, t),
            (l + sprite.width as f64, t),
            (l, t + sprite.height as f64),
            (l + sprite.width as f64, t + sprite.height as f64),
        ]
        .map(|(px, py)| {
            let px = if flip_x {
                f64::from(sprite.canvas[0]) - px
            } else {
                px
            };
            let py = if flip_y {
                f64::from(sprite.canvas[1]) - py
            } else {
                py
            };
            (
                f64::from(x) + px * sx * cos - py * sy * sin,
                f64::from(y) + px * sx * sin + py * sy * cos,
            )
        });
        let left = corners
            .iter()
            .map(|p| p.0)
            .fold(f64::INFINITY, f64::min)
            .floor()
            .max(0.0) as usize;
        let top = corners
            .iter()
            .map(|p| p.1)
            .fold(f64::INFINITY, f64::min)
            .floor()
            .max(0.0) as usize;
        let right = corners
            .iter()
            .map(|p| p.0)
            .fold(f64::NEG_INFINITY, f64::max)
            .ceil()
            .clamp(0.0, self.width as f64) as usize;
        let bottom = corners
            .iter()
            .map(|p| p.1)
            .fold(f64::NEG_INFINITY, f64::max)
            .ceil()
            .clamp(0.0, self.height as f64) as usize;
        for yy in top..bottom {
            for xx in left..right {
                let (dx, dy) = (
                    xx as f64 + 0.5 - f64::from(x),
                    yy as f64 + 0.5 - f64::from(y),
                );
                let (mut px, mut py) = ((dx * cos + dy * sin) / sx, (-dx * sin + dy * cos) / sy);
                if flip_x {
                    px = f64::from(sprite.canvas[0]) - px;
                }
                if flip_y {
                    py = f64::from(sprite.canvas[1]) - py;
                }
                let (px, py) = ((px - l).floor() as i64, (py - t).floor() as i64);
                if px < 0 || py < 0 || px >= sprite.width as i64 || py >= sprite.height as i64 {
                    continue;
                }
                let source = sprite.pixels[py as usize * sprite.width + px as usize];
                let rgba = std::array::from_fn(|i| {
                    if i < 3 && style.effect == 5 {
                        style.effect_rgb.unwrap_or([0; 3])[i]
                    } else {
                        ((u32::from(source[i]) * u32::from(style.rgba[i]) + 127) / 255) as u8
                    }
                });
                self.effect(xx as i32, yy as i32, rgba, style.effect);
            }
        }
    }

    /// 把一帧图像平铺到指定矩形，支持原控件中一像素宽的边框和背景条。
    pub fn tile(&mut self, sprite: &Sprite, rect: [i32; 4]) {
        let [x, y, w, h] = rect;
        if w <= 0 || h <= 0 || sprite.canvas[0] <= 0 || sprite.canvas[1] <= 0 {
            return;
        }
        let clipped = if let Some([l, t, cw, ch]) = self.clip {
            let left = x.max(l);
            let top = y.max(t);
            [
                left,
                top,
                x.saturating_add(w)
                    .min(l.saturating_add(cw))
                    .saturating_sub(left),
                y.saturating_add(h)
                    .min(t.saturating_add(ch))
                    .saturating_sub(top),
            ]
        } else {
            rect
        };
        let old = self.clip(Some(clipped));
        let first_x = x.max(0) - x.max(0).saturating_sub(x) % sprite.canvas[0];
        let first_y = y.max(0) - y.max(0).saturating_sub(y) % sprite.canvas[1];
        for yy in (first_y..y.saturating_add(h).min(self.height as i32))
            .step_by(sprite.canvas[1] as usize)
        {
            for xx in (first_x..x.saturating_add(w).min(self.width as i32))
                .step_by(sprite.canvas[0] as usize)
            {
                self.sprite(sprite, xx, yy);
            }
        }
        self.clip(old);
    }

    /// 绘制矩形，边界被裁剪后再迭代，避免越界坐标造成巨量循环。
    pub fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: [u8; 4]) {
        for yy in y.max(0)..y.saturating_add(h).min(self.height as i32) {
            for xx in x.max(0)..x.saturating_add(w).min(self.width as i32) {
                self.blend(xx, yy, color);
            }
        }
    }

    /// 按 IMG 裁剪位置合成图片，空帧不访问正文。
    pub fn sprite(&mut self, sprite: &Sprite, x: i32, y: i32) {
        for (i, pixel) in sprite
            .pixels
            .iter()
            .take(sprite.width * sprite.height)
            .enumerate()
        {
            self.blend(
                x.saturating_add(sprite.trim[0])
                    .saturating_add((i % sprite.width) as i32),
                y.saturating_add(sprite.trim[1])
                    .saturating_add((i / sprite.width) as i32),
                *pixel,
            );
        }
    }

    /// 以整数像素取样缩放到实际窗口，使用等比缩放和居中留边。
    pub fn present(&self, target: &mut [u32], width: usize, height: usize) {
        target.fill(0x101010);
        let scale = (width as f64 / self.width as f64).min(height as f64 / self.height as f64);
        let w = (self.width as f64 * scale) as usize;
        let h = (self.height as f64 * scale) as usize;
        if w == 0 || h == 0 {
            return;
        }
        let (left, top) = ((width - w) / 2, (height - h) / 2);
        for y in 0..h {
            for x in 0..w {
                target[(top + y) * width + left + x] =
                    self.pixels[(y * self.height / h) * self.width + x * self.width / w];
            }
        }
    }

    /// 将窗口中的鼠标位置转换回逻辑坐标，排除居中留边区域。
    pub fn pointer(&self, x: f64, y: f64, width: usize, height: usize) -> Option<[i32; 2]> {
        if width == 0 || height == 0 {
            return None;
        }
        let scale = (width as f64 / self.width as f64).min(height as f64 / self.height as f64);
        let w = (self.width as f64 * scale) as usize;
        let h = (self.height as f64 * scale) as usize;
        if w == 0 || h == 0 {
            return None;
        }
        let x = (x - (width - w) as f64 / 2.0) / scale;
        let y = (y - (height - h) as f64 / 2.0) / scale;
        (x >= 0.0 && y >= 0.0 && x < self.width as f64 && y < self.height as f64)
            .then_some([x as i32, y as i32])
    }

    /// 独占写出 PNG，供 Python 检查和人工查看，不操作桌面窗口。
    pub fn save(&self, path: &Path) -> Result<()> {
        let writer = BufWriter::new(OpenOptions::new().write(true).create_new(true).open(path)?);
        let mut encoder = png::Encoder::new(writer, self.width as u32, self.height as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let raw: Vec<u8> = self
            .pixels
            .iter()
            .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8])
            .collect();
        encoder.write_header()?.write_image_data(&raw)?;
        Ok(())
    }
}
