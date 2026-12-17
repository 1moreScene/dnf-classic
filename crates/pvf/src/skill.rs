//! 固定版本 SKL 解析，入口 0x91D720；模式选择 0x91D200，模式名称表由 0xCFAC30 构造。
use crate::{character::TextValue, reader::Reader, script::TokenKind};
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use std::collections::BTreeMap;
mod modification;
pub use modification::{SkillDataSource, SkillModification};

/// 原 0x91D460 读取 RDARKeyIndex.dat：编号可跟多个括号名称，同名项以后一次赋值为准。
pub fn command_key_indexes(raw: &[u8]) -> Result<BTreeMap<String, i32>> {
    let mut r = Reader::new(raw)?;
    let mut current = 0;
    let mut indexes = BTreeMap::new();
    while r.more() {
        let token = r.take(TokenKind::Atom)?;
        if let Some(name) = token.strip_prefix('(').and_then(|v| v.strip_suffix(')')) {
            ensure!(!name.is_empty(), "empty command key name");
            indexes.insert(name.to_owned(), current);
        } else {
            current = crate::script::integer_value(token)?;
        }
    }
    Ok(indexes)
}

/// 模式编号与原十二项表逐项对应；同名段可被多个模式使用，最后一项没有段名。
pub const MODE_TAGS: [&str; 12] = [
    "[dungeon]",
    "[dungeon]",
    "[dungeon]",
    "[dungeon]",
    "[pvp]",
    "[dungeon]",
    "[warroom]",
    "[warroom]",
    "[dungeon]",
    "[pvp]",
    "[death tower]",
    "",
];

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SkillProperty {
    pub level_range: [i32; 2],
    pub text: TextValue,
    pub arguments: Vec<PropertyArgument>,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PropertyArgument {
    pub source: i32,
    pub index: i32,
    pub scale: f32,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SkillIcon {
    pub normal: TextValue,
    pub normal_frame: i32,
    pub disabled: TextValue,
    pub disabled_frame: i32,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum SkillValue {
    Integers(Vec<i32>),
    Floats(Vec<f32>),
    Text(TextValue),
    Texts(Vec<TextValue>),
    Property(SkillProperty),
    LevelInfo {
        width: usize,
        rows: Vec<Vec<i32>>,
    },
    Icon(SkillIcon),
    /// 保留原指令词法序列；按键顺序、并按与间隔由公共指令解析器消费。
    Command(Vec<String>),
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SkillDeclaration {
    pub tag: String,
    pub line: usize,
    /// None 表示模式段外的公共声明；空模式段也在文档中单独保存。
    pub mode: Option<String>,
    pub value: SkillValue,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SkillDocument {
    pub declarations: Vec<SkillDeclaration>,
    pub sections: Vec<String>,
    /// 能保留原参数和后续标签的源文件差异，区别于无法继续读取的错误。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

/// 读取连续整数，保留下一标签供调用者判定列表或模式边界。
fn integers_until_tag(r: &mut Reader) -> Result<Vec<i32>> {
    let mut values = Vec::new();
    while r.peek().is_some_and(|v| v.kind != TokenKind::Tag) {
        values.push(r.integer()?);
    }
    Ok(values)
}
impl SkillDocument {
    /// 物品的技能引用只取名称，未装载的技能无需构造等级表或识别战斗段。
    pub fn name(raw: &[u8]) -> Result<Option<TextValue>> {
        let mut r = Reader::new(raw)?;
        let Some(at) = r
            .values
            .iter()
            .position(|t| t.kind == TokenKind::Tag && t.value == "[name]")
        else {
            return Ok(None);
        };
        r.at = at + 1;
        Ok(Some(r.text()?))
    }

    /// 解释当前 EXE 的全部 SKL 主标签，保留重复声明及各模式，畸形原文明确诊断。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let mut r = Reader::new(raw)?;
        let mut declarations = Vec::new();
        let mut sections = Vec::new();
        let mut warnings = Vec::new();
        let mut mode: Option<String> = None;
        while r.more() {
            let line = r.peek().expect("more checked").line;
            // 403FD0 / 4048D0 按原拼写比较，内部沿用小写名称。
            let original = r.exact_tag()?;
            let tag = original.to_ascii_lowercase();
            let expected = match tag.as_str() {
                "[consume mp]" => "[consume MP]",
                "[maintain mp]" => "[maintain MP]",
                _ => tag.as_str(),
            };
            ensure!(
                original == expected,
                "line {line}: invalid SKL spelling {original}"
            );
            if MODE_TAGS.contains(&tag.as_str()) {
                ensure!(mode.is_none(), "line {line}: nested SKL mode section");
                mode = Some(tag.clone());
                sections.push(tag);
                continue;
            }
            if tag.starts_with("[/") {
                let open = mode.take().context("unexpected SKL closing mode")?;
                ensure!(tag == format!("[/{}", &open[1..]), "mismatched SKL mode");
                continue;
            }
            let value = match tag.as_str() {
                "[name]"
                | "[name2]"
                | "[explain]"
                | "[basic explain]"
                | "[command key explain]"
                | "[type]"
                | "[weapon effect type]" => SkillValue::Text(r.text()?),
                "[maximum level]"
                | "[required level]"
                | "[required level range]"
                | "[required guild level]"
                | "[required guild level range]"
                | "[skill class]"
                | "[durability decrease rate]"
                | "[auto limit count reduce]"
                | "[league ban]"
                | "[auto cooltime apply]"
                | "[seal enable]"
                | "[is linked blast]"
                | "[linked blast add point]"
                | "[linked blast dec point]" => SkillValue::Integers(vec![r.integer()?]),
                "[steel learning skill]" => SkillValue::Integers(r.integers::<4>()?.to_vec()),
                "[growtype fitness]" | "[growtype maximum level]" | "[start cool time]" => {
                    // 旧样例分别只有四项和一项。仅保留原声明，安装时仍要求当前版本的完整宽度。
                    let width = if tag == "[start cool time]" { 2 } else { 5 };
                    let values = integers_until_tag(&mut r)?;
                    if values.len() + 1 == width {
                        warnings.push(format!(
                            "line {line}: {tag} has {} values, expected {width}",
                            values.len()
                        ));
                    } else {
                        ensure!(values.len() == width, "line {line}: invalid {tag} width");
                    }
                    SkillValue::Integers(values)
                }
                "[second growtype fitness]" | "[second growtype maximum level]" => {
                    SkillValue::Integers(r.integers::<10>()?.to_vec())
                }
                "[casting time]"
                | "[cool time]"
                | "[shake screen]"
                | "[skill command advantage]" => SkillValue::Integers(r.integers::<2>()?.to_vec()),
                "[consume mp]" | "[maintain mp]" => {
                    SkillValue::Floats(vec![r.float()?, r.float()?])
                }
                "[purchase cost]"
                | "[skill fitness growtype]"
                | "[skill fitness second growtype]"
                | "[limit count]"
                | "[skill under cooltime effect]"
                | "[static data]"
                | "[purchase gsp]"
                | "[purchase gold]"
                | "[pre required skill]"
                | "[consume item]" => {
                    let values = integers_until_tag(&mut r)?;
                    ensure!(
                        r.exact_tag()? == format!("[/{}", &tag[1..]),
                        "line {line}: missing closing tag for {tag}"
                    );
                    let width = match tag.as_str() {
                        "[pre required skill]" => 2,
                        "[consume item]" => 3,
                        _ => 1,
                    };
                    ensure!(
                        values.len().is_multiple_of(width),
                        "line {line}: incomplete {tag} row"
                    );
                    SkillValue::Integers(values)
                }
                "[icon]" => SkillValue::Icon(SkillIcon {
                    normal: r.text()?,
                    normal_frame: r.integer()?,
                    disabled: r.text()?,
                    disabled_frame: r.integer()?,
                }),
                "[level info]" => {
                    let width =
                        usize::try_from(r.integer()?).context("negative SKL level row width")?;
                    let values = integers_until_tag(&mut r)?;
                    // 91E81B / 91E87B 遇到非数值时结束。完整行后若已经到本模式末尾，
                    // 交回外层关闭该模式，避免吞掉下一段；其余错配仍报错。
                    if mode.as_ref().is_some_and(|open| {
                        r.peek()
                            .is_some_and(|t| t.value == format!("[/{}", &open[1..]))
                    }) {
                        warnings.push(format!(
                            "line {line}: missing closing tag for {tag} before mode end"
                        ));
                    } else {
                        ensure!(
                            r.exact_tag()? == "[/level info]",
                            "line {line}: missing closing tag for {tag}"
                        );
                    }
                    ensure!(
                        if width == 0 {
                            values.is_empty()
                        } else {
                            values.len().is_multiple_of(width)
                        },
                        "line {line}: incomplete SKL level row"
                    );
                    SkillValue::LevelInfo {
                        width,
                        rows: if width == 0 {
                            Vec::new()
                        } else {
                            values.chunks_exact(width).map(<[i32]>::to_vec).collect()
                        },
                    }
                }
                "[basic property]" | "[level property]" => {
                    let level_range = r.integers::<2>()?;
                    let text = r.text()?;
                    let mut arguments = Vec::new();
                    while r.peek().is_some_and(|v| v.kind != TokenKind::Tag) {
                        arguments.push(PropertyArgument {
                            source: r.integer()?,
                            index: r.integer()?,
                            scale: r.float()?,
                        });
                    }
                    ensure!(
                        r.exact_tag()? == format!("[/{}", &tag[1..]),
                        "missing SKL property closing tag"
                    );
                    SkillValue::Property(SkillProperty {
                        level_range,
                        text,
                        arguments,
                    })
                }
                "[skill preloading image]" => {
                    let mut texts = Vec::new();
                    while r.peek().is_some_and(|v| v.kind != TokenKind::Tag) {
                        texts.push(r.text()?);
                    }
                    ensure!(
                        r.exact_tag()? == "[/skill preloading image]",
                        "missing SKL image closing tag"
                    );
                    SkillValue::Texts(texts)
                }
                "[command]" => {
                    let mut command = Vec::new();
                    while let Some(token) = r.peek().filter(|v| v.kind != TokenKind::Tag) {
                        command.push(token.value.clone());
                        r.at += 1;
                    }
                    ensure!(
                        r.exact_tag()? == "[/command]",
                        "missing SKL command closing tag"
                    );
                    SkillValue::Command(command)
                }
                _ => bail!("line {line}: unsupported SKL tag {tag}"),
            };
            ensure!(
                !r.peek().is_some_and(|v| v.kind != TokenKind::Tag),
                "line {line}: extra SKL arguments for {tag}"
            );
            declarations.push(SkillDeclaration {
                tag,
                line,
                mode: mode.clone(),
                value,
            });
        }
        ensure!(mode.is_none(), "unclosed SKL mode section");
        Ok(Self {
            declarations,
            sections,
            warnings,
        })
    }
    /// 按原 0x91D200 的输入顺序筛选公共、地下城回退和当前模式声明；空模式不会清掉回退数据。
    pub fn declarations_for_mode(
        &self,
        mode: usize,
    ) -> Result<impl Iterator<Item = &SkillDeclaration>> {
        let selected = MODE_TAGS
            .get(mode)
            .context("SKL mode outside native table")?;
        Ok(self.declarations.iter().filter(move |v| {
            v.mode
                .as_deref()
                .is_none_or(|m| m == "[dungeon]" || m == *selected)
        }))
    }
}
