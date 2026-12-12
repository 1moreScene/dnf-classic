//! 原始 InvalidName.etc 和 SlangName.etc 的命名限制，客户端与服务端共用。
use crate::{appearance::tokens, script::TokenKind};
use anyhow::{Context, Result, bail, ensure};
use std::collections::BTreeMap;

pub struct NameRules {
    single: Vec<u16>,
    double: Vec<u16>,
    single_ranges: Vec<[u16; 2]>,
    double_ranges: Vec<[u16; 2]>,
    skip_single: Vec<u16>,
    skip_double: Vec<u16>,
    slang: Vec<String>,
}

/// 完整读取这些脚本的具名闭合列表；未知、重复和未闭合标签均明确失败。
fn blocks(raw: &[u8], allowed: &[&str]) -> Result<BTreeMap<String, Vec<(TokenKind, String)>>> {
    let values = tokens(raw)?;
    let mut at = 0;
    let mut result = BTreeMap::new();
    while at < values.len() {
        let tag = &values[at];
        ensure!(
            tag.kind == TokenKind::Tag && allowed.contains(&tag.value.as_str()),
            "unknown naming rule tag {}",
            tag.value
        );
        let closing = format!("[/{}", &tag.value[1..]);
        at += 1;
        let mut body = Vec::new();
        while at < values.len() && values[at].kind != TokenKind::Tag {
            body.push((values[at].kind, values[at].value.clone()));
            at += 1;
        }
        ensure!(
            values.get(at).is_some_and(|v| v.value == closing),
            "unclosed naming rule block"
        );
        at += 1;
        ensure!(
            result.insert(tag.value.clone(), body).is_none(),
            "duplicate naming rule block"
        );
    }
    Ok(result)
}

/// 读取整数限制列表并保留原始无符号码值。
fn numbers(blocks: &BTreeMap<String, Vec<(TokenKind, String)>>, tag: &str) -> Result<Vec<u16>> {
    blocks
        .get(tag)
        .context("naming rule block missing")?
        .iter()
        .map(|(kind, value)| {
            ensure!(*kind == TokenKind::Atom, "invalid naming rule number");
            Ok(value.parse()?)
        })
        .collect()
}

/// 验证闭合区间成对出现且起点不大于终点。
fn ranges(values: Vec<u16>) -> Result<Vec<[u16; 2]>> {
    ensure!(
        values.len().is_multiple_of(2),
        "odd naming rule range length"
    );
    values
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            ensure!(pair[0] <= pair[1], "reversed naming rule range");
            Ok([pair[0], pair[1]])
        })
        .collect()
}

impl NameRules {
    /// 解释固定 PVF 中命名限制的全部列表标签，不写入脚本镜像。
    pub fn parse(invalid: &[u8], slang: &[u8]) -> Result<Self> {
        let invalid = blocks(
            invalid,
            &[
                "[one byte range]",
                "[one byte]",
                "[two byte range]",
                "[two byte]",
            ],
        )?;
        let slang = blocks(
            slang,
            &["[SLANG]", "[one byte skip char]", "[two byte skip char]"],
        )?;
        let words = slang
            .get("[SLANG]")
            .context("SLANG list missing")?
            .iter()
            .map(|(kind, value)| {
                ensure!(*kind == TokenKind::Quoted, "invalid slang string");
                Ok(value[1..value.len() - 1].to_owned())
            })
            .collect::<Result<Vec<_>>>()?;
        let this = Self {
            single: numbers(&invalid, "[one byte]")?,
            double: numbers(&invalid, "[two byte]")?,
            single_ranges: ranges(numbers(&invalid, "[one byte range]")?)?,
            double_ranges: ranges(numbers(&invalid, "[two byte range]")?)?,
            skip_single: numbers(&slang, "[one byte skip char]")?,
            skip_double: numbers(&slang, "[two byte skip char]")?,
            slang: words,
        };
        ensure!(
            this.single
                .iter()
                .chain(&this.skip_single)
                .all(|value| *value <= 255)
                && this
                    .single_ranges
                    .iter()
                    .flatten()
                    .all(|value| *value <= 255),
            "one byte rule exceeds byte range"
        );
        Ok(this)
    }

    /// 按中文客户端实际 GBK 字节分类校验禁用字符，再对原名和移除跳过字符的名字执行词条匹配。
    pub fn check(&self, name: &str) -> Result<()> {
        ensure!(!name.is_empty(), "角色名不能为空");
        let mut filtered = String::new();
        for ch in name.chars() {
            let text = ch.to_string();
            let (bytes, _, failed) = encoding_rs::GBK.encode(&text);
            ensure!(!failed, "角色名包含无法使用的字符");
            let (code, blocked, intervals, skip) = match bytes.as_ref() {
                [a] => (
                    u16::from(*a),
                    &self.single,
                    &self.single_ranges,
                    &self.skip_single,
                ),
                [a, b] => (
                    (u16::from(*a) << 8) | u16::from(*b),
                    &self.double,
                    &self.double_ranges,
                    &self.skip_double,
                ),
                _ => bail!("角色名包含无法使用的字符"),
            };
            ensure!(
                !blocked.contains(&code)
                    && !intervals
                        .iter()
                        .any(|[first, last]| (*first..=*last).contains(&code)),
                "角色名包含无法使用的字符"
            );
            if !skip.contains(&code) {
                filtered.push(ch);
            }
        }
        ensure!(
            !self
                .slang
                .iter()
                .any(|word| name.contains(word) || filtered.contains(word)),
            "该角色名无法使用"
        );
        Ok(())
    }
}
