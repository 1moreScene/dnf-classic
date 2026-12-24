//! Citris 60 二进制与文本 ANI 的结构读取，证据见 docs/pvf-script/ani.md。
mod text;

use crate::script::{Content, decode_content};
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;

/// OBJ 加载器只隔离有对应读取分支的二进制错误，其他解析错误仍须逐项核查。
#[derive(Debug)]
pub enum BinaryReadError {
    Truncated(usize, usize),
    ImagePathIndex(usize),
    FrameTag(i16, usize),
    GraphicEffect(i16, usize),
}
impl std::fmt::Display for BinaryReadError {
    /// 保留严格审计中的原偏移和长度。
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Truncated(at, n) => write!(f, "ANI truncated at {at:#x}, need {n} bytes"),
            Self::FrameTag(code, at) => write!(f, "ANI unsupported Frame tag {code:#x} at {at:#x}"),
            Self::GraphicEffect(mode, at) => write!(f, "ANI GRAPHIC EFFECT {mode} rejected by baseline EXE at {at:#x}"),
            Self::ImagePathIndex(at) => write!(f, "ANI image path index out of range at {at:#x}"),
        }
    }
}
impl std::error::Error for BinaryReadError {}

// ADB970 和 ADC017 共用 0x104 字节的缓冲区，末字节留给字符串终止符。
const STRING_LIMIT: usize = 0x103;

// 同一帧字段在两条读取路径中共用二进制编号，不能直接使用文本跳转表的下标。
const PARAMETERS: &[(i16, &str)] = &[
    (0, "[LOOP]"),
    (1, "[SHADOW]"),
    (3, "[COORD]"),
    (7, "[IMAGE RATE]"),
    (8, "[IMAGE ROTATE]"),
    (9, "[RGBA]"),
    (10, "[INTERPOLATION]"),
    (11, "[GRAPHIC EFFECT]"),
    (12, "[DELAY]"),
    (13, "[DAMAGE TYPE]"),
    (14, "[DAMAGE BOX]"),
    (15, "[ATTACK BOX]"),
    (16, "[PLAY SOUND]"),
    (17, "[PRELOAD]"),
    (18, "[SPECTRUM]"),
    (23, "[SET FLAG]"),
    (24, "[FLIP TYPE]"),
    (25, "[LOOP START]"),
    (26, "[LOOP END]"),
    (27, "[CLIP]"),
];

#[derive(Debug, Serialize)]
pub struct AniString {
    pub bytes: Vec<u8>,
    pub text: Option<String>,
    /// 仅声音长度被 ADC01F 限制时，另存原始前缀以便无损重编码。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub declared_length: Option<i32>,
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum Value {
    Byte(u8),
    Short(i16),
    Int(i32),
    /// 按原始位保存 IEEE 754 数值，避免 NaN、负零和序列化导致信息损失。
    FloatBits(Vec<u32>),
    Rgba([u8; 4]),
    GraphicEffect {
        mode: i16,
        rgb: Option<[u8; 3]>,
    },
    /// 文本 SPACEDISTORT 的两个整数，二进制模式 6 没有这个读取分支。
    SpaceDistort([i32; 2]),
    Bounds([i32; 6]),
    String(AniString),
    Spectrum {
        enabled: u8,
        parameters: [i32; 2],
        rgba: [u8; 4],
        effect: i16,
    },
    Empty,
    Clip([i16; 4]),
}

#[derive(Debug, Serialize)]
pub struct Parameter {
    pub code: i16,
    pub tag: &'static str,
    pub offset: usize,
    pub value: Value,
}

impl Parameter {
    /// ADC0E4 将二进制 i16 符号扩展，ADD98F 则直接把文本整数写入同一 i32 字段。
    pub fn loop_repetitions(&self) -> Result<i32> {
        match (self.code, &self.value) {
            (26, Value::Short(n)) => Ok(i32::from(*n)),
            (26, Value::Int(n)) => Ok(*n),
            _ => bail!("invalid ANI LOOP END at {:#x}", self.offset),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Frame {
    pub offset: usize,
    pub boxes: Vec<Parameter>,
    pub image_path_index: i16,
    /// 二进制 -1 索引无编号，其他索引跟 i16。文本 IMAGE 直接读取 i32。
    pub image_frame: Option<i32>,
    pub image_position: [i32; 2],
    pub parameters: Vec<Parameter>,
}

impl Frame {
    /// AE0B6F 的 FF 表示当前帧不改写动画的阴影位。重复声明取最后一个。
    pub fn shadow_override(&self) -> Option<bool> {
        self.parameters
            .iter()
            .rev()
            .find_map(|p| match (p.code, &p.value) {
                (1, Value::Byte(value)) => Some(*value),
                _ => None,
            })
            .filter(|v| *v != u8::MAX)
            .map(|v| v != 0)
    }
}

#[derive(Debug, Serialize)]
pub struct Animation {
    /// 仅文本 ANI 有此字段，偏移均以解码后的 UTF-8 正文计。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_encoding: Option<&'static str>,
    pub image_paths: Vec<AniString>,
    pub global_parameters: Vec<Parameter>,
    pub frames: Vec<Frame>,
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    /// 按固定长度读取字节，并在推进位置前验证范围。
    fn take<const N: usize>(&mut self) -> Result<[u8; N]> {
        let end = self.at.checked_add(N).context("ANI offset overflow")?;
        let bytes = self
            .bytes
            .get(self.at..end)
            .ok_or(BinaryReadError::Truncated(self.at, N))?;
        self.at = end;
        Ok(bytes.try_into().expect("checked fixed length"))
    }

    /// 读取有符号短整数，保持 EXE 的 movsx 读取方式。
    fn short(&mut self) -> Result<i16> {
        Ok(i16::from_le_bytes(self.take()?))
    }

    /// 读取有符号四字节整数。
    fn int(&mut self) -> Result<i32> {
        Ok(i32::from_le_bytes(self.take()?))
    }

    /// 读取数量并拒绝负数或超过剩余输入所能容纳的最小记录数。
    fn count(&mut self, minimum_record_size: usize) -> Result<usize> {
        let offset = self.at;
        let count = self.short()?;
        ensure!(count >= 0, "ANI negative count at {offset:#x}");
        let count = count as usize;
        ensure!(
            count <= (self.bytes.len() - self.at) / minimum_record_size,
            "ANI count exceeds remaining data at {offset:#x}"
        );
        Ok(count)
    }

    /// 路径表按完整长度定位下一条，声音按 ADC060 的实际复制长度推进游标。
    fn string(&mut self, kind: StringKind) -> Result<AniString> {
        let offset = self.at;
        let length = self.int()?;
        ensure!(length >= 0, "ANI negative string length at {offset:#x}");
        let consumed = match kind {
            StringKind::Sound => (length as usize).min(STRING_LIMIT),
            StringKind::ImagePath => length as usize,
        };
        let end = self
            .at
            .checked_add(consumed)
            .context("ANI string offset overflow")?;
        let bytes = self
            .bytes
            .get(self.at..end)
            .with_context(|| format!("ANI string is truncated at {offset:#x}"))?
            .to_vec();
        self.at = end;
        let buffer = &bytes[..bytes.len().min(STRING_LIMIT)];
        let visible = buffer.split(|b| *b == 0).next().unwrap_or_default();
        let text = encoding_rs::EUC_KR
            .decode_without_bom_handling_and_without_replacement(visible)
            .map(|s| s.into_owned());
        Ok(AniString {
            bytes,
            text,
            declared_length: (consumed != length as usize).then_some(length),
        })
    }

    /// 按全局、碰撞框、帧内区段分别验证编号及载荷，未知格式不猜测长度。
    fn parameter(&mut self, scope: Scope) -> Result<Parameter> {
        let offset = self.at;
        let code = self.short()?;
        let allowed = match scope {
            Scope::Global => matches!(code, 0 | 1 | 3 | 18),
            Scope::Box => matches!(code, 14 | 15),
            Scope::Frame => matches!(code, 1 | 7..=13 | 16 | 17 | 23..=27),
        };
        // ADBEDC 的帧表越界和 ADB961 共用失败出口 ADBFBE。
        if !allowed && matches!(scope, Scope::Frame) {
            return Err(BinaryReadError::FrameTag(code, offset).into());
        }
        ensure!(
            allowed,
            "ANI unsupported {scope:?} tag {code:#x} at {offset:#x}"
        );
        let &(_, tag) = PARAMETERS
            .iter()
            .find(|&&(id, _)| id == code)
            .context("missing ANI tag")?;
        let value = match code {
            0 | 1 | 10 => Value::Byte(self.take::<1>()?[0]),
            // 0x00ADB69A 只使用低字节，但经 0x00ADB709 将游标推进两字节。
            3 | 13 | 24 | 26 => Value::Short(self.short()?),
            7 => Value::FloatBits(vec![
                u32::from_le_bytes(self.take()?),
                u32::from_le_bytes(self.take()?),
            ]),
            8 => Value::FloatBits(vec![u32::from_le_bytes(self.take()?)]),
            9 => Value::Rgba(self.take()?),
            11 => {
                let mode = self.short()?;
                // 0x00ADBF73：仅编号 5 消费额外三个字节；编号 6 在原函数中失败。
                ensure!(
                    mode != 6,
                    BinaryReadError::GraphicEffect(mode, offset)
                );
                let rgb = if mode == 5 { Some(self.take()?) } else { None };
                Value::GraphicEffect { mode, rgb }
            }
            12 | 23 => Value::Int(self.int()?),
            14 | 15 => Value::Bounds([
                self.int()?,
                self.int()?,
                self.int()?,
                self.int()?,
                self.int()?,
                self.int()?,
            ]),
            16 => Value::String(self.string(StringKind::Sound)?),
            17 | 25 => Value::Empty,
            18 => Value::Spectrum {
                enabled: self.take::<1>()?[0],
                parameters: [self.int()?, self.int()?],
                rgba: self.take()?,
                effect: self.short()?,
            },
            27 => Value::Clip([self.short()?, self.short()?, self.short()?, self.short()?]),
            _ => bail!("ANI unsupported tag {code:#x} at {offset:#x}"),
        };
        Ok(Parameter {
            code,
            tag,
            offset,
            value,
        })
    }

    /// 读取整个参数列表，保持原顺序与重复参数。
    fn parameters(&mut self, scope: Scope, strict: bool) -> Result<Vec<Parameter>> {
        if !strict && !matches!(scope, Scope::Global) {
            // ADB748、ADBEBA 的有符号计数小于等于零时不进入循环。
            let count = self.short()?;
            let mut result = Vec::new();
            for _ in 0..count {
                if matches!(scope, Scope::Box) {
                    // ADB760..ADB924 只对 14、15 读取六个整数，其余编号已消耗两个字节。
                    let at = self.at;
                    if !matches!(self.short()?, 14 | 15) {
                        continue;
                    }
                    self.at = at;
                }
                result.push(self.parameter(scope)?);
            }
            return Ok(result);
        }
        let count = self.count(2)?;
        (0..count).map(|_| self.parameter(scope)).collect()
    }
}

enum StringKind {
    ImagePath,
    Sound,
}

#[derive(Debug, Clone, Copy)]
enum Scope {
    Global,
    Box,
    Frame,
}

impl Animation {
    /// 按归档正文区分两种 ANI，任一路径报错都不回退到另一种布局。
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        Self::read(bytes, true)
    }

    /// ADE11D 调用的播放读取器在 ADC154 的最后一帧结束，不要求恰好到达文件尾。
    /// 逐项检查载荷长度、帧参数和路径索引。归档校验与重编码必须使用严格解析。
    pub fn parse_for_playback(bytes: &[u8]) -> Result<Self> {
        Self::read(bytes, false)
    }

    /// 文本 ANI 沿用完整文法。只有二进制播放路径允许最后一帧后留有未读字节。
    fn read(bytes: &[u8], strict: bool) -> Result<Self> {
        match decode_content(bytes) {
            Content::Binary => Self::parse_binary(bytes, strict),
            Content::Text { text, encoding } => text::parse(&text, encoding),
            Content::Empty => bail!("empty ANI"),
            Content::UndecodableText => bail!("ANI text cannot be decoded without replacement"),
        }
    }

    /// 所有模式下拒绝截断和未知帧参数。默认入口另查尾部，保证逐字节往返。
    fn parse_binary(bytes: &[u8], strict: bool) -> Result<Self> {
        let mut reader = Reader { bytes, at: 0 };
        let frame_count = reader.count(14)?;
        let path_count = reader.count(4)?;
        ensure!(
            path_count <= 255,
            "ANI image path count exceeds baseline table size"
        );
        let image_paths = (0..path_count)
            .map(|_| reader.string(StringKind::ImagePath))
            .collect::<Result<Vec<_>>>()?;
        let global_parameters = reader.parameters(Scope::Global, strict)?;
        let mut frames = Vec::with_capacity(frame_count);
        for _ in 0..frame_count {
            let offset = reader.at;
            let boxes = reader.parameters(Scope::Box, strict)?;
            let image_path_index = reader.short()?;
            let image_frame = if image_path_index == -1 {
                None
            } else {
                ensure!(
                    image_path_index >= 0 && (image_path_index as usize) < image_paths.len(),
                    BinaryReadError::ImagePathIndex(reader.at - 2)
                );
                Some(i32::from(reader.short()?))
            };
            let image_position = [reader.int()?, reader.int()?];
            let parameters = reader.parameters(Scope::Frame, strict)?;
            frames.push(Frame {
                offset,
                boxes,
                image_path_index,
                image_frame,
                image_position,
                parameters,
            });
        }
        ensure!(
            !strict || reader.at == bytes.len(),
            "ANI trailing {} bytes at {:#x}",
            bytes.len() - reader.at,
            reader.at
        );
        Ok(Self {
            text_encoding: None,
            image_paths,
            global_parameters,
            frames,
        })
    }

    /// 按二进制字段重编码，不将文本专有参数误写为二进制记录。
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        ensure!(
            self.text_encoding.is_none(),
            "expected binary ANI for re-encoding"
        );
        let mut bytes = Vec::new();
        put_count(&mut bytes, self.frames.len())?;
        put_count(&mut bytes, self.image_paths.len())?;
        for path in &self.image_paths {
            put_string(&mut bytes, path)?;
        }
        put_parameters(&mut bytes, &self.global_parameters)?;
        for frame in &self.frames {
            put_parameters(&mut bytes, &frame.boxes)?;
            bytes.extend(frame.image_path_index.to_le_bytes());
            ensure!(
                (frame.image_path_index == -1) == frame.image_frame.is_none(),
                "ANI image path and frame disagree"
            );
            if let Some(index) = frame.image_frame {
                bytes.extend(
                    i16::try_from(index)
                        .context("ANI image frame exceeds i16")?
                        .to_le_bytes(),
                );
            }
            for value in frame.image_position {
                bytes.extend(value.to_le_bytes());
            }
            put_parameters(&mut bytes, &frame.parameters)?;
        }
        // 同一套严格结构校验也约束程序调用者手工构造的模型。
        Self::parse_binary(&bytes, true)
            .context("re-encoded ANI does not match supported structure")?;
        Ok(bytes)
    }
}

/// 写入有符号短整数数量，拒绝无法表示的长度。
fn put_count(bytes: &mut Vec<u8>, count: usize) -> Result<()> {
    bytes.extend(
        i16::try_from(count)
            .context("ANI count exceeds i16")?
            .to_le_bytes(),
    );
    Ok(())
}

/// 写回原长度前缀与实际字节，不依据显示文本重新编码。
fn put_string(bytes: &mut Vec<u8>, text: &AniString) -> Result<()> {
    let length = i32::try_from(text.bytes.len()).context("ANI string exceeds i32")?;
    bytes.extend(text.declared_length.unwrap_or(length).to_le_bytes());
    bytes.extend(&text.bytes);
    Ok(())
}

/// 写入参数列表；浮点值始终使用原始位模式，重复记录保持原顺序。
fn put_parameters(bytes: &mut Vec<u8>, parameters: &[Parameter]) -> Result<()> {
    put_count(bytes, parameters.len())?;
    for parameter in parameters {
        bytes.extend(parameter.code.to_le_bytes());
        match &parameter.value {
            Value::Byte(value) => bytes.push(*value),
            Value::Short(value) => bytes.extend(value.to_le_bytes()),
            Value::Int(value) => bytes.extend(value.to_le_bytes()),
            Value::FloatBits(values) => {
                for value in values {
                    bytes.extend(value.to_le_bytes());
                }
            }
            Value::Rgba(value) => bytes.extend(value),
            Value::GraphicEffect { mode, rgb } => {
                ensure!(
                    (*mode == 5) == rgb.is_some(),
                    "invalid ANI GRAPHIC EFFECT color"
                );
                bytes.extend(mode.to_le_bytes());
                if let Some(rgb) = rgb {
                    bytes.extend(rgb);
                }
            }
            Value::SpaceDistort(_) => bail!("SPACEDISTORT is a text ANI effect"),
            Value::Bounds(values) => {
                for value in values {
                    bytes.extend(value.to_le_bytes());
                }
            }
            Value::String(value) => put_string(bytes, value)?,
            Value::Spectrum {
                enabled,
                parameters,
                rgba,
                effect,
            } => {
                bytes.push(*enabled);
                for value in parameters {
                    bytes.extend(value.to_le_bytes());
                }
                bytes.extend(rgba);
                bytes.extend(effect.to_le_bytes());
            }
            Value::Empty => (),
            Value::Clip(values) => {
                for value in values {
                    bytes.extend(value.to_le_bytes());
                }
            }
        }
    }
    Ok(())
}
