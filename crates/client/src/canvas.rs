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

#[cfg(test)]
mod tests {
    use super::Canvas;

    #[test]
    /// 逐像素验证整数放大、奇数留边和强制缩小时，点击命中始终指向实际显示的源像素。
    fn presentation_and_pointer_share_physical_pixels() {
        let mut canvas = Canvas::new(7, 5).unwrap();
        canvas.pixels = (1..=35).collect();
        for (width, height, expected) in [
            (7, 5, [0, 0, 7, 5]),
            (9, 6, [1, 0, 7, 5]),
            (17, 11, [1, 0, 14, 10]),
            (21, 15, [0, 0, 21, 15]),
            (6, 4, [0, 0, 5, 4]),
        ] {
            assert_eq!(canvas.viewport(width, height), Some(expected));
            let [left, top, w, h] = expected;
            let mut pixels = vec![0; width * height];
            canvas.present(&mut pixels, width, height);
            for y in 0..height {
                for x in 0..width {
                    let pointer = canvas.pointer(x as f64 + 0.75, y as f64 + 0.25, width, height);
                    if x >= left && y >= top && x < left + w && y < top + h {
                        let sx = (x - left) * 7 / w;
                        let sy = (y - top) * 5 / h;
                        assert_eq!(pixels[y * width + x], canvas.pixels[sy * 7 + sx]);
                        assert_eq!(pointer, Some([sx as i32, sy as i32]));
                    } else {
                        assert_eq!(pixels[y * width + x], 0x101010);
                        assert_eq!(pointer, None);
                    }
                }
            }
            assert_eq!(canvas.pointer(width as f64, 0.0, width, height), None);
            assert_eq!(canvas.pointer(0.0, height as f64, width, height), None);
            assert_eq!(canvas.pointer(-0.01, 0.0, width, height), None);
        }
    }

    #[test]
    /// 最小化、极窄表面和非数鼠标坐标不会产生越界或错误命中。
    fn empty_surface_and_invalid_pointer_are_ignored() {
        let canvas = Canvas::new(640, 480).unwrap();
        for (width, height) in [(0, 0), (0, 480), (640, 0), (1, 480)] {
            assert_eq!(canvas.viewport(width, height), None);
            assert_eq!(canvas.pointer(0.0, 0.0, width, height), None);
            let mut pixels = vec![0; width * height];
            canvas.present(&mut pixels, width, height);
            assert!(pixels.iter().all(|p| *p == 0x101010));
        }
        assert_eq!(canvas.pointer(f64::NAN, 0.0, 640, 480), None);
        assert_eq!(canvas.pointer(0.0, f64::INFINITY, 640, 480), None);
    }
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
        if self.clip.is_none() {
            self.pixels.fill(color & 0x00ff_ffff);
            return;
        }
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
        if a == 0 {
            return;
        }
        if a == 255 {
            *old = (u32::from(rgba[0]) << 16) | (u32::from(rgba[1]) << 8) | u32::from(rgba[2]);
            return;
        }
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

    /// 将新裁剪与当前消费者边界取交集，保留旧值供调用方恢复，防止 ANI 内部裁剪越过窗口。
    pub fn intersect_clip(&mut self, rect: [i32; 4]) -> Option<[i32; 4]> {
        let clipped = if let Some([x, y, w, h]) = self.clip {
            let left = x.max(rect[0]);
            let top = y.max(rect[1]);
            [
                left,
                top,
                x.saturating_add(w)
                    .min(rect[0].saturating_add(rect[2]))
                    .saturating_sub(left)
                    .max(0),
                y.saturating_add(h)
                    .min(rect[1].saturating_add(rect[3]))
                    .saturating_sub(top)
                    .max(0),
            ]
        } else {
            rect
        };
        self.clip(Some(clipped))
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
        self.sprite_anchored(sprite, position, [0; 2], style);
    }

    /// AD5DED..AD5EA7 以负帧位置作为旋转和缩放中心。先合并裁剪偏移，再绕 ANI 锚点变换。
    pub fn sprite_anchored(
        &mut self,
        sprite: &Sprite,
        position: [i32; 2],
        offset: [i32; 2],
        style: SpriteStyle,
    ) {
        if sprite.pixels.is_empty()
            || style.scale.contains(&0.0)
            || !style.scale.iter().all(|v| v.is_finite())
            || !style.rotation.is_finite()
        {
            return;
        }
        if style.scale == [1.0; 2] && style.rotation == 0.0 && style.flip == 0 {
            self.sprite_untransformed(
                sprite,
                std::array::from_fn(|i| position[i].saturating_add(offset[i])),
                style,
            );
            return;
        }
        let [x, y] = position;
        let [sx, sy] = style.scale.map(f64::from);
        // 54A6E2、54A6F9 使用 π 和 π/2，B96144 在构造屏幕旋转矩阵前取负。
        let angle = -f64::from(style.rotation);
        let [ox, oy] = offset.map(f64::from);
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
            let (px, py) = (px + ox, py + oy);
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
                let (mut px, mut py) = (
                    (dx * cos + dy * sin) / sx - ox,
                    (-dx * sin + dy * cos) / sy - oy,
                );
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

    /// 普通原尺寸图像按整数行绘制，避免每像素重复执行无需使用的矩阵逆变换。
    fn sprite_untransformed(&mut self, sprite: &Sprite, position: [i32; 2], style: SpriteStyle) {
        let x = i64::from(position[0]) + i64::from(sprite.trim[0]);
        let y = i64::from(position[1]) + i64::from(sprite.trim[1]);
        let mut bounds = [
            x.max(0),
            y.max(0),
            (x + sprite.width as i64).min(self.width as i64),
            (y + sprite.height as i64).min(self.height as i64),
        ];
        if let Some([left, top, width, height]) = self.clip {
            bounds[0] = bounds[0].max(i64::from(left));
            bounds[1] = bounds[1].max(i64::from(top));
            bounds[2] = bounds[2].min(i64::from(left) + i64::from(width));
            bounds[3] = bounds[3].min(i64::from(top) + i64::from(height));
        }
        if bounds[0] >= bounds[2] || bounds[1] >= bounds[3] {
            return;
        }
        let tinted = style.rgba != [255; 4] || style.effect == 5;
        for yy in bounds[1]..bounds[3] {
            let row = (yy - y) as usize * sprite.width;
            for xx in bounds[0]..bounds[2] {
                let source = sprite.pixels[row + (xx - x) as usize];
                let rgba = if tinted {
                    std::array::from_fn(|i| {
                        if i < 3 && style.effect == 5 {
                            style.effect_rgb.unwrap_or([0; 3])[i]
                        } else {
                            ((u32::from(source[i]) * u32::from(style.rgba[i]) + 127) / 255) as u8
                        }
                    })
                } else {
                    source
                };
                if rgba[3] == 255 && matches!(style.effect, 0 | 5) {
                    self.pixels[yy as usize * self.width + xx as usize] =
                        (u32::from(rgba[0]) << 16) | (u32::from(rgba[1]) << 8) | u32::from(rgba[2]);
                } else if rgba[3] != 0 {
                    self.effect(xx as i32, yy as i32, rgba, style.effect);
                }
            }
        }
    }

    /// 把一帧图像平铺到指定矩形，支持原控件中一像素宽的边框和背景条。
    pub fn tile(&mut self, sprite: &Sprite, rect: [i32; 4]) {
        let [x, y, w, h] = rect;
        if w <= 0 || h <= 0 || sprite.canvas[0] <= 0 || sprite.canvas[1] <= 0 {
            return;
        }
        let old = self.intersect_clip(rect);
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

    /// 计算物理像素视口：放大只取整数倍，居中留边；小于原图时才缩小。
    pub fn viewport(&self, width: usize, height: usize) -> Option<[usize; 4]> {
        if width == 0 || height == 0 {
            return None;
        }
        let scale = (width / self.width).min(height / self.height);
        let (w, h) = if scale > 0 {
            (self.width * scale, self.height * scale)
        } else if width * self.height <= height * self.width {
            (width, self.height * width / self.width)
        } else {
            (self.width * height / self.height, height)
        };
        (w > 0 && h > 0).then_some([(width - w) / 2, (height - h) / 2, w, h])
    }

    /// 按公共视口复制原始像素或整数倍像素块，不对放大的文字和素材重新采样。
    pub fn present(&self, target: &mut [u32], width: usize, height: usize) {
        if width == self.width && height == self.height && target.len() == self.pixels.len() {
            target.copy_from_slice(&self.pixels);
            return;
        }
        target.fill(0x101010);
        let Some([left, top, w, h]) = self.viewport(width, height) else {
            return;
        };
        for y in 0..h {
            for x in 0..w {
                target[(top + y) * width + left + x] =
                    self.pixels[(y * self.height / h) * self.width + x * self.width / w];
            }
        }
    }

    /// 将窗口中的鼠标位置转换回逻辑坐标，排除居中留边区域。
    pub fn pointer(&self, x: f64, y: f64, width: usize, height: usize) -> Option<[i32; 2]> {
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        let [left, top, w, h] = self.viewport(width, height)?;
        let (x, y) = (x - left as f64, y - top as f64);
        (x >= 0.0 && y >= 0.0 && x < w as f64 && y < h as f64).then(|| {
            [
                (x.floor() as usize * self.width / w) as i32,
                (y.floor() as usize * self.height / h) as i32,
            ]
        })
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
