//! 仅上传变化块用到的指令和新增源纹理。每个块内部严格保持提交顺序。
use super::{
    Sprite,
    retained::{Command, Frame, Operation, TILE},
};
use anyhow::{Result, bail, ensure};
use std::{
    collections::HashMap,
    sync::{Arc, Weak},
};

// 与合成着色器的 Command 一一对应，每项为一个 16 字节向量。
type Encoded = [[u32; 4]; 6];

/// 逆变换由比例、锚点偏移和展开长度决定。非展开轴的取样值与源图尺寸无关。
#[derive(Eq, PartialEq, Hash)]
struct Axis {
    scale: u32,
    offset: i32,
    expanded_size: Option<u32>,
}

struct Samples {
    first: i64,
    end: i64,
    index: u32,
}

/// 每个变化块独立保存底层指令数。压紧原图时重编指令，不重复推进缓存状态。
#[derive(Clone, Copy, Default)]
struct Backdrop {
    count: usize,
    restore: bool,
}

#[derive(Default)]
pub(super) struct Batch {
    // 弱引用阻止分配地址重用，源图被淘汰后不保留其像素。
    offsets: HashMap<usize, (Weak<Vec<[u8; 4]>>, u32)>,
    pub base: usize,
    pub uploads: Vec<[u8; 4]>,
    pub commands: Vec<Encoded>,
    // 指令缓冲区开头保存可见地图原图的世界坐标，图集变动后仍逐字校验偏移。
    world: Vec<Encoded>,
    pub command_skip: usize,
    pub indices: Vec<u32>,
    remap: Vec<u32>,
    axes: HashMap<Axis, Samples>,
    backdrops: Vec<Backdrop>,
    pub count: u32,
}

/// 将裁剪矩形转换成左闭右开区间，保留描边可能用到的负坐标。
fn edges([x, y, w, h]: [i32; 4]) -> [u32; 4] {
    [x, y, x.saturating_add(w), y.saturating_add(h)].map(|v| v as u32)
}

/// 54A6C0、B96144 的锚点逆变换。每个屏幕像素中心到锚点的两倍距离是整数。
/// 用 14 + 16 + 16 位小数编码旋转矩阵，在最后一次取整前保留低位，避免旋转到一半时
/// f32 先抹掉接近纹素边界的小量。每条旋转指令只需八个字，不上传展开后的全图。
fn rotated_samples(c: &mut Encoded, indices: &mut Vec<u32>, sin: f64, cos: f64) -> bool {
    // BBC68F 的双向展开另有非线性投影，保留原分支。
    if (c[4][3] >> 8) & 255 != 0 {
        return false;
    }
    let margin = i64::from(c[4][3] >> 16);
    let reach = [0, 1].map(|axis| {
        let origin = i64::from(c[2][axis] as i32);
        let a = i64::from(c[0][axis] as i32) - margin - origin;
        let b = i64::from(c[0][axis + 2] as i32) + margin - origin;
        (a * 2 + 1).abs().max((b * 2 - 1).abs())
    });
    // 中、低两位每项最多 32768。为每次乘加后向高位的进位留一个单位。
    if reach[0] + reach[1] > i64::from(i32::MAX) / 32769 {
        return false;
    }
    let [x, y] = [0, 1].map(|axis| 2. * f64::from(f32::from_bits(c[3][axis])));
    let mut hi = [0i64; 4];
    let mut packed = [0u32; 4];
    for (i, value) in [cos / x, sin / x, -sin / y, cos / y].into_iter().enumerate() {
        if !value.is_finite() || value.abs() * (1 << 14) as f64 >= f64::from(i32::MAX) {
            return false;
        }
        let v = (value * (1u64 << 46) as f64).round() as i64;
        let middle = (v + (1 << 15)) >> 16;
        hi[i] = (middle + (1 << 15)) >> 16;
        packed[i] = ((middle as u32) << 16) | (v as u16 as u32);
    }
    for row in hi.chunks_exact(2) {
        let limit = (row[0].abs() + 1) * reach[0] + (row[1].abs() + 1) * reach[1];
        if limit > i64::from(i32::MAX) {
            return false;
        }
    }
    c[1][0] += 5;
    c[3] = [indices.len() as u32, 0, 0, 0];
    indices.extend(hi.map(|v| v as u32));
    indices.extend(packed);
    true
}

impl Batch {
    /// 分轴查表已包含缩放与展开。其余贴图只允许原尺寸平移或镜像，调色仍按四通道取整。
    pub(super) fn sprites_only(&self) -> bool {
        self.commands.iter().all(|c| {
            c[1][0] == 7
                || (matches!(c[1][0], 3 | 5)
                    && c[3][2] & 0x7fff_ffff == 0
                    && c[4][1] == 0
                    && matches!(c[4][2], 0 | 2)
                    && c[4][3] & 255 == 0)
        })
    }

    /// 无旋转时两轴独立。只需每列、每行各一次 f64 除法，避免 GPU 的 f32
    /// 在整数边界把相邻纹素选反。纹理读取、颜色调制与混合仍全部在 GPU。
    fn axes(&mut self) {
        self.axes.clear();
        for c in &mut self.commands {
            if !matches!(c[1][0], 3 | 4) {
                continue;
            }
            let angle = -f64::from(f32::from_bits(c[3][2]));
            if angle != 0. {
                let (sin, cos) = angle.sin_cos();
                if !rotated_samples(c, &mut self.indices, sin, cos) {
                    c[3][2] = (sin as f32).to_bits();
                    c[3][3] = (cos as f32).to_bits();
                }
                continue;
            }
            let flip = (c[4][3] >> 8) & 255;
            // 描边采样会越过当前输出范围。与 WGSL 的查表起点保持相同的留边。
            let margin = (c[4][3] >> 16) as i32;
            if flip == 0 && c[3][..2].iter().all(|&s| f32::from_bits(s).abs() == 1.) {
                continue;
            }
            for axis in 0..2 {
                let scale = f64::from(f32::from_bits(c[3][axis]));
                let offset = f64::from(c[2][axis + 2] as i32);
                let position = f64::from(c[2][axis] as i32);
                let radius = offset.abs();
                let size = f64::from(c[1][axis + 2]);
                let start = c[0][axis] as i32 - margin;
                let end = c[0][axis + 2] as i32 + margin;
                // 同一变换平移到不同落点时，裁剪后的小段可以直接引用已有列号或行号。
                // 用 i64 相减，保留窗口外极端锚点的精确像素中心。
                let origin = i64::from(c[2][axis] as i32);
                let first = i64::from(start) - origin;
                let last = i64::from(end) - origin;
                let key = Axis {
                    scale: c[3][axis],
                    offset: c[2][axis + 2] as i32,
                    expanded_size: (flip & (1 << axis) != 0).then_some(c[1][axis + 2]),
                };
                if let Some(previous) = self.axes.get(&key)
                    && first >= previous.first
                    && last <= previous.end
                {
                    c[3][axis] = previous.index + (first - previous.first) as u32;
                    continue;
                }
                c[3][axis] = self.indices.len() as u32;
                self.axes.insert(
                    key,
                    Samples {
                        first,
                        end: last,
                        index: c[3][axis],
                    },
                );
                for pixel in start..end {
                    let x = (f64::from(pixel) + 0.5 - position) / scale;
                    let value = if flip & (1 << axis) == 0 {
                        x - offset
                    } else if radius == 0. {
                        -1.
                    } else {
                        (radius - x.abs()) * (size / radius)
                    };
                    self.indices.push(value.floor() as i32 as u32);
                }
            }
            c[1][0] += 2;
        }
    }

    /// 显存中的原图按 RGBA 连续排布，多个 ANI 变换和落点共用一个偏移。
    fn image(&mut self, sprite: &Sprite) -> u32 {
        let key = Arc::as_ptr(&sprite.pixels) as usize;
        let (_, offset) = self.offsets.entry(key).or_insert_with(|| {
            let start = self.base + self.uploads.len();
            self.uploads.extend_from_slice(&sprite.pixels);
            (Arc::downgrade(&sprite.pixels), start as u32)
        });
        *offset
    }

    /// 颜色按 RGBA 字节序打包。缩放、旋转和按锚点展开交给着色器。
    fn encode(&mut self, cmd: &Command) -> Result<Encoded> {
        let mut data = [[0; 4]; 6];
        data[0] = edges(cmd.bounds);
        match &cmd.operation {
            Operation::Clear(c) => {
                data[4][0] = u32::from_le_bytes([(c >> 16) as u8, (c >> 8) as u8, *c as u8, 255])
            }
            Operation::Rect(_, color) => data[4][0] = u32::from_le_bytes(*color),
            Operation::Vignette([x, y], [a, b]) => {
                data[1][0] = 1;
                data[2] = [*x, *y, *a, *b].map(|v| v as u32);
            }
            Operation::Tile(s, [x, y, _, _]) => {
                data[1] = [2, self.image(s), s.width as u32, s.height as u32];
                data[2] = [*x, *y, s.trim[0], s.trim[1]].map(|v| v as u32);
                data[3] = [s.canvas[0] as u32, s.canvas[1] as u32, 0, 0];
                data[4][0] = u32::MAX;
            }
            Operation::Sprite {
                sprite: s,
                position: [x, y],
                offset,
                style,
                outline,
            } => {
                data[1] = [
                    if *outline != 0 { 4 } else { 3 },
                    self.image(s),
                    s.width as u32,
                    s.height as u32,
                ];
                data[2] = [
                    *x,
                    *y,
                    offset[0].saturating_add(s.trim[0]),
                    offset[1].saturating_add(s.trim[1]),
                ]
                .map(|v| v as u32);
                // 在块索引登记完毕后统一编码缩放、旋转，保留原始角度直到 f64 矩阵生成。
                data[3] = [style.scale[0], style.scale[1], style.rotation, 0.].map(f32::to_bits);
                let tint = match style.effect {
                    5 => Some(style.effect_rgb.unwrap_or_default()),
                    2 | 3 => style.effect_rgb,
                    _ => None,
                };
                let flip = if matches!(style.flip, 1..=3) {
                    style.flip as u32
                } else {
                    0
                };
                data[4] = [
                    u32::from_le_bytes(style.rgba),
                    tint.map_or(0, |[r, g, b]| crate::global::draw::RGB(r.into(), g.into(), b.into())),
                    if *outline != 0 { 2 } else { style.effect as u32 },
                    (u32::from(*outline) << 16) | (flip << 8) | u32::from(style.alpha_ref),
                ];
                data[5] = cmd.clip.map_or(
                    [
                        i32::MIN as u32,
                        i32::MIN as u32,
                        i32::MAX as u32,
                        i32::MAX as u32,
                    ],
                    edges,
                );
            }
            Operation::Hit(..) => bail!("软件命中缓存不能作为 GPU 原图"),
        }
        Ok(data)
    }

    /// 扩容前才检查弱引用。已释放的纹理足以腾出空间时，优先在原容量内重建。
    fn needs_compaction(&self, capacity: usize, limit: usize) -> bool {
        let required = self.base + self.uploads.len();
        if required <= capacity || self.base == 0 {
            return false;
        }
        if required > limit {
            return true;
        }
        let mut live = 0;
        for (image, _) in self.offsets.values() {
            if let Some(pixels) = image.upgrade() {
                live += pixels.len();
                if live > capacity {
                    return false;
                }
            }
        }
        true
    }

    /// 仅重建当前变化块可见的原图，其他区域的合成结果仍留在输出缓冲区。
    fn reset(&mut self) {
        self.offsets.clear();
        self.base = 0;
        self.uploads.clear();
    }

    /// 各块的索引仍按原次序排列。图块采样使用世界坐标，边界由原图尺寸裁剪。
    fn world_commands(&mut self, frame: &Frame, width: usize, height: usize) {
        if frame.world_images.is_empty() {
            return;
        }
        self.indices[2..4].copy_from_slice(&frame.camera.map(|v| v as u32));
        for &index in &frame.world_images {
            let Operation::Sprite {
                sprite, position, ..
            } = &frame.current[index].operation
            else {
                continue;
            };
            // 缓存命中时维持稳定的指令位置。新图或压紧重建时不上传已被遮住的图块。
            let key = Arc::as_ptr(&sprite.pixels) as usize;
            let offset = if let Some((_, offset)) = self.offsets.get(&key) {
                *offset
            } else {
                let visible = frame.tiles.iter().enumerate().any(|(i, tile)| {
                    let state = self.backdrops[i];
                    let skip = if state.restore { state.count } else { 0 };
                    frame.dirty[i] && tile[skip..].binary_search(&index).is_ok()
                });
                if !visible {
                    continue;
                }
                self.image(sprite)
            };
            let mut data = [[0; 4]; 6];
            data[0] = [0, 0, width as u32, height as u32];
            data[1] = [7, offset, sprite.width as u32, sprite.height as u32];
            for axis in 0..2 {
                data[2][axis] = position[axis]
                    .wrapping_add(frame.camera[axis])
                    .wrapping_add(sprite.trim[axis]) as u32;
            }
            self.remap[index] = self.commands.len() as u32;
            self.commands.push(data);
        }
    }

    /// 只有和显卡上一批逐字相同的前缀可以跳过上传，扩容时由后端复制这段数据。
    pub(super) fn command_bytes(&self) -> &[u8] {
        bytemuck::cast_slice(&self.commands[self.command_skip..])
    }

    /// 图集和世界坐标指令分别保留自己的前缀，分块索引始终从零开始。
    pub(super) fn byte_offset(&self, input: usize) -> usize {
        match input {
            0 => self.base * 4,
            1 => self.command_skip * std::mem::size_of::<Encoded>(),
            _ => 0,
        }
    }

    /// 每个变化块登记起止索引和屏幕原点。同一指令跨块时仅编码一次。
    pub fn prepare(
        &mut self,
        frame: &Frame,
        width: usize,
        height: usize,
        capacity: usize,
        limit: usize,
    ) -> Result<()> {
        self.base += self.uploads.len();
        self.uploads.clear();
        self.count = frame.dirty.iter().filter(|&&d| d).count() as u32;
        self.backdrops
            .resize(frame.tiles.len(), Backdrop::default());
        for (i, state) in self.backdrops.iter_mut().enumerate() {
            if frame.dirty[i] {
                let limit = if state.count == 0 {
                    usize::MAX
                } else {
                    state.count
                };
                let same = frame.stable_prefix(i, limit);
                state.restore = state.count > 0 && same == state.count;
                // 仅有清屏指令无需缓存。新底图在第一条变化指令之前写入显存。
                state.count = if state.restore || (same > 1 && same < frame.tiles[i].len()) {
                    same
                } else {
                    0
                };
            }
        }
        let mut world_count = 0;
        for compact in [false, true] {
            if compact {
                self.reset();
            }
            self.commands.clear();
            self.remap.clear();
            self.remap.resize(frame.current.len(), u32::MAX);
            self.indices.clear();
            self.indices.resize(4 + self.count as usize * 5, 0);
            self.indices[..2].copy_from_slice(&[width as u32, height as u32]);
            self.world_commands(frame, width, height);
            world_count = self.commands.len();
            let columns = width.div_ceil(TILE);
            let mut head = 4;
            for (i, tile) in frame.tiles.iter().enumerate() {
                if !frame.dirty[i] {
                    continue;
                }
                let start = self.indices.len() as u32;
                let state = self.backdrops[i];
                let skip = if state.restore { state.count } else { 0 };
                for &idx in &tile[skip..] {
                    if self.remap[idx] == u32::MAX {
                        self.remap[idx] = self.commands.len() as u32;
                        let encoded = self.encode(&frame.current[idx])?;
                        self.commands.push(encoded);
                    }
                    self.indices.push(self.remap[idx]);
                }
                let end = self.indices.len() as u32;
                self.indices[head..head + 5].copy_from_slice(&[
                    start,
                    end,
                    ((i % columns) * TILE) as u32,
                    ((i / columns) * TILE) as u32,
                    if state.restore {
                        1
                    } else if state.count > 0 {
                        start + state.count as u32
                    } else {
                        0
                    },
                ]);
                head += 5;
            }
            if !self.needs_compaction(capacity, limit) {
                break;
            }
        }
        self.command_skip = self
            .world
            .iter()
            .zip(&self.commands[..world_count])
            .take_while(|(old, new)| old == new)
            .count();
        self.world.clear();
        self.world.extend_from_slice(&self.commands[..world_count]);
        self.axes();
        ensure!(
            self.base + self.uploads.len() <= limit,
            "当前帧纹理超过 GPU 存储缓冲区上限"
        );
        Ok(())
    }
}

/// 旧图仍在使用时允许增长，超过绑定上限或旧图已释放时在原空间重建。
#[test]
fn atlas_compaction() {
    let mut batch = Batch::default();
    let old = Arc::new(vec![[0; 4]; 4]);
    let new = Arc::new(vec![[0; 4]; 2]);
    batch.base = old.len();
    batch.uploads.extend_from_slice(&new);
    batch.offsets.insert(0, (Arc::downgrade(&old), 0));
    batch.offsets.insert(1, (Arc::downgrade(&new), 4));
    assert!(!batch.needs_compaction(4, 8));
    assert!(batch.needs_compaction(4, 4));
    drop(old);
    assert!(batch.needs_compaction(4, 8));
    assert!(!batch.needs_compaction(8, 8));
}

/// 等长指令表在同一位置换图时，前帧的底色不得包含第一条已经改变的指令。
#[test]
fn changing_backdrop() -> Result<()> {
    let mut frame = Frame::new(TILE, TILE);
    let mut canvas = crate::canvas::Canvas::new(TILE, TILE)?;
    let mut batch = Batch::default();
    for (bottom, top, expected) in [(1, 1, 0), (1, 2, 2), (1, 3, 2), (2, 3, 0)] {
        frame.begin();
        frame.push(Operation::Clear(0), None);
        for value in [bottom, top] {
            frame.push(Operation::Rect([0, 0, 8, 8], [value, 0, 0, 120]), None);
        }
        frame.damage(&mut canvas);
        batch.prepare(&frame, TILE, TILE, 0, 1024)?;
        assert_eq!(batch.backdrops[0].count, expected);
        assert_eq!(batch.backdrops[0].restore, top == 3 && bottom == 1);
        frame.commit();
    }
    Ok(())
}

/// 同比例镜像平移后可共用局部列号，展开轴的源图尺寸不同则必须重新取样。
#[test]
fn clipped_sampling_tables() {
    let mut batch = Batch::default();
    let mut command = [[0; 4]; 6];
    command[0] = [0, 0, 20, 20];
    command[1] = [3, 0, 16, 16];
    command[2] = [10, 10, (-8i32) as u32, (-8i32) as u32];
    command[3] = [-1.5f32, 1.25, 0., 1.].map(f32::to_bits);
    command[4][3] = 2 << 8;
    batch.commands.push(command);
    command[0] = [20, 0, 35, 20];
    command[2][0] = 25;
    batch.commands.push(command);
    command[1][3] = 24;
    batch.commands.push(command);
    // 两像素描边沿用相同几何，但取样范围更宽，不能复用缺少上下留边的表。
    command[1][0] = 4;
    command[4][3] |= 2 << 16;
    batch.commands.push(command);
    batch.axes();
    assert_eq!(batch.commands[1][3][0], batch.commands[0][3][0] + 5);
    assert_eq!(batch.commands[1][3][1], batch.commands[0][3][1]);
    assert_ne!(batch.commands[2][3][1], batch.commands[0][3][1]);
    assert_eq!(batch.commands[3][1][0], 6);
    assert_eq!(batch.commands[3][3][0], 3 * 20);
    assert_eq!(batch.commands[3][3][1], 3 * 20 + 19);
    assert_eq!(batch.indices.len(), 3 * 20 + 19 + 24);
}

/// 旋转矩阵接在变化块索引之后。比较半圈、负倍率、非整数角和描边外一圈的所有像素中心。
#[test]
fn rotated_sample_boundaries() {
    assert_eq!(std::mem::size_of::<Encoded>(), 6 * 16);
    for (position, scale, angle, outline) in [
        ([856, 289], [0.9_f32, 0.35999998], 3.141593_f32, 0u32),
        ([294, 340], [-1., 1.], 0.5743048, 1),
        ([511, 39], [1.23, -0.88], -1.2357, 2),
    ] {
        let mut batch = Batch::default();
        let mut command = [[0; 4]; 6];
        command[0] = [640, 0, 854, 480];
        command[1][0] = if outline != 0 { 4 } else { 3 };
        command[2] = [position[0], position[1], 0, 0];
        command[3] = [scale[0], scale[1], angle, 0.].map(f32::to_bits);
        command[4][3] = outline << 16;
        batch.indices.extend([1, 2, 3]);
        batch.commands.push(command);
        batch.axes();
        assert_eq!(batch.command_bytes().len(), 96);
        assert!(!batch.sprites_only());
        assert_eq!(batch.commands[0][1][0], command[1][0] + 5);
        assert_eq!(batch.commands[0][3][0], 3);
        assert_eq!(&batch.indices[..3], &[1, 2, 3]);
        assert_eq!(batch.indices.len(), 3 + 8);
        let data = &batch.indices[3..];
        let (sin, cos) = (-f64::from(angle)).sin_cos();
        let border = outline as i32;
        for y in -border..480 + border {
            for x in 640 - border..854 + border {
                let dx = 2 * (x - position[0] as i32) + 1;
                let dy = 2 * (y - position[1] as i32) + 1;
                let a = f64::from(dx) * 0.5;
                let b = f64::from(dy) * 0.5;
                let expected = [a * cos + b * sin, -a * sin + b * cos];
                for (axis, v) in expected.into_iter().enumerate() {
                    let i = axis * 2;
                    let lo = (i32::from(data[i + 4] as i16) * dx
                        + i32::from(data[i + 5] as i16) * dy)
                        >> 16;
                    let carry = (((data[i + 4] as i32) >> 16) * dx
                        + ((data[i + 5] as i32) >> 16) * dy
                        + lo)
                        >> 16;
                    let coord = (data[i] as i32 * dx + data[i + 1] as i32 * dy + carry) >> 14;
                    assert_eq!(coord, (v / f64::from(scale[axis])).floor() as i32);
                }
            }
        }
        // 展开轴与超出有符号乘加范围的极端锚点不允许绕回首个可见纹素。
        for (flag, origin) in [(1 << 8, position[0]), (0, i32::MAX as u32)] {
            command[2][0] = origin;
            command[4][3] = flag;
            assert!(!rotated_samples(&mut command, &mut batch.indices, sin, cos));
            assert_eq!(batch.indices.len(), 3 + 8);
        }
    }
}
