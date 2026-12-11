//! Citris 60 二进制 ANI 的结构读取；证据见 docs/pvf-script/ani.md。
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct AniString {
    pub bytes: Vec<u8>,
    pub text: Option<String>,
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

#[derive(Debug, Serialize)]
pub struct Frame {
    pub offset: usize,
    pub boxes: Vec<Parameter>,
    pub image_path_index: i16,
    /// 索引为 -1 时，旧版读取器不读取图像帧编号。
    pub image_frame: Option<i16>,
    pub image_position: [i32; 2],
    pub parameters: Vec<Parameter>,
}

#[derive(Debug, Serialize)]
pub struct Animation {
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
            .with_context(|| format!("ANI truncated at {:#x}, need {N} bytes", self.at))?;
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

    /// 读取长度前缀字符串，原始字节保留，CP949 仅严格解码用于显示。
    fn string(&mut self) -> Result<AniString> {
        let offset = self.at;
        let length = self.int()?;
        ensure!(length >= 0, "ANI negative string length at {offset:#x}");
        let end = self
            .at
            .checked_add(length as usize)
            .context("ANI string offset overflow")?;
        let bytes = self
            .bytes
            .get(self.at..end)
            .with_context(|| format!("ANI string is truncated at {offset:#x}"))?
            .to_vec();
        self.at = end;
        let text = encoding_rs::EUC_KR
            .decode_without_bom_handling_and_without_replacement(&bytes)
            .map(|s| s.into_owned());
        Ok(AniString { bytes, text })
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
        ensure!(
            allowed,
            "ANI unsupported {scope:?} tag {code:#x} at {offset:#x}"
        );
        let (tag, value) = match code {
            0 => ("[LOOP]", Value::Byte(self.take::<1>()?[0])),
            1 => ("[SHADOW]", Value::Byte(self.take::<1>()?[0])),
            // 0x00ADB69A 只使用低字节，但经 0x00ADB709 将游标推进两字节。
            3 => ("[COORD]", Value::Short(self.short()?)),
            7 => (
                "[IMAGE RATE]",
                Value::FloatBits(vec![
                    u32::from_le_bytes(self.take()?),
                    u32::from_le_bytes(self.take()?),
                ]),
            ),
            8 => (
                "[IMAGE ROTATE]",
                Value::FloatBits(vec![u32::from_le_bytes(self.take()?)]),
            ),
            9 => ("[RGBA]", Value::Rgba(self.take()?)),
            10 => ("[INTERPOLATION]", Value::Byte(self.take::<1>()?[0])),
            11 => {
                let mode = self.short()?;
                // 0x00ADBF73：仅编号 5 消费额外三个字节；编号 6 在原函数中失败。
                ensure!(
                    mode != 6,
                    "ANI GRAPHIC EFFECT 6 rejected by baseline EXE at {offset:#x}"
                );
                let rgb = if mode == 5 { Some(self.take()?) } else { None };
                ("[GRAPHIC EFFECT]", Value::GraphicEffect { mode, rgb })
            }
            12 => ("[DELAY]", Value::Int(self.int()?)),
            13 => ("[DAMAGE TYPE]", Value::Short(self.short()?)),
            14 | 15 => {
                let values = [
                    self.int()?,
                    self.int()?,
                    self.int()?,
                    self.int()?,
                    self.int()?,
                    self.int()?,
                ];
                (
                    if code == 14 {
                        "[DAMAGE BOX]"
                    } else {
                        "[ATTACK BOX]"
                    },
                    Value::Bounds(values),
                )
            }
            16 => ("[PLAY SOUND]", Value::String(self.string()?)),
            17 => ("[PRELOAD]", Value::Empty),
            18 => (
                "[SPECTRUM]",
                Value::Spectrum {
                    enabled: self.take::<1>()?[0],
                    parameters: [self.int()?, self.int()?],
                    rgba: self.take()?,
                    effect: self.short()?,
                },
            ),
            23 => ("[SET FLAG]", Value::Int(self.int()?)),
            24 => ("[FLIP TYPE]", Value::Short(self.short()?)),
            25 => ("[LOOP START]", Value::Empty),
            26 => ("[LOOP END]", Value::Short(self.short()?)),
            27 => (
                "[CLIP]",
                Value::Clip([self.short()?, self.short()?, self.short()?, self.short()?]),
            ),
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
    fn parameters(&mut self, scope: Scope) -> Result<Vec<Parameter>> {
        let count = self.count(2)?;
        (0..count).map(|_| self.parameter(scope)).collect()
    }
}

#[derive(Debug, Clone, Copy)]
enum Scope {
    Global,
    Box,
    Frame,
}

impl Animation {
    /// 读取 Citris 60 的二进制 ANI；截断、未知编号及尾部数据均返回错误。
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let mut reader = Reader { bytes, at: 0 };
        let frame_count = reader.count(14)?;
        let path_count = reader.count(4)?;
        ensure!(
            path_count <= 255,
            "ANI image path count exceeds baseline table size"
        );
        let image_paths = (0..path_count)
            .map(|_| reader.string())
            .collect::<Result<Vec<_>>>()?;
        let global_parameters = reader.parameters(Scope::Global)?;
        let mut frames = Vec::with_capacity(frame_count);
        for _ in 0..frame_count {
            let offset = reader.at;
            let boxes = reader.parameters(Scope::Box)?;
            let image_path_index = reader.short()?;
            let image_frame = if image_path_index == -1 {
                None
            } else {
                ensure!(
                    image_path_index >= 0 && (image_path_index as usize) < image_paths.len(),
                    "ANI image path index out of range at {:#x}",
                    reader.at - 2
                );
                Some(reader.short()?)
            };
            let image_position = [reader.int()?, reader.int()?];
            let parameters = reader.parameters(Scope::Frame)?;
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
            reader.at == bytes.len(),
            "ANI trailing {} bytes at {:#x}",
            bytes.len() - reader.at,
            reader.at
        );
        Ok(Self {
            image_paths,
            global_parameters,
            frames,
        })
    }

    /// 将已解析结构按原字段重编码，用于逐字节验证；不写入来源归档。
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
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
            if let Some(index) = frame.image_frame {
                bytes.extend(index.to_le_bytes());
            }
            for value in frame.image_position {
                bytes.extend(value.to_le_bytes());
            }
            put_parameters(&mut bytes, &frame.parameters)?;
        }
        // 同一套严格结构校验也约束程序调用者手工构造的模型。
        Self::parse(&bytes).context("re-encoded ANI does not match supported structure")?;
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

/// 写入字符串的实际字节，不依据显示文本重新编码。
fn put_string(bytes: &mut Vec<u8>, text: &AniString) -> Result<()> {
    bytes.extend(
        i32::try_from(text.bytes.len())
            .context("ANI string exceeds i32")?
            .to_le_bytes(),
    );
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
                bytes.extend(mode.to_le_bytes());
                if let Some(rgb) = rgb {
                    bytes.extend(rgb);
                }
            }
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
