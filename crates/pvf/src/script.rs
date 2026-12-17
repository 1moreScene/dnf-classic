//! Lexical inventory, not a game-script semantic parser.
use anyhow::{Result, bail, ensure};
use serde::Serialize;

#[derive(Debug)]
pub enum Content {
    Empty,
    Binary,
    Text {
        text: String,
        encoding: &'static str,
    },
    UndecodableText,
}

/// 0x899610 读取单精度数，十六进制按整数的位模式转换。
pub fn float_value(atom: &str) -> Result<f32> {
    let value = if atom.starts_with("0x") || atom.starts_with("0X") {
        integer_value(atom)? as f32
    } else {
        atom.parse::<f32>()?
    };
    ensure!(value.is_finite(), "non-finite script number");
    Ok(value)
}

/// 按原 0x899580 读取整数：十六进制保留位模式，浮点先转 f32 再经 0xC5C294 向零截断。
/// 非有限值与越界输入返回诊断，避免复制原生未定义或异常输入产生的内存副作用。
pub fn integer_value(value: &str) -> Result<i32> {
    if let Some(hex) = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
    {
        return Ok(u32::from_str_radix(hex, 16)? as i32);
    }
    if let Ok(integer) = value.parse::<i32>() {
        return Ok(integer);
    }
    // 没有浮点形式的超大十进制整数不能借浮点舍入变成另一个合法整数。
    ensure!(
        value.contains(['.', 'e', 'E']),
        "integer outside i32 or invalid number"
    );
    let number: f32 = value.parse()?;
    ensure!(
        number.is_finite() && (-2147483648.0..2147483648.0).contains(&f64::from(number)),
        "integer outside i32 or non-finite"
    );
    Ok(number.trunc() as i32)
}

/// CP949 is the baseline encoding. BOMs explicitly select Unicode encodings.
/// 严格判断内容编码和二进制状态，不插入替代字符。
pub fn decode_content(raw: &[u8]) -> Content {
    if raw.is_empty() {
        return Content::Empty;
    }
    let (encoding, bytes, name) = if raw.starts_with(b"\xef\xbb\xbf") {
        (encoding_rs::UTF_8, &raw[3..], "utf-8-bom")
    } else if raw.starts_with(b"\xff\xfe") {
        (encoding_rs::UTF_16LE, &raw[2..], "utf-16le-bom")
    } else if raw.starts_with(b"\xfe\xff") {
        (encoding_rs::UTF_16BE, &raw[2..], "utf-16be-bom")
    } else {
        if raw
            .iter()
            .any(|b| *b < 32 && !matches!(*b, b'\t' | b'\r' | b'\n'))
        {
            return Content::Binary;
        }
        (encoding_rs::EUC_KR, raw, "cp949")
    };
    match encoding.decode_without_bom_handling_and_without_replacement(bytes) {
        Some(text) => Content::Text {
            text: text.into_owned(),
            encoding: name,
        },
        None if name == "cp949" => match std::str::from_utf8(bytes) {
            Ok(text) => Content::Text {
                text: text.to_owned(),
                encoding: "utf-8-no-bom-cp949-invalid",
            },
            Err(_) => Content::UndecodableText,
        },
        None => Content::UndecodableText,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TokenKind {
    Tag,
    Quoted,
    Atom,
}

#[derive(Debug, Serialize)]
pub struct Token {
    pub kind: TokenKind,
    /// Offsets into the decoded UTF-8 text, not original CP949 bytes.
    pub utf8_start: usize,
    pub utf8_end: usize,
    pub line: usize,
    pub value: String,
}

#[derive(Debug, Serialize)]
pub struct Diagnostic {
    pub utf8_offset: usize,
    pub line: usize,
    pub message: String,
}

#[derive(Debug, Serialize)]
pub struct Lexed {
    pub tokens: Vec<Token>,
    pub diagnostics: Vec<Diagnostic>,
}

/// Backticks quote strings; bracket pairs delimit tags; comments are excluded.
/// Unknown tags and all atom spellings are retained. Unterminated constructs are
/// diagnosed, and the already parsed prefix remains available for the inventory.
/// 识别标签、反引号字符串、注释和原始词法单元。
pub fn lex(text: &str) -> Lexed {
    let bytes = text.as_bytes();
    let mut tokens = Vec::new();
    let mut diagnostics = Vec::new();
    let (mut at, mut line) = (0, 1);
    while at < bytes.len() {
        if bytes[at].is_ascii_whitespace() {
            if bytes[at] == b'\n' {
                line += 1;
            }
            at += 1;
            continue;
        }
        if bytes[at..].starts_with(b"//") {
            at += bytes[at..]
                .iter()
                .position(|b| *b == b'\n')
                .unwrap_or(bytes.len() - at);
            continue;
        }
        if bytes[at..].starts_with(b"/*") {
            let Some(end) = text[at + 2..].find("*/").map(|i| at + 2 + i + 2) else {
                diagnostics.push(Diagnostic {
                    utf8_offset: at,
                    line,
                    message: "unterminated block comment".into(),
                });
                break;
            };
            line += bytes[at..end].iter().filter(|b| **b == b'\n').count();
            at = end;
            continue;
        }
        let start = at;
        let start_line = line;
        let (kind, end) = match bytes[at] {
            b'`' | b'[' => {
                let (kind, terminator) = if bytes[at] == b'`' {
                    (TokenKind::Quoted, b'`')
                } else {
                    (TokenKind::Tag, b']')
                };
                let Some(end) = bytes[at + 1..]
                    .iter()
                    .position(|b| *b == terminator)
                    .map(|i| at + i + 2)
                else {
                    diagnostics.push(Diagnostic {
                        utf8_offset: at,
                        line,
                        message: format!("unterminated {kind:?}"),
                    });
                    break;
                };
                (kind, end)
            }
            _ => {
                at += 1;
                while at < bytes.len()
                    && !bytes[at].is_ascii_whitespace()
                    && !bytes[at..].starts_with(b"//")
                    && !bytes[at..].starts_with(b"/*")
                {
                    at += 1;
                }
                (TokenKind::Atom, at)
            }
        };
        tokens.push(Token {
            kind,
            utf8_start: start,
            utf8_end: end,
            line: start_line,
            value: text[start..end].to_owned(),
        });
        line += bytes[start..end].iter().filter(|b| **b == b'\n').count();
        at = end;
    }
    Lexed {
        tokens,
        diagnostics,
    }
}

/// 严格解码文本并在词法诊断出现时返回失败。
pub fn text_and_tokens(raw: &[u8]) -> Result<(String, &'static str, Lexed)> {
    let (text, encoding) = match decode_content(raw) {
        Content::Text { text, encoding } => (text, encoding),
        Content::Empty => (String::new(), "empty"),
        Content::Binary => bail!("binary content: script text decoding is unsupported"),
        Content::UndecodableText => bail!("text cannot be decoded without replacement"),
    };
    let lexed = lex(&text);
    if let Some(first) = lexed.diagnostics.first() {
        bail!(
            "line {} (UTF-8 offset {}): {}",
            first.line,
            first.utf8_offset,
            first.message
        );
    }
    Ok((text, encoding, lexed))
}
