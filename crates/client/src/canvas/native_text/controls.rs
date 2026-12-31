//! 触控原图一次缩放到物理像素。保留裁剪前的锚点，先计算覆盖面积再合成半透明颜色。
use super::{Canvas, Sprite, same_sprite};
use crate::canvas::TouchImage;

struct Entry {
    source: Sprite,
    size: [usize; 2],
    kind: TouchImage,
    image: Sprite,
    used: bool,
}

#[derive(Default)]
pub(super) struct Cache(Vec<Entry>);

impl Cache {
    /// 只留前一帧实际使用的尺寸。拖动和改变透明度复用原图，连续缩放不会累计历史尺寸。
    pub(super) fn begin_frame(&mut self) {
        self.0.retain_mut(|entry| std::mem::take(&mut entry.used));
    }

    /// 同帧多个技能环共用像素，保留原图的强引用以免地址复用导致误命中。
    fn image(&mut self, source: &Sprite, size: [usize; 2], kind: TouchImage) -> Sprite {
        if let Some(entry) = self
            .0
            .iter_mut()
            .find(|e| e.kind == kind && e.size == size && same_sprite(&e.source, source))
        {
            entry.used = true;
            return entry.image.clone();
        }
        let image =
            if kind == TouchImage::Button && size[0] > source.width && size[1] > source.height {
                enlarge_button(source, size)
            } else {
                resize(source, size, kind.turns())
            };
        self.0.push(Entry {
            source: source.clone(),
            size,
            kind,
            image: image.clone(),
            used: true,
        });
        image
    }
}

impl Canvas {
    /// 环按四个方向顺时针旋转。先旋转裁剪框，再按视口两个轴的实际倍率对齐像素边界。
    pub(in crate::canvas) fn physical_control(
        &mut self,
        source: &Sprite,
        offset: [i32; 2],
        scale: f32,
        kind: TouchImage,
    ) -> (Sprite, [i32; 2]) {
        let [x, y] = [source.trim[0] + offset[0], source.trim[1] + offset[1]];
        let (w, h) = (source.width as i32, source.height as i32);
        let [x, y, w, h] = match kind.turns() {
            1 => [-y - h, x, h, w],
            2 => [-x - w, -y - h, w, h],
            3 => [y, -x - w, h, w],
            _ => [x, y, w, h],
        };
        let axis = |pos: i32, len: i32, factor: f32| {
            let edge = |v: i32| (v as f32 * scale * factor).round() as i32;
            (edge(pos), (edge(pos + len) - edge(pos)).max(1) as usize)
        };
        let [sx, sy] = self.text_layer.scale;
        let (left, width) = axis(x, w, sx);
        let (top, height) = axis(y, h, sy);
        let image = self
            .text_layer
            .controls
            .image(source, [width, height], kind);
        (image, [left, top])
    }
}

/// 按像素中心做 Catmull-Rom 插值。横纵分开计算，在透明度还未还原时保留四个通道的精度。
fn cubic(i: usize, src: usize, dst: usize, read: impl Fn(usize) -> [f32; 4]) -> [f32; 4] {
    let p = (i as f32 + 0.5) * src as f32 / dst as f32 - 0.5;
    let t = p - p.floor();
    let [a, b, c, d] =
        [-1, 0, 1, 2].map(|n| read((p.floor() as i32 + n).clamp(0, src as i32 - 1) as usize));
    std::array::from_fn(|k| {
        let (a, b, c, d) = (a[k], b[k], c[k], d[k]);
        b + 0.5 * t * ((c - a) + t * (2. * a - 5. * b + 4. * c - d + t * (3. * (b - c) + d - a)))
    })
}

/// 动作键自带平滑的金属轮廓，放大时重建曲线；不对技能像素画使用平滑插值。
fn enlarge_button(source: &Sprite, [width, height]: [usize; 2]) -> Sprite {
    let mut rows = Vec::with_capacity(width * source.height);
    for row in source.pixels.chunks_exact(source.width) {
        for x in 0..width {
            rows.push(cubic(x, source.width, width, |i| {
                let [r, g, b, a] = row[i].map(f32::from);
                [r * a, g * a, b * a, a]
            }));
        }
    }
    let mut pixels = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let [r, g, b, a] = cubic(y, source.height, height, |i| rows[i * width + x]);
            let color = |v: f32| (v / a).round() as u8;
            pixels.push(if a.round() > 0. {
                [color(r), color(g), color(b), a.round() as u8]
            } else {
                [0; 4]
            });
        }
    }
    raster(width, height, pixels)
}

/// 用目标边长作公共分母，精确计算一个输出像素覆盖的源像素及各自权重。
/// 放大时只有跨越原像素边界的点会混色，缩小时细刻度和金色轮廓也会计入。
fn coverage(pixel: usize, source: usize, target: usize) -> impl Iterator<Item = (usize, u64)> {
    let start = pixel * source;
    let end = start + source;
    (start / target..end.div_ceil(target)).map(move |i| {
        let weight = end.min((i + 1) * target) - start.max(i * target);
        (i, weight as u64)
    })
}

/// 以预乘透明度累计颜色，返回物理图层所需的直通 RGBA，避免透明边缘渗入黑色。
fn resize(source: &Sprite, [width, height]: [usize; 2], turns: usize) -> Sprite {
    let (w, h) = (source.width, source.height);
    let (sw, sh) = if turns % 2 == 0 { (w, h) } else { (h, w) };
    let area = (sw * sh) as u64;
    let mut pixels = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let mut sum = [0u64; 4];
            for (v, wy) in coverage(y, sh, height) {
                for (u, wx) in coverage(x, sw, width) {
                    let index = match turns {
                        1 => (h - 1 - u) * w + v,
                        2 => (h - 1 - v) * w + w - 1 - u,
                        3 => u * w + w - 1 - v,
                        _ => v * w + u,
                    };
                    let pixel = source.pixels[index];
                    let weight = wx * wy * u64::from(pixel[3]);
                    sum[3] += weight;
                    for i in 0..3 {
                        sum[i] += weight * u64::from(pixel[i]);
                    }
                }
            }
            let a = sum[3];
            let color = |i: usize| ((sum[i] + a / 2) / a.max(1)) as u8;
            pixels.push([color(0), color(1), color(2), ((a + area / 2) / area) as u8]);
        }
    }
    raster(width, height, pixels)
}

/// 新图的裁剪原点已经折进物理锚点偏移，不能再套一次原 PNG 的留边。
fn raster(width: usize, height: usize, pixels: Vec<[u8; 4]>) -> Sprite {
    Sprite {
        width,
        height,
        canvas: [width as i32, height as i32],
        trim: [0; 2],
        pixels: std::sync::Arc::new(pixels),
        additive: Default::default(),
        raster: Default::default(),
    }
}

#[cfg(test)]
#[path = "controls_test.rs"]
mod tests;
