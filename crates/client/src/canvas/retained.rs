//! 按实际绘制指令比较区域，不降低动画、游戏逻辑或窗口提交频率。
use crate::global::draw::{DrawBox, releaseClip};
use super::{Canvas, Sprite, SpriteStyle};
use std::{collections::HashMap, sync::Arc};

// 这是软件合成器的缓存块尺寸，不属于游戏数值，也不改变像素坐标。
pub(super) const TILE: usize = 32;
type Rect = [i32; 4];

#[derive(Clone)]
pub(super) enum Operation {
    Clear(u32),
    Vignette([i32; 2], [i32; 2]),
    Rect(Rect, [u8; 4]),
    Tile(Sprite, Rect),
    Hit(Arc<super::HitRaster>, [i32; 2], bool),
    Sprite {
        sprite: Sprite,
        position: [i32; 2],
        offset: [i32; 2],
        style: SpriteStyle,
        /// 0 为正常贴图，非零为八向单色描边的像素距离。
        outline: u8,
    },
}

/// 比较不可变图像的身份和几何；保留 Arc 所有权，防止释放后的地址重用造成误命中。
pub(super) fn same_sprite(a: &Sprite, b: &Sprite) -> bool {
    a.width == b.width
        && a.height == b.height
        && a.trim == b.trim
        && a.canvas == b.canvas
        && Arc::ptr_eq(&a.pixels, &b.pixels)
}

impl PartialEq for Operation {
    /// 使用精确参数比较，不以可能碰撞的哈希决定像素是否需要重绘。
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Hit(a, ap, am), Self::Hit(b, bp, bm)) => {
                ap == bp && am == bm && Arc::ptr_eq(a, b)
            }
            (Self::Clear(a), Self::Clear(b)) => a == b,
            (Self::Vignette(a, ar), Self::Vignette(b, br)) => a == b && ar == br,
            (Self::Rect(a, ac), Self::Rect(b, bc)) => a == b && ac == bc,
            (Self::Tile(a, ar), Self::Tile(b, br)) => ar == br && same_sprite(a, b),
            (
                Self::Sprite {
                    sprite: a,
                    position: ap,
                    offset: ao,
                    style: as_,
                    outline: al,
                },
                Self::Sprite {
                    sprite: b,
                    position: bp,
                    offset: bo,
                    style: bs,
                    outline: bl,
                },
            ) => ap == bp && ao == bo && as_ == bs && al == bl && same_sprite(a, b),
            _ => false,
        }
    }
}

/// 取屏幕矩形交集，所有加法先提升到 i64，保持极端离屏坐标安全。
pub(crate) fn intersection(a: Rect, b: Rect) -> Rect {
    let left = i64::from(a[0]).max(i64::from(b[0]));
    let top = i64::from(a[1]).max(i64::from(b[1]));
    let right =
        (i64::from(a[0]) + i64::from(a[2].max(0))).min(i64::from(b[0]) + i64::from(b[2].max(0)));
    let bottom =
        (i64::from(a[1]) + i64::from(a[3].max(0))).min(i64::from(b[1]) + i64::from(b[3].max(0)));
    [
        left as i32,
        top as i32,
        (right - left).max(0) as i32,
        (bottom - top).max(0) as i32,
    ]
}

/// 判断不透明矩形是否完整覆盖一个缓存块。
fn contains(outer: Rect, inner: Rect) -> bool {
    intersection(outer, inner) == inner
}

impl Operation {
    /// 帧裁剪随各副本移动。输出范围和局部回放所需的源范围都按同一距离向外扩展。
    fn outline_bounds(&self, [x, y, w, h]: Rect) -> Rect {
        let Self::Sprite { outline, .. } = self else {
            return [x, y, w, h];
        };
        let d = i32::from(*outline);
        [
            x.saturating_sub(d),
            y.saturating_sub(d),
            w.saturating_add(2 * d),
            h.saturating_add(2 * d),
        ]
    }

    /// 求保守覆盖范围；旋转与镜像使用原绘制器相同的四角变换。
    fn bounds(&self, screen: Rect) -> Rect {
        match self {
            Self::Clear(_) | Self::Vignette(..) => screen,
            Self::Rect(rect, _) => *rect,
            Self::Hit(image, pos, mirror) => image.bounds(*pos, *mirror),
            Self::Tile(sprite, rect) => {
                if sprite.canvas[0] > 0 && sprite.canvas[1] > 0 && !sprite.pixels.is_empty() {
                    *rect
                } else {
                    [0; 4]
                }
            }
            Self::Sprite {
                sprite,
                position,
                offset,
                style,
                outline,
            } => {
                if sprite.pixels.is_empty()
                    || style.rgba[3] == 0
                    || style.scale.contains(&0.)
                    || !style.scale.iter().all(|v| v.is_finite())
                    || !style.rotation.is_finite()
                {
                    return [0; 4];
                }
                // 原尺寸快速路径使用整数镜像和饱和坐标，不能用浮点近似代替。
                if style.scale[0].abs() == 1.
                    && style.scale[1] == 1.
                    && style.rotation == 0.
                    && style.flip == 0
                {
                    let x = if style.scale[0] < 0. {
                        i64::from(position[0].saturating_sub(offset[0]))
                            - i64::from(sprite.trim[0])
                            - sprite.width as i64
                    } else {
                        i64::from(position[0].saturating_add(offset[0])) + i64::from(sprite.trim[0])
                    };
                    let y = i64::from(position[1].saturating_add(offset[1]))
                        + i64::from(sprite.trim[1]);
                    let margin = i64::from(*outline);
                    let left = (x - margin).clamp(0, i64::from(screen[2]));
                    let top = (y - margin).clamp(0, i64::from(screen[3]));
                    let right = (x + sprite.width as i64 + margin).clamp(0, i64::from(screen[2]));
                    let bottom = (y + sprite.height as i64 + margin).clamp(0, i64::from(screen[3]));
                    return [
                        left as i32,
                        top as i32,
                        (right - left).max(0) as i32,
                        (bottom - top).max(0) as i32,
                    ];
                }
                let (sin, cos) = (-f64::from(style.rotation)).sin_cos();
                let [sx, sy] = style.scale.map(f64::from);
                let corners = style.local_corners(sprite, *offset).map(|(x, y)| {
                    (
                        f64::from(position[0]) + x * sx * cos - y * sy * sin,
                        f64::from(position[1]) + x * sx * sin + y * sy * cos,
                    )
                });
                let margin = f64::from(*outline);
                let left = (corners
                    .iter()
                    .map(|v| v.0)
                    .fold(f64::INFINITY, f64::min)
                    .floor()
                    - margin)
                    .clamp(0., f64::from(screen[2]));
                let top = (corners
                    .iter()
                    .map(|v| v.1)
                    .fold(f64::INFINITY, f64::min)
                    .floor()
                    - margin)
                    .clamp(0., f64::from(screen[3]));
                let right = (corners
                    .iter()
                    .map(|v| v.0)
                    .fold(f64::NEG_INFINITY, f64::max)
                    .ceil()
                    + margin)
                    .clamp(0., f64::from(screen[2]));
                let bottom = (corners
                    .iter()
                    .map(|v| v.1)
                    .fold(f64::NEG_INFINITY, f64::max)
                    .ceil()
                    + margin)
                    .clamp(0., f64::from(screen[3]));
                [
                    left as i32,
                    top as i32,
                    (right - left).max(0.) as i32,
                    (bottom - top).max(0.) as i32,
                ]
            }
        }
    }

    /// 按实际源区段确认缓存块被完全遮挡；图像透明边角不妨碍其内部的不透明区域。
    pub(super) fn opaque(&self, region: Rect) -> bool {
        match self {
            Self::Clear(_) => true,
            Self::Vignette(..) | Self::Hit(..) => false,
            Self::Rect(_, color) => color[3] == 255,
            Self::Tile(sprite, _) => {
                sprite.trim == [0; 2]
                    && sprite.canvas == [sprite.width as i32, sprite.height as i32]
                    && sprite.opaque()
            }
            Self::Sprite {
                sprite,
                position,
                offset,
                style,
                outline,
            } => {
                if *outline != 0
                    || style.rgba[3] != 255
                    || !matches!(style.effect, 0 | 5)
                    || style.scale[0].abs() != 1.
                    || style.scale[1] != 1.
                    || style.rotation != 0.
                    || style.flip != 0
                {
                    return false;
                }
                if sprite.opaque() {
                    return true;
                }
                let mirror = style.scale[0] < 0.;
                let x = if mirror {
                    i64::from(position[0].saturating_sub(offset[0]))
                        - i64::from(sprite.trim[0])
                        - sprite.width as i64
                } else {
                    i64::from(position[0].saturating_add(offset[0])) + i64::from(sprite.trim[0])
                };
                let y =
                    i64::from(position[1].saturating_add(offset[1])) + i64::from(sprite.trim[1]);
                let left = (i64::from(region[0]) - x) as usize;
                let right = left + region[2] as usize;
                let top = (i64::from(region[1]) - y) as usize;
                let bottom = top + region[3] as usize;
                let (first, last) = if mirror {
                    (sprite.width - right, sprite.width - left)
                } else {
                    (left, right)
                };
                sprite.opaque_region([first, top, last - first, bottom - top])
            }
        }
    }

    /// 按原入口执行一次指令，回放时录制开关已经关闭。
    fn draw(&self, canvas: &mut Canvas) {
        let start = canvas.profile_start();
        match self {
            Self::Clear(color) => canvas.clear(*color),
            Self::Hit(image, pos, mirror) => image.draw(canvas, *pos, *mirror),
            Self::Vignette(center, radii) => canvas.vignette(*center, *radii),
            Self::Rect([x, y, w, h], color) => DrawBox(canvas, *x, *y, *w, *h, *color),
            Self::Tile(sprite, rect) => canvas.tile(sprite, *rect),
            Self::Sprite {
                sprite,
                position,
                offset,
                style,
                outline,
            } => {
                if *outline != 0 {
                    canvas.sprite_outline_at_distance(sprite, *position, *offset, *style, *outline);
                } else {
                    canvas.sprite_anchored(sprite, *position, *offset, *style);
                }
            }
        }
        if start.is_some() {
            let name = match self {
                Self::Clear(_) => "raster:clear".into(),
                Self::Hit(..) => "raster:hit".into(),
                Self::Vignette(..) => "raster:vignette".into(),
                Self::Rect(_, color) => format!("raster:rect:{color:?}"),
                Self::Tile(sprite, _) => format!("raster:tile:{}x{}", sprite.width, sprite.height),
                Self::Sprite {
                    sprite,
                    style,
                    outline,
                    ..
                } => format!(
                    "raster:sprite:{}x{}:{style:?}:outline={outline}",
                    sprite.width, sprite.height
                ),
            };
            canvas.profile_control(&name, start);
        }
    }
}

pub(super) struct Command {
    pub(super) operation: Operation,
    pub(super) clip: Option<Rect>,
    pub(super) bounds: Rect,
}

impl PartialEq for Command {
    /// 裁剪、几何和源内容都相同才认为该绘制操作可复用。
    fn eq(&self, other: &Self) -> bool {
        self.clip == other.clip && self.operation == other.operation
    }
}

/// 连续的 LINEARDODGE 只做逐通道饱和加法。先在黑底按原取整顺序画一次，
/// 重绘时即可用一次行加法覆盖变化区域。混入普通透明层时这个等式不成立。
struct AdditiveLayers {
    end: usize,
    bounds: Rect,
    pixels: Vec<u32>,
}

impl Command {
    /// 局部回放时描边需要读取相邻源像素，但输出不得越过重绘区域。
    fn clip_region(&self, canvas: &mut Canvas, region: Rect) -> Rect {
        let source = self.operation.outline_bounds(region);
        let clip = self.clip.map_or(source, |c| intersection(c, source));
        let full = region == [0, 0, canvas.width as i32, canvas.height as i32];
        releaseClip(canvas, if full { self.clip } else { Some(clip) });
        canvas.outline_clip = (source != region && !full).then_some(region);
        clip
    }

    /// 用原始混合和裁剪在字形周围重放前景。
    #[cfg(any(test, mobile_platform))]
    pub(super) fn draw_region(&self, canvas: &mut Canvas, region: Rect) {
        self.clip_region(canvas, region);
        self.operation.draw(canvas);
    }

    /// 限于相同锚点的无旋转附层。描边、特殊翻转和其他混合都中止合成。
    fn additive_anchor(&self) -> Option<[i32; 2]> {
        match &self.operation {
            Operation::Sprite {
                position,
                style,
                outline: 0,
                ..
            } if style.effect == 2 && style.rotation == 0. && style.flip == 0 => Some(*position),
            _ => None,
        }
    }
}

impl AdditiveLayers {
    /// 只缓存被重复请求的可见区域。裁剪、位置、样式或源图变化由 Command 相等性检查淘汰。
    fn build(commands: &[Command], start: usize, region: Rect, budget: usize) -> Option<Self> {
        if budget < TILE * TILE {
            return None;
        }
        let first = &commands[start];
        let anchor = first.additive_anchor()?;
        let mut end = start + 1;
        let [mut x, mut y, w, h] = first.bounds;
        let (mut right, mut bottom) = (x + w, y + h);
        for c in &commands[end..] {
            if c.clip != first.clip || c.additive_anchor() != Some(anchor) {
                break;
            }
            let [l, t, w, h] = c.bounds;
            x = x.min(l);
            y = y.min(t);
            right = right.max(l + w);
            bottom = bottom.max(t + h);
            end += 1;
        }
        if end == start + 1 {
            return None;
        }
        let bounds = intersection([x, y, right - x, bottom - y], region);
        let [x, y, w, h] = bounds;
        let area = w as usize * h as usize;
        if area > budget || area < TILE * TILE {
            return None;
        }
        let pos = [anchor[0].checked_sub(x)?, anchor[1].checked_sub(y)?];
        let mut image = Canvas::new(w as usize, h as usize).ok()?;
        for c in &commands[start..end] {
            if let Operation::Sprite {
                sprite,
                offset,
                style,
                ..
            } = &c.operation
            {
                image.sprite_anchored(sprite, pos, *offset, *style);
            }
        }
        Some(Self {
            end,
            bounds,
            pixels: image.pixels,
        })
    }

    /// 保留原始指令做脏块比较，仅当整个重绘区域都在缓存内时才替换连续指令。
    fn draw(&self, canvas: &mut Canvas, region: Rect) {
        let [x, y, w, h] = intersection(self.bounds, region);
        for row in y..y + h {
            let dst = row as usize * canvas.width + x as usize;
            let src = ((row - self.bounds[1]) * self.bounds[2] + x - self.bounds[0]) as usize;
            super::blend::add_packed_row(
                &mut canvas.pixels[dst..dst + w as usize],
                &self.pixels[src..src + w as usize],
                false,
            );
        }
    }
}

/// 画面锚点以外的全部取样参数。源地址的有效期由当前帧及上一帧的指令持有。
#[derive(PartialEq, Eq, Hash)]
struct SampleKey {
    source: usize,
    dimensions: [usize; 2],
    trim: [i32; 2],
    offset: [i32; 2],
    rgba: [u8; 4],
    effect: i16,
    flip: i16,
    rotation: u32,
    scale: [u32; 2],
}

/// 只对需要的局部矩形采样，命中上一帧时直接分发已有图像。
struct SampleJob<'a> {
    ids: Vec<usize>,
    saved: usize,
    cost: usize,
    key: SampleKey,
    cached: Option<Arc<super::HitRaster>>,
    sprite: &'a Sprite,
    style: SpriteStyle,
    window: Rect,
}

/// 软件合成时保留一张完整底图。end 是已经按原顺序绘制的指令数，零表示不可复用。
#[derive(Default)]
struct Backdrop {
    pixels: Vec<u32>,
    end: usize,
}

impl Backdrop {
    /// 只有前后帧的全部底层指令一致时，才能直接恢复变化区内的底色。
    fn restore(&self, canvas: &mut Canvas, [x, y, w, h]: Rect) {
        let start = y as usize * canvas.width;
        let end = start + h as usize * canvas.width;
        if w as usize == canvas.width {
            canvas.pixels[start..end].copy_from_slice(&self.pixels[start..end]);
        } else {
            for row in (start..end).step_by(canvas.width) {
                let left = row + x as usize;
                let range = left..left + w as usize;
                canvas.pixels[range.clone()].copy_from_slice(&self.pixels[range]);
            }
        }
    }
}

pub(super) struct Frame {
    #[cfg(test)]
    gpu: Option<Box<super::gpu::TestDevice>>,
    additive: HashMap<usize, AdditiveLayers>,
    #[cfg(test)]
    disable_additive: bool,
    samples: HashMap<SampleKey, Arc<super::HitRaster>>,
    // 本帧未使用、同源粒子仍在旋转的取样。与本帧取样共用一份预算。
    older_samples: HashMap<SampleKey, Arc<super::HitRaster>>,
    backdrop: Backdrop,
    screen: Rect,
    columns: usize,
    // 缩放加法层每列共用同一段源图横坐标。
    source_columns: Vec<[usize; 2]>,
    rows: usize,
    pub(super) world_images: Vec<usize>,
    pub(super) camera: [i32; 2],
    pub(super) current: Vec<Command>,
    pub(super) previous: Vec<Command>,
    pub(super) tiles: Vec<Vec<usize>>,
    previous_tiles: Vec<Vec<usize>>,
    // 同一幅大图可能覆盖数百个脏块。每帧对相同的前后指令索引只比较一次。
    compared: Vec<(usize, bool)>,
    pub(super) dirty: Vec<bool>,
    pub(super) regions: Vec<Rect>,
    reference: Option<Box<Canvas>>,
    used: Vec<bool>,
}

impl Frame {
    /// 后端丢失时完整重放当前画面，避免再次推进动画、音频和命中登记。
    pub(super) fn replay(&self, canvas: &mut Canvas, committed: bool) {
        let original = canvas.clip;
        let commands = if committed {
            &self.previous
        } else {
            &self.current
        };
        for command in commands {
            releaseClip(canvas, command.clip);
            command.operation.draw(canvas);
        }
        releaseClip(canvas, original);
    }

    /// 前后两帧保存指令和索引，软件底图只在大面积反复重绘时按需分配。
    pub(super) fn new(width: usize, height: usize) -> Self {
        let columns = width.div_ceil(TILE);
        let rows = height.div_ceil(TILE);
        Self {
            #[cfg(test)]
            gpu: None,
            additive: HashMap::new(),
            #[cfg(test)]
            disable_additive: false,
            samples: HashMap::new(),
            older_samples: HashMap::new(),
            backdrop: Backdrop::default(),
            screen: [0, 0, width as i32, height as i32],
            columns,
            source_columns: vec![[0; 2]; columns],
            rows,
            world_images: Vec::new(),
            camera: [0; 2],
            current: Vec::new(),
            previous: Vec::new(),
            tiles: vec![Vec::new(); columns * rows],
            previous_tiles: vec![Vec::new(); columns * rows],
            compared: Vec::new(),
            dirty: vec![true; columns * rows],
            regions: Vec::new(),
            reference: std::env::var_os("DNF_VERIFY_DRAW_CACHE")
                .map(|_| Box::new(Canvas::new(width, height).unwrap())),
            used: Vec::new(),
        }
    }

    /// 清空复用的容器，保留上一帧用于精确比较。
    pub(super) fn begin(&mut self) {
        self.world_images.clear();
        self.current.clear();
        for tile in &mut self.tiles {
            tile.clear();
        }
    }

    /// 记录同一镜头下未被屏幕裁掉的图块。其它镜头仍使用已有屏幕坐标。
    pub(super) fn push_world(&mut self, operation: Operation, camera: [i32; 2]) {
        let index = self.current.len();
        self.push(operation, None);
        if self.current.len() != index && (self.world_images.is_empty() || self.camera == camera) {
            self.camera = camera;
            self.world_images.push(index);
        }
    }

    /// 登记屏幕内指令，将被完全不透明上层遮住的旧指令从相应块中排除。
    pub(super) fn push(&mut self, operation: Operation, clip: Option<Rect>) {
        let output_clip = clip.map(|rect| operation.outline_bounds(rect));
        let bounds = intersection(
            operation.bounds(self.screen),
            output_clip.map_or(self.screen, |c| intersection(c, self.screen)),
        );
        if bounds[2] == 0 || bounds[3] == 0 {
            return;
        }
        let index = self.current.len();
        self.current.push(Command {
            operation,
            clip,
            bounds,
        });
        let x_end = (bounds[0] + bounds[2]) as usize;
        let y_end = (bounds[1] + bounds[3]) as usize;
        let cols = bounds[0] as usize / TILE..x_end.div_ceil(TILE);
        let rows = bounds[1] as usize / TILE..y_end.div_ceil(TILE);
        let op = &self.current[index].operation;
        // 加法不会遮挡底层。只对放缩且跨行跨列的贴图检查透明空块，按轴复用源区间。
        if let Operation::Sprite {
            sprite,
            position,
            offset,
            style,
            outline: 0,
        } = op
            && style.effect == 2
            && style.effect_rgb.is_none()
            && style.rotation == 0.
            && style.flip == 0
            && (style.scale[0].abs() != 1. || style.scale[1] != 1.)
            && bounds[2] > TILE as i32
            && bounds[3] > TILE as i32
        {
            let range = |axis: usize, tile: usize| {
                let size = [sprite.width, sprite.height][axis] as f64;
                let sample = |pixel: i32| {
                    ((f64::from(pixel) + 0.5 - f64::from(position[axis]))
                        / f64::from(style.scale[axis])
                        - f64::from(offset[axis])
                        - f64::from(sprite.trim[axis]))
                    .floor()
                };
                let a = sample((tile * TILE) as i32);
                let b = sample(((tile + 1) * TILE).min(self.screen[axis + 2] as usize) as i32 - 1);
                [
                    a.min(b).clamp(0., size) as usize,
                    (a.max(b) + 1.).clamp(0., size) as usize,
                ]
            };
            for x in cols.clone() {
                self.source_columns[x] = range(0, x);
            }
            for y in rows {
                let [top, bottom] = range(1, y);
                for x in cols.clone() {
                    let [left, right] = self.source_columns[x];
                    if sprite.additive_visible([left, top, right, bottom], style.rgba[3]) {
                        self.tiles[y * self.columns + x].push(index);
                    }
                }
            }
            return;
        }
        if matches!(op, Operation::Hit(..))
            || matches!(op, Operation::Sprite { style, .. } if style.effect == 2 || style.rgba[3] != 255)
        {
            for y in rows {
                let row = y * self.columns;
                for tile in &mut self.tiles[row + cols.start..row + cols.end] {
                    tile.push(index);
                }
            }
            return;
        }
        for y in rows {
            for x in cols.clone() {
                let left = (x * TILE) as i32;
                let top = (y * TILE) as i32;
                let rect = [
                    left,
                    top,
                    (self.screen[2] - left).min(TILE as i32),
                    (self.screen[3] - top).min(TILE as i32),
                ];
                let tile = &mut self.tiles[y * self.columns + x];
                if contains(bounds, rect) && self.current[index].operation.opaque(rect) {
                    tile.clear();
                }
                tile.push(index);
            }
        }
    }

    /// 按局部坐标复用同源精灵的取样，不合并有前后顺序的半透明图层。
    fn repeated_sprites(&mut self, start: usize) -> Vec<Option<Arc<super::HitRaster>>> {
        use rayon::prelude::*;
        let mut previous = std::mem::take(&mut self.samples);
        let mut groups = HashMap::with_capacity(previous.len().min(self.current.len() - start));
        let screen = self.screen[2] as usize * self.screen[3] as usize;
        let mut work = 0usize;
        for (i, cmd) in self.current.iter().enumerate().skip(start) {
            let Operation::Sprite {
                sprite,
                offset,
                style,
                outline,
                ..
            } = &cmd.operation
            else {
                continue;
            };
            // 旋转的单色描边只取源 Alpha，和同一几何的原色本体共用一张取样图。
            // 描边颜色及透明度仍由各自的绘制指令在原层次调制。
            let mut style = *style;
            if *outline != 0 {
                if style.rotation == 0. || style.effect != 2 || style.effect_rgb.is_none() {
                    continue;
                }
                style.rgba = [255; 4];
                style.effect = 0;
                style.effect_rgb = None;
            }
            if (style.flip != 0 && (style.rotation != 0. || !matches!(style.flip, 1..=3)))
                || style.alpha_ref != 0
                || !matches!(style.effect, 0 | 2)
                || style.effect_rgb.is_some()
                // 负比例也由相同的逆变换取样，方向已包含在键中。原尺寸正反向均有整数行路径。
                || (style.flip == 0 && style.rotation == 0.
                    && style.scale[0].abs() == 1. && style.scale[1] == 1.)
            {
                continue;
            }
            let key = SampleKey {
                source: Arc::as_ptr(&sprite.pixels) as usize,
                dimensions: [sprite.width, sprite.height],
                trim: sprite.trim,
                offset: *offset,
                rgba: style.rgba,
                effect: style.effect,
                flip: style.flip,
                rotation: style.rotation.to_bits(),
                scale: style.scale.map(f32::to_bits),
            };
            let entry = groups.entry(key).or_insert_with(|| (Vec::new(), 0usize));
            entry.0.push(i);
            entry.1 += cmd.bounds[2] as usize * cmd.bounds[3] as usize;
            if entry.0.len() > 1 || style.flip != 0 {
                work += cmd.bounds[2] as usize * cmd.bounds[3] as usize;
            }
        }
        // 对称附层在爆炸起始帧已超过半屏取样量，此时同源粒子的重复量仍小。
        // 旋转图像需要逐点逆变换，即使总面积不到半屏，重复投影也值得共用取样。
        let large = work >= screen / 2;
        // 每个落点先减去自身坐标，再合并同源图的局部可见范围。对称展开的单图也可分轴并行取样。
        let mut jobs = Vec::with_capacity(groups.len());
        for (key, (ids, area)) in groups {
            let Operation::Sprite { sprite, style, .. } = &self.current[ids[0]].operation else {
                continue;
            };
            // 成群缩放的同帧精灵即使不足半屏也只取样一次，仍逐个按原顺序混合。
            if !large && style.rotation == 0. && ids.len() == 1 && style.flip != 0 {
                continue;
            }
            // 投影常被多个变化区分割。按不相交区域的总面积判断是否值得一次性取样。
            let single = ids.len() == 1 && style.flip == 0;
            if single && !previous.contains_key(&key) && !self.older_samples.contains_key(&key) {
                if style.rotation == 0. {
                    continue;
                }
                let cmd = &self.current[ids[0]];
                // 镜头改变投影的落点，原图、局部偏移和样式相同时仍可共用局部坐标取样。
                let moved = self.previous.get(ids[0]).is_some_and(|old| {
                    matches!(&old.operation, Operation::Sprite {
                        sprite: source, offset, style: old_style, outline: 0, ..
                    } if same_sprite(sprite, source) && *offset == key.offset && old_style == style)
                });
                // 连续发射的同图粒子各自插值，下一帧通常由后一个粒子走到这个角度。
                // 邻接只决定是否值得取样。跨位置复用仍需完整 SampleKey 和裁剪范围匹配。
                let rotating = |index| matches!(self.current.get(index),
                    Some(Command { operation: Operation::Sprite {
                        sprite: other, style: adjacent, outline: 0, ..
                    }, .. }) if adjacent.rotation != 0. && same_sprite(sprite, other));
                if !moved && !(ids[0] > 0 && rotating(ids[0] - 1)) && !rotating(ids[0] + 1) {
                    continue;
                }
                let dirty: usize = self
                    .regions
                    .iter()
                    .map(|&region| {
                        let [_, _, w, h] = intersection(region, cmd.bounds);
                        w as usize * h as usize
                    })
                    .sum();
                // 至少一半可见区域需要重画时才预取，其余小块沿用直接绘制。
                if dirty * 2 < area {
                    continue;
                }
            }
            let (mut left, mut top, mut right, mut bottom) =
                (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
            for &i in &ids {
                let cmd = &self.current[i];
                let Operation::Sprite { position, outline, .. } = &cmd.operation else {
                    unreachable!()
                };
                let [x, y, w, h] = cmd.bounds.map(i64::from);
                let x = x - i64::from(position[0]);
                let y = y - i64::from(position[1]);
                // 画布外处于描边距离内的源中心仍可向画布内贡献颜色。
                let margin = i64::from(*outline);
                left = left.min(x - margin);
                top = top.min(y - margin);
                right = right.max(x + w + margin);
                bottom = bottom.max(y + h + margin);
            }
            let [Ok(x), Ok(y), Ok(w), Ok(h)] =
                [left, top, right - left, bottom - top].map(i32::try_from)
            else {
                continue;
            };
            if x.checked_add(w).is_none() || y.checked_add(h).is_none() {
                continue;
            }
            let size = (w as usize).saturating_mul(h as usize);
            if area > size || (area == size && (style.flip != 0 || single)) {
                let window = [x, y, w, h];
                let cached = previous
                    .remove(&key)
                    .or_else(|| self.older_samples.remove(&key))
                    .filter(|image| contains(image.bounds([0, 0], false), window));
                let cost = cached.as_ref().map_or(size, |image| image.sample_cost());
                let style = SpriteStyle {
                    rgba: key.rgba,
                    effect: key.effect,
                    effect_rgb: None,
                    ..*style
                };
                jobs.push(SampleJob {
                    ids,
                    saved: area - size,
                    cost,
                    key,
                    cached,
                    sprite,
                    style,
                    window,
                });
            }
        }
        // 新图按完整矩形预留，缓存按实际存储量计入原有八屏预算。本帧使用的图像优先。
        let mut budget = screen * 8;
        let total = jobs.iter().map(|job| job.cost).sum::<usize>();
        if total <= budget {
            budget -= total;
        } else {
            jobs.sort_unstable_by_key(|j| (std::cmp::Reverse(j.saved), j.ids[0]));
            jobs.retain(|j| {
                if j.cost > budget {
                    return false;
                }
                budget -= j.cost;
                true
            });
        }
        if jobs.is_empty() {
            self.older_samples.clear();
            return Vec::new();
        }
        // 帧间隔不等时，相同的旋转角、大小与透明度可能隔几帧再次出现。
        // 同一源图须在本帧有不同角度，单一投影或描边不留历史。当前命令持有源图，
        // 防止释放后的地址复用。额外索引数也受本帧指令数限制，避免极小图累积。
        if budget != 0 && (large || total >= screen / 2)
            && (!previous.is_empty() || !self.older_samples.is_empty())
        {
            let mut sources = HashMap::new();
            for job in jobs.iter().filter(|j| j.style.rotation != 0.) {
                let (angle, multiple) = sources
                    .entry(job.key.source)
                    .or_insert((job.key.rotation, false));
                *multiple |= *angle != job.key.rotation;
            }
            let mut remaining = self.current.len() - start;
            let mut keep = |key: &SampleKey, image: &mut Arc<super::HitRaster>| {
                let cost = image.sample_cost();
                if remaining == 0 || key.rotation == 0 || cost > budget
                    || !matches!(sources.get(&key.source), Some((_, true)))
                {
                    return false;
                }
                remaining -= 1;
                budget -= cost;
                true
            };
            // 优先保留最近一帧使用过的样本，其次才是更早的角度。
            previous.retain(&mut keep);
            self.older_samples.retain(keep);
            self.older_samples.extend(previous.drain());
        } else {
            self.older_samples.clear();
            previous.clear();
        }
        self.samples = previous;
        // 已有取样直接分发，不为全命中帧启动并行任务。
        if jobs.iter().any(|job| job.cached.is_none()) {
            // 小批量轴对齐缩放按整张图取样，避免投递比取样本身更耗时的并行任务。
            let missing = jobs.iter()
                .filter(|j| j.cached.is_none())
                .map(|j| j.cost)
                .sum::<usize>();
            let parallel = missing >= screen / rayon::current_num_threads()
                && (large || jobs.iter().any(|job| job.style.rotation != 0.));
            // 已按图片分工时，小图不再逐块派发到同一线程池。
            let split = parallel && jobs.len() < rayon::current_num_threads();
            let sample = |job: &mut SampleJob<'_>| {
                if job.cached.is_none() {
                    job.cached = Some(Arc::new(super::HitRaster::transformed(
                        job.sprite,
                        job.key.offset,
                        job.style,
                        job.window,
                        if split { TILE } else { job.window[3] as usize },
                    )));
                }
            };
            if parallel {
                jobs.par_iter_mut().for_each(sample);
            } else {
                jobs.iter_mut().for_each(sample);
            }
        }
        let mut images = vec![None; self.current.len()];
        for job in jobs {
            let image = job.cached.unwrap();
            for i in job.ids {
                images[i] = Some(image.clone());
            }
            self.samples.insert(job.key, image);
        }
        images
    }

    /// 合并相邻变化块，按原始顺序、混合公式和裁剪重新绘制，最后交换前后帧。
    pub(super) fn finish(&mut self, canvas: &mut Canvas) {
        self.damage(canvas);
        self.rasterize(canvas);
        #[cfg(test)]
        self.compare_gpu(canvas);
        self.commit();
    }

    /// 同一对指令在覆盖到的所有块中共用一次比较，前帧索引改变时重新判断。
    fn compare_tiles(&mut self) {
        self.compared.clear();
        self.compared
            .resize(self.current.len(), (usize::MAX, false));
        for (i, tile) in self.tiles.iter().enumerate() {
            let previous = &self.previous_tiles[i];
            self.dirty[i] = self.previous.is_empty()
                || tile.len() != previous.len()
                || tile.iter().zip(previous).any(|(&a, &b)| {
                    let pair = &mut self.compared[a];
                    if pair.0 != b {
                        *pair = (b, self.current[a] != self.previous[b]);
                    }
                    pair.1
                });
        }
    }

    /// 两种后端共用遮挡剔除后的有序指令和变化范围。
    pub(super) fn damage(&mut self, canvas: &mut Canvas) {
        self.compare_tiles();
        self.regions.clear();
        for y in 0..self.rows {
            let mut x = 0;
            while x < self.columns {
                if !self.dirty[y * self.columns + x] {
                    x += 1;
                    continue;
                }
                let start = x;
                while x < self.columns && self.dirty[y * self.columns + x] {
                    x += 1;
                }
                let rect = intersection(
                    [
                        (start * TILE) as i32,
                        (y * TILE) as i32,
                        ((x - start) * TILE) as i32,
                        TILE as i32,
                    ],
                    self.screen,
                );
                if let Some(previous) = self
                    .regions
                    .iter_mut()
                    .rev()
                    .find(|r| r[0] == rect[0] && r[2] == rect[2] && r[1] + r[3] == rect[1])
                {
                    previous[3] += rect[3];
                } else {
                    self.regions.push(rect);
                }
            }
        }
        canvas.frame_damage = [
            self.current.len(),
            self.regions
                .iter()
                .map(|r| r[2] as usize * r[3] as usize)
                .sum(),
            self.regions.len(),
        ];
    }

    /// 显存底图只保存从不透明底色开始的连续指令。复用脏块比较中已经核对的结果。
    #[cfg(not(target_env = "ohos"))]
    pub(super) fn stable_prefix(&self, tile: usize, limit: usize) -> usize {
        // 全屏清除之后，每块起点只能是清除本身或完全遮住该块的不透明指令。
        if !matches!(
            self.current.first(),
            Some(Command {
                operation: Operation::Clear(_),
                clip: None,
                ..
            })
        ) {
            return 0;
        }
        self.tiles[tile]
            .iter()
            .zip(&self.previous_tiles[tile])
            .take(limit)
            .take_while(|&(&a, &b)| {
                let (old, changed) = self.compared[a];
                if old == b {
                    !changed
                } else {
                    self.current[a] == self.previous[b]
                }
            })
            .count()
    }

    /// 在合成完成后交换缓存，保留本帧指令供下帧逐块比较。
    pub(super) fn commit(&mut self) {
        std::mem::swap(&mut self.current, &mut self.previous);
        std::mem::swap(&mut self.tiles, &mut self.previous_tiles);
    }

    /// 仅在整屏重绘时顺手保存连续两帧相同的底层。只要有一块被后续不透明层剔除了底色，
    /// 就不能从这次回放取底图，否则遮挡物移走后会露出旧像素。无变化帧也要检查被遮住的指令。
    fn backdrop_boundary(&mut self) -> Option<usize> {
        let end = self.backdrop.end;
        if end != 0 && self.current.get(..end) != Some(&self.previous[..end]) {
            self.backdrop.end = 0;
        }
        if self.backdrop.end != 0
            || self.regions.as_slice() != [self.screen]
            || !matches!(
                self.current.first(),
                Some(Command {
                    operation: Operation::Clear(_),
                    clip: None,
                    ..
                })
            )
        {
            return None;
        }
        let end = self
            .current
            .iter()
            .zip(&self.previous)
            .take_while(|(a, b)| !matches!(a.operation, Operation::Hit(..)) && a == b)
            .count();
        // 复制底图也需要一屏读写。少量指令仍交给普通回放。
        if end <= 1
            || end == self.current.len()
            || self
                .tiles
                .iter()
                .any(|tile| tile.first().is_none_or(|&i| i >= end))
        {
            return None;
        }
        let area: usize = self.current[1..end]
            .iter()
            .map(|c| c.bounds[2] as usize * c.bounds[3] as usize)
            .sum();
        (area > self.screen[2] as usize * self.screen[3] as usize).then_some(end)
    }

    /// 全屏移动时，只清除仍需底色的连续块。其它块已被不透明图层完全覆盖。
    fn clear_visible(&self, canvas: &mut Canvas, color: u32) {
        let fill = color & 0x00ff_ffff;
        for (row, tiles) in self.tiles.chunks_exact(self.columns).enumerate() {
            let top = row * TILE;
            let bottom = (top + TILE).min(canvas.height);
            let mut x = 0;
            while x < self.columns {
                if tiles[x].first() != Some(&0) {
                    x += 1;
                    continue;
                }
                let left = x * TILE;
                x += 1;
                while x < self.columns && tiles[x].first() == Some(&0) {
                    x += 1;
                }
                let right = (x * TILE).min(canvas.width);
                if left == 0 && right == canvas.width {
                    canvas.pixels[top * canvas.width..bottom * canvas.width].fill(fill);
                } else {
                    for y in top..bottom {
                        let line = y * canvas.width;
                        canvas.pixels[line + left..line + right].fill(fill);
                    }
                }
            }
        }
    }

    /// 软件后端只回放变化区域。
    fn rasterize(&mut self, canvas: &mut Canvas) {
        let original_clip = canvas.clip;
        let capture = self.backdrop_boundary();
        let start = self.backdrop.end;
        self.used.resize(self.current.len(), false);
        let repeated = if self.regions.is_empty() {
            // 同一毫秒可能多次提交。指令完全一致时源图仍由当前帧持有，不丢弃局部取样。
            // 即使屏幕未变化，被遮挡的源图也可能换帧，不能只凭空变化区延长地址的有效期。
            if (!self.samples.is_empty() || !self.older_samples.is_empty())
                && self.current != self.previous
            {
                self.samples.clear();
                self.older_samples.clear();
            }
            Vec::new()
        } else {
            self.repeated_sprites(start)
        };
        // 最多缓存一个屏幕的加法图像。被插入、删除或换帧的指令不复用旧像素。
        self.additive.retain(|&i, batch| {
            self.current
                .get(i..batch.end)
                .is_some_and(|commands| commands == &self.previous[i..batch.end])
        });
        let mut budget = canvas.pixels.len()
            - self
                .additive
                .values()
                .map(|v| v.pixels.len())
                .sum::<usize>();
        #[cfg(test)]
        self.apply_additive_limit(&mut budget);
        let mut hits = Vec::new();
        for &region in &self.regions {
            if start != 0 {
                self.backdrop.restore(canvas, region);
            }
            self.used.fill(false);
            for y in region[1] as usize / TILE..((region[1] + region[3]) as usize).div_ceil(TILE) {
                for x in
                    region[0] as usize / TILE..((region[0] + region[2]) as usize).div_ceil(TILE)
                {
                    for &index in &self.tiles[y * self.columns + x] {
                        self.used[index] = true;
                    }
                }
            }
            for (index, command) in self.current.iter().enumerate().skip(start) {
                if capture == Some(index) {
                    super::hit_raster::draw_hits(canvas, &mut hits, TILE);
                    self.backdrop.pixels.clone_from(&canvas.pixels);
                    self.backdrop.end = index;
                }
                if !self.used[index] {
                    continue;
                }
                if index == 0
                    && command.clip.is_none()
                    && region == self.screen
                    && let Operation::Clear(color) = command.operation
                {
                    self.clear_visible(canvas, color);
                    continue;
                }
                let Some(bounds) = crate::global::draw::IsIntersectRect(command.bounds, region) else {
                    continue;
                };
                // 粒子和命中均按原次序合成。其他指令须等此前所有落点完成。
                if let Some(Some(image)) = repeated.get(index)
                    && let Operation::Sprite { position, outline: 0, .. } = &command.operation
                {
                    hits.push(super::hit_raster::HitBlit {
                        image,
                        pos: *position,
                        mirror: false,
                        bounds,
                    });
                    continue;
                }
                if let Operation::Hit(image, pos, mirror) = &command.operation {
                    hits.push(super::hit_raster::HitBlit {
                        image,
                        pos: *pos,
                        mirror: *mirror,
                        bounds,
                    });
                    continue;
                }
                super::hit_raster::draw_hits(canvas, &mut hits, TILE);
                if let Some(anchor) = command.additive_anchor()
                    && self
                        .current
                        .get(index + 1)
                        .is_some_and(|c| c.additive_anchor() == Some(anchor))
                {
                    if !self.additive.contains_key(&index)
                        && self
                            .previous
                            .get(index..index + 2)
                            .is_some_and(|pair| self.current.get(index..index + 2) == Some(pair))
                        && let Some(batch) =
                            AdditiveLayers::build(&self.current, index, region, budget)
                    {
                        budget -= batch.pixels.len();
                        self.additive.insert(index, batch);
                    }
                    if let Some(batch) = self.additive.get(&index)
                        && capture.is_none_or(|cut| index >= cut || batch.end <= cut)
                        && self.current[index..batch.end].iter().all(|c| {
                            crate::global::draw::IsIntersectRect(c.bounds, region)
                                .is_none_or(|r| contains(batch.bounds, r))
                        })
                    {
                        batch.draw(canvas, region);
                        self.used[index + 1..batch.end].fill(false);
                        continue;
                    }
                }
                let clip = command.clip_region(canvas, region);
                if let Some(Some(image)) = repeated.get(index)
                    && let Operation::Sprite { position, style, outline, .. } = &command.operation
                    && *outline != 0
                    && let Some(color) = style.effect_rgb
                    && let Some(pixels) = image.alpha_rows()
                {
                    let rect = image.bounds(*position, false);
                    let [l, t, w, h] = intersection(rect, clip).map(i64::from);
                    if w > 0 && h > 0 {
                        canvas.outline_rows(
                            pixels,
                            [i64::from(rect[0]), i64::from(rect[1])],
                            [l, t, l + w, t + h],
                            false,
                            *style,
                            color,
                            *outline,
                        );
                    }
                    continue;
                }
                command.operation.draw(canvas);
            }
            super::hit_raster::draw_hits(canvas, &mut hits, TILE);
        }
        releaseClip(canvas, original_clip);
        canvas.outline_clip = None;
        if let Some(reference) = &mut self.reference {
            for command in &self.current {
                reference.clip(command.clip);
                command.operation.draw(reference);
            }
            if let Some(i) = canvas
                .pixels
                .iter()
                .zip(&reference.pixels)
                .position(|(a, b)| a != b)
            {
                panic!(
                    "retained/full pixel mismatch at ({},{}): {:06x} != {:06x}",
                    i % canvas.width,
                    i / canvas.width,
                    canvas.pixels[i],
                    reference.pixels[i]
                );
            }
        }
    }
}

#[cfg(test)]
#[path = "retained_test.rs"]
mod tests;

#[cfg(test)]
include!("retained_support_test.rs");
