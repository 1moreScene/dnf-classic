//! 8B54E0、8B8693 读取的强化、增幅声明。保留费用、分解和材料字段的原作用域。
use super::ItemFields;
use crate::Archive;
use anyhow::{Context, Result, ensure};

pub struct Upgrade {
    pub table: Vec<[f32; 10]>,
    pub costs: [u32; 100],
    pub by_rarity: [f32; 6],
    pub by_type: [f32; 10],
    pub destroy: [Option<u8>; 6],
    pub maximum: [Option<u8>; 6],
    pub bonus: [Option<f32>; 6],
    pub bonus_item: u32,
    pub bonus_grade: i32,
    pub bonus_level: u8,
    pub notice: u8,
    pub repair_rates: [f32; 100],
    pub level: [f32; 3],
    pub stat_weights: [f32; 6],
    pub correction_grade: [i32; 6],
    pub amplification: Vec<[i32; 4]>,
    pub fields: ItemFields,
}
pub struct AmplifyItem {
    pub mapping: Vec<(u8, String)>,
    pub options: Vec<(u8, u32, u16)>,
    pub materials: [Vec<(u32, u32, u8)>; 2],
    pub purify: [u32; 2],
    pub by_level: f32,
    pub rarity: [f32; 6],
    pub equip_level: i32,
    pub correction_grade: [i32; 6],
    pub by_type: [f32; 10],
    pub fields: ItemFields,
}

/// 读取固定列数，拒绝缺列、多列和非法倍率。
fn floats<const N: usize>(values: &[String]) -> Result<[f32; N]> {
    ensure!(values.len() == N, "invalid upgrade column count");
    let mut row = [0.0_f32; N];
    for (out, value) in row.iter_mut().zip(values) {
        *out = value.parse()?;
        ensure!(out.is_finite(), "invalid upgrade coefficient");
    }
    Ok(row)
}

/// 稀有度编号固定，文件中的键值对顺序不影响选择。
fn rarity<T: Copy + std::str::FromStr>(values: &[String]) -> Result<[T; 6]> {
    let mut result = Vec::new();
    ensure!(values.len() == 12, "incomplete rarity table");
    for name in ["common", "uncommon", "rare", "unique", "epic", "chronicle"] {
        let pair = values
            .chunks_exact(2)
            .find(|p| p[0] == name)
            .context("missing rarity")?;
        result.push(pair[1].parse().ok().context("invalid rarity parameter")?);
    }
    result.try_into().ok().context("invalid rarity table")
}

/// 只声明部分稀有度的破碎、上限和奖励表保留缺项，不能补零。
fn subset<T: Copy + std::str::FromStr>(values: &[String]) -> Result<[Option<T>; 6]> {
    let mut rows = [None; 6];
    for pair in values.chunks(2) {
        ensure!(pair.len() == 2, "invalid rarity pair");
        let i = ["common", "uncommon", "rare", "unique", "epic", "chronicle"]
            .iter()
            .position(|&v| v == pair[0])
            .context("unknown rarity")?;
        ensure!(rows[i].is_none(), "duplicate rarity");
        rows[i] = Some(pair[1].parse().ok().context("invalid rarity value")?);
    }
    Ok(rows)
}

impl Upgrade {
    /// 8B5613 首列为整数，物防与魔防的追加百分比分别在第三、第五列。
    pub fn load(archive: &Archive, amplified: bool) -> Result<Self> {
        let path = if amplified {
            "etc/amplifyupgrade.etc"
        } else {
            "etc/upgrade.etc"
        };
        let fields = ItemFields::parse(&archive.read(path)?)?;
        let table = fields
            .args("[table]")
            .chunks(10)
            .map(|row| {
                let values = floats(row)?;
                for &i in &[0, 5, 6, 7, 8, 9] {
                    crate::script::integer_value(&row[i])?;
                }
                Ok(values)
            })
            .collect::<Result<Vec<_>>>()?;
        let mut repair_rates = [1.0_f32; 100];
        let rates = fields.args("[repair cost rate by upgrade level]");
        ensure!(rates.len() <= repair_rates.len(), "too many repair rates");
        for (dst, src) in repair_rates.iter_mut().zip(rates) {
            *dst = src.parse()?;
            ensure!(dst.is_finite() && *dst >= 0., "invalid repair rate");
        }
        let level = floats(fields.args("[level]"))?;
        ensure!(
            !table.is_empty() && level.iter().all(|v| *v > 0.),
            "invalid upgrade table"
        );
        let stat_weights = floats(fields.args("[stat weights by rarity]"))?;
        let disjoint = &fields
            .field("[disjoint]")
            .context("missing disjoint")?
            .children;
        let correction_grade = rarity(disjoint.args("[correction grade by rarity]"))?;
        let mut amplification = vec![];
        if amplified {
            for row in fields.args("[amplification const]").chunks(4) {
                ensure!(row.len() == 4, "incomplete amplification row");
                amplification.push([
                    row[0].parse()?,
                    row[1].parse()?,
                    row[2].parse()?,
                    row[3].parse()?,
                ]);
            }
            ensure!(
                amplification.len() == table.len(),
                "amplification table length mismatch"
            );
        }
        Ok(Self {
            costs: fields
                .args("[cost]")
                .iter()
                .map(|v| v.parse())
                .collect::<Result<Vec<_>, _>>()?
                .try_into()
                .ok()
                .context("invalid grade costs")?,
            by_rarity: floats(fields.args("[cost weights by rarity]"))?,
            by_type: floats(fields.args("[type]"))?,
            destroy: subset(fields.args("[destroy level by rarity]"))?,
            maximum: subset(fields.args("[max upgrade level by rarity]"))?,
            bonus: subset(disjoint.args("[upgrade failed bonus weight by rarity]"))?,
            bonus_item: disjoint
                .number("[disjoint bonus item]")
                .context("missing bonus item")?
                .try_into()?,
            bonus_grade: disjoint
                .number("[equip level const]")
                .context("missing bonus grade")?,
            bonus_level: disjoint
                .number("[upgrade const for bonus item count]")
                .context("missing bonus level")?
                .try_into()?,
            notice: fields
                .number("[notice]")
                .context("missing notice")?
                .try_into()?,
            table,
            repair_rates,
            level,
            stat_weights,
            correction_grade,
            amplification,
            fields,
        })
    }
}

impl AmplifyItem {
    /// 1183..1191 的说明与赋予规则共用稀有度、最低等级、修正品级和人物装备部位。
    pub fn eligible(&self, fields: &ItemFields) -> bool {
        let Some(rarity) = fields
            .number("[rarity]")
            .and_then(|v| usize::try_from(v).ok())
        else {
            return false;
        };
        let Some(&correction) = self.correction_grade.get(rarity) else {
            return false;
        };
        rarity >= 2
            && fields
                .number("[minimum level]")
                .is_some_and(|v| v >= self.equip_level)
            && fields
                .number("[grade]")
                .and_then(|v| v.checked_sub(correction))
                .is_some_and(|v| v >= self.equip_level)
            && matches!(
                super::TYPES
                    .iter()
                    .position(|&t| t == fields.value("[equipment type]")),
                Some(9 | 11..=18)
            )
            && !fields
                .args("[impossible contents]")
                .iter()
                .any(|s| matches!(s.as_str(), "amplify" | "[amplify]"))
    }

    /// 45FDF0 按实例选项、稀有度、部位查询，基础值来自实例本身。
    pub fn load(archive: &Archive) -> Result<Self> {
        let fields = ItemFields::parse(&archive.read("etc/amplifyitem.etc")?)?;
        let mut mapping = vec![];
        for pair in fields.args("[option mapping table]").chunks(2) {
            ensure!(pair.len() == 2, "invalid amplification option");
            mapping.push((pair[1].parse()?, pair[0].to_ascii_lowercase()));
        }
        let option = |s: &str| {
            mapping
                .iter()
                .find(|(_, name)| s.eq_ignore_ascii_case(name))
                .map(|v| v.0)
                .context("unknown amplify option")
        };
        let mut options = Vec::new();
        for row in fields.args("[option data]").chunks(3) {
            ensure!(row.len() == 3, "invalid option data");
            options.push((option(&row[0])?, row[1].parse()?, row[2].parse()?));
        }
        let total = options
            .iter()
            .try_fold(0u32, |sum, &(_, weight, _)| sum.checked_add(weight))
            .context("invalid option weight")?;
        ensure!(
            total != 0
                && options.iter().any(|&(kind, _, _)| kind == 0)
                && options.iter().any(|&(kind, w, _)| kind != 0 && w > 0),
            "empty amplification choices"
        );
        let mut materials = [vec![], vec![]];
        for (index, key) in ["[invest option]", "[reinvest option]"].iter().enumerate() {
            for row in fields.args(key).chunks(3) {
                ensure!(row.len() == 3, "invalid option material");
                materials[index].push((row[1].parse()?, row[2].parse()?, option(&row[0])?));
            }
        }
        let [id, count] = fields.args("[purify material]") else {
            anyhow::bail!("invalid purify material")
        };
        Ok(Self {
            correction_grade: subset(fields.args("[correction grade by rarity]"))?
                .map(Option::unwrap_or_default),
            materials,
            options,
            purify: [id.parse()?, count.parse()?],
            mapping,
            by_level: floats::<1>(fields.args("[amplification weight by level]"))?[0],
            rarity: rarity(fields.args("[rarity weight]"))?,
            equip_level: fields
                .number("[equip level const]")
                .context("missing equip level const")?,
            by_type: floats(fields.args("[bonus weight by equipment type]"))?,
            fields,
        })
    }
}
