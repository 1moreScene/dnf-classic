//! ATK 声明解析，对应固定版本 EXE 0x8A19D0；声明顺序和重复标签均保留。
use crate::{reader::Reader, script::TokenKind};
use anyhow::{Result, bail, ensure};
use serde::Serialize;

/// 原 899A30：ATK 与 EQU 共用元素名表，未识别的字符串返回无属性编号四。
pub fn elemental_property(value: &str) -> i32 {
    [
        "[fire element]",
        "[water element]",
        "[dark element]",
        "[light element]",
    ]
    .iter()
    .position(|text| *text == value)
    .map_or(4, |index| index as i32)
}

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
        Self::read(raw, true)
    }
    /// 8A2C1C 按下一个根标签继续扫描。仅播放使用原始参数读取器的失败返回值。
    pub fn parse_for_playback(raw: &[u8]) -> Result<Self> {
        Self::read(raw, false)
    }
    /// 原标签比较仍区分大小写。未识别的标签不会进入安装器。
    fn read(raw: &[u8], strict: bool) -> Result<Self> {
        let mut r = AttackReader {
            input: Reader::new(raw)?,
            strict,
            text: String::new(),
        };
        let mut declarations = Vec::new();
        let mut hit_wav = String::new();
        while r.input.more() {
            if !strict && r.input.peek().is_some_and(|v| v.kind != TokenKind::Tag) {
                // 89AE06 清除成功标志，找到下一标签也不恢复，8A2C2C 因此结束安装。
                break;
            }
            let line = r.input.peek().expect("more checked").line;
            let original_tag = r.input.exact_tag()?;
            let tag = original_tag.to_ascii_lowercase();
            let original_spelling = match tag.as_str() {
                "[hp drain]" => "[HP drain]",
                "[mp drain]" => "[MP drain]",
                _ => tag.as_str(),
            };
            if !strict && original_tag != original_spelling {
                continue;
            }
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
                | "[hit direction]" => AttackValue::Text(r.string()?),
                "[hit wav]" => {
                    // 8A2879 直接传入攻击资料 +158，不与枚举共用临时字符串。
                    if let Some(value) = r.read_string()? {
                        hit_wav = value;
                    }
                    AttackValue::Text(hit_wav.clone())
                }
                "[weakness]" => AttackValue::Weakness([r.float()?, r.float()?]),
                "[hit info]" => {
                    let attack = r.string()?;
                    let blood = r.string()?;
                    AttackValue::HitInfo(HitInfo {
                        attack,
                        blood,
                        integer: r.integer()?,
                        scale: r.float()?,
                    })
                }
                "[active status]" => {
                    let status = r.string()?;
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
                _ if !strict => continue,
                _ => bail!("line {line}: unsupported ATK tag {tag}"),
            };
            ensure!(
                !strict || !r.input.peek().is_some_and(|v| v.kind != TokenKind::Tag),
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

/// 只在 ATK 的无成功标志读取处使用，避免改变其它脚本的严格读取器。
struct AttackReader {
    input: Reader,
    strict: bool,
    text: String,
}

impl AttackReader {
    /// 89ACE0 取走一个词元，类型不匹配或到达文件末尾时不写目的字符串。
    fn read_string(&mut self) -> Result<Option<String>> {
        if self.strict
            || self
                .input
                .peek()
                .is_some_and(|t| t.kind == TokenKind::Quoted)
        {
            return self.input.string().map(Some);
        }
        self.input.at += usize::from(self.input.more());
        Ok(None)
    }
    /// 8A1A32 初始化的临时字符串由所有文本枚举及 hit info 两项共用。
    fn string(&mut self) -> Result<String> {
        if let Some(value) = self.read_string()? {
            self.text = value;
        }
        Ok(self.text.clone())
    }
    /// 9301A0 已取走不匹配的单元，下一次扫描不能再次把它作为根标签。
    fn missing_number(&mut self) -> bool {
        if self.strict || self.input.peek().is_some_and(|t| t.kind == TokenKind::Atom) {
            return false;
        }
        self.input.at += usize::from(self.input.more());
        true
    }
    /// 899580 从零初始化 ESI，合法的数值仍须通过范围检查。
    fn integer(&mut self) -> Result<i32> {
        if self.missing_number() {
            Ok(0)
        } else {
            self.input.integer()
        }
    }
    /// 899623、89969F 在非数字或文件尾返回初始化的浮点零。
    fn float(&mut self) -> Result<f32> {
        if self.missing_number() {
            Ok(0.)
        } else {
            self.input.float()
        }
    }
}
