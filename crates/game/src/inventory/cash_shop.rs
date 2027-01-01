//! 商城商品的客户端预览和服务器结算使用同一份 PVF 选择条件。
use super::{Archive, Catalog};
use anyhow::{Context, Result, ensure};
use dnf_protocol::cash_shop::CashSelection;
use dnf_pvf::{
    cash_shop::{CashGoods, Category},
    passive_object::declarations,
};

/// A87950 判断商城金库工具。礼包中的绝对扩容奖励 68、110、415 不走逐档购买。
pub fn is_cargo_upgrade(g: &CashGoods) -> bool {
    g.category == Category::Item && matches!(g.item, 4..=7 | 50 | 57..=62)
}

/// A87A30 按当前档位选货号，A879D0 选下一档物品。满档或容量未知时没有可售项。
pub fn cargo_offer(capacity: Option<u16>) -> Option<(u32, u32)> {
    const OFFERS: [(u32, u32); 7] = [
        (100063, 50),
        (100064, 57),
        (100065, 58),
        (100066, 59),
        (100067, 60),
        (100068, 61),
        (100069, 62),
    ];
    OFFERS.get(usize::from(super::cargo_tier(capacity?)?)).copied()
}

#[derive(Clone, Debug)]
pub struct Quote {
    pub gold: u32,
    pub cera: u32,
    pub days: u32,
    pub options: usize,
    pub sockets: [u16; 5],
}

/// AvatarShopRules.ReadAvatarPurchase 的期限从一开始，装扮的价格由 EQU 决定。
pub fn quote(catalog: &Catalog, g: &CashGoods) -> Option<Quote> {
    if let Some(period) = g.period {
        let av = catalog.0.get(&g.item)?.avatar.as_ref()?;
        let row = av.choices.get(usize::from(period.checked_sub(1)?))?;
        let [gold, medal, cera] = row.prices;
        if medal != 0 || !(0..=365).contains(&row.days) {
            return None;
        }
        return Some(Quote {
            gold: gold.try_into().ok()?,
            cera: cera.try_into().ok()?,
            days: row.days as u32,
            options: av.select_ability.len(),
            sockets: row.socket_plan().ok()?,
        });
    }
    let [gold, medal, cera] = g.price?;
    (medal == 0).then_some(Quote {
        gold,
        cera,
        days: 0,
        options: 0,
        sockets: [0; 5],
    })
}

impl Quote {
    /// 选择属性只在购买带选项的装扮时出现，非礼包不允许夹带额外选择。
    pub fn accepts(&self, g: &CashGoods, s: &CashSelection) -> bool {
        if g.category != Category::Package && (!s.item_options.is_empty() || !s.choices.is_empty())
        {
            return false;
        }
        let option = if self.options == 0 {
            s.option == u8::MAX
        } else {
            usize::from(s.option) < self.options
        };
        let duration = match g.period {
            Some(period) => s.period == period,
            None if g.category == Category::Coin => s.period == u8::MAX,
            None => matches!(s.period, 0 | u8::MAX),
        };
        option && duration
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Grant {
    pub id: u32,
    pub count: u32,
    pub days: u32,
}

/// PackageRewardRules.ReadPackageRewards 区分二元和带天数的三元组，任选组保留脚本顺序。
pub fn package(pvf: &Archive, catalog: &Catalog, id: u32) -> Result<(Vec<Grant>, Vec<Vec<Grant>>)> {
    let item = catalog
        .1
        .stackables
        .get(&id)
        .context("unregistered package")?;
    ensure!(item.kind == "[cera package]", "not a CERA package");
    let mut grants = vec![];
    let mut groups = vec![];
    let mut entries = declarations(&pvf.read(&item.path)?)?.into_iter();
    while let Some(row) = entries.next() {
        let tag = row.tag.as_str();
        let stride = match tag {
            "[package data]" | "[package data selection]" => 2,
            "[package data include usable period]" => 3,
            _ => continue,
        };
        let end = entries.next().context("missing package end")?;
        ensure!(
            end.tag == tag.replacen('[', "[/", 1)
                && end.values.is_empty()
                && row.values.len().is_multiple_of(stride),
            "invalid package data"
        );
        let mut rewards = vec![];
        for v in row.values.chunks_exact(stride) {
            let reward = Grant {
                id: v[0].parse()?,
                count: v[1].parse()?,
                days: if stride == 3 { v[2].parse()? } else { 0 },
            };
            ensure!(
                reward.id != 0
                    && reward.count > 0
                    && reward.count <= i32::MAX as u32
                    && reward.days <= 36500,
                "invalid reward"
            );
            rewards.push(reward);
        }
        if tag == "[package data selection]" {
            groups.push(rewards)
        } else {
            grants.extend(rewards)
        }
    }
    ensure!(
        !grants.is_empty() && grants.len() <= 100,
        "invalid package length"
    );
    Ok((grants, groups))
}

/// 递归展开子礼包。祖先只约束当前路径，每个自选组准确消费一条选择。
pub fn expand_package(
    archive: &Archive,
    catalog: &Catalog,
    entry: Grant,
    ancestors: &mut Vec<u32>,
    s: &mut CashSelection,
    grants: &mut Vec<Grant>,
) -> Result<()> {
    ensure!(
        grants.len() < 100 && ancestors.len() < 16 && entry.count <= i32::MAX as u32,
        "invalid reward size"
    );
    if !catalog
        .1
        .stackables
        .get(&entry.id)
        .is_some_and(|it| it.kind == "[cera package]")
    {
        grants.push(entry);
        return Ok(());
    }
    ensure!(
        entry.days == 0 && !ancestors.contains(&entry.id),
        "invalid nested package"
    );
    ancestors.push(entry.id);
    let (mut items, groups) = package(archive, catalog, entry.id)?;
    for (group, choices) in groups.iter().enumerate() {
        let pos = s
            .choices
            .iter()
            .position(|&(id, i, _)| id == entry.id && usize::from(i) == group)
            .context("missing choice")?;
        let idx = s.choices.remove(pos).2;
        items.push(*choices.get(usize::from(idx)).context("wrong choice")?);
    }
    for mut it in items {
        it.count = it
            .count
            .checked_mul(entry.count)
            .context("package overflow")?;
        expand_package(archive, catalog, it, ancestors, s, grants)?;
    }
    ancestors.pop();
    Ok(())
}
