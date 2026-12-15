//! ATK 声明解析，对应固定版本 EXE 0x8A19D0；声明顺序和重复标签均保留。
use crate::{reader::Reader, script::TokenKind};
use anyhow::{Result, bail, ensure};
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum AttackValue {
    Integer(i32),
    Float(f32),
    Text(String),
    Weakness([f32; 2]),
    ActiveStatus(ActiveStatus),
    HitInfo(HitInfo),
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ActiveStatus {
    pub status: String,
    pub probability: f32,
    pub level: i32,
    /// weakness 不读持续时间；其它类型先读取这一项，再读取类型专有参数。
    pub duration: Option<i32>,
    pub parameters: Vec<i32>,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HitInfo {
    pub attack: String,
    pub blood: String,
    pub integer: i32,
    pub scale: f32,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AttackDeclaration {
    pub tag: String,
    pub line: usize,
    pub value: AttackValue,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AttackDocument {
    pub declarations: Vec<AttackDeclaration>,
}
impl AttackDocument {
    /// 完整读取原 ATK 主解析器的全部标签；未知根标签明确失败，不按现代版本猜测语义。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let mut r = Reader::new(raw)?;
        let mut declarations = Vec::new();
        while r.more() {
            let line = r.peek().expect("more checked").line;
            let original_tag = r.exact_tag()?;
            let tag = original_tag.to_ascii_lowercase();
            let original_spelling = match tag.as_str() {
                "[hp drain]" => "[HP drain]",
                "[mp drain]" => "[MP drain]",
                _ => tag.as_str(),
            };
            ensure!(
                original_tag == original_spelling,
                "line {line}: ATK tag has unrecognized spelling {original_tag}"
            );
            let value = match tag.as_str() {
                "[absolute damage]"
                | "[damage bonus]"
                | "[weapon damage apply]"
                | "[attack myself]"
                | "[attack friend]"
                | "[attack enemy]"
                | "[push aside]"
                | "[lift up]"
                | "[stuck prob increase]"
                | "[knuck back]"
                | "[bounce]"
                | "[ignore defense]"
                | "[hp drain]"
                | "[mp drain]"
                | "[ignore super armor]"
                | "[ignore weight]"
                | "[is hit number increasing]" => AttackValue::Integer(r.integer()?),
                "[damage]"
                | "[critical hit]"
                | "[stuck]"
                | "[human damage rate]"
                | "[fort damage rate]"
                | "[monster damage rate]"
                | "[human active status rate]" => AttackValue::Float(r.float()?),
                "[attack type]"
                | "[elemental property]"
                | "[damage reaction]"
                | "[attack direction]"
                | "[hit direction]"
                | "[hit wav]" => AttackValue::Text(r.string()?),
                "[weakness]" => AttackValue::Weakness([r.float()?, r.float()?]),
                "[hit info]" => AttackValue::HitInfo(HitInfo {
                    attack: r.string()?,
                    blood: r.string()?,
                    integer: r.integer()?,
                    scale: r.float()?,
                }),
                "[active status]" => {
                    let status = r.string()?;
                    // SpecialForce 的两份 ATK 以单独的 [none] 结束，不补写脚本没有的数值。
                    if status == "[none]" && r.peek().is_none_or(|v| v.kind == TokenKind::Tag) {
                        declarations.push(AttackDeclaration {
                            tag,
                            line,
                            value: AttackValue::Text(status),
                        });
                        continue;
                    }
                    let probability = r.float()?;
                    let level = r.integer()?;
                    let duration = if status == "[weakness]" {
                        None
                    } else {
                        Some(r.integer()?)
                    };
                    let count = match status.as_str() {
                        "[blind]" | "[slow]" | "[haste]" => 2,
                        "[stone]" | "[confuse]" | "[weakness]" | "[armor break]"
                        | "[weapon break]" | "[poison]" | "[lightning]" | "[bleeding]" => 1,
                        "[burn]" | "[bless]" | "[curse]" => 4,
                        _ => 0,
                    };
                    let mut parameters = Vec::with_capacity(count);
                    for _ in 0..count {
                        parameters.push(r.integer()?);
                    }
                    AttackValue::ActiveStatus(ActiveStatus {
                        status,
                        probability,
                        level,
                        duration,
                        parameters,
                    })
                }
                _ => bail!("line {line}: unsupported ATK tag {tag}"),
            };
            ensure!(
                !r.peek().is_some_and(|v| v.kind != TokenKind::Tag),
                "line {line}: extra ATK arguments for {tag}"
            );
            declarations.push(AttackDeclaration { tag, line, value });
        }
        Ok(Self { declarations })
    }
    /// 按原逐声明赋值顺序查找最后一个同名标签；异常状态须按顺序消费，不能借此合并。
    pub fn last(&self, tag: &str) -> Option<&AttackValue> {
        self.declarations
            .iter()
            .rev()
            .find(|v| v.tag == tag)
            .map(|v| &v.value)
    }
}
