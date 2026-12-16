//! 46BC10、466FB0 的装备实例属性。所有抽取共用同一个显式品质种子。
use crate::{physics::round_coordinate, random::SeededRandom, skill::interpolate_level};
use anyhow::{Context, Result, ensure};
use dnf_pvf::{
    Archive,
    equipment::{ItemFields, OldEquipmentStatInfoList, PriceTable},
    parameter::EtcParameterDocument,
};

#[derive(Debug)]
pub struct StatRandomVariation {
    pairs: [[i32; 2]; 15],
    old: OldEquipmentStatInfoList,
}

// 顺序对应 108D7E0 起十五对百分比和上限。零属性不消耗随机数。
const GROUPS: [&[&str]; 15] = [
    &["[hp max]"],
    &["[mp max]"],
    &["[physical attack]"],
    &["[physical defense]"],
    &["[magical attack]"],
    &["[magical defense]"],
    &["[equipment physical attack]"],
    &["[equipment physical defense]"],
    &["[equipment magical attack]"],
    &["[equipment magical defense]"],
    &[
        "[fire resistance]",
        "[water resistance]",
        "[dark resistance]",
        "[light resistance]",
    ],
    &["[all elemental resistance]"],
    &[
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
        "[weakness resistance]",
        "[bleeding resistance]",
        "[haste resistance]",
        "[bless resistance]",
        "[element resistance]",
        "[confuse resistance]",
        "[hold resistance]",
    ],
    &["[all activestatus resistance]"],
    &[
        "[fire attack]",
        "[water attack]",
        "[dark attack]",
        "[light attack]",
    ],
];

impl StatRandomVariation {
    /// 44D3AE 顺序读取 30 个整数，保留百分比与上限的组合。
    pub fn load(archive: &Archive) -> Result<Self> {
        let doc = EtcParameterDocument::parse(&archive.read("etc/etcparameter.etc")?)?;
        let entries = &doc
            .declarations
            .iter()
            .rev()
            .find(|d| d.tag == "[stat random variation]")
            .context("missing [stat random variation]")?
            .values;
        ensure!(
            entries.len() == GROUPS.len() * 2,
            "invalid [stat random variation]"
        );
        let mut pairs = [[0; 2]; 15];
        for (pair, args) in pairs.iter_mut().zip(entries.chunks_exact(2)) {
            *pair = [args[0].integer()?, args[1].integer()?];
        }
        Ok(Self {
            pairs,
            old: OldEquipmentStatInfoList::load(archive)?,
        })
    }

    /// 45B5B0 从负幅度插值到正幅度。取余前完整推进 92B830，最后按 449F70 舍入。
    fn roll(seed: &mut SeededRandom, value: i32, [rate, cap]: [i32; 2]) -> Result<i32> {
        if value == 0 {
            return Ok(0);
        }
        // 45B63E 的 FILD/FIMUL 先乘为 x87 浮点，再写回单精度，不先做 i32 乘法。
        let product = (f64::from(value) * f64::from(rate)) as f32;
        let range = round_coordinate(product / 100.).min(cap) as f32;
        let sample = (seed.next_value() % 1000) as i32;
        let change = interpolate_level(-range, range, sample + 1, 1000)?;
        Ok(value.wrapping_add(round_coordinate(change as f32)))
    }

    /// 468E14 根据装备类型选择物攻与魔攻之和、物防或魔防。只计入非零武器攻击项。
    fn measure(&self, fields: &ItemFields, slot: u8) -> Option<(i32, i32)> {
        let groups: &[usize] = match slot {
            9 => &[6, 8],
            11..=15 => &[7],
            16..=18 => &[9],
            _ => return None,
        };
        let (mut base, mut cap) = (0, 0);
        for &index in groups {
            let value = fields.number(GROUPS[index][0]).unwrap_or_default();
            if slot == 9 && value == 0 {
                continue;
            }
            base += value;
            cap += self.pairs[index][1];
        }
        (slot != 9 || cap != 0).then_some((base, cap))
    }

    /// 466FB0 先抽取旧表非零项和属性强化，468F92 判级后再按 4693EA 补抽新增字段。
    pub fn apply(
        &self,
        fields: &mut ItemFields,
        id: u32,
        slot: u8,
        additional: u32,
    ) -> Result<Option<usize>> {
        if slot < 9 || slot == 19 {
            return Ok(None);
        }
        let mut seed = SeededRandom { seed: additional };
        let old = self.old.get(id);
        let base = self.measure(fields, slot);
        let mut quality = None;
        for deferred in [false, true] {
            if deferred && old.is_none() {
                break;
            }
            let mut index = 0;
            for (group, &pair) in GROUPS.iter().zip(&self.pairs) {
                for &tag in *group {
                    let later = old.and_then(|row| row.get(index)) == Some(&0);
                    index += 1;
                    if later == deferred
                        && let Some(v) = fields.number(tag)
                        && let Some(field) = fields.0.iter_mut().find(|f| f.tag == tag)
                    {
                        field.values[0] = Self::roll(&mut seed, v, pair)?.to_string();
                    }
                }
            }
            if !deferred && let Some((original, cap)) = base {
                let actual = self.measure(fields, slot).map_or(0, |v| v.0);
                quality = Some(equipment_quality(original, actual, cap));
            }
        }
        Ok(quality)
    }
}

/// 459D00 以基础值减去变化上限为起点，按原有的严格小于比较划分五档。
fn equipment_quality(base: i32, actual: i32, cap: i32) -> usize {
    if actual <= 5 || base < cap {
        return 2;
    }
    match actual - (base - cap) {
        ..=1 => 0,
        2..=5 => 1,
        6..=10 => 2,
        11..=14 => 3,
        _ => 4,
    }
}

/// 4843F0、484F50 先按价表首项千分率截断，再按当前和最大耐久折价。堆叠物品只显示单价。
pub fn sale_price(table: &PriceTable, fields: &ItemFields, durability: u16) -> Option<u32> {
    // 483F70 检查公共数据 +40 的积分价格，484070 检查实例的附着类型。
    if fields.value("[attach type]") == "[trade delete]"
        || fields.number("[finish point price]").unwrap_or_default() != 0
    {
        return None;
    }
    let value = fields
        .number("[value]")
        .filter(|&v| v != -1)
        .or_else(|| fields.number("[price]"))?;
    let mut amount = i64::from(value) * i64::from(table.ratios[0]) / 1000;
    if let Some(max) = fields.number("[durability]").filter(|&v| v > 0) {
        amount = amount * i64::from(durability) / i64::from(max);
    }
    u32::try_from(amount).ok().filter(|&v| v > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 459D00 的五档边界、低数值和小于变化上限的回退。
    #[test]
    fn quality_ranges() {
        let grades: Vec<_> = (2728..=2744)
            .map(|n| equipment_quality(2736, n, 8))
            .collect();
        assert_eq!(grades, [0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4]);
        assert_eq!(equipment_quality(13, 5, 8), 2);
        assert_eq!(equipment_quality(7, 8, 8), 2);
    }

    /// 价值回退、两次整数截断以及不能显示金币的附着类型与积分价格。
    #[test]
    fn sale_conditions() -> Result<()> {
        let table = PriceTable {
            ratios: [200, 150, 225],
            rows: vec![],
        };
        for (extra, expected) in [
            ("", Some(20)),
            ("[value] -1", Some(20)),
            ("[value] 0", None),
            ("[value] 19 [durability] 5", Some(2)),
            ("[finish point price] 1", None),
            ("[attach type] `[trade delete]`", None),
        ] {
            let fields = ItemFields::parse(format!("[price] 100 {extra}").as_bytes())?;
            assert_eq!(sale_price(&table, &fields, 4), expected, "{extra}");
        }
        Ok(())
    }
}
