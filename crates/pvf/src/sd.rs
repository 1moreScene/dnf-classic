//! data/ 下的 SD 脚本。复用 PVF 词法器，按段区分同名的不同类型。
use crate::script::{TokenKind, integer_value, text_and_tokens};
use anyhow::{Context, Result, bail, ensure};
use std::collections::BTreeMap;

#[derive(Default, Clone, Debug)]
pub struct Document {
    pub integers: BTreeMap<String, i32>,
    pub floats: BTreeMap<String, f32>,
    pub strings: BTreeMap<String, String>,
}

impl Document {
    /// 读取完整的 int、float、string 段，保留反引号内的空格和大小写。
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let mut document = Self::default();
        let mut tokens = text_and_tokens(bytes)?.2.tokens.into_iter();
        while let Some(tag) = tokens.next() {
            let end = match tag.value.as_str() {
                "[int]" => "[/int]",
                "[float]" => "[/float]",
                "[string]" => "[/string]",
                _ => bail!("unexpected SD section {} at {}", tag.value, tag.line),
            };
            loop {
                let key = tokens.next().context("unclosed SD section")?;
                if key.value == end {
                    break;
                }
                ensure!(
                    key.kind == TokenKind::Quoted,
                    "SD key expected at {}",
                    key.line
                );
                let name = key.value[1..key.value.len() - 1].to_owned();
                let value = tokens.next().context("missing SD value")?;
                if end == "[/string]" {
                    ensure!(
                        value.kind == TokenKind::Quoted,
                        "SD string expected at {}",
                        value.line
                    );
                    document
                        .strings
                        .insert(name, value.value[1..value.value.len() - 1].to_owned());
                } else {
                    ensure!(
                        value.kind == TokenKind::Atom,
                        "SD number expected at {}",
                        value.line
                    );
                    if end == "[/int]" {
                        document.integers.insert(name, integer_value(&value.value)?);
                    } else {
                        let number = value.value.parse::<f32>()?;
                        ensure!(number.is_finite(), "non-finite SD value");
                        document.floats.insert(name, number);
                    }
                }
            }
        }
        Ok(document)
    }
    /// 9292F0 的整数查询。布局缺项时停止构建，不用臆测的坐标。
    pub fn int(&self, key: &str) -> Result<i32> {
        self.integers
            .get(key)
            .copied()
            .with_context(|| format!("SD integer missing: {key}"))
    }
    /// 读取原脚本中成对的横纵坐标。
    pub fn pair(&self, key: &str) -> Result<[i32; 2]> {
        Ok([
            self.int(&format!("{key} x"))?,
            self.int(&format!("{key} y"))?,
        ])
    }
}

#[cfg(test)]
#[path = "sd_test.rs"]
mod tests;
