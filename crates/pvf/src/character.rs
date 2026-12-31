//! 当前 Citris EXE 的 CHR 声明解析；读取原值，不执行属性成长、技能或战斗结算。
use crate::{
    normalize_path,
    script::{self, Token, TokenKind},
};
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use std::collections::BTreeMap;

/// 当前 EXE 的显式属性分支和 FECD38..FECD7C 异常状态抗性表。
pub const ATTRIBUTE_TAGS: &[&str] = &[
    "[hp max]",
    "[mp max]",
    "[physical attack]",
    "[physical defense]",
    "[magical attack]",
    "[magical defense]",
    "[fire resistance]",
    "[water resistance]",
    "[dark resistance]",
    "[light resistance]",
    "[inventory limit]",
    "[hp regen speed]",
    "[mp regen speed]",
    "[move speed]",
    "[attack speed]",
    "[cast speed]",
    "[hit recovery]",
    "[jump power]",
    "[weight]",
    "[slow resistance]",
    "[freeze resistance]",
    "[poison resistance]",
    "[stun resistance]",
    "[curse resistance]",
    "[blind resistance]",
    "[lightning resistance]",
    "[stone resistance]",
    "[sleep resistance]",
    "[burn resistance]",
    "[weapon break resistance]",
    "[bleeding resistance]",
    "[piercing resistance]",
    "[stuck resistance]",
    "[confuse resistance]",
    "[hold resistance]",
    "[armor break resistance]",
];

/// FECD38 起的 CHR 抗性列中含穿刺与回避，和 FECD90 的异常编号分开索引。
pub const STATUS_RESISTANCE_TAGS: &[&str] = ATTRIBUTE_TAGS.split_at(19).1;

/// 单独存储的公共动作声明；不把 EXE 对象字段偏移编造成动作编号。
pub const SINGLE_MOTION_TAGS: &[&str] = &[
    "[waiting motion]",
    "[move motion]",
    "[sit motion]",
    "[damage motion 1]",
    "[damage motion 2]",
    "[down motion]",
    "[overturn motion]",
    "[jump motion]",
    "[jumpattack motion]",
    "[rest motion]",
    "[throw motion 1-1]",
    "[throw motion 1-2]",
    "[throw motion 2-1]",
    "[throw motion 2-2]",
    "[throw motion 3-1]",
    "[throw motion 3-2]",
    "[throw motion 4-1]",
    "[throw motion 4-2]",
    "[dash motion]",
    "[dashattack motion]",
    "[getitem motion]",
    "[buff motion]",
    "[back motion]",
    "[simple rest motion]",
    "[simple move motion]",
];

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TextValue {
    Literal { text: String },
    Reference { table: u32, key: String },
}

impl TextValue {
    /// 跨脚本复用原反引号文本与 <表号::键> 词元的校验。
    pub(crate) fn from_token(value: &crate::script::Token) -> Result<Self> {
        if value.kind == TokenKind::Quoted {
            return Ok(TextValue::Literal {
                text: value.value[1..value.value.len() - 1].to_owned(),
            });
        }
        Self::reference(&value.value)
    }

    /// 解析已经由脚本词法器识别的字符串表引用，MOB 与 CHR 共用校验。
    pub fn reference(value: &str) -> Result<Self> {
        let reference = value
            .strip_prefix('<')
            .and_then(|v| v.strip_suffix('>'))
            .context("expected script string reference")?;
        let (table, key) = reference
            .split_once("::")
            .context("invalid script string reference")?;
        ensure!(
            !key.is_empty() && !key.contains(['<', '>', ':']),
            "invalid script reference key"
        );
        Ok(TextValue::Reference {
            table: table.parse()?,
            key: key.into(),
        })
    }
    /// 返回声明中的字面文本；字符串表引用须由调用方明确解析，禁止把引用键当成路径。
    pub fn literal(&self) -> Result<&str> {
        match self {
            Self::Literal { text } => Ok(text),
            Self::Reference { table, key } => {
                bail!("unresolved CHR string reference <{table}::{key}>")
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SkillLevel {
    pub skill: i32,
    pub level: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Attributes {
    /// 标签统一为 ASCII 小写；值保持脚本单位，不在解析时乘十或补缺省属性。
    pub values: BTreeMap<String, f64>,
    pub skills: Option<Vec<SkillLevel>>,
    pub awakening_skills: Option<Vec<SkillLevel>>,
    pub categories: Option<Vec<TextValue>>,
    pub module_damage_rate: Option<[f64; 4]>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct GrowType {
    pub attributes: Attributes,
    pub awakening_names: Option<[TextValue; 2]>,
    pub awakenings: BTreeMap<u8, Attributes>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Paths {
    Single { path: TextValue },
    List { paths: Vec<TextValue> },
}

impl Paths {
    /// 单项禁止传索引，列表必须指定从零开始的本表索引；空字符串保留占位但不解析成文件路径。
    pub fn get(&self, index: Option<usize>) -> Result<Option<&str>> {
        let path = match self {
            Self::Single { path } => {
                ensure!(index.is_none(), "single CHR declaration has no index");
                path
            }
            Self::List { paths } => paths
                .get(index.context("CHR list requires an index")?)
                .context("CHR declaration index out of range")?,
        };
        let path = path.literal()?;
        Ok((!path.is_empty()).then_some(path))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WeaponHitInfo {
    pub attack_type: TextValue,
    pub blood: TextValue,
    pub integer_parameter: i32,
    /// 对应武器记录 +20、+28、+30；后两项分别由 4E4200、4E4260 读取，修正物理、魔法技能耐久消耗率。
    pub float_parameters: [f64; 3],
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WeaponSkillInfo {
    /// 依次写入当前武器记录 +38、+40、+48、+50，运行时消费者另行核对。
    pub parameters: [f64; 4],
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Document {
    pub job: TextValue,
    pub growtype_names: [TextValue; 5],
    pub width: [i32; 2],
    /// 907359 将此字段存入职业记录 +BE4，与当前初始值或成长段无关。
    pub jump_speed: Option<i32>,
    pub initial: Option<Attributes>,
    pub growtypes: BTreeMap<u8, GrowType>,
    pub motions: BTreeMap<String, Paths>,
    pub attack_info: BTreeMap<String, Paths>,
    /// 外层顺序对应武器子类型；空列表同样占据一个位置。
    pub weapon_wav: Vec<Vec<TextValue>>,
    pub weapon_hit_info: Option<Vec<WeaponHitInfo>>,
    pub weapon_skill_info: Option<Vec<WeaponSkillInfo>>,
    /// 每个子类型两个连续参数；六对子类型来自 908519 的循环界限。
    pub upgrade_weapon_attack_power_rate: Option<[[f64; 2]; 6]>,
    pub body_image_path: Option<TextValue>,
}

#[derive(Clone, Copy)]
enum Section {
    Initial,
    Grow(u8),
    Awakening(u8, u8),
}

struct Record<'a> {
    tag: String,
    line: usize,
    values: &'a [Token],
}

impl Record<'_> {
    /// 验证固定参数个数，阻止多余参数被后续记录隐式吞掉。
    fn count(&self, expected: usize) -> Result<()> {
        ensure!(
            self.values.len() == expected,
            "expected {expected} parameters, found {}",
            self.values.len()
        );
        Ok(())
    }

    /// 复用原 0x899580 的整数读取转换，拒绝路径、非有限值和超出 i32 的原子。
    fn integer(&self, at: usize) -> Result<i32> {
        let value = self.values.get(at).context("missing integer")?;
        ensure!(value.kind == TokenKind::Atom, "expected integer");
        script::integer_value(&value.value).context("invalid CHR integer")
    }

    /// 读取有限数值，不执行 EXE 内部的定点缩放或运行时修正。
    fn number(&self, at: usize) -> Result<f64> {
        let value = self.values.get(at).context("missing number")?;
        ensure!(value.kind == TokenKind::Atom, "expected number");
        let number: f64 = value.value.parse().context("invalid CHR number")?;
        ensure!(
            number.is_finite() && (number as f32).is_finite(),
            "non-finite CHR number"
        );
        Ok(number)
    }

    /// 读取原字符串或字符串表引用，不在解析器中替换为某种语言的显示文本。
    fn text(&self, at: usize) -> Result<TextValue> {
        let value = self.values.get(at).context("missing text")?;
        TextValue::from_token(value)
    }

    /// 读取不去重的技能编号与等级配对，保留原顺序和零等级。
    fn skills(&self) -> Result<Vec<SkillLevel>> {
        ensure!(
            self.values.len().is_multiple_of(2),
            "incomplete skill/level pair"
        );
        (0..self.values.len())
            .step_by(2)
            .map(|i| {
                Ok(SkillLevel {
                    skill: self.integer(i)?,
                    level: self.integer(i + 1)?,
                })
            })
            .collect()
    }

    /// 读取固定长度的数值数组，不为旧样例缺失的参数补默认值。
    fn numbers<const N: usize>(&self, start: usize) -> Result<[f64; N]> {
        let values = (start..start + N)
            .map(|i| self.number(i))
            .collect::<Result<Vec<_>>>()?;
        values
            .try_into()
            .map_err(|_| anyhow::anyhow!("CHR numeric array size differs"))
    }

    /// 完整读取反引号字符串列表，保留重复项和空字符串。
    fn strings(&self) -> Result<Vec<TextValue>> {
        (0..self.values.len()).map(|i| self.text(i)).collect()
    }
}

/// 读取标签记录及严格配对的列表边界，不把列表结束标签当成独立声明。
fn records(tokens: &[Token]) -> Result<Vec<Record<'_>>> {
    let mut at = 0;
    let mut result = Vec::new();
    while let Some(token) = tokens.get(at) {
        ensure!(
            token.kind == TokenKind::Tag && !token.value.starts_with("[/"),
            "expected CHR opening tag at line {}",
            token.line
        );
        let tag = token.value.to_ascii_lowercase();
        at += 1;
        let start = at;
        while tokens.get(at).is_some_and(|t| t.kind != TokenKind::Tag) {
            at += 1;
        }
        let values = &tokens[start..at];
        if matches!(
            tag.as_str(),
            "[skill]"
                | "[awakening skill]"
                | "[category]"
                | "[attack motion]"
                | "[ghost motion]"
                | "[etc motion]"
                | "[attack info]"
                | "[etc attack info]"
                | "[weapon wav]"
                | "[weapon hit info]"
                | "[weapon skill info]"
                | "[upgrade weapon attack power rate]"
        ) {
            let closing = format!("[/{}", &tag[1..]);
            ensure!(
                tokens
                    .get(at)
                    .is_some_and(|t| t.value.to_ascii_lowercase() == closing),
                "missing {closing} for CHR {tag} at line {}",
                token.line
            );
            at += 1;
        }
        result.push(Record {
            tag,
            line: token.line,
            values,
        });
    }
    Ok(result)
}

/// 对唯一字段报重复错误，缺省与显式空列表通过 Option 区分。
fn set_once<T>(field: &mut Option<T>, value: T) -> Result<()> {
    ensure!(field.is_none(), "duplicate CHR declaration");
    *field = Some(value);
    Ok(())
}

/// 按当前段获取属性目标，禁止把觉醒值覆盖到转职或初始值中。
fn attributes<'a>(
    section: Option<Section>,
    initial: &'a mut Option<Attributes>,
    growtypes: &'a mut BTreeMap<u8, GrowType>,
) -> Result<&'a mut Attributes> {
    match section.context("CHR attribute outside initial/growtype/awakening section")? {
        Section::Initial => initial.as_mut().context("missing initial section"),
        Section::Grow(grow) => Ok(&mut growtypes
            .get_mut(&grow)
            .context("missing growtype")?
            .attributes),
        Section::Awakening(grow, awakening) => growtypes
            .get_mut(&grow)
            .context("missing growtype")?
            .awakenings
            .get_mut(&awakening)
            .context("missing awakening"),
    }
}

impl Document {
    /// 按原 character.lst 职业编号查找 CHR，场景、属性及服务端共用同一个资源入口。
    pub fn for_job(archive: &crate::Archive, job: u8) -> Result<(String, Self)> {
        let jobs = crate::appearance::numbered_paths(&archive.read("character/character.lst")?)?;
        let path = format!(
            "character/{}",
            jobs.get(&u32::from(job)).context("character job missing")?
        );
        let document = Self::parse(&archive.read(&path)?)?;
        Ok((path, document))
    }
    /// 按固定 EXE 的五个转职名、四项修正和完整武器记录解析当前 CHR；旧样例明确失败。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let (_, _, lexed) = script::text_and_tokens(raw)?;
        let mut job = None;
        let mut names = None;
        let mut width = None;
        let mut jump_speed = None;
        let mut initial = None;
        let mut growtypes = BTreeMap::<u8, GrowType>::new();
        let mut section = None;
        let mut current_grow = None;
        let mut motions = BTreeMap::new();
        let mut attack_info = BTreeMap::new();
        let mut weapon_wav = Vec::new();
        let mut weapon_hit_info = None;
        let mut weapon_skill_info = None;
        let mut upgrade = None;
        let mut body_image_path = None;
        for record in records(&lexed.tokens)? {
            let r = &record;
            let tag = r.tag.as_str();
            let parsed = (|| -> Result<()> {
                match tag {
                    "[job]" => {
                        r.count(1)?;
                        set_once(&mut job, r.text(0)?)?;
                    }
                    "[growtype name]" => {
                        r.count(5)?;
                        set_once(
                            &mut names,
                            [r.text(0)?, r.text(1)?, r.text(2)?, r.text(3)?, r.text(4)?],
                        )?;
                    }
                    "[width]" => {
                        r.count(2)?;
                        set_once(&mut width, [r.integer(0)?, r.integer(1)?])?;
                    }
                    "[jump speed]" => {
                        r.count(1)?;
                        set_once(&mut jump_speed, r.integer(0)?)?;
                    }
                    "[initial value]" => {
                        r.count(0)?;
                        set_once(&mut initial, Attributes::default())?;
                        section = Some(Section::Initial);
                        current_grow = None;
                    }
                    "[growtype 1]" | "[growtype 2]" | "[growtype 3]" | "[growtype 4]"
                    | "[growtype 5]" => {
                        r.count(0)?;
                        let grow = tag.as_bytes()[tag.len() - 2] - b'0';
                        ensure!(
                            growtypes.insert(grow, GrowType::default()).is_none(),
                            "duplicate growtype section"
                        );
                        current_grow = Some(grow);
                        section = Some(Section::Grow(grow));
                    }
                    "[awakening 1]" | "[awakening 2]" => {
                        r.count(0)?;
                        let grow = current_grow.context("awakening outside growtype")?;
                        let awakening = tag.as_bytes()[tag.len() - 2] - b'0';
                        ensure!(
                            growtypes
                                .get_mut(&grow)
                                .context("missing growtype")?
                                .awakenings
                                .insert(awakening, Attributes::default())
                                .is_none(),
                            "duplicate awakening section"
                        );
                        section = Some(Section::Awakening(grow, awakening));
                    }
                    "[awakening name]" => {
                        r.count(2)?;
                        let grow = current_grow.context("awakening name outside growtype")?;
                        set_once(
                            &mut growtypes
                                .get_mut(&grow)
                                .context("missing growtype")?
                                .awakening_names,
                            [r.text(0)?, r.text(1)?],
                        )?;
                    }
                    "[skill]" | "[awakening skill]" => {
                        let target = attributes(section, &mut initial, &mut growtypes)?;
                        if tag == "[skill]" {
                            set_once(&mut target.skills, r.skills()?)?;
                        } else {
                            ensure!(
                                matches!(section, Some(Section::Awakening(..))),
                                "awakening skill outside awakening"
                            );
                            set_once(&mut target.awakening_skills, r.skills()?)?;
                        }
                    }
                    "[category]" => {
                        set_once(
                            &mut attributes(section, &mut initial, &mut growtypes)?.categories,
                            r.strings()?,
                        )?;
                    }
                    "[module damage rate]" => {
                        r.count(4)?;
                        set_once(
                            &mut attributes(section, &mut initial, &mut growtypes)?
                                .module_damage_rate,
                            r.numbers(0)?,
                        )?;
                    }
                    _ if ATTRIBUTE_TAGS.contains(&tag) => {
                        r.count(1)?;
                        ensure!(
                            attributes(section, &mut initial, &mut growtypes)?
                                .values
                                .insert(tag.into(), r.number(0)?)
                                .is_none(),
                            "duplicate attribute in CHR section"
                        );
                    }
                    _ if SINGLE_MOTION_TAGS.contains(&tag)
                        || matches!(
                            tag,
                            "[attack motion]"
                                | "[ghost motion]"
                                | "[etc motion]"
                                | "[jumpattack info]"
                                | "[dashattack info]"
                                | "[attack info]"
                                | "[etc attack info]"
                        ) =>
                    {
                        let list = matches!(
                            tag,
                            "[attack motion]"
                                | "[ghost motion]"
                                | "[etc motion]"
                                | "[attack info]"
                                | "[etc attack info]"
                        );
                        let declaration = if list {
                            Paths::List {
                                paths: r.strings()?,
                            }
                        } else {
                            r.count(1)?;
                            Paths::Single { path: r.text(0)? }
                        };
                        let target = if tag.ends_with(" info]") {
                            &mut attack_info
                        } else {
                            &mut motions
                        };
                        ensure!(
                            target.insert(tag.into(), declaration).is_none(),
                            "duplicate CHR path declaration"
                        );
                        // 原 0x9071B0 的动作路径分支不改写当前属性段或转职段。
                        // 路径可穿插于属性声明，后续属性仍写入此前选择的段。
                    }
                    "[weapon wav]" => {
                        weapon_wav.push(r.strings()?);
                    }
                    "[weapon hit info]" => {
                        ensure!(
                            r.values.len().is_multiple_of(6),
                            "incomplete weapon hit row: expected two strings, integer and three numbers"
                        );
                        let rows = (0..r.values.len())
                            .step_by(6)
                            .map(|i| {
                                let attack_type = r.text(i)?;
                                let blood = r.text(i + 1)?;
                                if let TextValue::Literal { text } = &attack_type {
                                    ensure!(
                                        matches!(
                                            text.as_str(),
                                            "[blow]" | "[cut]" | "[burn]" | "[etc]"
                                        ),
                                        "unknown weapon attack type"
                                    );
                                }
                                if let TextValue::Literal { text } = &blood {
                                    ensure!(
                                        matches!(text.as_str(), "[blood]" | "[no blood]"),
                                        "unknown weapon blood type"
                                    );
                                }
                                Ok(WeaponHitInfo {
                                    attack_type,
                                    blood,
                                    integer_parameter: r.integer(i + 2)?,
                                    float_parameters: r.numbers(i + 3)?,
                                })
                            })
                            .collect::<Result<Vec<_>>>()?;
                        set_once(&mut weapon_hit_info, rows)?;
                    }
                    "[weapon skill info]" => {
                        ensure!(
                            r.values.len().is_multiple_of(4),
                            "incomplete weapon skill row"
                        );
                        let rows = (0..r.values.len())
                            .step_by(4)
                            .map(|i| {
                                Ok(WeaponSkillInfo {
                                    parameters: r.numbers(i)?,
                                })
                            })
                            .collect::<Result<Vec<_>>>()?;
                        set_once(&mut weapon_skill_info, rows)?;
                    }
                    "[upgrade weapon attack power rate]" => {
                        r.count(12)?;
                        set_once(
                            &mut upgrade,
                            [
                                r.numbers(0)?,
                                r.numbers(2)?,
                                r.numbers(4)?,
                                r.numbers(6)?,
                                r.numbers(8)?,
                                r.numbers(10)?,
                            ],
                        )?;
                    }
                    "[body image path]" => {
                        r.count(1)?;
                        set_once(&mut body_image_path, r.text(0)?)?;
                    }
                    _ => bail!("unknown or obsolete CHR tag {tag}"),
                }
                Ok(())
            })();
            parsed.with_context(|| format!("CHR {tag} at line {}", r.line))?;
        }
        Ok(Self {
            job: job.context("missing CHR job")?,
            growtype_names: names.context("missing CHR growtype names")?,
            width: width.context("missing CHR width")?,
            jump_speed,
            initial,
            growtypes,
            motions,
            attack_info,
            weapon_wav,
            weapon_hit_info,
            weapon_skill_info,
            upgrade_weapon_attack_power_rate: upgrade,
            body_image_path,
        })
    }

    /// 查询具名公共动作或本表索引动作；未声明与空路径都返回 None，错误索引明确失败。
    pub fn motion(&self, tag: &str, index: Option<usize>) -> Result<Option<&str>> {
        let tag = tag.to_ascii_lowercase();
        let list = matches!(
            tag.as_str(),
            "[attack motion]" | "[ghost motion]" | "[etc motion]"
        );
        ensure!(
            SINGLE_MOTION_TAGS.contains(&tag.as_str())
                || matches!(
                    tag.as_str(),
                    "[attack motion]" | "[ghost motion]" | "[etc motion]"
                ),
            "unknown CHR motion tag"
        );
        ensure!(
            list == index.is_some(),
            "CHR motion list requires an index; single motion forbids an index"
        );
        self.motions
            .get(&tag)
            .map(|paths| paths.get(index))
            .transpose()
            .map(Option::flatten)
    }

    /// 查询独立的攻击信息声明，不把其下标自动对应到 etc motion。
    pub fn attack(&self, tag: &str, index: Option<usize>) -> Result<Option<&str>> {
        let tag = tag.to_ascii_lowercase();
        ensure!(
            matches!(
                tag.as_str(),
                "[jumpattack info]" | "[dashattack info]" | "[attack info]" | "[etc attack info]"
            ),
            "unknown CHR attack info tag"
        );
        let list = matches!(tag.as_str(), "[attack info]" | "[etc attack info]");
        ensure!(
            list == index.is_some(),
            "CHR attack info list requires an index; single info forbids an index"
        );
        self.attack_info
            .get(&tag)
            .map(|paths| paths.get(index))
            .transpose()
            .map(Option::flatten)
    }
}

/// 相对 CHR 所在目录定位 ANI/ATK；空声明不拼接为目录，路径查询复用 PVF 的规范化规则。
pub fn resolve_path(chr_path: &str, declared: &str) -> Result<Option<String>> {
    if declared.is_empty() {
        return Ok(None);
    }
    let chr = normalize_path(chr_path);
    let directory = chr.rsplit_once('/').context("CHR path has no directory")?.0;
    Ok(Some(normalize_path(&format!("{directory}/{declared}"))))
}
