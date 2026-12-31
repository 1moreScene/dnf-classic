//! 移动端按物理像素栅格化文字和触控图像，按原绘制顺序合入后续前景。
mod controls;
use super::{
    Canvas, Sprite,
    retained::{Frame, TILE, intersection, same_sprite},
};

struct Draw {
    command: usize,
    glyph: Sprite,
    pos: [i32; 2],
    rgba: [u8; 4],
    bounds: [i32; 4],
    clip: [i32; 4],
    foreground: std::ops::Range<usize>,
}

/// 与 GLES 和 WGSL 的寻址一致。每个有文字的 32×32 块占纹理一行，块索引位于纹理开头。
const SIDE: usize = 32;
const ROW: usize = SIDE * SIDE;

impl Draw {
    /// 以裁剪后的物理像素范围索引字形。斜跨相邻块的字形在各块保留原绘制次序。
    fn slots(&self, cols: usize) -> impl Iterator<Item = usize> {
        let [x, y, w, h] = self.clip.map(|v| v as usize);
        (y / SIDE..(y + h).div_ceil(SIDE)).flat_map(move |row| {
            (x / SIDE..(x + w).div_ceil(SIDE)).map(move |col| row * cols + col)
        })
    }

    /// 控件插入后键名、指令下标和前景数组偏移都可能变化，只比较实际使用的图像与指令。
    fn unchanged(&self, old: &Draw, layer: &TextLayer, frame: &Frame) -> bool {
        self.pos == old.pos
            && self.rgba == old.rgba
            && self.clip == old.clip
            && self.foreground.len() == old.foreground.len()
            && same_sprite(&self.glyph, &old.glyph)
            && layer.foreground[self.foreground.clone()]
                .iter()
                .zip(&layer.previous_foreground[old.foreground.clone()])
                .all(|(&a, &b)| frame.previous.get(b) == Some(&frame.current[a]))
    }
}

#[derive(Default)]
struct TextTile {
    previous: Vec<usize>,
    current: Vec<usize>,
    dirty: bool,
}

#[derive(Default)]
pub(super) struct TextLayer {
    controls: controls::Cache,
    #[cfg(test)]
    pub(super) logical_controls: bool,
    scale: [f32; 2],
    size: [usize; 2],
    draws: Vec<Draw>,
    previous: Vec<Draw>,
    previous_size: [usize; 2],
    revision: u64,
    lifted: Vec<bool>,
    foreground: Vec<usize>,
    previous_foreground: Vec<usize>,
    scratch: Option<Box<Canvas>>,
    black: Vec<u32>,
    pixels: Vec<u32>,
    previous_pixels: Vec<u32>,
    tiles: Vec<TextTile>,
}

/// 与最终呈现共用像素中心和边缘钳制。返回相邻两点及第二点权重。
fn axis(p: usize, source: usize, output: usize) -> (usize, usize, f32) {
    let a = ((p as f32 + 0.5) * source as f32 / output as f32 - 0.5).clamp(0., (source - 1) as f32);
    (a as usize, (a as usize + 1).min(source - 1), a.fract())
}

/// 同一组前景在黑底和字色底的结果。字形正文和黑边的灰阶只在物理像素处插值。
struct Foreground<'a> {
    black: &'a [u32],
    tinted: &'a Canvas,
    bounds: [i32; 4],
    size: [usize; 2],
}

impl Foreground<'_> {
    /// 只在有交叠的局部重放指令。复用软件绘制器处理图像透明度、变换、裁剪和混合。
    fn render<'a>(
        canvas: &'a mut Canvas,
        black: &'a mut Vec<u32>,
        frame: &Frame,
        indices: &[usize],
        d: &Draw,
        size: [usize; 2],
    ) -> Option<Foreground<'a>> {
        let [l, t, w, h] = d.bounds.map(|v| v as usize);
        let [r, g, b, _] = d.rgba;
        let tint = u32::from_le_bytes([b, g, r, 0]);
        for color in [0, tint] {
            for y in t..t + h {
                let start = y * canvas.width + l;
                canvas.pixels[start..start + w].fill(color);
            }
            for &i in indices {
                frame.current[i].draw_region(canvas, d.bounds);
            }
            if color == 0 {
                black.clear();
                for y in t..t + h {
                    let start = y * canvas.width + l;
                    black.extend_from_slice(&canvas.pixels[start..start + w]);
                }
                if tint == 0 {
                    break;
                }
            }
        }
        // 图片透明留白常与名字重合，这时直接复用普通字形路径。
        let unchanged = (t..t + h).all(|y| {
            let start = y * canvas.width + l;
            canvas.pixels[start..start + w].iter().all(|&p| p == tint)
        });
        if unchanged && black.iter().all(|&p| p == 0) {
            return None;
        }
        Some(Foreground {
            black,
            tinted: canvas,
            bounds: d.bounds,
            size,
        })
    }

    /// 若后续图层为 F，普通透明混合满足 F(aG+(1-a)B)=aF(G)+(1-a)F(B)。
    /// 场景已绘制 F(B)，只需对 F(G) 做场景同款双线性采样，保留原始高清覆盖率 a。
    fn color(&self, x: usize, y: usize, pixel: [u8; 4]) -> [u8; 3] {
        let [left, top, width, _] = self.bounds.map(|v| v as usize);
        let (l, r, u) = axis(x, self.tinted.width, self.size[0]);
        let (t, b, v) = axis(y, self.tinted.height, self.size[1]);
        let sample = |x, y| {
            let light = self.tinted.pixels[y * self.tinted.width + x];
            let dark = self.black[(y - top) * width + x - left];
            (dark, light)
        };
        let taps = [sample(l, t), sample(r, t), sample(l, b), sample(r, b)];
        std::array::from_fn(|i| {
            let shift = [16, 8, 0][i];
            let mix = |a: f32, b: f32, f: f32| a + (b - a) * f;
            let [tl, tr, bl, br] = taps.map(|(dark, light)| {
                mix(
                    ((dark >> shift) & 255u32) as f32,
                    ((light >> shift) & 255u32) as f32,
                    pixel[i] as f32 / 255.,
                )
            });
            mix(mix(tl, tr, u), mix(bl, br, u), v).round() as u8
        })
    }
}

impl Canvas {
    /// 只对支持末级合成的表面启用，最小化或缩小时使用原画布的字形。
    pub(crate) fn begin_text(&mut self, w: usize, h: usize) {
        let size = self.viewport(w, h).map_or([0; 2], |[_, _, w, h]| [w, h]);
        self.text_layer.controls.begin_frame();
        self.text_layer.draws.clear();
        self.text_layer.size = size;
        self.text_layer.scale = [
            size[0] as f32 / self.width as f32,
            size[1] as f32 / self.height as f32,
        ];
    }

    /// 取得真实渲染字号倍率，不使用设备标称 DPI。
    pub(crate) fn text_scale(&self) -> Option<f32> {
        let scale = self.text_layer.scale[1];
        (self.recording && self.mobile_surface && scale > 1.).then_some(scale)
    }

    /// 未绘制或被裁剪掉的空格不应占用前一个字形的指令序号。
    pub(crate) fn command_count(&self) -> usize {
        self.retained.as_ref().map_or(0, |f| f.current.len())
    }

    /// 高分辨率和普通字形使用同一逻辑基线、字距和裁剪框。
    pub(crate) fn text_glyph(
        &mut self,
        command: usize,
        glyph: &Sprite,
        [x, y]: [i32; 2],
        offset: [i32; 2],
        rgba: [u8; 4],
    ) {
        if self.command_count() != command + 1 {
            return;
        }
        let origin = self.origin_x();
        let layer = &mut self.text_layer;
        let [sx, sy] = layer.scale;
        let [l, t, w, h] = self
            .clip
            .unwrap_or([-origin, 0, self.width as i32, self.height as i32]);
        let px = |x: i32| ((x + origin) as f32 * sx).round() as i32;
        let py = |y: i32| (y as f32 * sy).round() as i32;
        let pos = [px(x) + offset[0], py(y) + offset[1]];
        let clip = intersection(
            [px(l), py(t), px(l + w) - px(l), py(t + h) - py(t)],
            [0, 0, layer.size[0] as i32, layer.size[1] as i32],
        );
        let clip = intersection(
            clip,
            [pos[0], pos[1], glyph.width as i32, glyph.height as i32],
        );
        if clip[2] <= 0 || clip[3] <= 0 {
            return;
        }
        // 计入图片双线性采样的相邻像素，避免字形边缘越过前景。
        let [x, y, w, h] = clip.map(|v| v as usize);
        let left = axis(x, self.width, layer.size[0]).0;
        let top = axis(y, self.height, layer.size[1]).0;
        let bounds = [
            left,
            top,
            axis(x + w - 1, self.width, layer.size[0]).1 + 1 - left,
            axis(y + h - 1, self.height, layer.size[1]).1 + 1 - top,
        ]
        .map(|v| v as i32);
        layer.draws.push(Draw {
            command,
            glyph: glyph.clone(),
            pos,
            rgba,
            bounds,
            clip,
            foreground: 0..0,
        });
    }

    /// 从逻辑画布移除已有物理字形的指令。后画的文字直接在物理层叠加，其余前景按原序回放。
    pub(crate) fn finish_text(&mut self) {
        self.compose_text::<false>();
    }

    /// 保留逐字形全量合成作为测试基准。正式客户端只实例化按变化块更新的路径。
    fn compose_text<const FULL: bool>(&mut self) {
        let layer = &mut self.text_layer;

        let [w, h] = layer.size;
        let cols = w.div_ceil(SIDE);
        let table = (cols * h.div_ceil(SIDE)).div_ceil(ROW).max(1) * ROW;

        let Some(frame) = self.retained.as_mut() else {
            layer.pixels.clear();
            layer.pixels.resize(table, 0);
            layer.previous.clear();
            layer.revision = 0;
            return;
        };
        layer.lifted.clear();
        layer.lifted.resize(frame.current.len(), false);
        layer.foreground.clear();
        for d in &layer.draws {
            layer.lifted[d.command] = true;
        }
        let columns = self.width.div_ceil(TILE);
        let mut pending = Vec::new();
        layer.draws.retain_mut(|d| {
            pending.clear();
            let [x, y, bw, bh] = d.bounds.map(|v| v as usize);
            for row in y / TILE..(y + bh).div_ceil(TILE) {
                for col in x / TILE..(x + bw).div_ceil(TILE) {
                    for &i in frame.tiles[row * columns + col].iter().rev() {
                        if i <= d.command {
                            break;
                        }
                        if layer.lifted[i] {
                            continue;
                        }
                        let command = &frame.current[i];
                        let overlap = intersection(command.bounds, d.bounds);
                        if overlap == d.bounds && command.operation.opaque(d.bounds) {
                            return false;
                        }
                        if overlap[2] > 0 && overlap[3] > 0 {
                            pending.push(i);
                        }
                    }
                }
            }
            // 跨块的同一幅图只合成一次，避免半透明区域重复变暗。
            pending.sort_unstable();
            pending.dedup();
            let start = layer.foreground.len();
            layer.foreground.extend_from_slice(&pending);
            d.foreground = start..layer.foreground.len();
            true
        });
        for list in &mut frame.tiles {
            list.retain(|&i| !layer.lifted[i]);
        }
        // 名字跟随角色、帧率数字跳动时，静止的聊天区无需重新栅格化和混合前景。
        // 仍逐块核对所有交叠字形及其前景，旧位置消失的块同样要擦除。
        let reset = layer.revision == 0 || layer.previous_size != layer.size;
        let mut changed = reset || FULL;
        if !FULL {
            let mut tiles = std::mem::take(&mut layer.tiles);
            tiles.resize_with(cols * h.div_ceil(SIDE), TextTile::default);
            for (i, draw) in layer.draws.iter().enumerate() {
                for slot in draw.slots(cols) {
                    tiles[slot].current.push(i);
                }
            }
            for tile in &mut tiles {
                tile.dirty =
                    reset
                        || tile.current.len() != tile.previous.len()
                        || !tile.current.iter().zip(&tile.previous).all(|(&i, &j)| {
                            layer.draws[i].unchanged(&layer.previous[j], layer, frame)
                        });
                changed |= tile.dirty;
                std::mem::swap(&mut tile.current, &mut tile.previous);
                tile.current.clear();
            }
            layer.tiles = tiles;
        }
        // 即使内容相同，场景指令增删也可能改变索引，始终跟随 Frame::commit 换帧。
        std::mem::swap(&mut layer.previous_foreground, &mut layer.foreground);
        layer.previous_size = layer.size;
        std::mem::swap(&mut layer.previous, &mut layer.draws);
        layer.draws.clear();
        if !changed {
            return;
        }
        // 重建画布时不能误用同一呈现器上一次上传的内容。
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        layer.revision = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if reset || FULL {
            layer.pixels.clear();
            layer.pixels.resize(table, 0);
        } else {
            for (slot, tile) in layer.tiles.iter().enumerate() {
                if tile.dirty {
                    layer.pixels[slot] = 0;
                }
            }
        }
        for d in &layer.previous {
            if !FULL && !d.slots(cols).any(|slot| layer.tiles[slot].dirty) {
                continue;
            }
            let foreground = if d.foreground.is_empty() {
                None
            } else {
                let canvas = layer.scratch.get_or_insert_with(|| {
                    Box::new(Canvas::new(self.width, self.height).expect("沿用已验证的画布尺寸"))
                });
                Foreground::render(
                    canvas,
                    &mut layer.black,
                    frame,
                    &layer.previous_foreground[d.foreground.clone()],
                    d,
                    layer.size,
                )
            };
            let [l, t, w, h] = d.clip;
            for y in t..t + h {
                let src = (y - d.pos[1]) as usize * d.glyph.width;
                for x in l..l + w {
                    let p = d.glyph.pixels[src + (x - d.pos[0]) as usize];
                    if p[3] == 0 {
                        continue;
                    }
                    let (x, y) = (x as usize, y as usize);
                    let slot = y / SIDE * cols + x / SIDE;
                    if !FULL && !layer.tiles[slot].dirty {
                        continue;
                    }
                    if layer.pixels[slot] == 0 {
                        let n = layer.pixels.len();
                        layer.pixels[slot] = (n / ROW) as u32;
                        layer.pixels.resize(n + ROW, 0);
                    }
                    let index = layer.pixels[slot] as usize * ROW + (y % SIDE) * SIDE + x % SIDE;
                    let dst = layer.pixels[index].to_le_bytes();
                    let a = (p[3] as u32 * d.rgba[3] as u32 + 127) / 255;
                    let color = foreground.as_ref().map_or_else(
                        || {
                            std::array::from_fn(|i| {
                                ((p[i] as u32 * d.rgba[i] as u32 + 127) / 255) as u8
                            })
                        },
                        |f| f.color(x, y, p),
                    );
                    let rgb = |i: usize| {
                        ((a * color[i] as u32 + (255 - a) * dst[i] as u32 + 127) / 255) as u8
                    };
                    let alpha = a + (dst[3] as u32 * (255 - a) + 127) / 255;
                    layer.pixels[index] = u32::from_le_bytes([rgb(0), rgb(1), rgb(2), alpha as u8]);
                }
            }
        }
        if !FULL {
            // 稳定按物理块顺序收紧稀疏表，移除已擦掉的行。透明前景不会改变纹理布局。
            std::mem::swap(&mut layer.previous_pixels, &mut layer.pixels);
            layer.pixels.clear();
            layer.pixels.resize(table, 0);
            for slot in 0..layer.tiles.len() {
                let start = layer.previous_pixels[slot] as usize * ROW;
                if start != 0 {
                    layer.pixels[slot] = (layer.pixels.len() / ROW) as u32;
                    layer
                        .pixels
                        .extend_from_slice(&layer.previous_pixels[start..start + ROW]);
                }
            }
        }
    }

    /// 字形纹理内容的版本号，供不同后端分别记录最后一次上传。
    pub(crate) fn text_revision(&self) -> u64 {
        self.text_layer.revision
    }

    /// 向呈现后端提供已预乘透明度的稀疏字形块。
    pub(crate) fn text_pixels(&self) -> &[u32] {
        &self.text_layer.pixels
    }
}

#[cfg(test)]
#[path = "native_text_test.rs"]
mod tests;

#[cfg(test)]
include!("native_text_support_test.rs");
