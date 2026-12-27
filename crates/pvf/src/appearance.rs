//! 角色外观相关脚本：通用编号清单、完整 LAY 动作声明及装备外观字段。
use crate::script::{Content, Token, TokenKind, decode_content, lex};
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use std::collections::BTreeMap;

/// 只解释来源 ANI 使用的十进制变化占位符，按顺序代入 variation 的两个参数。
pub fn image_path(path: &str, variation: [u32; 2]) -> Result<String> {
    let mut rest = path;
    let mut result = String::new();
    let mut at = 0;
    while let Some(index) = rest.find('%') {
        result.push_str(&rest[..index]);
        rest = &rest[index..];
        ensure!(at < 2, "too many IMG path parameters");
        let (length, width) = if rest.starts_with("%04d") {
            (4, 4)
        } else if rest.starts_with("%02d") {
            (4, 2)
        } else if rest.starts_with("%d") {
            (2, 0)
        } else {
            anyhow::bail!("unsupported IMG path format")
        };
        result.push_str(&format!("{:0width$}", variation[at]));
        at += 1;
        rest = &rest[length..];
    }
    result.push_str(rest);
    Ok(result)
}

/// 去除已验证反引号字符串的两端分隔符，保留正文路径拼写。
fn quoted(token: &Token) -> Result<&str> {
    ensure!(
        token.kind == TokenKind::Quoted
            && token.value.starts_with('`')
            && token.value.ends_with('`'),
        "expected quoted string"
    );
    Ok(&token.value[1..token.value.len() - 1])
}

/// 将原始文本脚本解码为完整词法序列，不忽略词法错误。
pub fn tokens(raw: &[u8]) -> Result<Vec<Token>> {
    let Content::Text { text, .. } = decode_content(raw) else {
        bail!("appearance script is not text");
    };
    let result = lex(&text);
    ensure!(
        result.diagnostics.is_empty(),
        "appearance script lexical errors"
    );
    Ok(result.tokens)
}

/// 解析数字与反引号路径交替的完整编号清单。
pub fn numbered_paths(raw: &[u8]) -> Result<BTreeMap<u32, String>> {
    let values = tokens(raw)?;
    ensure!(
        values.len().is_multiple_of(2),
        "incomplete numbered path pair"
    );
    let mut result = BTreeMap::new();
    for pair in values.as_chunks::<2>().0 {
        ensure!(
            pair[0].kind == TokenKind::Atom && pair[1].kind == TokenKind::Quoted,
            "invalid numbered path pair"
        );
        let id = pair[0].value.parse()?;
        ensure!(
            result
                .insert(
                    id,
                    quoted(&pair[1])?.replace('\\', "/").to_ascii_lowercase()
                )
                .is_none(),
            "duplicate numbered path"
        );
    }
    Ok(result)
}

#[derive(Clone, Debug, Serialize)]
pub struct LayerDocument {
    pub layer: i32,
    pub motions: BTreeMap<String, Vec<String>>,
}
impl LayerDocument {
    /// 完整解释当前来源六份 LAY 的全部单动作和动作列表标签，未知标签明确失败。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        Self::from_tokens(&tokens(raw)?, false)
    }
    /// 独立 LAY 和内嵌于 EQU 的动作声明共用标签及列表规则。
    pub(crate) fn from_tokens(values: &[Token], inline: bool) -> Result<Self> {
        let mut at = 0;
        let mut layer = None;
        let mut motions = BTreeMap::new();
        while at < values.len() {
            let tag = &values[at];
            ensure!(tag.kind == TokenKind::Tag, "expected LAY tag");
            at += 1;
            let name = tag.value.to_ascii_lowercase();
            if name == "[layer]" {
                ensure!(layer.is_none(), "duplicate LAYER");
                layer = Some(values.get(at).context("missing layer")?.value.parse()?);
                at += 1;
                continue;
            }
            let list = matches!(name.as_str(), "[attack motion]" | "[etc motion]");
            ensure!(
                list || matches!(
                    name.as_str(),
                    "[waiting motion]"
                        | "[move motion]"
                        | "[sit motion]"
                        | "[damage motion 1]"
                        | "[damage motion 2]"
                        | "[down motion]"
                        | "[overturn motion]"
                        | "[jump motion]"
                        | "[jumpattack motion]"
                        | "[rest motion]"
                        | "[throw motion 1-1]"
                        | "[throw motion 1-2]"
                        | "[throw motion 2-1]"
                        | "[throw motion 2-2]"
                        | "[throw motion 3-1]"
                        | "[throw motion 3-2]"
                        | "[throw motion 4-1]"
                        | "[throw motion 4-2]"
                        | "[dash motion]"
                        | "[dashattack motion]"
                        | "[getitem motion]"
                        | "[buff motion]"
                        | "[back motion]"
                ),
                "unknown LAY tag {}",
                tag.value
            );
            let mut paths = Vec::new();
            while let Some(token) = values.get(at).filter(|v| v.kind == TokenKind::Quoted) {
                paths.push(quoted(token)?.into());
                at += 1;
                if !list {
                    break;
                }
            }
            ensure!(
                !paths.is_empty() || (inline && name == "[etc motion]"),
                "empty motion declaration"
            );
            if list {
                let closing = format!("[/{}", &name[1..]);
                ensure!(
                    values
                        .get(at)
                        .is_some_and(|v| v.value.to_ascii_lowercase() == closing),
                    "missing motion closing tag"
                );
                at += 1;
            }
            ensure!(
                motions.insert(name, paths).is_none(),
                "duplicate motion declaration"
            );
        }
        Ok(Self {
            layer: layer.context("missing LAYER")?,
            motions,
        })
    }
    /// 将当前装备的层名称代入动作路径格式，不执行任意格式字符串。
    pub fn motion(&self, tag: &str, folder: &str) -> Result<String> {
        self.motion_at(tag, folder, None)
    }
    /// 列表动作按角色实际段号选择同下标装备层；单动作不接受段号，不把普攻固定到第一段。
    pub fn motion_at(&self, tag: &str, folder: &str, index: Option<usize>) -> Result<String> {
        let list = matches!(tag, "[attack motion]" | "[etc motion]");
        ensure!(
            list == index.is_some(),
            "LAY motion list requires an index; single motion forbids an index"
        );
        let paths = self.motions.get(tag).context("motion missing in LAY")?;
        let path = paths
            .get(index.unwrap_or(0))
            .context("LAY motion index outside declaration")?;
        ensure!(
            path.matches("%s").count() == 1
                && !folder.contains(['%', '\\'])
                && !folder.starts_with('/'),
            "invalid LAY path substitution"
        );
        Ok(path.replace("%s", folder).to_ascii_lowercase())
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct EquipmentLayer {
    pub priority: i32,
    pub folder: String,
    pub include: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct StringReference {
    pub table: u32,
    pub key: String,
}

/// 完整读取 JobExplanation.etc 的重复 job info 区块，保留实际字符串表编号与键名。
pub fn job_descriptions(raw: &[u8]) -> Result<BTreeMap<u32, StringReference>> {
    let values = tokens(raw)?;
    let mut at = 0;
    let mut result = BTreeMap::new();
    while at < values.len() {
        ensure!(
            values[at].kind == TokenKind::Tag && values[at].value == "[job info]",
            "expected job info"
        );
        let job = values
            .get(at + 1)
            .context("job number missing")?
            .value
            .parse()?;
        let reference = &values
            .get(at + 2)
            .context("job text reference missing")?
            .value;
        let reference = reference
            .strip_prefix('<')
            .and_then(|r| r.strip_suffix('>'))
            .context("invalid text reference")?;
        let (table, key) = reference
            .split_once("::")
            .context("invalid text reference fields")?;
        ensure!(
            !key.is_empty() && values.get(at + 3).is_some_and(|v| v.value == "[/job info]"),
            "invalid job info closing tag"
        );
        ensure!(
            result
                .insert(
                    job,
                    StringReference {
                        table: table.parse()?,
                        key: key.into()
                    }
                )
                .is_none(),
            "duplicate job description"
        );
        at += 4;
    }
    Ok(result)
}
#[derive(Clone, Debug, Serialize)]
pub struct EquipmentAppearance {
    /// 没有图层的装备可以不声明变化参数，例如 glove_dummy.equ 和 club_dummy.equ。
    pub variation: Option<[u32; 2]>,
    pub layers: Vec<EquipmentLayer>,
}
impl EquipmentAppearance {
    /// 读取装备的外观变化和每个 layer variation；其他装备经济及战斗标签仍由原词法层保留。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        Self::parse_section(raw, None)
    }
    /// 按装备的 animation job 分组选择变化和层，同一件装备允许声明多个职业。
    pub fn for_job(raw: &[u8], job: u8) -> Result<Self> {
        let names = crate::equipment::JOBS;
        Self::parse_section(
            raw,
            Some(
                names
                    .get(usize::from(job))
                    .context("invalid appearance job")?,
            ),
        )
    }
    /// 未分组的外观声明直接读取，分组后仅保留所属职业。
    fn parse_section(raw: &[u8], job: Option<&str>) -> Result<Self> {
        let values = tokens(raw)?;
        let mut active = true;
        let mut variation = None;
        let mut layers = Vec::new();
        let mut at = 0;
        while at < values.len() {
            let token = &values[at];
            if token.kind == TokenKind::Tag && token.value == "[animation job]" {
                let name = quoted(values.get(at + 1).context("animation job missing")?)?;
                active = job.is_none_or(|j| j.eq_ignore_ascii_case(name));
                at += 2;
            } else if !active {
                at += 1;
            } else if token.kind == TokenKind::Tag && token.value == "[variation]" {
                ensure!(variation.is_none(), "duplicate variation");
                variation = Some([
                    values
                        .get(at + 1)
                        .context("variation index missing")?
                        .value
                        .parse()?,
                    values
                        .get(at + 2)
                        .context("variation palette missing")?
                        .value
                        .parse()?,
                ]);
                at += 3;
            } else if token.kind == TokenKind::Tag && token.value == "[layer variation]" {
                let priority = values
                    .get(at + 1)
                    .context("layer priority missing")?
                    .value
                    .parse()?;
                let folder =
                    quoted(values.get(at + 2).context("layer folder missing")?)?.to_owned();
                ensure!(
                    values.get(at + 3).is_some_and(|v| v.value == "<include>"),
                    "layer include missing"
                );
                let include = quoted(values.get(at + 4).context("layer include path missing")?)?
                    .replace('\\', "/")
                    .to_ascii_lowercase();
                layers.push(EquipmentLayer {
                    priority,
                    folder,
                    include,
                });
                at += 5;
            } else {
                at += 1;
            }
        }
        ensure!(layers.is_empty() || variation.is_some(), "equipment variation missing");
        Ok(Self { variation, layers })
    }
}
