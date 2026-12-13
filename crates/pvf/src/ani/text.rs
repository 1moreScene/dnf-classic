//! CNRDAnimation 的文本读取分支 ADC210，字段与二进制 ANI 共用同一模型。
use super::{AniString, Animation, Frame, PARAMETERS, Parameter, Value};
use crate::{reader::Reader, script};
use anyhow::{Context, Result, bail, ensure};
use std::collections::HashMap;

/// 依照 AE0AA0 初始化无图像帧，不为缺省值伪造参数记录。
fn empty_frame(offset: usize) -> Frame {
    Frame {
        offset,
        boxes: Vec::new(),
        image_path_index: -1,
        image_frame: None,
        image_position: [0; 2],
        parameters: Vec::new(),
    }
}

/// 按正文编码保留反引号内的字节，不将路径转换为小写或替换分隔符。
fn ani_string(text: String, encoding: &str) -> Result<AniString> {
    let bytes = match encoding {
        "cp949" => {
            let (bytes, _, errors) = encoding_rs::EUC_KR.encode(&text);
            ensure!(!errors, "ANI string is not representable in CP949");
            bytes.into_owned()
        }
        "utf-16le-bom" => text.encode_utf16().flat_map(u16::to_le_bytes).collect(),
        "utf-16be-bom" => text.encode_utf16().flat_map(u16::to_be_bytes).collect(),
        "utf-8-bom" | "utf-8-no-bom-cp949-invalid" => text.as_bytes().to_vec(),
        _ => bail!("unknown ANI encoding {encoding}"),
    };
    Ok(AniString {
        bytes,
        text: Some(text),
        declared_length: None,
    })
}

/// 两组效果名相同，只有帧的 MONOCHROME 额外读取三个颜色值。
fn effect(name: &str) -> Result<i16> {
    Ok(match name {
        "NONE" => 0,
        "DODGE" => 1,
        "LINEARDODGE" => 2,
        "DARK" => 3,
        "XOR" => 4,
        "MONOCHROME" => 5,
        _ => bail!("unknown ANI effect {name:?}"),
    })
}

/// 要求 SPECTRUM 子标签按 ADCC75–ADCD97 中的比较顺序出现。
fn expect(reader: &mut Reader, expected: &str) -> Result<()> {
    let actual = reader.exact_tag()?;
    ensure!(actual == expected, "expected {expected}, got {actual}");
    Ok(())
}

/// AD68B0 只在启用时创建对象，已有对象不会因再次传入零而释放。
fn spectrum(reader: &mut Reader, allocated: &mut bool) -> Result<Value> {
    let enabled = reader.integer()? != 0;
    *allocated |= enabled;
    expect(reader, "[SPECTRUM TERM]")?;
    if !*allocated {
        // ADCCA4 在读取 TERM 标签之后检查指针，空指针不读取数值。
        return Ok(Value::Byte(0));
    }
    let term = reader.integer()?;
    expect(reader, "[SPECTRUM LIFE TIME]")?;
    let life_time = reader.integer()?;
    expect(reader, "[SPECTRUM COLOR]")?;
    // ADCD26 将首项放在最高字节，统一为 ADB6FA 写入内存时的低字节在前。
    let mut rgba = reader.integers::<4>()?.map(|v| v as u8);
    rgba.reverse();
    expect(reader, "[SPECTRUM EFFECT]")?;
    Ok(Value::Spectrum {
        enabled: u8::from(enabled),
        parameters: [term, life_time],
        rgba,
        effect: effect(&reader.string()?)?,
    })
}

/// 按文本处理函数实际调用的整数、浮点或字符串读取器消费各参数。
fn value(reader: &mut Reader, code: i16, encoding: &str, allocated: &mut bool) -> Result<Value> {
    Ok(match code {
        0 | 1 | 10 => Value::Byte(u8::from(reader.integer()? != 0)),
        3 => Value::Byte(reader.integer()? as u8),
        7 => Value::FloatBits(vec![reader.float()?.to_bits(), reader.float()?.to_bits()]),
        8 => Value::FloatBits(vec![reader.float()?.to_bits()]),
        9 => Value::Rgba(reader.integers()?.map(|v| v as u8)),
        11 => {
            let name = reader.string()?;
            if name == "SPACEDISTORT" {
                Value::SpaceDistort(reader.integers()?)
            } else {
                let mode = effect(&name)?;
                let rgb = if mode == 5 {
                    Some(reader.integers()?.map(|v| v as u8))
                } else {
                    None
                };
                Value::GraphicEffect { mode, rgb }
            }
        }
        12 | 17 | 23 | 26 => Value::Int(reader.integer()?),
        13 => Value::Short(match reader.string()?.as_str() {
            "NORMAL" => 0,
            "SUPERARMOR" => 1,
            "UNBREAKABLE" => 2,
            name => bail!("unknown ANI damage type {name:?}"),
        }),
        14 | 15 => Value::Bounds(reader.integers()?),
        16 => Value::String(ani_string(reader.string()?, encoding)?),
        18 => spectrum(reader, allocated)?,
        24 => Value::Short(match reader.string()?.as_str() {
            "HORIZON" => 1,
            "VERTICAL" => 2,
            "ALL" => 3,
            name => bail!("unknown ANI flip type {name:?}"),
        }),
        25 => Value::Empty,
        27 => Value::Clip(reader.integers()?.map(|v| v as i16)),
        _ => bail!("unknown ANI parameter {code}"),
    })
}

/// 文本帧按声明次序推进，FRAME MAX 调整容器大小，帧标签中的数字不参与索引。
pub(super) fn parse(text: &str, encoding: &'static str) -> Result<Animation> {
    let lexed = script::lex(text);
    if let Some(error) = lexed.diagnostics.first() {
        bail!("ANI line {}: {}", error.line, error.message);
    }
    ensure!(!lexed.tokens.is_empty(), "empty ANI script");
    let mut reader = Reader {
        values: lexed.tokens,
        at: 0,
    };
    let mut animation = Animation {
        text_encoding: Some(encoding),
        image_paths: Vec::new(),
        global_parameters: Vec::new(),
        frames: Vec::new(),
    };
    let mut paths = HashMap::new();
    let mut allocated = false;
    let mut current = None;
    let mut next = 0;
    while let Some(token) = reader.peek() {
        let (offset, line) = (token.utf8_start, token.line);
        let name = reader.exact_tag()?;
        let location = || format!("ANI line {line} {name}");
        if name == "[FRAME MAX]" {
            let count = reader.integer().with_context(location)?;
            // 限制无对应正文的预分配，避免小文件触发无界分配。
            ensure!(
                (0..=i32::from(i16::MAX)).contains(&count),
                "ANI line {line}: invalid FRAME MAX {count}"
            );
            animation
                .frames
                .resize_with(count as usize, || empty_frame(offset));
            current = None;
        } else if name.starts_with("[FRAME") {
            let index = next.min(animation.frames.len());
            if index == animation.frames.len() {
                animation.frames.push(empty_frame(offset));
            } else {
                animation.frames[index] = empty_frame(offset);
            }
            current = Some(index);
            next = index + 1;
        } else if name == "[IMAGE]" || name == "[IMAGE POS]" {
            let index =
                current.with_context(|| format!("ANI line {line}: {name} outside frame"))?;
            let frame = &mut animation.frames[index];
            if name == "[IMAGE POS]" {
                frame.image_position = reader.integers().with_context(location)?;
                continue;
            }
            let path = reader.string().with_context(location)?;
            let number = reader.integer().with_context(location)?;
            if !path.is_empty() {
                let path_index = match paths.get(&path) {
                    Some(&i) => i,
                    None => {
                        let i = i16::try_from(animation.image_paths.len())
                            .context("too many ANI image paths")?;
                        animation
                            .image_paths
                            .push(ani_string(path.clone(), encoding)?);
                        paths.insert(path, i);
                        i
                    }
                };
                frame.image_path_index = path_index;
                frame.image_frame = Some(number);
            }
        } else {
            let &(code, tag) = PARAMETERS
                .iter()
                .find(|&&(_, tag)| name == tag)
                .with_context(|| format!("unknown ANI tag {name} at line {line}"))?;
            let global = matches!(code, 0 | 3 | 18) || (code == 1 && current.is_none());
            let value =
                value(&mut reader, code, encoding, &mut allocated).with_context(location)?;
            let parameter = Parameter {
                code,
                tag,
                offset,
                value,
            };
            if global {
                animation.global_parameters.push(parameter);
            } else {
                let index =
                    current.with_context(|| format!("ANI line {line}: {name} outside frame"))?;
                let frame = &mut animation.frames[index];
                if matches!(parameter.value, Value::SpaceDistort(_)) {
                    // ADD4DC 只清空当前图像，后续 IMAGE 仍可重新赋值。
                    frame.image_path_index = -1;
                    frame.image_frame = None;
                }
                if matches!(code, 14 | 15) {
                    frame.boxes.push(parameter);
                } else {
                    frame.parameters.push(parameter);
                }
            }
        }
    }
    Ok(animation)
}
