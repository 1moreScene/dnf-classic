//! 914236 至 914899 读取的 etc/power.etc。单值和显式闭合的数组保持脚本次序。
use crate::{Archive, passive_object::declarations};
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;

/// 9147E1..91481C 的原表行。四个数值由 899610 按单精度读取，等级一取首项。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RandomBuffRow {
    pub kind: u8,
    pub percent: bool,
    pub amounts: [f32; 4],
}

#[derive(Debug)]
pub struct PowerRules {
    pub cost: u32,
    pub guild_level: u32,
    pub quest: u16,
    pub level: u16,
    pub age: u16,
    /// B1E7D0 的 +A0、+A4 为城镇号和区域号。
    pub dungeon_area: [u8; 2],
    /// B1EB18 将个人战点和规则表 +9C 比较。
    pub dungeon_points: u16,
    pub random_buffs: Vec<RandomBuffRow>,
    pub values: BTreeMap<String, Vec<i32>>,
}

impl PowerRules {
    /// 加入费用和要求在 A39B95、A39BE1 分别写入原 UI 的两个格式串。
    pub fn load(pvf: &Archive) -> Result<Self> {
        Self::parse(&pvf.read("etc/power.etc")?)
    }
    /// 保留战斗数组的有符号数，拒绝残缺行、错配结束段、重复定义及未知字段。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let mut iter = declarations(raw)?.into_iter();
        let mut values = BTreeMap::new();
        let mut random_buffs = Vec::new();
        loop {
            let row = iter.next().context("missing power parameter end")?;
            let tag = row.tag.as_str();
            let stride = match tag {
                "[power parameter end]" => {
                    ensure!(
                        row.values.is_empty() && iter.next().is_none(),
                        "trailing power data"
                    );
                    break;
                }
                "[power up noti time]" => 1,
                "[kill count effect range]" => 2,
                "[power up bonus]" => 10,
                "[random buff info]" => 6,
                "[power war dungeon info]" => {
                    ensure!(row.values.len() == 2, "invalid power dungeon info");
                    0
                }
                "[power join cost]"
                | "[power join guild level]"
                | "[power join quest]"
                | "[kill point to end power war]"
                | "[easy assault range]"
                | "[exp reward]"
                | "[ghost revival base time]"
                | "[respon penalty time]"
                | "[refresh power war process info]"
                | "[power up ratio]"
                | "[power up assault count]"
                | "[power up assault victory ratio]"
                | "[power up generate period]"
                | "[straight victories]"
                | "[abuser ban time]"
                | "[item initial cooltime]"
                | "[powerwar enter level limit]"
                | "[powerwar enter age limit]"
                | "[basic powerwar point]"
                | "[first grade bonus powerwar point]"
                | "[ranking bonus grade]"
                | "[ranking bonus decrease point]"
                | "[decrease powerwar point per day]"
                | "[required user powerwar point 4 dungeon]"
                | "[pc room bonus]"
                | "[powerwar point multiple number]"
                | "[time assault super power state on join powerwar]"
                | "[time assault super power state after powerwar]" => {
                    ensure!(row.values.len() == 1, "invalid power field {tag}");
                    0
                }
                _ => anyhow::bail!("unknown power field {tag}"),
            };
            if stride > 0 {
                let end = iter.next().context("unterminated power array")?;
                ensure!(
                    end.tag == tag.replacen('[', "[/", 1)
                        && end.values.is_empty()
                        && !row.values.is_empty()
                        && row.values.len().is_multiple_of(stride),
                    "invalid power array {tag}"
                );
            }
            if tag == "[random buff info]" {
                ensure!(random_buffs.is_empty() && row.values.len() == 8 * 6,
                    "invalid random buff table");
                for (index, fields) in row.values.chunks_exact(6).enumerate() {
                    let kind = fields[0].parse::<u8>()?;
                    ensure!(usize::from(kind) == index, "invalid random buff type");
                    let mut amounts = [0.; 4];
                    for (amount, value) in amounts.iter_mut().zip(&fields[2..]) {
                        *amount = value.parse::<f32>()?;
                        ensure!(amount.is_finite(), "invalid random buff amount");
                    }
                    random_buffs.push(RandomBuffRow {
                        kind,
                        percent: fields[1].parse::<i32>()? != 0,
                        amounts,
                    });
                }
                continue;
            }
            let v = row
                .values
                .iter()
                .map(|s| s.parse::<i32>())
                .collect::<Result<Vec<_>, _>>()?;
            ensure!(values.insert(row.tag, v).is_none(), "duplicate power field");
        }
        let field = |key: &str| {
            values
                .get(key)
                .and_then(|v| v.first())
                .copied()
                .with_context(|| format!("missing power field {key}"))
        };
        let gate = values.get("[power war dungeon info]").context("missing power war dungeon info")?;
        let [town, area] = gate.as_slice() else {anyhow::bail!("invalid power war dungeon gate")};
        Ok(Self {
            dungeon_area: [(*town).try_into()?, (*area).try_into()?],
            dungeon_points: field("[required user powerwar point 4 dungeon]")?.try_into()?,
            cost: field("[power join cost]")?.try_into()?,
            guild_level: field("[power join guild level]")?.try_into()?,
            quest: field("[power join quest]")?.try_into()?,
            level: field("[powerwar enter level limit]")?.try_into()?,
            age: field("[powerwar enter age limit]")?.try_into()?,
            random_buffs,
            values,
        })
    }
}

#[cfg(test)]
include!("power_test.rs");
