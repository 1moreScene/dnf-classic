//! 8B54E0、8B8693 读取的强化、增幅声明。保留费用、分解和材料字段的原作用域。
use super::ItemFields;
use crate::Archive;
use anyhow::{Context, Result, ensure};

pub struct Upgrade {
    pub table: Vec<[f32; 10]>,
    pub level: [f32; 3],
    pub stat_weights: [f32; 6],
    pub correction_grade: [i32; 6],
    pub amplification: Vec<[i32; 4]>,
    pub fields: ItemFields,
}
pub struct AmplifyItem {
    pub mapping: Vec<(u8, String)>,
    pub by_level: f32,
    pub rarity: [f32; 6],
    pub equip_level: i32,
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
            table,
            level,
            stat_weights,
            correction_grade,
            amplification,
            fields,
        })
    }
}

impl AmplifyItem {
    /// 45FDF0 按实例选项、稀有度、部位查询，基础值来自实例本身。
    pub fn load(archive: &Archive) -> Result<Self> {
        let fields = ItemFields::parse(&archive.read("etc/amplifyitem.etc")?)?;
        let mut mapping = vec![];
        for pair in fields.args("[option mapping table]").chunks(2) {
            ensure!(pair.len() == 2, "invalid amplification option");
            mapping.push((pair[1].parse()?, pair[0].to_ascii_lowercase()));
        }
        Ok(Self {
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
