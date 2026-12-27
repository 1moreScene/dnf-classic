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
mod tests {
    use super::*;

    /// 用两行不同颜色校验四向旋转和缩放，不依赖 PNG 中恰好对称的区域。
    fn image(pixels: Vec<[u8; 4]>) -> Sprite {
        Sprite {
            width: 2,
            height: 2,
            canvas: [2; 2],
            trim: [0; 2],
            pixels: std::sync::Arc::new(pixels),
            additive: Default::default(),
            raster: Default::default(),
        }
    }

    /// 验证一像素边界的覆盖率。透明像素自带的 RGB 不能污染金色描边。
    #[test]
    fn alpha_and_quarter_turns() {
        let icon = image(vec![
            [255, 0, 0, 255],
            [0, 255, 0, 255],
            [0, 0, 255, 255],
            [255; 4],
        ]);
        for (turns, expected) in [[0, 1, 2, 3], [2, 0, 3, 1], [3, 2, 1, 0], [1, 3, 0, 2]]
            .into_iter()
            .enumerate()
        {
            let sized = resize(&icon, [5, 3], turns);
            assert_eq!(
                [0, 4, 10, 14].map(|i| sized.pixels[i]),
                expected.map(|i| icon.pixels[i])
            );
            assert_eq!(sized.pixels[7], [128, 128, 128, 255]);
        }
        let gold = [238, 183, 98, 255];
        let transparent = [0, 255, 0, 0];
        let rim = image(vec![gold, transparent, transparent, gold]);
        assert_eq!(resize(&rim, [1, 1], 0).pixels[0], [238, 183, 98, 128]);
        assert_eq!(resize(&rim, [5, 5], 0).pixels[2], [238, 183, 98, 128]);
        let enlarged = enlarge_button(&rim, [9, 9]);
        assert_eq!(enlarged.pixels[40], [238, 183, 98, 128]);
        for pixel in enlarged.pixels.iter().filter(|p| p[3] > 0) {
            assert_eq!(pixel[..3], gold[..3]);
        }
    }

    /// 同一张图在移动、裁剪、变暗和半透明模态层下保留顺序，移除时不能留下旧块。
    #[test]
    fn touch_coverage_and_cache() -> anyhow::Result<()> {
        let sprite = image(vec![
            [255, 0, 0, 255],
            [0, 255, 0, 255],
            [0, 0, 255, 255],
            [255; 4],
        ]);
        let mut canvas = Canvas::new(640, 32)?;
        canvas.mobile_surface = true;
        for step in 0..5 {
            let previous = canvas.text_revision();
            canvas.begin_frame();
            canvas.begin_text(1920, 96);
            canvas.clear(0);
            if step < 4 {
                let x = if step < 2 { 30 } else { 40 };
                if step == 2 {
                    canvas.clip(Some([40, 0, 8, 32]));
                }
                canvas.touch_sprite(&sprite, [x, 8], [-1, -1], 2., TouchImage::Icon, [255; 4]);
                canvas.clip(None);
                if step == 3 {
                    canvas.rect(36, 4, 8, 8, [0, 0, 0, 128]);
                }
            }
            canvas.finish_text();
            canvas.finish_frame();
            let physical = canvas.physical_frame()?;
            let pixel = |x: usize| physical.pixels[21 * physical.width + x];
            if step < 2 {
                assert_eq!(pixel(89), 0xff0000);
                assert_eq!(pixel(90), 0x00ff00);
            } else {
                assert_eq!(pixel(89), 0);
                assert_eq!(pixel(117), if step == 3 { 0x7f0000 } else { 0 });
                assert_eq!(pixel(123), [0x00ff00, 0x007f00, 0][step - 2]);
            }
            assert_eq!(canvas.text_revision() == previous, step == 1);
        }
        Ok(())
    }
}
