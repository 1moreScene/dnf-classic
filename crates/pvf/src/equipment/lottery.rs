//! LotteryRules 的袖珍罐奖池和 serverparameter.etc。权重保留原单位，末尾空余概率属于默认物品。
use super::{Catalog, ItemFields, Stackable};
use crate::{Archive, passive_object::declarations};
use anyhow::{Context, Result, ensure};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LotteryChoice {
    pub item: u32,
    pub count: u32,
}

pub struct LotteryRule {
    pub upgrade: bool,
    pub default: LotteryChoice,
    pub choices: Vec<(u32, LotteryChoice)>,
}

impl Stackable {
    /// 47D840、58A490 只给类型 6 和 12 打开袖珍罐窗口。
    pub fn lottery_window(&self) -> Option<u16> {
        match self.kind.as_str() {
            "[legacy]" => Some(51),
            "[upgradable legacy]" => Some(106),
            _ => None,
        }
    }
}

impl LotteryRule {
    /// ReadLotteryRule 对普通罐读单列默认值和二元组，可强化罐另读每项数量。
    pub fn read(catalog: &Catalog, archive: &Archive, id: u32) -> Result<Self> {
        let stk = catalog.1.stackables.get(&id).context("unknown lottery")?;
        stk.lottery_window().context("not a usable lottery")?;
        let fields = catalog.item_info(archive, id)?;
        Self::parse(fields.args("[int data]"), stk.kind == "[upgradable legacy]")
    }

    /// 原表中权重越界的旧样例必须整表拒绝，不影响其他 STK 的加载。
    fn parse(data: &[String], upgrade: bool) -> Result<Self> {
        let width = 1 + usize::from(upgrade);
        ensure!(
            data.len() >= width && (data.len() - width) % (width + 1) == 0,
            "invalid lottery size"
        );
        let choice = |row: &[String]| -> Result<LotteryChoice> {
            let item = row[0].parse()?;
            let count = if upgrade {
                row.last().unwrap().parse()?
            } else {
                1
            };
            ensure!(count > 0, "zero lottery count");
            Ok(LotteryChoice { item, count })
        };
        let default = choice(&data[..width])?;
        let mut choices = Vec::new();
        let mut total = 0u32;
        for row in data[width..].chunks_exact(width + 1) {
            total = total
                .checked_add(row[1].parse()?)
                .context("weight overflow")?;
            ensure!(total <= 100_000, "invalid lottery weight");
            choices.push((total, choice(row)?));
        }
        Ok(Self {
            upgrade,
            default,
            choices,
        })
    }

    /// SelectLotteryReward 使用严格小于，100000 仍然落入默认项。
    pub fn select(&self, roll: u32) -> LotteryChoice {
        self.choices
            .iter()
            .find(|(end, _)| roll < *end)
            .map_or(self.default, |v| v.1)
    }
}

pub struct LotteryParameters {
    bands: Vec<(u32, u8, u8)>,
    rarity: i32,
    level: u8,
    kinds: Vec<String>,
}

impl LotteryParameters {
    /// ReadLotteryUpgradeBands 要求各段覆盖全部万分位，强化等级不得超过属性字节的低五位。
    pub fn load(pvf: &Archive) -> Result<Self> {
        let rows = declarations(&pvf.read("etc/serverparameter.etc")?)?;
        let values = |key: &str| {
            rows.iter()
                .find(|r| r.tag == key)
                .map(|r| &r.values)
                .context("missing lottery parameter")
        };
        let data = values("[upgrade with legacy]")?;
        ensure!(data.len() % 3 == 0, "invalid upgrade bands");
        let mut total = 0u32;
        let mut bands = Vec::new();
        for row in data.chunks_exact(3) {
            let (min, max) = (row[0].parse()?, row[1].parse()?);
            total = total
                .checked_add(row[2].parse()?)
                .context("upgrade weight overflow")?;
            ensure!(
                min <= max && max <= 31 && total <= 10000,
                "invalid upgrade band"
            );
            bands.push((total, min, max));
        }
        ensure!(total == 10000, "incomplete upgrade bands");
        let number = |key| -> Result<i32> {
            let [value] = values(key)?.as_slice() else {
                anyhow::bail!("invalid {key}")
            };
            Ok(value.parse()?)
        };
        Ok(Self {
            bands,
            rarity: number("[notice legacy with rarity]")?,
            level: number("[notice legacy with upgrade]")?.try_into()?,
            kinds: values("[notice legacy with type]")?.clone(),
        })
    }

    /// 服务器先抽强化区间，再在该闭区间内等概率取值。
    pub fn band(&self, roll: u32) -> Option<std::ops::RangeInclusive<u8>> {
        self.bands.iter().find(|r| roll < r.0).map(|r| r.1..=r.2)
    }

    /// ShouldAnnounceLegacy 独立比较稀有度、强化等级和装扮类型。
    pub fn announce(&self, item: &ItemFields, level: u8) -> bool {
        let kind = item.value("[equipment type]");
        item.number("[rarity]").is_some_and(|n| n >= self.rarity)
            || level >= self.level
            || (kind.ends_with(" avatar]") && self.kinds.iter().any(|k| k == kind))
    }
}
