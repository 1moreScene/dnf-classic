//! 914236 至 914899 读取的 etc/power.etc。单值和显式闭合的数组保持脚本次序。
use crate::{Archive, passive_object::declarations};
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;

#[derive(Debug)]
pub struct PowerRules {
    pub cost: u32,
    pub guild_level: u32,
    pub quest: u16,
    pub level: u16,
    pub age: u16,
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
        Ok(Self {
            cost: field("[power join cost]")?.try_into()?,
            guild_level: field("[power join guild level]")?.try_into()?,
            quest: field("[power join quest]")?.try_into()?,
            level: field("[powerwar enter level limit]")?.try_into()?,
            age: field("[powerwar enter age limit]")?.try_into()?,
            values,
        })
    }
}

#[test]
/// 核对本地完整脚本，负数增益与两个入场参数不被截断。
fn power_rules() -> Result<()> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client/Script.pvf");
    if !path.is_file() {
        return Ok(());
    }
    let a = Archive::open(path, &Default::default())?;
    let p = PowerRules::load(&a)?;
    assert_eq!(
        (p.cost, p.guild_level, p.quest, p.level, p.age),
        (0, 1, 101, 40, 12)
    );
    assert_eq!(p.values["[random buff info]"][5], -20);
    assert_eq!(p.values["[power war dungeon info]"], [2, 7]);
    assert!(
        PowerRules::parse(b"[random buff info] 1 2 [/random buff info] [power parameter end]")
            .is_err()
    );
    Ok(())
}
