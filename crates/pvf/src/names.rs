//! 原始 InvalidName.etc、SlangName.etc 的命名限制，以及独立的 SlangList.etc 过滤表。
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

/// 44DDDF、B3C400 的词和替换文本逐对登记，保留脚本次序。
#[derive(Clone, Debug)]
pub struct SlangList {
    pub entries: Vec<[String; 2]>,
}

/// A22B60 先检查完整名称，再执行 A22BF6 的词表过滤。两种失败使用不同的界面词条。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreatureNameError {
    Reserved,
    Slang,
}

#[derive(Clone, Debug)]
pub struct CreatureNameRules {
    pub prohibited: std::collections::BTreeSet<String>,
    pub slang: SlangList,
}

impl CreatureNameRules {
    /// 44C919、44DDDF 分别载入保留名称和替换表，原版中文 4 号词条由调用方提供。
    pub fn load(archive: &crate::Archive, table: &BTreeMap<String, String>) -> Result<Self> {
        let parameters =
            crate::parameter::EtcParameterDocument::parse(&archive.read("etc/etcparameter.etc")?)?;
        Ok(Self {
            prohibited: parameters.prohibited_names(table)?,
            slang: SlangList::parse(&archive.read("etc/slanglist.etc")?)?,
        })
    }

    /// A22B69..A22C20 校验空名、完整保留名和过滤词。编码和包长由协议入口检查。
    pub fn rejection(&self, name: &str) -> Option<CreatureNameError> {
        if name.is_empty() || self.prohibited.contains(name) {
            Some(CreatureNameError::Reserved)
        } else if self.slang.contains(name) {
            Some(CreatureNameError::Slang)
        } else {
            None
        }
    }

    /// 频道复用同一套判定，无须获取界面提示类别。
    pub fn accepts(&self, name: &str) -> bool {
        self.rejection(name).is_none()
    }
}

impl SlangList {
    /// 8B5000 读取独立的 Etc/SlangList.etc。SlangName.etc 虽有同名区段，但每行只有一个词。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let rows = blocks(raw, &["[SLANG]"])?;
        let words = rows.get("[SLANG]").context("missing [SLANG]")?;
        let (pairs, rest) = words.as_chunks::<2>();
        ensure!(rest.is_empty(), "incomplete [SLANG] replacement");
        let mut entries = Vec::with_capacity(pairs.len());
        for [word, replacement] in pairs {
            ensure!(
                word.0 == TokenKind::Quoted && replacement.0 == TokenKind::Quoted,
                "invalid [SLANG] replacement"
            );
            let key = &word.1[1..word.1.len() - 1];
            ensure!(!key.is_empty(), "empty [SLANG] word");
            entries.push([
                key.to_owned(),
                replacement.1[1..replacement.1.len() - 1].to_owned(),
            ]);
        }
        Ok(Self { entries })
    }

    /// B3BC40 → B3B680 忽略三种空白，B3B740 按原大小写查找子串。A22BF6 只取命中标记。
    pub fn contains(&self, text: &str) -> bool {
        let text = text.replace([' ', '\t', '\n'], "");
        self.entries.iter().any(|[word, _]| text.contains(word))
    }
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
