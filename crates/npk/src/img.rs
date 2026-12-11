use anyhow::{Context, Result, bail, ensure};
use flate2::{Decompress, FlushDecompress, Status};
use serde::Serialize;

use crate::{Limits, buffer};

/// 保留磁盘实际存在的五字段短头或九字段帧头，不补造索引中的坐标字段。
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum FrameFields {
    Short([u32; 5]),
    Full([u32; 9]),
}

#[derive(Debug, Serialize)]
pub struct PixelFrame {
    pub record_offset: u64,
    /// 保留磁盘原始字段；客户端实际几何字段只使用低 16 位。
    pub raw_fields: FrameFields,
    /// 编号 1 的 16 位输入正文坐标；它们不属于帧索引，也不属于像素。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payload_coordinates: Option<[u32; 2]>,
    pub color: u32,
    pub compression: u32,
    pub width: u16,
    pub height: u16,
    pub declared_bytes: u32,
    pub trim_x: i16,
    pub trim_y: i16,
    pub canvas_width: u16,
    pub canvas_height: u16,
    pub body_offset: u64,
    pub stored_bytes: u64,
    pub empty: bool,
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Frame {
    Pixels(PixelFrame),
    Link {
        record_offset: u64,
        target: u32,
        resolved: u32,
    },
}

#[derive(Debug, Serialize)]
pub struct Image<'a> {
    pub version: u32,
    pub unknown_20: u32,
    pub index_bytes: Option<u32>,
    frames: Vec<Frame>,
    pub unavailable_empty_payloads: Vec<u32>,
    #[serde(skip)]
    data: &'a [u8],
    #[serde(skip)]
    limits: Limits,
}

/// 安全读取小端字段，不允许截断数据导致切片越界。
fn u32_at(data: &[u8], at: usize) -> Result<u32> {
    let end = at.checked_add(4).context("IMG field offset overflow")?;
    Ok(u32::from_le_bytes(
        data.get(at..end)
            .context("IMG field truncated")?
            .try_into()?,
    ))
}

/// 根据已证实的磁盘颜色编号返回像素字节数，不使用 GPU 回退纹理类型推断。
pub fn pixel_stride(color: u32) -> Result<usize> {
    match color {
        14 | 15 => Ok(2),
        16 => Ok(4),
        _ => bail!("unsupported IMG color {color}"),
    }
}

impl PixelFrame {
    /// 计算有效尺寸对应的原始像素长度。
    pub fn pixel_bytes(&self) -> Result<usize> {
        usize::from(self.width)
            .checked_mul(usize::from(self.height))
            .and_then(|size| size.checked_mul(pixel_stride(self.color).ok()?))
            .context("IMG pixel length overflow or unsupported color")
    }
}

impl Frame {
    /// 返回本帧索引记录在 IMG 中的字节偏移及长度。
    pub fn record_range(&self) -> (usize, usize) {
        match self {
            Self::Pixels(frame) => (
                frame.record_offset as usize,
                if frame.compression == 1 { 20 } else { 36 },
            ),
            Self::Link { record_offset, .. } => (*record_offset as usize, 8),
        }
    }
}

impl<'a> Image<'a> {
    /// 只读返回帧记录，防止调用方破坏已验证的引用与正文边界。
    pub fn frames(&self) -> &[Frame] {
        &self.frames
    }

    /// 使用默认资源上限解析 IMG 版本 1/2 的全部元数据及正文边界。
    pub fn parse(data: &'a [u8]) -> Result<Self> {
        Self::with_limits(data, Limits::default())
    }

    /// 解析全部帧，拒绝未知分支和普通像素越界，只豁免客户端明确跳过的空帧正文。
    pub fn with_limits(data: &'a [u8], limits: Limits) -> Result<Self> {
        ensure!(data.len() >= 32, "IMG header truncated");
        ensure!(
            data.len() <= limits.max_entry_bytes,
            "IMG exceeds configured byte limit"
        );
        let version = u32_at(data, 24)?;
        let unknown_20 = u32_at(data, 20)?;
        ensure!(
            unknown_20 < 2,
            "unsupported IMG header field at offset 20: {unknown_20}"
        );
        let count = u32_at(data, 28)? as usize;
        ensure!(
            count <= limits.max_frames,
            "IMG frame count exceeds configured limit"
        );
        let index_bytes = match version {
            1 if &data[..18] == b"Neople Image File\0" => None,
            2 if &data[..16] == b"Neople Img File\0" => Some(u32_at(data, 16)?),
            _ => bail!("unsupported IMG header/version pair"),
        };
        let index_end = match index_bytes {
            Some(bytes) => 32usize
                .checked_add(bytes as usize)
                .context("IMG index length overflow")?,
            None => data.len(),
        };
        ensure!(index_end <= data.len(), "IMG frame index outside entry");
        ensure!(
            count <= (index_end - 32) / 8,
            "IMG frame count exceeds index minimum record size"
        );
        let mut frames: Vec<Frame> = Vec::new();
        frames.try_reserve_exact(count)?;
        let mut at = 32;
        let mut body_total = 0u64;
        let mut unavailable_empty_payloads = Vec::new();
        for index in 0..count {
            let color = u32_at(&data[..index_end], at).with_context(|| format!("frame {index}"))?;
            if color == 17 {
                let target = u32_at(&data[..index_end], at + 4)?;
                ensure!(
                    (target as usize) < index,
                    "frame {index}: link target must refer to an earlier frame"
                );
                let resolved = match &frames[target as usize] {
                    Frame::Pixels(_) => target,
                    Frame::Link { resolved, .. } => *resolved,
                };
                frames.push(Frame::Link {
                    record_offset: at as u64,
                    target,
                    resolved,
                });
                at += 8;
                continue;
            }
            let stride = pixel_stride(color).with_context(|| format!("frame {index}"))?;
            let compression = u32_at(&data[..index_end], at + 4)?;
            ensure!(
                matches!(compression, 1 | 5 | 6),
                "frame {index}: unsupported IMG compression {compression}; no inferred compatibility"
            );
            let header_bytes = if compression == 1 { 20 } else { 36 };
            ensure!(
                at + header_bytes <= index_end,
                "frame {index}: frame metadata truncated"
            );
            let mut fields = [0; 9];
            for (field, output) in fields.iter_mut().enumerate().take(header_bytes / 4) {
                *output = u32_at(data, at + field * 4)?;
            }
            if compression == 1 {
                // 索引路径截为 16 位，完整读取路径用原始宽高循环；只接受两条路径一致的范围。
                ensure!(
                    fields[2] <= u16::MAX.into() && fields[3] <= u16::MAX.into(),
                    "frame {index}: compression 1 dimensions above 16-bit range are unsupported"
                );
            }
            let width = fields[2] as u16;
            let height = fields[3] as u16;
            let mut trim_x = fields[5] as i16;
            let mut trim_y = fields[6] as i16;
            let canvas_width = if compression == 1 {
                width
            } else {
                fields[7] as u16
            };
            let canvas_height = if compression == 1 {
                height
            } else {
                fields[8] as u16
            };
            // 编号 1 的索引初始坐标为零；正文中的坐标在实际加载后才生效，不能据此豁免读取。
            let empty = compression != 1
                && width == 1
                && height == 1
                && i32::from(trim_x) == i32::from(canvas_width)
                && trim_y == 0;
            let raw_bytes = u64::from(width) * u64::from(height) * stride as u64;
            let stored_bytes = if compression == 6 {
                u64::from(fields[4])
            } else {
                raw_bytes
                    + if compression == 1 && color != 16 {
                        8
                    } else {
                        0
                    }
            };
            let body_offset = if index_bytes.is_some() {
                (index_end as u64)
                    .checked_add(body_total)
                    .context("IMG body offset overflow")?
            } else {
                (at + header_bytes) as u64
            };
            let body_end = body_offset
                .checked_add(stored_bytes)
                .context("IMG body length overflow")?;
            if body_end > data.len() as u64 {
                ensure!(
                    index_bytes.is_some() && empty,
                    "frame {index}: non-empty pixel data exceeds entry"
                );
                unavailable_empty_payloads.push(index as u32);
            }
            let payload_coordinates = if compression == 1 && color != 16 {
                let position = usize::try_from(body_offset)?;
                let coordinates = [u32_at(data, position)?, u32_at(data, position + 4)?];
                trim_x = coordinates[0] as i16;
                trim_y = coordinates[1] as i16;
                Some(coordinates)
            } else {
                None
            };
            frames.push(Frame::Pixels(PixelFrame {
                record_offset: at as u64,
                raw_fields: if compression == 1 {
                    FrameFields::Short(fields[..5].try_into()?)
                } else {
                    FrameFields::Full(fields)
                },
                payload_coordinates,
                color,
                compression,
                width,
                height,
                declared_bytes: fields[4],
                trim_x,
                trim_y,
                canvas_width,
                canvas_height,
                body_offset,
                stored_bytes,
                empty,
            }));
            at = if index_bytes.is_some() {
                at + header_bytes
            } else {
                usize::try_from(body_end)?
            };
            body_total = body_total
                .checked_add(stored_bytes)
                .context("IMG payload sum overflow")?;
        }
        ensure!(at == index_end, "IMG index/body has trailing bytes");
        if index_bytes.is_some() {
            let expected = (index_end as u64)
                .checked_add(body_total)
                .context("IMG body end overflow")?;
            ensure!(
                expected == data.len() as u64
                    || (expected > data.len() as u64 && !unavailable_empty_payloads.is_empty()),
                "IMG payload boundary mismatch"
            );
        }
        Ok(Self {
            version,
            unknown_20,
            index_bytes,
            frames,
            unavailable_empty_payloads,
            data,
            limits,
        })
    }

    /// 将普通帧或引用链解析为共享的实际像素帧，不使用递归。
    pub fn resolve(&self, index: usize) -> Result<(usize, &PixelFrame)> {
        let resolved = match self
            .frames
            .get(index)
            .context("IMG frame index out of range")?
        {
            Frame::Pixels(_) => index,
            Frame::Link { resolved, .. } => *resolved as usize,
        };
        match self
            .frames
            .get(resolved)
            .context("IMG resolved frame index out of range")?
        {
            Frame::Pixels(frame) => Ok((resolved, frame)),
            Frame::Link { .. } => bail!("IMG internal link invariant failed"),
        }
    }

    /// 返回非空帧的原始存储正文；空帧永不访问可能省略的正文范围。
    pub fn stored_pixels(&self, index: usize) -> Result<Option<&'a [u8]>> {
        let (_, frame) = self.resolve(index)?;
        if frame.empty {
            return Ok(None);
        }
        let start = usize::try_from(frame.body_offset)?;
        let end = start
            .checked_add(usize::try_from(frame.stored_bytes)?)
            .context("IMG body offset overflow")?;
        Ok(Some(
            self.data
                .get(start..end)
                .context("IMG pixel body truncated")?,
        ))
    }

    /// 返回磁盘颜色格式的原始像素，不做未验证的颜色转换；客户端空帧返回 None。
    pub fn decode_frame(&self, index: usize) -> Result<Option<Vec<u8>>> {
        let (_, frame) = self.resolve(index)?;
        let Some(source) = self.stored_pixels(index)? else {
            return Ok(None);
        };
        let expected = frame.pixel_bytes()?;
        ensure!(
            expected <= self.limits.max_pixel_bytes,
            "decoded IMG pixels exceed configured byte limit"
        );
        // 16 位编号 1 正文先存两个坐标；只有后续字节才是原始像素。
        let source = if frame.payload_coordinates.is_some() {
            source.get(8..).context("IMG coordinate prefix truncated")?
        } else {
            source
        };
        if matches!(frame.compression, 1 | 5) {
            ensure!(source.len() == expected, "IMG raw pixel size mismatch");
            let mut output = buffer(expected, self.limits.max_pixel_bytes, "IMG pixels")?;
            output.copy_from_slice(source);
            return Ok(Some(output));
        }
        // 多分配一个字节检测超过尺寸的解压流，不能只截取预期长度后当作成功。
        let size = expected
            .checked_add(1)
            .context("IMG pixel length overflow")?;
        let mut output = buffer(
            size,
            self.limits.max_pixel_bytes.saturating_add(1),
            "IMG pixels",
        )?;
        let mut decoder = Decompress::new(true);
        let status = decoder
            .decompress(source, &mut output, FlushDecompress::Finish)
            .context("invalid IMG zlib stream")?;
        ensure!(
            status == Status::StreamEnd
                && decoder.total_in() == source.len() as u64
                && decoder.total_out() == expected as u64,
            "IMG zlib size/end mismatch or trailing compressed data"
        );
        output.truncate(expected);
        Ok(Some(output))
    }
}
