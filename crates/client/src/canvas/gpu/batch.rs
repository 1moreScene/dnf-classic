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

#[derive(Default)]
pub(super) struct Batch {
    // 弱引用阻止分配地址重用，源图被淘汰后不保留其像素。
    offsets: HashMap<usize, (Weak<Vec<[u8; 4]>>, u32)>,
    pub base: usize,
    pub uploads: Vec<[u8; 4]>,
    pub commands: Vec<Encoded>,
    pub indices: Vec<u32>,
    remap: Vec<u32>,
    pub count: u32,
}

/// 将裁剪矩形转换成左闭右开区间，保留描边可能用到的负坐标。
fn edges([x, y, w, h]: [i32; 4]) -> [u32; 4] {
    [x, y, x.saturating_add(w), y.saturating_add(h)].map(|v| v as u32)
}

impl Batch {
    /// 无旋转时两轴独立。只需每列、每行各一次 f64 除法，避免 GPU 的 f32
    /// 在整数边界把相邻纹素选反。纹理读取、颜色调制与混合仍全部在 GPU。
    fn axes(&mut self) {
        for c in &mut self.commands {
            if c[1][0] < 3 || f32::from_bits(c[3][2]) != 0. {
                continue;
            }
            let flip = c[4][3] >> 8;
            if flip == 0 && c[3][..2].iter().all(|&s| f32::from_bits(s).abs() == 1.) {
                continue;
            }
            for axis in 0..2 {
                let scale = f64::from(f32::from_bits(c[3][axis]));
                let offset = f64::from(c[2][axis + 2] as i32);
                let position = f64::from(c[2][axis] as i32);
                let radius = offset.abs();
                let size = f64::from(c[1][axis + 2]);
                let start = c[0][axis] as i32 - 1;
                let end = c[0][axis + 2] as i32 + 1;
                c[3][axis] = self.indices.len() as u32;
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
                    if *outline { 4 } else { 3 },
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
                let (sin, cos) = (-f64::from(style.rotation)).sin_cos();
                data[3] =
                    [style.scale[0], style.scale[1], sin as f32, cos as f32].map(f32::to_bits);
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
                    tint.map_or(0, |[r, g, b]| u32::from_le_bytes([r, g, b, 255])),
                    if *outline { 2 } else { style.effect as u32 },
                    (flip << 8) | u32::from(style.alpha_ref),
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
        for compact in [false, true] {
            if compact {
                self.reset();
            }
            self.commands.clear();
            self.remap.clear();
            self.remap.resize(frame.current.len(), u32::MAX);
            self.indices.clear();
            self.indices.resize(4 + self.count as usize * 4, 0);
            self.indices[..2].copy_from_slice(&[width as u32, height as u32]);
            let columns = width.div_ceil(TILE);
            let mut head = 4;
            for (i, tile) in frame.tiles.iter().enumerate() {
                if !frame.dirty[i] {
                    continue;
                }
                let start = self.indices.len() as u32;
                for &idx in tile {
                    if self.remap[idx] == u32::MAX {
                        self.remap[idx] = self.commands.len() as u32;
                        let encoded = self.encode(&frame.current[idx])?;
                        self.commands.push(encoded);
                    }
                    self.indices.push(self.remap[idx]);
                }
                let end = self.indices.len() as u32;
                self.indices[head..head + 4].copy_from_slice(&[
                    start,
                    end,
                    ((i % columns) * TILE) as u32,
                    ((i / columns) * TILE) as u32,
                ]);
                head += 4;
            }
            if !self.needs_compaction(capacity, limit) {
                break;
            }
        }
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
