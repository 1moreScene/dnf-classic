//! 同一命中动画在多处出现时，在局部坐标系里只做一次缩放、调色及透明行裁剪。
use super::{Canvas, Sprite, SpriteStyle, blend, retained};
use std::sync::Arc;

pub(crate) struct HitRaster {
    offset: [i32; 2],
    width: usize,
    rows: Vec<(usize, usize)>,
    pixels: Pixels,
}

enum Pixels {
    Add(Vec<u32>),
    Alpha {
        normal: Vec<[u8; 4]>,
        reversed: Vec<[u8; 4]>,
    },
}

/// 与 Canvas::draw_sprite 相同的像素中心逆变换。只缓存不超过逻辑画面大小的图，超出时由原绘制器裁剪。
fn axis(
    trim: i32,
    anchor: i32,
    size: usize,
    scale: f32,
    limit: usize,
) -> Option<(i32, Vec<usize>)> {
    if !scale.is_finite() || scale <= 0. || size == 0 {
        return None;
    }
    let scale = f64::from(scale);
    let origin = f64::from(trim) + f64::from(anchor);
    let left = (origin * scale).floor() as i32;
    let right = ((origin + size as f64) * scale).ceil() as i32;
    let len = usize::try_from(right.checked_sub(left)?).ok()?;
    if len > limit {
        return None;
    }
    let mut out = Vec::with_capacity(len);
    let mut first = left;
    for x in left..right {
        let p = ((f64::from(x) + 0.5) / scale - f64::from(anchor) - f64::from(trim)).floor();
        if p >= 0. && p < size as f64 {
            out.push(p as usize);
        } else if out.is_empty() {
            first += 1;
        }
    }
    (!out.is_empty()).then_some((first, out))
}

impl HitRaster {
    /// 正比例且无旋转的镜像是原来像素行的反序。旋转、特殊混色及 ANI 自带翻转继续由公共路径处理。
    pub(crate) fn prepare(sprite: &Sprite, anchor: [i32; 2], style: SpriteStyle) -> Option<Self> {
        if style.rotation != 0.
            || style.flip != 0
            || style.alpha_ref != 0
            || !matches!(style.effect, 0 | 2)
            || style.effect_rgb.is_some()
            || sprite.pixels.is_empty()
        {
            return None;
        }
        let (x, columns) = axis(sprite.trim[0], anchor[0], sprite.width, style.scale[0], 640)?;
        let (y, lines) = axis(
            sprite.trim[1],
            anchor[1],
            sprite.height,
            style.scale[1],
            480,
        )?;
        let width = columns.len();
        let count = width * lines.len();
        let mut rows = Vec::with_capacity(lines.len());
        let pixels = if style.effect == 2 {
            // 插值透明度需要先调制 Alpha 再预乘。整图连续交给现有 SIMD 行函数，避免逐像素反复调色。
            let data = if style.rgba == [255; 4] {
                let source = sprite.additive_pixels();
                let mut data = Vec::with_capacity(count);
                for row in lines {
                    let start = row * sprite.width;
                    data.extend(columns.iter().map(|&i| source[start + i]));
                }
                data
            } else {
                let mut sampled = Vec::with_capacity(count);
                let mut data = vec![0; count];
                for row in lines {
                    let start = row * sprite.width;
                    sampled.extend(columns.iter().map(|&i| sprite.pixels[start + i]));
                }
                let opacity = if style.rgba[..3] == [255; 3] {
                    style.rgba[3]
                } else {
                    for p in &mut sampled {
                        *p = modulate(*p, style.rgba);
                    }
                    255
                };
                blend::add_alpha_row(&mut data, &sampled, opacity);
                data
            };
            rows.extend(data.chunks_exact(width).map(|line| span(line, |&v| v != 0)));
            Pixels::Add(data)
        } else {
            let mut normal = Vec::with_capacity(count);
            let mut reversed = Vec::with_capacity(count);
            for row in lines {
                let start = row * sprite.width;
                let base = normal.len();
                normal.extend(
                    columns
                        .iter()
                        .map(|&i| modulate(sprite.pixels[start + i], style.rgba)),
                );
                let line = &normal[base..];
                rows.push(span(line, |v| v[3] != 0));
                reversed.extend(line.iter().rev().copied());
            }
            Pixels::Alpha { normal, reversed }
        };
        Some(Self {
            offset: [x, y],
            width,
            rows,
            pixels,
        })
    }

    /// 以原 ANI 锚点翻转，返回屏幕覆盖矩形。只裁掉确定无贡献的首尾透明像素。
    pub(super) fn bounds(&self, [x, y]: [i32; 2], mirror: bool) -> [i32; 4] {
        let width = self.width as i32;
        let left = if mirror {
            x.saturating_sub(self.offset[0]).saturating_sub(width)
        } else {
            x.saturating_add(self.offset[0])
        };
        [
            left,
            y.saturating_add(self.offset[1]),
            width,
            self.rows.len() as i32,
        ]
    }

    /// 合成时只读取本行有效区间，重叠像素仍按每个命中的独立次序混合。
    pub(super) fn draw(&self, canvas: &mut Canvas, pos: [i32; 2], mirror: bool) {
        let [cx, cy, cw, ch] =
            canvas
                .clip
                .unwrap_or([0, 0, canvas.width as i32, canvas.height as i32]);
        let x = cx.max(0);
        let y = cy.max(0);
        let right = cx.saturating_add(cw).min(canvas.width as i32);
        let bottom = cy.saturating_add(ch).min(canvas.height as i32);
        if x < right && y < bottom {
            self.draw_rows(
                &mut canvas.pixels,
                canvas.width,
                0,
                pos,
                mirror,
                [x, y, right - x, bottom - y],
            );
        }
    }

    /// 所有坐标按画布计算，借用的连续行只包含本任务负责的像素。clip 已与画布取交集。
    fn draw_rows(
        &self,
        pixels: &mut [u32],
        stride: usize,
        first_y: usize,
        pos: [i32; 2],
        mirror: bool,
        [cx, cy, cw, ch]: [i32; 4],
    ) {
        let [left, top, w, h] = self.bounds(pos, mirror);
        let first_y = first_y as i32;
        let last_y = first_y + (pixels.len() / stride) as i32;
        let t = cy.max(first_y).saturating_sub(top).max(0);
        let b = (cy + ch).min(last_y).saturating_sub(top).min(h);
        if t >= b {
            return;
        }
        let l = cx.saturating_sub(left).max(0);
        let r = (cx + cw).saturating_sub(left).min(w);
        if l >= r {
            return;
        }
        let width = self.width;
        for row in t as usize..b as usize {
            let (a, z) = self.rows[row];
            let (a, z) = if mirror {
                (width - z, width - a)
            } else {
                (a, z)
            };
            let a = a.max(l as usize);
            let z = z.min(r as usize);
            if a >= z {
                continue;
            }
            let first = (top + row as i32 - first_y) as usize * stride + (left + a as i32) as usize;
            let out = &mut pixels[first..first + (z - a)];
            let src = row * width;
            match &self.pixels {
                Pixels::Add(data) => {
                    let (start, end) = if mirror {
                        (width - z, width - a)
                    } else {
                        (a, z)
                    };
                    blend::add_packed_row(out, &data[src + start..src + end], mirror);
                }
                Pixels::Alpha { normal, reversed } => {
                    let data = if mirror { reversed } else { normal };
                    blend::alpha_row(out, &data[src + a..src + z], 255);
                }
            }
        }
    }
}

/// 连续出现的命中指令保留原始先后关系，裁剪矩形已取当前重绘区域与场景裁剪的交集。
pub(super) struct HitBlit<'a> {
    pub image: &'a HitRaster,
    pub pos: [i32; 2],
    pub mirror: bool,
    pub bounds: [i32; 4],
}

/// 用可见像素总量决定是否分工。复用窗口现有的缓存行高，单个小区域和轻载时直接串行画完。
pub(super) fn draw_hits(canvas: &mut Canvas, hits: &mut Vec<HitBlit<'_>>, rows: usize) {
    use rayon::prelude::*;
    if hits.is_empty() {
        return;
    }
    let stride = canvas.width;
    let mut first = canvas.height;
    let mut end = 0;
    let mut work = 0usize;
    for hit in hits.iter() {
        let [_, y, w, h] = hit.bounds;
        first = first.min(y as usize);
        end = end.max((y + h) as usize);
        work = work.saturating_add(w as usize * h as usize);
    }
    let draw = |start: usize, pixels: &mut [u32]| {
        let finish = (start + pixels.len() / stride) as i32;
        for hit in hits.iter() {
            let [_, y, _, h] = hit.bounds;
            if y < finish && y + h > start as i32 {
                hit.image
                    .draw_rows(pixels, stride, start, hit.pos, hit.mirror, hit.bounds);
            }
        }
    };
    let screen = canvas.pixels.len();
    let pixels = &mut canvas.pixels[first * stride..end * stride];
    if work > screen && end - first > rows {
        pixels
            .par_chunks_mut(rows * stride)
            .enumerate()
            .for_each(|(i, band)| draw(first + i * rows, band));
    } else {
        draw(first, pixels);
    }
    hits.clear();
}

/// 源颜色与样式的各通道独立舍入，不能提前把图像和样式的透明度乘进颜色。
#[inline]
fn modulate(p: [u8; 4], color: [u8; 4]) -> [u8; 4] {
    std::array::from_fn(|i| ((u32::from(p[i]) * u32::from(color[i]) + 127) / 255) as u8)
}

/// 保留首尾有效像素之间的完整区间，短空隙也由行混色函数一起处理。
fn span<T>(line: &[T], visible: impl Fn(&T) -> bool) -> (usize, usize) {
    let Some(first) = line.iter().position(&visible) else {
        return (0, 0);
    };
    (first, line.iter().rposition(visible).unwrap() + 1)
}

impl Canvas {
    /// 窗口缓存与离屏画布复用同一份不可变帧数据，裁剪仍随原场景指令变化。
    pub(crate) fn hit_raster(&mut self, image: &Arc<HitRaster>, pos: [i32; 2], mirror: bool) {
        if self.recording && self.record(retained::Operation::Hit(image.clone(), pos, mirror)) {
            return;
        }
        image.draw(self, pos, mirror);
    }
}

/// 与未预处理的普通贴图逐像素比较，含两端裁剪、镜像、缩放和连续缓存回放。
#[cfg(test)]
#[test]
fn elemental_hit_raster_matches_sprite() -> anyhow::Result<()> {
    let sprite = Sprite {
        width: 19,
        height: 13,
        canvas: [24, 30],
        trim: [-3, 5],
        pixels: Arc::new(
            (0..19 * 13)
                .map(|n| {
                    [
                        (n * 19) as u8,
                        (n * 53) as u8,
                        (n * 11) as u8,
                        if n / 19 == 1 || n % 19 < 2 {
                            0
                        } else {
                            [0, 1, 42, 173, 254, 255][n % 6]
                        },
                    ]
                })
                .collect(),
        ),
        additive: Default::default(),
        raster: Default::default(),
    };
    let mut direct = Canvas::new(47, 31)?;
    let mut actual = Canvas::new(47, 31)?;
    let anchor = [-7, -9];
    for effect in [0, 2] {
        for scale in [[1., 1.], [0.5, 0.5], [0.915, 0.75], [1.7, 1.7]] {
            for rgba in [
                [255; 4],
                [175, 0, 0, 255],
                [255, 255, 255, 137],
                [17, 98, 215, 3],
            ] {
                let style = SpriteStyle {
                    rgba,
                    scale,
                    effect,
                    ..Default::default()
                };
                let stamp = Arc::new(HitRaster::prepare(&sprite, anchor, style).unwrap());
                for clip in [None, Some([9, 4, 20, 15]), Some([-3, 12, 15, 9])] {
                    actual.begin_frame();
                    for canvas in [&mut actual, &mut direct] {
                        canvas.clip(None);
                        canvas.clear(0x5786bd);
                        canvas.clip(clip);
                    }
                    for mirror in [false, true] {
                        let mut raw = style;
                        if mirror {
                            raw.scale[0] *= -1.;
                        }
                        for pos in [[-3, 0], [18, 10], [26, 18], [45, 29], [64, 37]] {
                            actual.hit_raster(&stamp, pos, mirror);
                            direct.sprite_anchored(&sprite, pos, anchor, raw);
                        }
                    }
                    actual.finish_frame();
                    assert!(actual.pixels == direct.pixels, "{style:?} {clip:?}");
                }
            }
        }
    }
    Ok(())
}
