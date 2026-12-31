//! ISO/IEC 11172-2 的 I/P 图像解码。只接收本版 AVI 使用的默认量化矩阵与单切片图像。
use super::vlc::Bits;
use anyhow::{Context, Result, ensure};
use std::sync::LazyLock;

const SCAN: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];
const INTRA: [i32; 64] = [
    8, 16, 19, 22, 26, 27, 29, 34, 16, 16, 22, 24, 27, 29, 34, 37, 19, 22, 26, 27, 29, 34, 34, 38,
    22, 22, 26, 27, 29, 34, 37, 40, 22, 26, 27, 29, 32, 35, 40, 48, 26, 27, 29, 32, 35, 40, 48, 58,
    26, 27, 29, 34, 38, 46, 56, 69, 27, 29, 35, 38, 46, 56, 69, 83,
];

/// 反余弦变换的正交基。按行、列分两遍计算，跳过全零的频率行。
fn idct(block: &mut [i32; 64]) {
    static BASIS: LazyLock<[[f32; 8]; 8]> = LazyLock::new(|| {
        std::array::from_fn(|u| {
            std::array::from_fn(|x| {
                if u == 0 {
                    std::f32::consts::FRAC_1_SQRT_2 * 0.5
                } else {
                    dnf_game::global::math::Cos((2 * x + 1) as f32 * u as f32 * std::f32::consts::PI / 16.) * 0.5
                }
            })
        })
    });
    let basis = &*BASIS;
    let mut rows = [[0f32; 8]; 8];
    for (row, coefficients) in rows.iter_mut().zip(block.chunks_exact(8)) {
        for (u, &value) in coefficients.iter().enumerate() {
            if value != 0 {
                for (x, p) in row.iter_mut().enumerate() {
                    *p += value as f32 * basis[u][x];
                }
            }
        }
    }
    for (y, out) in block.chunks_exact_mut(8).enumerate() {
        let mut sum = [0.; 8];
        for (v, row) in rows.iter().enumerate() {
            for (x, p) in sum.iter_mut().enumerate() {
                *p += row[x] * basis[v][y];
            }
        }
        for (p, value) in out.iter_mut().zip(sum) {
            *p = (value + 0.5).floor() as i32;
        }
    }
}

/// 先按扫描顺序恢复量化系数，再执行 MPEG-1 的奇数化、饱和及反变换。
fn block(bits: &mut Bits, intra: bool, luma: bool, dc: &mut i32, scale: i32) -> Result<[i32; 64]> {
    let mut out = [0; 64];
    if intra {
        *dc += bits.dc(luma)?;
        ensure!((0..=255).contains(dc), "MPEG 直流预测越界");
        out[0] = *dc * 8;
    }
    let mut next = usize::from(intra);
    while let Some((run, level)) = bits.coefficient(next == 0)? {
        next += run;
        let index = *SCAN.get(next).context("MPEG 系数越界")?;
        let weight = if intra { INTRA[index] } else { 16 };
        let magnitude = ((2 * level.abs() + i32::from(!intra)) * weight * scale) >> 4;
        out[index] = (((magnitude - 1) | 1) * level.signum()).clamp(-2048, 2047);
        next += 1;
    }
    if next == 1 {
        let value = (out[0] + 4) >> 3;
        out.fill(value);
    } else {
        idct(&mut out);
    }
    Ok(out)
}

#[derive(Clone)]
pub(super) struct Picture {
    stride: usize,
    planes: [Vec<u8>; 3],
}

impl Picture {
    /// 宏块按 16×16 补齐，色差平面按 4:2:0 存放。输出只读取有效区域。
    pub fn new(width: usize, height: usize) -> Self {
        let stride = width.next_multiple_of(16);
        let size = stride * height.next_multiple_of(16);
        Self {
            stride,
            planes: [vec![0; size], vec![0; size / 4], vec![0; size / 4]],
        }
    }

    /// 半像素运动补偿。色差向量先向零截断，再分离整数位置和半像素。
    fn predict(&mut self, previous: &Self, address: usize, motion: [i32; 2]) {
        for channel in 0..3 {
            let factor = if channel == 0 { 1 } else { 2 };
            let size = 16 / factor;
            let stride = self.stride / factor;
            let left = address % (stride / size) * size;
            let top = address / (stride / size) * size;
            let [dx, dy] = motion.map(|n| n / factor as i32);
            let src = &previous.planes[channel];
            let dst = &mut self.planes[channel];
            let height = src.len() / stride;
            for y in top..top + size {
                let row = (y as i32 + (dy >> 1)).clamp(0, height as i32 - 1) as usize;
                let next = (y as i32 + (dy >> 1) + 1).clamp(0, height as i32 - 1) as usize;
                for x in left..left + size {
                    let col = (x as i32 + (dx >> 1)).clamp(0, stride as i32 - 1) as usize;
                    let right = (x as i32 + (dx >> 1) + 1).clamp(0, stride as i32 - 1) as usize;
                    let sample = |r: usize, c: usize| u16::from(src[r * stride + c]);
                    let a = sample(row, col);
                    dst[y * stride + x] = match (dx & 1, dy & 1) {
                        (0, 0) => a,
                        (1, 0) => (a + sample(row, right) + 1) >> 1,
                        (0, 1) => (a + sample(next, col) + 1) >> 1,
                        _ => {
                            (a + sample(row, right) + sample(next, col) + sample(next, right) + 2)
                                >> 2
                        }
                    } as u8;
                }
            }
        }
    }

    /// 一个 AVI 视频块含一幅图像。每个序列头必须从 I 帧开始，可直接作为 seek 起点。
    pub fn decode(
        &mut self,
        previous: &Self,
        packet: &[u8],
        width: usize,
        height: usize,
    ) -> Result<()> {
        let key = packet.starts_with(&[0, 0, 1, 0xb3]);
        let mut bits = Bits::new(packet);
        if key {
            bits.read(24)?;
            bits.read(8)?;
            ensure!(
                bits.read(12)? as usize == width && bits.read(12)? as usize == height,
                "MPEG 尺寸与 AVI 不一致"
            );
            bits.read(8)?;
            bits.read(18)?;
            ensure!(bits.read(1)? == 1, "MPEG 序列标记错误");
            bits.read(11)?;
            ensure!(bits.read(2)? == 0, "不支持自定义量化矩阵");
            ensure!(
                bits.read(24)? == 1 && bits.read(8)? == 0xb8,
                "缺少 MPEG 图像组"
            );
            bits.read(24)?;
            bits.read(8)?;
        }
        ensure!(bits.read(24)? == 1 && bits.read(8)? == 0, "缺少 MPEG 图像");
        bits.read(10)?;
        let kind = bits.read(3)?;
        ensure!(
            kind == if key { 1 } else { 2 },
            "不支持的 MPEG 图像类型 {kind}"
        );
        bits.read(16)?;
        let (full, shift) = if key {
            (0, 0)
        } else {
            let full = bits.read(1)?;
            let code = bits.read(3)?;
            ensure!(code != 0, "非法运动精度");
            (full, (code - 1) as u32)
        };
        bits.extra()?;
        bits.align();
        ensure!(bits.read(24)? == 1 && bits.read(8)? == 1, "缺少 MPEG 切片");
        let mut scale = bits.read(5)?;
        bits.extra()?;
        let mut dc = [128; 3];
        let mut motion = [0; 2];
        let mut next = 0;
        let columns = self.stride / 16;
        let total = columns * height.div_ceil(16);
        while next < total {
            let step = bits.increment()?;
            let address = next + step - 1;
            ensure!(
                address < total && (!key || step == 1),
                "非法宏块地址 {address}"
            );
            if step > 1 {
                motion = [0; 2];
                dc = [128; 3];
                for skipped in next..address {
                    self.predict(previous, skipped, motion);
                }
            }
            next = address + 1;
            let [quant, forward, pattern, intra] = bits.macroblock(key)?;
            if quant {
                scale = bits.read(5)?;
            }
            ensure!(scale != 0, "非法量化尺度");
            if forward {
                for component in &mut motion {
                    *component = bits.motion(*component, shift)?;
                }
            } else {
                motion = [0; 2];
            }
            if !intra {
                dc = [128; 3];
                self.predict(previous, address, motion.map(|n| n << full));
            }
            let mask = if pattern {
                bits.pattern()?
            } else if intra {
                63
            } else {
                0
            };
            for n in 0..6 {
                if mask & (32 >> n) == 0 {
                    continue;
                }
                let channel = [0, 0, 0, 0, 1, 2][n];
                let luma = channel == 0;
                let size = if luma { 16 } else { 8 };
                let stride = columns * size;
                let x = address % columns * size + if luma { n % 2 * 8 } else { 0 };
                let y = address / columns * size + if luma { n / 2 * 8 } else { 0 };
                let pixels = block(&mut bits, intra, luma, &mut dc[channel], scale)
                    .with_context(|| format!("宏块 {address} 块 {n}"))?;
                let plane = &mut self.planes[channel];
                for (j, row) in pixels.chunks_exact(8).enumerate() {
                    let start = (y + j) * stride + x;
                    for (dst, &value) in plane[start..start + 8].iter_mut().zip(row) {
                        let base = if intra { 0 } else { i32::from(*dst) };
                        *dst = (base + value).clamp(0, 255) as u8;
                    }
                }
            }
        }
        ensure!(bits.end(), "MPEG 切片尾部异常");
        Ok(())
    }

    /// MPEG-1 的有限范围 BT.601 转换为通用画布使用的不透明 RGBA。
    pub fn rgba(&self, width: usize, height: usize) -> Vec<[u8; 4]> {
        let mut pixels = Vec::with_capacity(width * height);
        for y in 0..height {
            for x in 0..width {
                let chroma = y / 2 * (self.stride / 2) + x / 2;
                let lum = (i32::from(self.planes[0][y * self.stride + x]) - 16) * 298 + 128;
                let cb = i32::from(self.planes[1][chroma]) - 128;
                let cr = i32::from(self.planes[2][chroma]) - 128;
                let color = |delta: i32| ((lum + delta) >> 8).clamp(0, 255) as u8;
                pixels.push([
                    color(409 * cr),
                    color(-100 * cb - 208 * cr),
                    color(516 * cb),
                    255,
                ]);
            }
        }
        pixels
    }
}
