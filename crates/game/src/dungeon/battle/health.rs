//! 通知 29 的等级、MOB 能力表、地下城难度与怪物最终生命。
use crate::numeric::truncate_i32;
use anyhow::{Context, Result, ensure};
use dnf_pvf::{
    monster::{BaseParameter, MonsterDocument, MonsterTables},
    town::dungeon::{DungeonScript, Parameter},
};

#[derive(Clone, Copy, Debug)]
pub struct MonsterDifficulty {
    pub basis: i32,
    pub difficulty: u8,
    hp_bonus: Option<f32>,
}

impl MonsterDifficulty {
    /// 50CB00 和 9289E0 先查 DGN 的十三行，缺省时才按怪物实际等级取难度附表。
    pub fn new(script: &DungeonScript, difficulty: u8) -> Result<Self> {
        ensure!(difficulty < 4, "invalid difficulty");
        let basis = script.basis_level.context("missing dungeon basis level")?;
        ensure!(
            (1..=255).contains(&basis),
            "invalid dungeon basis level {basis}"
        );
        let hp_bonus = script.parameters.iter().find_map(|(_, param)| match param {
            Parameter::DifficultyBonus(rows) => Some(rows[4][usize::from(difficulty)]),
            _ => None,
        });
        Ok(Self {
            basis,
            difficulty,
            hp_bonus,
        })
    }

    /// 92810B 与 928A5D 先以单精度存回第一项乘积，第二项乘完才向零转换。
    fn apply(self, tables: &MonsterTables, level: i32, hp: i32) -> i32 {
        let d = usize::from(self.difficulty);
        let base = hp as f32 * tables.monster[4][d];
        let extra = self
            .hp_bonus
            .or_else(|| tables.levels[d].get(&level).map(|row| row[4]));
        truncate_i32(f64::from(base) * f64::from(extra.unwrap_or(1.)))
    }
}

/// 925B60 先检查是否有独立的领主 HP 项，再按原声明顺序只应用选中的一组。
pub(super) fn apply_abilities(
    doc: &MonsterDocument,
    values: &mut BaseParameter,
    boss: bool,
) -> Result<()> {
    let abilities = doc.ability_category()?;
    let use_boss = boss && abilities.iter().any(|a| a.index == 13);
    for a in abilities {
        let col = match a.index {
            2..=5 => a.index - 1,
            6..=9 => a.index + 1,
            10 if !use_boss => 5,
            13 if use_boss => 5,
            _ => continue,
        };
        let value = &mut values[col];
        *value = if a.multiply {
            // D15FF4 存的是 0.01f，直接除以 100 会改变整数边界上的结果。
            truncate_i32(f64::from(*value) * f64::from(a.amount) * f64::from(0.01_f32))
        } else {
            value.wrapping_add(a.amount / 100)
        };
    }
    Ok(())
}

/// 925800、925790 改写基础 HP，4BD2F0 在最终属性层叠加不死族倍率，7A6D60 读取上限。
pub(super) fn maximum_hp(
    tables: &MonsterTables,
    values: &BaseParameter,
    categories: &[usize],
    kind: u8,
    difficulty: Option<MonsterDifficulty>,
) -> Result<i32> {
    let mut hp = values[5];
    if let Some(difficulty) = difficulty {
        hp = difficulty.apply(tables, values[0], hp);
    }
    let factor = match kind {
        0 => 1.,
        1 => 1.5,
        2 => 3.,
        3 => 2.5,
        _ => anyhow::bail!("invalid map monster type {kind}"),
    };
    hp = truncate_i32(f64::from(hp) * factor);
    let mut rate = 1_f32;
    for &category in categories {
        if category == 7 {
            rate *= 1.2;
        }
    }
    Ok(truncate_i32(f64::from(hp as f32) * f64::from(rate)))
}

/// 495646 以本房随机数重置 BD3C00，926B40 从本怪物的元素表挑选名称前缀。
pub(super) fn champion_element(doc: &MonsterDocument, seed: u32) -> usize {
    let elements = doc.champion_elements();
    let roll = ((seed.wrapping_mul(0x343fd).wrapping_add(0x269ec3) >> 16) & 0x7fff) as usize;
    if elements.is_empty() {
        roll % 4 + 1
    } else {
        elements[roll % elements.len()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 逐步核对独立运行原映像生成的中间值，防止末尾倍率掩盖基表或截断偏差。
    #[test]
    fn native_hp() -> Result<()> {
        let pvf = dnf_pvf::Archive::open(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
            &dnf_pvf::KeyMaterial::default(),
        )?;
        let tables = MonsterTables::load(&pvf)?;
        let paths = MonsterDocument::paths(&pvf)?;
        let samples: Vec<serde_json::Value> = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/resources/evidence/monster-health.json"
        )))?;
        for row in samples {
            let n = |key: &str| row[key].as_i64().unwrap() as i32;
            let (_, doc) = MonsterDocument::load(&pvf, &paths, n("index") as u16)?;
            let mut values = tables.row(doc.ability_table()?, n("level"))?;
            assert_eq!(values[5], n("base"));
            let kind = n("kind") as u8;
            apply_abilities(&doc, &mut values, kind == 3)?;
            assert_eq!(values[5], n("modified"));
            let dgn = if row["override"].is_null() {
                DungeonScript::load(&pvf, 1)?
            } else {
                DungeonScript::parse(&pvf.read("dungeon/impossible/goblinkingdom.dgn")?)?
            };
            let difficulty = MonsterDifficulty::new(&dgn, n("difficulty") as u8)?;
            assert_eq!(
                difficulty.hp_bonus,
                row["override"].as_f64().map(|v| v as f32)
            );
            assert_eq!(difficulty.apply(&tables, values[0], values[5]), n("scaled"));
            assert_eq!(
                maximum_hp(&tables, &values, &doc.categories(), kind, Some(difficulty))?,
                n("hp")
            );
        }
        Ok(())
    }
}
