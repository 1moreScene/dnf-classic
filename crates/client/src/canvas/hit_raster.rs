//! 同一命中动画在多处出现时，在局部坐标系里只做一次缩放、调色及透明行裁剪。
use super::{Canvas, Sprite, SpriteStyle, blend, retained};
use std::sync::Arc;

pub(crate) struct HitRaster {
    offset: [i32; 2],
    width: usize,
    rows: Vec<(usize, usize)>,
    covered: usize,
    pixels: Pixels,
}

/// 同一 IMG 只保留一套等比或缩小的加法调色结果。动画时钟、裁剪、落点和绘制顺序仍归实例。
pub(crate) struct TintedFrame {
    anchor: [i32; 2],
    trim: [i32; 2],
    size: [usize; 2],
    style: SpriteStyle,
    image: Option<Arc<HitRaster>>,
}

impl TintedFrame {
    /// 缓存随源图的预算一并淘汰，不保留回指源图的强引用。
    pub(crate) fn cached_bytes(&self) -> usize {
        self.image.as_ref().map_or(0, |i| {
            let Pixels::Add(data) = &i.pixels else { return 0 };
            data.capacity() * std::mem::size_of::<u32>()
                + i.rows.capacity() * std::mem::size_of::<(usize, usize)>()
        })
    }
}

impl Sprite {
    /// 缩小的带色加法粒子沿用命中图的取样与两次舍入，样式改变则按原路径绘制。
    pub(super) fn tinted_frame(&self, anchor: [i32; 2], style: SpriteStyle) -> Option<&Arc<HitRaster>> {
        if style.effect != 2 || style.rgba[..3] == [255; 3] || style.rgba[3] == 0
            || style.alpha_ref != 0 || style.effect_rgb.is_some() || style.flip != 0
            || style.rotation != 0. || style.scale.iter().any(|&v| !(v > 0. && v <= 1.))
        {
            return None;
        }
        let size = [self.width, self.height];
        let cached = self.raster.tinted.get_or_init(|| TintedFrame {
            anchor, trim: self.trim, size, style,
            image: HitRaster::prepare(self, anchor, style).map(Arc::new),
        });
        if cached.style == style && cached.anchor == anchor && cached.size == size && cached.trim == self.trim {
            cached.image.as_ref()
        } else {
            None
        }
    }
}

enum Pixels {
    Add(Vec<u32>),
    // 旋转后每一行只保留从首个可见像素到最后一个可见像素的闭区间。
    // starts 对应行首在紧凑数组中的下标。局部坐标与取样窗口仍使用完整矩形。
    Spans {
        starts: Vec<usize>,
        pixels: Vec<[u8; 4]>,
    },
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
        // 缓存上限按当前逻辑画幅取值。超过预算的帧仍由普通贴图路径裁剪。
        let (x, columns) = axis(
            sprite.trim[0],
            anchor[0],
            sprite.width,
            style.scale[0],
            crate::town::mobile::width() as usize,
        )?;
        let (y, lines) = axis(
            sprite.trim[1],
            anchor[1],
            sprite.height,
            style.scale[1],
            crate::town::mobile::HEIGHT as usize,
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
            covered: rows.iter().map(|(a, b)| b - a).sum(),
            rows,
            pixels,
        })
    }

    /// 同帧的粒子在局部坐标下合并取样。只处理可见区域的并集外框，不展开屏幕外的大图。
    pub(super) fn transformed(
        sprite: &Sprite,
        anchor: [i32; 2],
        style: SpriteStyle,
        [x, y, w, h]: [i32; 4],
        band: usize,
    ) -> Self {
        use rayon::prelude::*;
        let (width, height) = (w as usize, h as usize);
        let count = width * height;
        let [sx, sy] = style.scale.map(f64::from);
        let (sin, cos) = (-f64::from(style.rotation)).sin_cos();
        let [ox, oy] = anchor.map(f64::from);
        let [l, t] = sprite.trim.map(f64::from);
        // 放大时直接调制较小的源图。RGBA 取整后才计算混色，和逐粒子路径保持一致。
        let tinted = (count > sprite.pixels.len() && style.rgba != [255; 4]).then(|| {
            sprite
                .pixels
                .iter()
                .map(|&p| modulate(p, style.rgba))
                .collect::<Vec<_>>()
        });
        let source = tinted.as_deref().unwrap_or(&sprite.pixels);
        let adjust = tinted.is_none() && style.rgba != [255; 4];
        let sample = |idx: usize| {
            let p = source[idx];
            if adjust { modulate(p, style.rgba) } else { p }
        };
        // 轴对齐时同列共用一次除法。旋转时保持与 draw_sprite 相同的浮点运算顺序。
        // BBC68F..BBC744 从裁剪起点到锚点铺满源图，两半共用一条边。旋转展开仍走逐点路径。
        let (flip_x, flip_y) = (matches!(style.flip, 1 | 3), matches!(style.flip, 2 | 3));
        let (rx, ry) = ((ox + l).abs(), (oy + t).abs());
        let ux = if flip_x { sprite.width as f64 / rx } else { 1. };
        let uy = if flip_y {
            sprite.height as f64 / ry
        } else {
            1.
        };
        let columns: Vec<_> = if sin == 0. && cos == 1. {
            (x..x + w)
                .map(|i| {
                    let px = (f64::from(i) + 0.5) / sx;
                    let u = if flip_x {
                        (rx - px.abs()) * ux
                    } else {
                        px - ox - l
                    };
                    (u.floor() as i64) as usize
                })
                .collect()
        } else {
            Vec::new()
        };
        let mut samples = vec![[0; 4]; count];
        let mut rows = vec![(0, 0); height];
        let sample_band = |index: usize, pixels: &mut [[u8; 4]], spans: &mut [(usize, usize)]| {
            for (n, (line, range)) in pixels.chunks_exact_mut(width).zip(spans).enumerate() {
                let dy = f64::from(y) + (index * band + n) as f64 + 0.5;
                if columns.is_empty() {
                    let a = dy * sin;
                    let b = dy * cos;
                    for (i, out) in line.iter_mut().enumerate() {
                        let dx = f64::from(x) + i as f64 + 0.5;
                        let u = ((dx * cos + a) / sx - ox - l).floor() as i64;
                        let v = ((-dx * sin + b) / sy - oy - t).floor() as i64;
                        if (u as usize) < sprite.width && (v as usize) < sprite.height {
                            *out = sample(v as usize * sprite.width + u as usize);
                        }
                    }
                } else {
                    let py = dy / sy;
                    let v = if flip_y {
                        (ry - py.abs()) * uy
                    } else {
                        py - oy - t
                    };
                    let v = (v.floor() as i64) as usize;
                    if v >= sprite.height {
                        continue;
                    }
                    for (&u, out) in columns.iter().zip(line.iter_mut()) {
                        if u < sprite.width {
                            *out = sample(v * sprite.width + u);
                        }
                    }
                }
                *range = span(line, |p| p[3] != 0);
            }
        };
        // 整幅只有一个分块时直接取样，避免为一张小图唤醒工作线程。
        if height <= band {
            sample_band(0, &mut samples, &mut rows);
        } else {
            samples
                .par_chunks_mut(band * width)
                .zip(rows.par_chunks_mut(band))
                .enumerate()
                .for_each(|(index, (pixels, spans))| sample_band(index, pixels, spans));
        }
        let covered = rows.iter().map(|(a, b)| b - a).sum::<usize>();
        let pixels = if style.effect == 2 {
            let mut data = vec![0; count];
            blend::add_alpha_row(&mut data, &samples, 255);
            Pixels::Add(data)
        } else if style.rotation != 0.
            && style.rgba[3] < 255
            && covered + height * (size_of::<usize>() / size_of::<[u8; 4]>()) < count
        {
            // 描边共用的白色原图仍保留完整矩形。普通半透明旋转图的空角不占用跨帧缓存。
            let mut starts = Vec::with_capacity(height);
            let mut pixels = Vec::with_capacity(covered);
            for (line, &(a, b)) in samples.chunks_exact(width).zip(&rows) {
                starts.push(pixels.len());
                pixels.extend_from_slice(&line[a..b]);
            }
            Pixels::Spans { starts, pixels }
        } else {
            Pixels::Alpha {
                normal: samples,
                reversed: Vec::new(),
            }
        };
        Self {
            offset: [x, y],
            width,
            covered,
            rows,
            pixels,
        }
    }

    /// 按实际保存的像素和紧凑行索引计算缓存占用，裁剪验证仍用原始窗口。
    pub(super) fn sample_cost(&self) -> usize {
        match &self.pixels {
            Pixels::Spans { starts, pixels } => {
                pixels.len() + std::mem::size_of_val(starts.as_slice()) / size_of::<[u8; 4]>()
            }
            Pixels::Alpha { normal, reversed } => normal.len() + reversed.len(),
            Pixels::Add(data) => data.len(),
        }
    }

    /// 旋转本体和描边共享逆变换后的 RGBA。预乘加法图已丢失源 Alpha，不能用于描边。
    pub(super) fn alpha_rows(&self) -> Option<(&[[u8; 4]], usize)> {
        match &self.pixels {
            Pixels::Alpha { normal, .. } => Some((normal, self.width)),
            Pixels::Add(_) | Pixels::Spans { .. } => None,
        }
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
                Pixels::Spans { starts, pixels } => {
                    // transformed 已在取样时处理朝向，只有 prepare 的命中图会在回放时镜像。
                    debug_assert!(!mirror);
                    let i = starts[row] + (a - self.rows[row].0);
                    blend::alpha_row(out, &pixels[i..i + (z - a)], 255);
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
        // 大量稀疏粒子叠在同一目标时，透明行不参与实际混色，不应按整张矩形反复分工。
        work = work.saturating_add(hit.image.covered.min(w as usize * h as usize));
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
    // 变化区常常只有一块高。大量图像叠在同一块时，按实际工作量细分行，
    // 每条扫描线仍由一个任务按原始指令顺序完成全部 Alpha 混合。
    let height = end - first;
    if work > screen && height > 1 {
        let tasks = work.div_ceil(screen).min(rayon::current_num_threads());
        let rows = rows.min(height.div_ceil(tasks));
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
    // 同一张放大到 836 列的命中图，原画幅走回退，宽屏命中缓存。两侧裁剪和镜像须逐像素一致。
    use crate::town::mobile;
    let style = SpriteStyle { effect: 2, scale: [44., 1.], ..Default::default() };
    mobile::configure(640, 480);
    assert!(HitRaster::prepare(&sprite, anchor, style).is_none());
    for width in [854, 1067] {
        mobile::configure(width, 480);
        let stamp = Arc::new(HitRaster::prepare(&sprite, anchor, style).unwrap());
        let mut actual = Canvas::mobile()?;
        let mut direct = Canvas::new(width as usize, 480)?;
        for mirror in [false, true] {
            let mut raw = style;
            if mirror { raw.scale[0] *= -1.; }
            actual.begin_frame();
            actual.clear(0x5786bd);
            direct.clear(0x5786bd);
            for x in [0, 640] {
                actual.hit_raster(&stamp, [x, 140], mirror);
                direct.sprite_anchored(&sprite, [x + mobile::inset(), 140], anchor, raw);
            }
            actual.finish_frame();
            assert!(actual.pixels == direct.pixels, "命中图 {width} {mirror}");
        }
    }
    Ok(())
}
