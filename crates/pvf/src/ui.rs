//! Citris 60 的 .ui 控件记录；参数消费者证据见 docs/pvf-script/ui.md。
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;

use crate::script::{self, Token, TokenKind};

pub mod parameters;
pub mod changeable;
pub use parameters::Parameters;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlKind {
    Button,
    Image,
    Text,
    Animation,
    NumberSet,
    EditBox,
    VScroll,
    CheckBox,
    RadioButton,
    BasicButton,
    BasicCheckBox,
    BasicComboBox,
    BasicListBox,
    TextButton,
    Time,
}

impl ControlKind {
    /// 按 EXE 0x00ACDC20 的完整工厂表识别控件，不折叠原始拼写。
    pub fn parse(value: &str) -> Result<Self> {
        Ok(match value {
            "[button]" => Self::Button,
            "[image]" => Self::Image,
            "[text]" => Self::Text,
            "[animation]" => Self::Animation,
            "[numberset]" => Self::NumberSet,
            "[editbox]" => Self::EditBox,
            "[vscroll]" => Self::VScroll,
            "[checkbox]" => Self::CheckBox,
            "[radiobutton]" => Self::RadioButton,
            "[basic button]" => Self::BasicButton,
            "[basic check box]" => Self::BasicCheckBox,
            "[basic combo box]" => Self::BasicComboBox,
            "[basic list box]" => Self::BasicListBox,
            "[text button]" => Self::TextButton,
            "[time]" => Self::Time,
            _ => bail!("unsupported UI control type {value:?}"),
        })
    }

    /// 返回固定版本控件消费者实际会访问的最小字符串及整数数量。
    pub fn minimum_arguments(self) -> (usize, usize) {
        match self {
            Self::Button => (1, 4),
            Self::Image => (1, 1),
            Self::Text => (0, 9),
            Self::Animation => (1, 0),
            Self::NumberSet | Self::EditBox => (1, 6),
            Self::VScroll => (2, 11),
            Self::CheckBox => (1, 5),
            Self::RadioButton => (1, 2),
            Self::BasicButton | Self::BasicCheckBox => (0, 1),
            Self::BasicComboBox | Self::BasicListBox => (0, 0),
            Self::TextButton => (1, 5),
            Self::Time => (1, 9),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Control {
    pub kind: ControlKind,
    pub type_name: String,
    pub name: String,
    pub position: [i32; 2],
    /// 完整保留计数指定的参数，包括消费者没有使用的附加参数。
    pub strings: Vec<String>,
    pub integers: Vec<i32>,
    pub line: usize,
    pub utf8_start: usize,
    pub utf8_end: usize,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct TextStyle {
    pub string_id: i32,
    pub width: u16,
    pub alignment: u8,
    /// EXE 0x00B97DFA 在 x+1 再绘制一次，形成加粗。
    pub bold: bool,
    pub outline: bool,
    pub line_limit: u16,
    pub rgba: [u8; 4],
}

impl Control {
    /// 按 0x00AD0B69 至 0x00AD0BF4 的截断和非零判断构造文字样式。
    pub fn text_style(&self) -> Option<TextStyle> {
        (self.kind == ControlKind::Text && self.integers.len() >= 9).then(|| {
            let p = &self.integers;
            TextStyle {
                string_id: p[0],
                width: p[1] as u16,
                alignment: p[2] as u8,
                bold: p[4] != 0,
                outline: p[3] != 0,
                line_limit: p[5] as u16,
                rgba: [p[6] as u8, p[7] as u8, p[8] as u8, 255],
            }
        })
    }

    /// 验证控件消费者的参数访问范围，拒绝负单选数量和不足的动态记录。
    fn validate(&self) -> Result<()> {
        ensure!(
            ControlKind::parse(&self.type_name)? == self.kind,
            "UI type name does not match kind"
        );
        let (strings, integers) = self.kind.minimum_arguments();
        ensure!(
            self.strings.len() >= strings && self.integers.len() >= integers,
            "line {}: {} requires at least {strings} strings and {integers} integers",
            self.line,
            self.type_name
        );
        if self.kind == ControlKind::RadioButton {
            let count = self.integers[0];
            ensure!(
                count >= 0,
                "line {}: negative radio button count",
                self.line
            );
            let required = (count as usize)
                .checked_mul(6)
                .and_then(|n| n.checked_add(2))
                .context("radio button count overflow")?;
            ensure!(
                self.integers.len() >= required,
                "line {}: radio button count exceeds integer arguments",
                self.line
            );
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Document {
    pub encoding: &'static str,
    pub controls: Vec<Control>,
}

struct Reader<'a> {
    tokens: &'a [Token],
    at: usize,
}

impl<'a> Reader<'a> {
    /// 读取下一个词法单元，截断时报告当前脚本位置。
    fn next(&mut self) -> Result<&'a Token> {
        let token = self.tokens.get(self.at).with_context(|| {
            format!(
                "UI truncated after line {}",
                self.tokens.last().map_or(1, |t| t.line)
            )
        })?;
        self.at += 1;
        Ok(token)
    }

    /// 严格读取指定标签，不将反引号中的控件名误识别为区段标签。
    fn tag(&mut self, expected: &str) -> Result<&'a Token> {
        let token = self.next()?;
        ensure!(
            token.kind == TokenKind::Tag && token.value == expected,
            "line {}: expected {expected}, got {:?}",
            token.line,
            token.value
        );
        Ok(token)
    }

    /// 读取反引号字符串并保留空串、大小写和原始路径分隔符。
    fn string(&mut self) -> Result<String> {
        let token = self.next()?;
        ensure!(
            token.kind == TokenKind::Quoted,
            "line {}: expected UI quoted string",
            token.line
        );
        Ok(token.value[1..token.value.len() - 1].to_owned())
    }

    /// 读取有符号十进制 32 位整数，禁止溢出、小数和混合后缀。
    fn int(&mut self) -> Result<i32> {
        let token = self.next()?;
        ensure!(
            token.kind == TokenKind::Atom,
            "line {}: expected UI integer",
            token.line
        );
        token
            .value
            .parse()
            .with_context(|| format!("line {}: invalid UI i32 {:?}", token.line, token.value))
    }

    /// 先核对非负数量与剩余词法单元数，再分配参数列表。
    fn count(&mut self) -> Result<usize> {
        let count = self.int()?;
        ensure!(count >= 0, "negative UI argument count");
        let count = count as usize;
        ensure!(
            count <= self.tokens.len() - self.at,
            "UI argument count exceeds remaining tokens"
        );
        Ok(count)
    }
}

impl Document {
    /// 按原编码写出规范 UI 记录；拒绝未配对参数、反引号及无法编码的字符。
    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut text = String::new();
        for control in &self.controls {
            control.validate()?;
            ensure!(
                ControlKind::parse(&control.type_name)? == control.kind,
                "UI kind and type name differ"
            );
            for value in [&control.type_name, &control.name]
                .into_iter()
                .chain(control.strings.iter())
            {
                ensure!(
                    !value.contains('`'),
                    "UI string contains unescaped backtick"
                );
            }
            text.push_str(&format!(
                "[ui controls]\r\n`{}`\r\n`{}`\r\n{}\r\n{}\r\n{}\r\n",
                control.type_name,
                control.name,
                control.position[0],
                control.position[1],
                control.strings.len()
            ));
            for value in &control.strings {
                text.push_str(&format!("`{value}`\r\n"));
            }
            text.push_str(&format!("{}\r\n", control.integers.len()));
            for value in &control.integers {
                text.push_str(&format!("{value}\r\n"));
            }
            text.push_str("[/ui controls]\r\n\r\n");
        }
        Ok(match self.encoding {
            "cp949" => {
                let (bytes, _, errors) = encoding_rs::EUC_KR.encode(&text);
                ensure!(!errors, "UI contains characters not representable in CP949");
                bytes.into_owned()
            }
            "utf-8-bom" => [b"\xef\xbb\xbf".as_slice(), text.as_bytes()].concat(),
            "utf-8-no-bom-cp949-invalid" => text.into_bytes(),
            "utf-16le-bom" => b"\xff\xfe"
                .iter()
                .copied()
                .chain(text.encode_utf16().flat_map(u16::to_le_bytes))
                .collect(),
            "utf-16be-bom" => b"\xfe\xff"
                .iter()
                .copied()
                .chain(text.encode_utf16().flat_map(u16::to_be_bytes))
                .collect(),
            other => bail!("unsupported UI output encoding {other}"),
        })
    }

    /// 完整读取全部控件记录，复用公共词法器并验证区段闭合及消费者参数范围。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let (_, encoding, lexed) = script::text_and_tokens(raw)?;
        let mut reader = Reader {
            tokens: &lexed.tokens,
            at: 0,
        };
        let mut controls = Vec::new();
        while reader.at < reader.tokens.len() {
            let start = reader.tag("[ui controls]")?;
            let type_name = reader.string()?;
            let kind =
                ControlKind::parse(&type_name).with_context(|| format!("line {}", start.line))?;
            let name = reader.string()?;
            let position = [reader.int()?, reader.int()?];
            let mut strings = Vec::new();
            for _ in 0..reader.count()? {
                strings.push(reader.string()?);
            }
            let mut integers = Vec::new();
            for _ in 0..reader.count()? {
                integers.push(reader.int()?);
            }
            let end = reader.tag("[/ui controls]")?;
            let control = Control {
                kind,
                type_name,
                name,
                position,
                strings,
                integers,
                line: start.line,
                utf8_start: start.utf8_start,
                utf8_end: end.utf8_end,
            };
            control.validate()?;
            controls.push(control);
        }
        Ok(Self { encoding, controls })
    }
}
