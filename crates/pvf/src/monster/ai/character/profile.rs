//! 89EC81…8A049A。角色模板和实例分离，保留空表、重复登记和原档缺列。
use super::MonsterDocument;
use crate::{
    character::TextValue,
    monster::drops::MonsterDrops,
    reader::Reader,
    script::{float_value, integer_value},
    skill::SkillModification,
};
use anyhow::{Context, Result, bail, ensure};

#[derive(Debug)]
pub struct Identity {
    pub name: TextValue,
    pub job: u8,
    pub growth: u8,
    pub flags: [i32; 2],
    pub level: u8,
    pub parameters: [i32; 6],
    pub creature: String,
    pub creature_parameters: [i32; 3],
}

#[derive(Debug, PartialEq, Eq)]
pub enum Situation {
    Stand,
    Die,
    Appear,
    Disappear,
    Damage,
    Attack(Selector),
    Key(Selector),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Selector {
    Number(i32),
    Name(String),
}

/// 89F806、89F8CC 区分字符串与数字索引，字符串可以是纯数字。
fn selector(r: &mut Reader) -> Result<Selector> {
    Ok(
        if r.peek()
            .is_some_and(|t| t.kind == crate::script::TokenKind::Quoted)
        {
            Selector::Name(r.string()?)
        } else {
            Selector::Number(r.integer()?)
        },
    )
}

#[derive(Debug)]
pub struct Speech {
    pub situation: Situation,
    pub text: TextValue,
    pub probability: Option<i32>,
}

#[derive(Debug)]
pub struct AvatarDrop {
    pub rates: [[f32; 4]; 2],
    pub parameters: [i32; 2],
    pub items: Vec<[i32; 3]>,
}

#[derive(Debug)]
pub struct Targeting {
    pub weights: [i32; 22],
    pub states: Vec<String>,
    pub statuses: Vec<String>,
    pub trailing: Vec<i32>,
}

impl Targeting {
    /// 903A18 读取的两组名称和二十二项权重由 MOB 与 AIC 共用。
    fn from_row(row: &crate::monster::Declaration) -> Result<Self> {
        let target = crate::monster::additional::targeting(row)?;
        Ok(Self {
            weights: target.weights,
            states: target.states.to_vec(),
            statuses: target.statuses.to_vec(),
            trailing: target.trailing.iter().map(|s| integer_value(s)).collect::<Result<_>>()?,
        })
    }

    /// 5472F9 → 4D7420 初始化 +6C 为 50，其余为零。9034C0 再用 MOB 的声明覆盖。
    pub fn for_monster(doc: &MonsterDocument) -> Result<Self> {
        if let Some(row) = doc.last("[targeting bonus]") {
            return Self::from_row(row);
        }
        let mut weights = [0; 22];
        weights[0] = 50;
        Ok(Self { weights, states: Vec::new(), statuses: Vec::new(), trailing: Vec::new() })
    }
}

#[derive(Debug)]
pub struct Profile {
    pub identity: Identity,
    pub additional: Vec<i32>,
    pub rates: Vec<Vec<f32>>,
    pub quick_skills: Vec<[i32; 2]>,
    pub skills: Vec<[i32; 2]>,
    pub quick_items: Vec<[i32; 2]>,
    pub equipment: Vec<[i32; 3]>,
    pub default_equipment: Option<i32>,
    pub equipment_status_from_level: Option<i32>,
    /// 4D92BC 初始化为 2，8A0088 读取声明时覆盖。仅用于按等级追加的防具属性。
    pub armor_subtype: i32,
    pub skill_corrections: Vec<(i32, f32)>,
    pub custom_levels: Vec<[i32; 4]>,
    pub modifications: Vec<SkillModification>,
    pub limited_objects: Vec<i32>,
    pub party: Vec<[i32; 2]>,
    pub attack_damage_rate: Option<f32>,
    /// 8A00E5 写入 +28B，4D4462 复制到紧凑记录末项。保留未声明与显式零的区别。
    pub attack_stuck_rate: Option<f32>,
    /// 89FBFE 对百分数乘一百后截断，重复声明覆盖同一个字段。
    pub far_reaction_rate: i32,
    pub summon_rates: Vec<[f32; 2]>,
    /// 8A016C 写入模板 +B44，1 允许不同队伍也显示量表。
    pub overhead_gauge_type: Option<i32>,
    pub appearance_point: Option<i32>,
    pub pvp_win_point: Option<[i32; 2]>,
    pub rarity: Option<String>,
    pub warlike: i32,
    pub keep_range: Option<[i32; 4]>,
    pub targeting: Targeting,
    pub speech: Vec<Vec<Speech>>,
    pub drops: MonsterDrops,
    pub avatar_drop: Option<AvatarDrop>,
}

/// 固定列按标签逐段检查，不能把后一段的首个参数拿来补前一段。
fn table<const N: usize>(doc: &MonsterDocument, tag: &str) -> Result<Vec<[i32; N]>> {
    let mut result = Vec::new();
    for d in doc.0.iter().filter(|d| d.tag == tag) {
        let (rows, tail) = d.values.as_chunks::<N>();
        ensure!(tail.is_empty(), "{}: incomplete {tag}", d.line);
        for row in rows {
            let mut values = [0; N];
            for (x, s) in values.iter_mut().zip(row) {
                *x = integer_value(s)?;
            }
            result.push(values);
        }
    }
    Ok(result)
}

impl Profile {
    /// 4FA410、4FA680 按完整编号检查 APC 直接创建的对象，不递归限制已生成对象的子物件。
    pub fn permits_object(&self, index: u32) -> bool {
        !self.limited_objects.contains(&(index as i32))
    }

    /// 同一份词法数据供文本引用和公共技能修正读取器使用，保留原始反引号类型。
    pub(super) fn parse(raw: &[u8], doc: &MonsterDocument) -> Result<Self> {
        let mut r = Reader::new(raw)?;
        let mut identity = None;
        let mut speech: Vec<Vec<Speech>> = Vec::new();
        let mut modifications = Vec::new();
        let mut rates = Vec::new();
        let mut skill_corrections = Vec::new();
        let mut avatar_drop = None;
        let mut pvp_win_point = None;
        let mut attack_stuck_rate = None;
        let mut summon_rates = Vec::new();
        let mut in_speech = false;
        for d in &doc.0 {
            let tag = r.exact_tag()?;
            let end = r.at + d.values.len();
            ensure!(tag == d.tag, "{}: AIC token mismatch", d.line);
            match tag.as_str() {
                "[minimum info]" => {
                    identity = Some(Identity {
                        name: r.text()?,
                        job: r.integer()?.try_into()?,
                        growth: r.integer()?.try_into()?,
                        flags: r.integers()?,
                        level: r.integer()?.try_into()?,
                        parameters: r.integers()?,
                        creature: r.string()?,
                        creature_parameters: r.integers()?,
                    });
                }
                "[skill data up]" => {
                    while r.at < end {
                        modifications.push(SkillModification::read(&mut r)?);
                    }
                }
                "[skill correction]" => {
                    while r.at < end {
                        skill_corrections.push((r.integer()?, r.float()?));
                    }
                }
                "[character status rate]" => {
                    ensure!(
                        matches!(d.values.len(), 37 | 41),
                        "{}: invalid {tag}",
                        d.line
                    );
                    rates.push(
                        d.values
                            .iter()
                            .map(|v| float_value(v))
                            .collect::<Result<_>>()?,
                    );
                    r.at = end;
                }
                "[summon monster status rate]" => summon_rates.push([r.float()?, r.float()?]),
                "[drop avatar item]" => {
                    let mut rates = [[0.; 4]; 2];
                    for v in rates.iter_mut().flatten() {
                        *v = r.float()?;
                    }
                    let parameters = r.integers()?;
                    let mut items = Vec::new();
                    while r.at < end {
                        items.push(r.integers()?);
                    }
                    avatar_drop = Some(AvatarDrop {
                        rates,
                        parameters,
                        items,
                    });
                }
                "[speech on situation]" => {
                    speech.push(Vec::new());
                    in_speech = true;
                }
                "[/speech on situation]" => in_speech = false,
                t if t.starts_with("[on ") => {
                    ensure!(in_speech, "{}: {tag} outside speech", d.line);
                    let text = r.text()?;
                    let probability = (r.at < end).then(|| r.integer()).transpose()?;
                    let situation = match t {
                        "[on stand]" => Situation::Stand,
                        "[on die]" => Situation::Die,
                        "[on appear]" => Situation::Appear,
                        "[on disappear]" => Situation::Disappear,
                        "[on damage]" => Situation::Damage,
                        "[on attack]" => Situation::Attack(selector(&mut r)?),
                        "[on key]" => Situation::Key(selector(&mut r)?),
                        _ => bail!("{}: invalid speech {tag}", d.line),
                    };
                    speech.last_mut().context("missing speech")?.push(Speech {
                        situation,
                        text,
                        probability,
                    });
                }
                "[think term]"
                | "[destination change term]"
                | "[keep distance with target]"
                | "[warlike]"
                | "[vision]"
                | "[back vision]"
                | "[overhead gauge type]"
                | "[appearance point]"
                | "[attack damage rate]"
                | "[default equipment]"
                | "[armor subtype]"
                | "[add equipment status from level]"
                | "[far attack reaction rate]"
                | "[rarity]" => r.at += 1,
                "[keep range distance with target]" => r.at += 4,
                "[intelligence]" => r.at += 3,
                "[attack stuck rate]" => attack_stuck_rate = Some(r.float()?),
                "[pvp win point]" => {
                    // 89FC81 使用有符号比较，每个声明都须满足下限不超过上限。
                    let [low, high] = r.integers()?;
                    ensure!(low <= high, "{}: invalid {tag} range", d.line);
                    pvp_win_point = Some([low, high]);
                }
                "[additional character status]"
                | "[quick skill]"
                | "[skill]"
                | "[quick item]"
                | "[equipment]"
                | "[targeting bonus]"
                | "[key cooltime]"
                | "[key stream]"
                | "[ai pattern]"
                | "[normal]"
                | "[expert]"
                | "[master]"
                | "[king]"
                | "[limit passiveobject]"
                | "[party member]"
                | "[death tower item]"
                | "[independent drop]"
                | "[custom skill level]" => r.at = end,
                t if t.starts_with("[/") && doc.get(&format!("[{}", &t[2..])).is_some() => (),
                _ => bail!("{}: unknown AIC tag {tag}", d.line),
            }
            ensure!(r.at == end, "{}: invalid {tag} width", d.line);
        }
        let targeting = Targeting::from_row(doc.field("[targeting bonus]")?)?;
        let number = |tag| doc.last(tag).map(|d| d.integer(0)).transpose();
        let list =
            |tag| table::<1>(doc, tag).map(|v| v.into_iter().map(|[n]| n).collect::<Vec<_>>());
        let additional = list("[additional character status]")?;
        ensure!(
            matches!(additional.len(), 36 | 37),
            "invalid additional character status"
        );
        let rarity = doc
            .last("[rarity]")
            .map(|d| d.first().map(str::to_owned))
            .transpose()?;
        if let Some(name) = &rarity {
            ensure!(
                matches!(
                    name.as_str(),
                    "common" | "uncommon" | "rare" | "unique" | "epic" | "chronicle"
                ),
                "invalid rarity {name}"
            );
        }
        Ok(Self {
            identity: identity.context("missing AIC identity")?,
            additional,
            rates,
            quick_skills: table(doc, "[quick skill]")?,
            skills: table(doc, "[skill]")?,
            quick_items: table(doc, "[quick item]")?,
            equipment: table(doc, "[equipment]")?,
            default_equipment: number("[default equipment]")?,
            equipment_status_from_level: number("[add equipment status from level]")?,
            armor_subtype: number("[armor subtype]")?.unwrap_or(2),
            skill_corrections,
            custom_levels: table(doc, "[custom skill level]")?,
            modifications,
            limited_objects: list("[limit passiveobject]")?,
            party: table(doc, "[party member]")?,
            attack_damage_rate: doc
                .last("[attack damage rate]")
                .map(|d| float_value(d.first()?))
                .transpose()?,
            attack_stuck_rate,
            far_reaction_rate: doc
                .last("[far attack reaction rate]")
                .map(|d| float_value(d.first()?))
                .transpose()?
                .map_or(0, |rate| (rate * 100.) as i32),
            summon_rates,
            overhead_gauge_type: number("[overhead gauge type]")?,
            appearance_point: number("[appearance point]")?,
            pvp_win_point,
            rarity,
            // 4D74F9 初始化 AI 模板，903C24 覆盖有符号原值。
            warlike: number("[warlike]")?.unwrap_or(100),
            keep_range: doc
                .last("[keep range distance with target]")
                .map(|d| d.numbers())
                .transpose()?,
            targeting,
            speech,
            drops: doc.drops()?,
            avatar_drop,
        })
    }
}
