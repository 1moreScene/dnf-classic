//! MOB 动作、投掷与 AI 表。索引始终对应脚本槽位，空路径不压缩。
use super::{Declaration, MonsterDocument, relative};
use crate::script::{float_value, integer_value};
use anyhow::{Context, Result, ensure};

#[derive(Debug)]
pub struct AttackKind {
    pub parameters: [f32; 3],
    pub enabled: bool,
    pub ranges: [[i32; 2]; 4],
}

#[derive(Debug)]
pub struct ThrowObject<'a> {
    pub filename: &'a str,
    pub offset: [i32; 3],
}

#[derive(Debug)]
pub struct ThrowAttack<'a> {
    pub index: usize,
    /// [throw frame] 原值，主体动画帧号超过它时才能投掷。
    pub frame: usize,
    pub kind: i32,
    pub object: u32,
    pub power: i32,
    pub count: i32,
    pub sound: &'a str,
    pub objects: Vec<ThrowObject<'a>>,
}

/// 905BE0…905E94。文件名和三个坐标列分别按对象数取值，禁止把下一个键当作缺少的值。
fn column<'a>(row: &'a Declaration, name: &str, count: usize) -> Result<&'a [String]> {
    let start = row
        .values
        .iter()
        .position(|v| v == name)
        .with_context(|| format!("missing {name} at line {}", row.line))?
        + 1;
    let values = row.values[start..]
        .get(..count)
        .context("short throw attack column")?;
    ensure!(
        !values.iter().any(|v| v.starts_with('[')),
        "invalid {name} at line {}",
        row.line
    );
    Ok(values)
}

impl<'a> ThrowAttack<'a> {
    /// 相同序号的 PTL 与偏移组成一次发射记录，所有对象共用投掷帧。
    fn parse(row: &'a Declaration) -> Result<Self> {
        let value = |name| Ok::<_, anyhow::Error>(column(row, name, 1)?[0].as_str());
        let number = |name| integer_value(value(name)?);
        let n = usize::try_from(number("[passive object number]")?)?;
        let files = column(row, "[passive object filename]", n)?;
        let x = column(row, "[passive object start x cood]", n)?;
        let y = column(row, "[passive object start y cood]", n)?;
        let z = column(row, "[passive object start z cood]", n)?;
        let mut objects = Vec::with_capacity(n);
        for (i, filename) in files.iter().enumerate() {
            objects.push(ThrowObject {
                filename,
                offset: [
                    integer_value(&x[i])?,
                    integer_value(&y[i])?,
                    integer_value(&z[i])?,
                ],
            });
        }
        Ok(Self {
            index: number("[attack index]")?.try_into()?,
            frame: number("[throw frame]")?.try_into()?,
            kind: number("[object type]")?,
            object: number("[passive object index]")?.try_into()?,
            power: number("[power]")?,
            count: number("[attack number]")?,
            sound: value("[throw sound]")?,
            objects,
        })
    }
}

impl MonsterDocument {
    /// 905EE7 读取本段数量，905F12 逐项追加到已有装备。
    pub fn equipment(&self) -> Result<Vec<&str>> {
        let mut items = Vec::new();
        for row in self
            .0
            .iter()
            .filter(|r| r.tag == "[equipment]" && !r.values.is_empty())
        {
            let count = usize::try_from(row.integer(0)?)?;
            let paths = row.values[1..]
                .get(..count)
                .with_context(|| format!("short equipment at line {}", row.line))?;
            items.extend(paths.iter().map(String::as_str));
        }
        Ok(items)
    }

    /// 905E9E 每段追加一条，不能用攻击序号代替对象数量。
    pub fn throws(&self) -> Result<Vec<ThrowAttack<'_>>> {
        self.0
            .iter()
            .filter(|r| r.tag == "[throw attack]")
            .map(ThrowAttack::parse)
            .collect()
    }

    /// 905223…905370 的三个浮点数、布尔和四对整数。保留脚本顺序。
    pub fn attack_kinds(&self) -> Result<Vec<AttackKind>> {
        let Some(d) = self.last("[attack kind]") else {
            return Ok(vec![]);
        };
        // 90523D 只检查首列的读取结果，后续列使用 899610/899580 的缺值返回。
        d.values
            .chunks(12)
            .map(|r| {
                let mut parameters = [0.; 3];
                for (to, from) in parameters.iter_mut().zip(r) {
                    *to = float_value(from)?;
                }
                let mut ranges = [[0; 2]; 4];
                for (to, from) in ranges.iter_mut().flatten().zip(r.iter().skip(4)) {
                    *to = integer_value(from)?;
                }
                Ok(AttackKind {
                    parameters,
                    enabled: r.get(3).map_or(Ok(0), |s| integer_value(s))? != 0,
                    ranges,
                })
            })
            .collect()
    }

    /// 906C97…906CDF 顺序写入 +12C，数值是有符号整数，保留负值。
    pub fn cooltimes(&self) -> Result<Vec<i32>> {
        self.0
            .iter()
            .filter(|d| d.tag == "[cooltime]")
            .flat_map(|d| &d.values)
            .map(|s| integer_value(s))
            .collect()
    }

    /// 9037C4 从普通难度开始，识别四个切换标签，直至 [/ai pattern]。其他区段的同名标签不参与。
    pub fn ai_paths(&self, owner: &str) -> Result<[Vec<Option<String>>; 4]> {
        self.pattern_paths(owner, false)
    }

    /// 900150 为 AIC 的脚本增加 ai/ 目录。按键表不属于 AI 文件行。
    pub(super) fn pattern_paths(
        &self,
        owner: &str,
        character: bool,
    ) -> Result<[Vec<Option<String>>; 4]> {
        let mut paths = std::array::from_fn(|_| Vec::new());
        let mut slot = None;
        for d in &self.0 {
            match d.tag.as_str() {
                "[ai pattern]" => slot = Some(0),
                "[/ai pattern]" => slot = None,
                "[key stream]" if character => slot = None,
                _ if slot.is_none() => continue,
                "[normal]" => slot = Some(0),
                "[expert]" => slot = Some(1),
                "[master]" => slot = Some(2),
                "[king]" => slot = Some(3),
                _ => {}
            }
            if let Some(index) = slot {
                for path in &d.values {
                    paths[index].push(
                        (!path.is_empty())
                            .then(|| {
                                if character {
                                    super::ai::script_path(owner, "ai", path)
                                } else {
                                    relative(owner, path)
                                }
                            })
                            .transpose()?,
                    );
                }
            }
        }
        Ok(paths)
    }
}
