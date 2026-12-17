//! 按实际绘制指令比较区域，不降低动画、游戏逻辑或窗口提交频率。
use super::{Canvas, Sprite, SpriteStyle};
use std::sync::Arc;

// 这是软件合成器的缓存块尺寸，不属于游戏数值，也不改变像素坐标。
const TILE: usize = 32;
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
        outline: bool,
    },
}

/// 比较不可变图像的身份和几何；保留 Arc 所有权，防止释放后的地址重用造成误命中。
fn same_sprite(a: &Sprite, b: &Sprite) -> bool {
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
fn intersection(a: Rect, b: Rect) -> Rect {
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
                let [ox, oy] = offset.map(f64::from);
                let [l, t] = sprite.trim.map(f64::from);
                let corners = [
                    (l, t),
                    (l + sprite.width as f64, t),
                    (l, t + sprite.height as f64),
                    (l + sprite.width as f64, t + sprite.height as f64),
                ]
                .map(|(x, y)| {
                    let x = if matches!(style.flip, 1 | 3) {
                        f64::from(sprite.canvas[0]) - x
                    } else {
                        x
                    };
                    let y = if matches!(style.flip, 2 | 3) {
                        f64::from(sprite.canvas[1]) - y
                    } else {
                        y
                    };
                    let (x, y) = (x + ox, y + oy);
                    (
                        f64::from(position[0]) + x * sx * cos - y * sy * sin,
                        f64::from(position[1]) + x * sx * sin + y * sy * cos,
                    )
                });
                let margin = if *outline { 1. } else { 0. };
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
    fn opaque(&self, region: Rect) -> bool {
        match self {
            Self::Clear(_) => true,
            Self::Vignette(..) | Self::Hit(..) => false,
            Self::Rect(_, color) => color[3] == 255,
            Self::Tile(sprite, _) => {
                sprite.trim == [0; 2]
                    && sprite.canvas == [sprite.width as i32, sprite.height as i32]
                    && sprite.raster().opaque
            }
            Self::Sprite {
                sprite,
                position,
                offset,
                style,
                outline,
            } => {
                if *outline
                    || style.rgba[3] != 255
                    || !matches!(style.effect, 0 | 5)
                    || style.scale[0].abs() != 1.
                    || style.scale[1] != 1.
                    || style.rotation != 0.
                    || style.flip != 0
                {
                    return false;
                }
                let raster = sprite.raster();
                if raster.opaque {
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
            Self::Rect([x, y, w, h], color) => canvas.rect(*x, *y, *w, *h, *color),
            Self::Tile(sprite, rect) => canvas.tile(sprite, *rect),
            Self::Sprite {
                sprite,
                position,
                offset,
                style,
                outline,
            } => {
                if *outline {
                    canvas.sprite_outline(sprite, *position, *offset, *style);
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

struct Command {
    operation: Operation,
    clip: Option<Rect>,
    bounds: Rect,
}

impl PartialEq for Command {
    /// 裁剪、几何和源内容都相同才认为该绘制操作可复用。
    fn eq(&self, other: &Self) -> bool {
        self.clip == other.clip && self.operation == other.operation
    }
}

pub(super) struct Frame {
    screen: Rect,
    columns: usize,
    rows: usize,
    current: Vec<Command>,
    previous: Vec<Command>,
    tiles: Vec<Vec<usize>>,
    previous_tiles: Vec<Vec<usize>>,
    dirty: Vec<bool>,
    pub(super) regions: Vec<Rect>,
    reference: Option<Box<Canvas>>,
    used: Vec<bool>,
}

impl Frame {
    /// 缓存只保留前后两帧的指令和索引，不保存每个控件的整幅位图。
    pub(super) fn new(width: usize, height: usize) -> Self {
        let columns = width.div_ceil(TILE);
        let rows = height.div_ceil(TILE);
        Self {
            screen: [0, 0, width as i32, height as i32],
            columns,
            rows,
            current: Vec::new(),
            previous: Vec::new(),
            tiles: vec![Vec::new(); columns * rows],
            previous_tiles: vec![Vec::new(); columns * rows],
            dirty: vec![true; columns * rows],
            regions: Vec::new(),
            reference: std::env::var_os("DNF_VERIFY_DRAW_CACHE")
                .map(|_| Box::new(Canvas::new(width, height).unwrap())),
            used: Vec::new(),
        }
    }

    /// 清空复用的容器，保留上一帧用于精确比较。
    pub(super) fn begin(&mut self) {
        self.current.clear();
        for tile in &mut self.tiles {
            tile.clear();
        }
    }

    /// 登记屏幕内指令，将被完全不透明上层遮住的旧指令从相应块中排除。
    pub(super) fn push(&mut self, operation: Operation, clip: Option<Rect>) {
        let output_clip = if matches!(operation, Operation::Sprite { outline: true, .. }) {
            clip.map(|[x, y, w, h]| {
                [
                    x.saturating_sub(1),
                    y.saturating_sub(1),
                    w.saturating_add(2),
                    h.saturating_add(2),
                ]
            })
        } else {
            clip
        };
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
        for y in bounds[1] as usize / TILE..y_end.div_ceil(TILE) {
            for x in bounds[0] as usize / TILE..x_end.div_ceil(TILE) {
                let rect = intersection(
                    [
                        (x * TILE) as i32,
                        (y * TILE) as i32,
                        TILE as i32,
                        TILE as i32,
                    ],
                    self.screen,
                );
                let tile = &mut self.tiles[y * self.columns + x];
                if contains(bounds, rect) && self.current[index].operation.opaque(rect) {
                    tile.clear();
                }
                tile.push(index);
            }
        }
    }

    /// 合并相邻变化块，按原始顺序、混合公式和裁剪重新绘制，最后交换前后帧。
    pub(super) fn finish(&mut self, canvas: &mut Canvas) {
        for (i, tile) in self.tiles.iter().enumerate() {
            let previous = &self.previous_tiles[i];
            self.dirty[i] = self.previous.is_empty()
                || tile.len() != previous.len()
                || tile
                    .iter()
                    .zip(previous)
                    .any(|(&a, &b)| self.current[a] != self.previous[b]);
        }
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
        let original_clip = canvas.clip;
        canvas.frame_damage = [
            self.current.len(),
            self.regions
                .iter()
                .map(|r| r[2] as usize * r[3] as usize)
                .sum(),
            self.regions.len(),
        ];
        self.used.resize(self.current.len(), false);
        let mut hits = Vec::new();
        for &region in &self.regions {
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
            for (index, command) in self.current.iter().enumerate() {
                if !self.used[index] {
                    continue;
                }
                let bounds = intersection(command.bounds, region);
                if bounds[2] == 0 || bounds[3] == 0 {
                    continue;
                }
                // 只并行合成相邻的命中层。遇到任意其他指令先完成此前所有落点，保持遮挡次序。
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
                let outline = matches!(command.operation, Operation::Sprite { outline: true, .. });
                let source_region = if outline {
                    [region[0] - 1, region[1] - 1, region[2] + 2, region[3] + 2]
                } else {
                    region
                };
                canvas.clip(if region == self.screen {
                    command.clip
                } else {
                    Some(
                        command
                            .clip
                            .map_or(source_region, |c| intersection(c, source_region)),
                    )
                });
                canvas.outline_clip = if outline && region != self.screen {
                    Some(region)
                } else {
                    None
                };
                command.operation.draw(canvas);
            }
            super::hit_raster::draw_hits(canvas, &mut hits, TILE);
        }
        canvas.clip(original_clip);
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
        std::mem::swap(&mut self.current, &mut self.previous);
        std::mem::swap(&mut self.tiles, &mut self.previous_tiles);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 透明边缘及内部半透明孔仍显示底层，完整不透明块才可忽略底层变化，镜像偏移同样成立。
    #[test]
    fn opaque_sprite_regions_hide_only_covered_background() {
        let sprite = Sprite {
            width: 128,
            height: 96,
            canvas: [130, 99],
            trim: [-2, 3],
            pixels: Arc::new(
                (0..128 * 96)
                    .map(|i| {
                        let (x, y) = (i % 128, i / 128);
                        [
                            37,
                            99,
                            171,
                            if x == 0 || x == 127 || y == 0 || y == 95 {
                                0
                            } else if x == 35 && y == 37 {
                                128
                            } else {
                                255
                            },
                        ]
                    })
                    .collect(),
            ),
            additive: Default::default(),
            raster: Default::default(),
        };
        for mirror in [false, true] {
            for effect in [0, 5] {
                let mut actual = Canvas::new(128, 96).unwrap();
                let mut expected = Canvas::new(128, 96).unwrap();
                for frame in 0..4 {
                    actual.begin_frame();
                    for canvas in [&mut actual, &mut expected] {
                        canvas.clear(0x152579 + frame * 29);
                        canvas.sprite_anchored(
                            &sprite,
                            [if mirror { 133 } else { -5 }, 1],
                            [7, -4],
                            SpriteStyle {
                                scale: [if mirror { -1. } else { 1. }, 1.],
                                rgba: [137, 155, 71, 255],
                                effect,
                                effect_rgb: Some([192, 70, 83]),
                                ..Default::default()
                            },
                        );
                    }
                    actual.finish_frame();
                    assert_eq!(actual.pixels, expected.pixels, "{mirror} {effect} {frame}");
                    if frame > 0 {
                        assert!(actual.frame_damage[1] < 128 * 96);
                        assert!(actual.frame_damage[1] > 0);
                    }
                }
            }
        }
    }

    /// 多帧插入、移除、移动、遮挡、透明度和变换必须与从头绘制逐像素一致。
    #[test]
    fn changed_regions_match_full_repaint() {
        let mut actual = Canvas::new(131, 99).unwrap();
        let mut expected = Canvas::new(131, 99).unwrap();
        let sprite = Sprite {
            width: 19,
            height: 13,
            canvas: [25, 21],
            trim: [-2, 3],
            pixels: Arc::new(
                (0..19 * 13)
                    .map(|i| {
                        [
                            (i * 71) as u8,
                            (i * 41) as u8,
                            (i * 199) as u8,
                            [0, 255, 128, 17][i % 4],
                        ]
                    })
                    .collect(),
            ),
            additive: Default::default(),
            raster: Default::default(),
        };
        let solid = Sprite {
            width: 5,
            height: 7,
            canvas: [5, 7],
            trim: [0, 0],
            pixels: Arc::new(vec![[72, 23, 171, 255]; 35]),
            additive: Default::default(),
            raster: Default::default(),
        };
        for frame in 0..100 {
            actual.begin_frame();
            for canvas in [&mut actual, &mut expected] {
                canvas.clip(None);
                canvas.clear(0x17391b);
                canvas.tile(&solid, [0, 0, 131, 99]);
                let step = frame / 3;
                canvas.clip(Some([1, 2, 129, 93]));
                canvas.sprite_anchored(
                    &sprite,
                    [step - 7, step * 2 - 9],
                    [3, -4],
                    SpriteStyle {
                        rgba: [255, 183, 197, (step * 37) as u8],
                        scale: [if step % 2 == 0 { -1. } else { 1. }, 1.],
                        effect: if step % 4 == 0 { 2 } else { 0 },
                        ..Default::default()
                    },
                );
                if step % 5 != 0 {
                    canvas.sprite_outline(
                        &sprite,
                        [71 - step, 39],
                        [-4, 3],
                        SpriteStyle {
                            effect: 2,
                            scale: [0.7, 1.4],
                            rotation: step as f32 * 0.03,
                            flip: (step % 4) as i16,
                            ..Default::default()
                        },
                    );
                }
                canvas.clip(None);
                canvas.rect(32, 32, 64, 32, [190, 93, 27, 255]);
                canvas.rect(78 - step, -4, 23, 81, [97, 173, 216, 128]);
                canvas.blend(130 - step, 98, [173, 23, 14, 201]);
            }
            actual.finish_frame();
            if let Some(i) = actual
                .pixels
                .iter()
                .zip(&expected.pixels)
                .position(|(a, b)| a != b)
            {
                panic!(
                    "frame {frame}, pixel ({},{}): {:06x} != {:06x}",
                    i % actual.width,
                    i / actual.width,
                    actual.pixels[i],
                    expected.pixels[i]
                );
            }
        }
    }
}
