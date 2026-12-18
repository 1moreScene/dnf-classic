//! A94E8D 从 Etc/NewCashShop.etc 读取商城货号。装备编号和商城货号不可互换。
use crate::{Archive, passive_object::declarations, script::integer_value};
use anyhow::{Context, Result, ensure};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Category {
    Avatar = 0,
    Coin = 1,
    Item = 2,
    Creature = 3,
    Package = 4,
    Premium = 5,
}

#[derive(Debug, PartialEq, Eq)]
pub struct CashGoods {
    pub category: Category,
    pub item: u32,
    pub count: u32,
    pub period: Option<u8>,
    pub price: Option<[u32; 3]>,
    pub name: Option<String>,
    pub sticker: u32,
    pub limit_group: u32,
    pub extra: Vec<i32>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct BonusRange {
    pub minimum: u32,
    pub maximum: u32,
    pub rewards: Vec<[u32; 3]>,
}

#[derive(Debug, Default)]
pub struct CashShopRules {
    pub npc_info: Vec<(String, i32)>,
    pub goods: BTreeMap<u32, CashGoods>,
    pub order: Vec<u32>,
    pub bonus: Vec<BonusRange>,
    pub gift_disallowance: BTreeSet<u32>,
    pub gift_only: BTreeSet<u32>,
    pub not_stackable_buy: BTreeSet<u32>,
    pub max_gift_count: u32,
    pub recommended: BTreeMap<u8, Vec<[i32; 9]>>,
    pub category_event_tag: [i32; 4],
}

impl CashShopRules {
    /// 8BC3A0 读取当前使用的目录，不合并 ori_newcashshop.etc。
    pub fn load(pvf: &Archive) -> Result<Self> {
        Self::parse(&pvf.read("etc/newcashshop.etc")?)
    }

    /// 8BC427..8BD143 的标记和列数。显式闭合段不能被下一段的数据补齐。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let mut doc = Self::default();
        let mut rows = declarations(raw)?.into_iter();
        let mut seen = BTreeSet::new();
        while let Some(row) = rows.next() {
            let tag = row.tag.as_str();
            ensure!(
                seen.insert(row.tag.clone()),
                "duplicate cash shop section {tag}"
            );
            if !matches!(tag, "[npc info]" | "[max gift count]") {
                let end = rows.next().context("missing cash shop end")?;
                ensure!(
                    end.tag == tag.replacen('[', "[/", 1) && end.values.is_empty(),
                    "unclosed {tag}"
                );
            }
            let v = &row.values;
            match tag {
                "[npc info]" => {
                    ensure!(v.len() == 14, "invalid cash NPC count");
                    for pair in v.chunks_exact(2) {
                        doc.npc_info
                            .push((pair[0].clone(), integer_value(&pair[1])?));
                    }
                }
                "[max gift count]" => {
                    ensure!(v.len() == 1, "invalid gift limit");
                    doc.max_gift_count = row.integer(0)?.try_into()?;
                }
                "[category event tag]" => {
                    ensure!(v.len() == 4, "invalid category event tags");
                    doc.category_event_tag = row.numbers()?;
                }
                "[gift disallowance]" | "[gift only]" | "[not stackable buy]" => {
                    let ids = match tag {
                        "[gift only]" => &mut doc.gift_only,
                        "[gift disallowance]" => &mut doc.gift_disallowance,
                        _ => &mut doc.not_stackable_buy,
                    };
                    for id in v {
                        ids.insert(id.parse()?);
                    }
                }
                "[recommended avatar list]" => {
                    ensure!(
                        v.len().is_multiple_of(10),
                        "missing recommended avatar slot"
                    );
                    for set in v.chunks_exact(10) {
                        let job = set[0].parse::<u8>()?;
                        ensure!(job < 6, "invalid recommended job");
                        let mut items = [-1; 9];
                        for (slot, s) in items.iter_mut().zip(&set[1..]) {
                            let key = integer_value(s)?;
                            if key != 0 {
                                *slot = key
                            }
                        }
                        doc.recommended.entry(job).or_default().push(items);
                    }
                }
                "[bonus item info]" => {
                    let mut it = v.iter();
                    while let Some(start) = it.next() {
                        let mut next = || -> Result<u32> {
                            Ok(it.next().context("truncated bonus")?.parse()?)
                        };
                        let minimum = start.parse()?;
                        let maximum = next()?;
                        ensure!(minimum <= maximum, "reversed bonus range");
                        let mut rewards = vec![];
                        for _ in 0..next()? {
                            rewards.push([next()?, next()?, next()?]);
                        }
                        ensure!(
                            rewards.iter().map(|r| u64::from(r[2])).sum::<u64>() == 1000,
                            "invalid bonus weights"
                        );
                        doc.bonus.push(BonusRange {
                            minimum,
                            maximum,
                            rewards,
                        });
                    }
                }
                _ => {
                    let (category, width) = match tag {
                        "[avatar]" => (Category::Avatar, 6),
                        "[coin]" => (Category::Coin, 9),
                        "[item]" => (Category::Item, 9),
                        "[creature]" => (Category::Creature, 9),
                        "[premium]" => (Category::Premium, 9),
                        "[package]" => (Category::Package, 10),
                        _ => anyhow::bail!("unknown cash shop section {tag}"),
                    };
                    ensure!(v.len().is_multiple_of(width), "incomplete {tag} row");
                    for fields in v.chunks_exact(width) {
                        doc.add(category, fields)?;
                    }
                }
            }
        }
        ensure!(!doc.goods.is_empty(), "empty cash shop");
        Ok(doc)
    }

    /// 按 CashShopRules.ReadCashGoods 跳过未上架占位和无价契约，重复货号只保留首条。
    fn add(&mut self, category: Category, v: &[String]) -> Result<()> {
        if v[0] == "-1" {
            return Ok(());
        }
        let id = v[0].parse::<u32>()?;
        let item = v[1].parse::<u32>()?;
        ensure!(id > 0 && item > 0, "invalid cash shop key");
        let (count, period, price, name, offset) = match category {
            Category::Avatar => (1, Some(v[2].parse()?), None, None, 3),
            Category::Package => (
                1,
                None,
                Some([v[2].parse()?, v[3].parse()?, v[4].parse()?]),
                Some(v[5].clone()),
                6,
            ),
            _ => (
                v[2].parse()?,
                None,
                Some([v[3].parse()?, v[4].parse()?, v[5].parse()?]),
                Some(v[6].clone()),
                7,
            ),
        };
        ensure!(count > 0, "invalid goods count");
        if category == Category::Premium && price == Some([0; 3]) {
            return Ok(());
        }
        let goods = CashGoods {
            category,
            item,
            count,
            period,
            price,
            name,
            sticker: v[offset].parse()?,
            limit_group: v[offset + 1].parse()?,
            extra: v[offset + 2..]
                .iter()
                .map(|t| integer_value(t))
                .collect::<Result<_>>()?,
        };
        if let std::collections::btree_map::Entry::Vacant(e) = self.goods.entry(id) {
            self.order.push(id);
            e.insert(goods);
        }
        Ok(())
    }
}

#[test]
/// 验证六类完整商品、负数占位、奖励范围、九部位推荐表和损坏输入。
fn cash_shop_catalog() -> Result<()> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client/Script.pvf");
    if !path.is_file() {
        return Ok(());
    }
    let a = Archive::open(path, &Default::default())?;
    let rules = CashShopRules::load(&a)?;
    assert_eq!(rules.goods.len(), 20725);
    assert_eq!(rules.goods[&120000].period, Some(1));
    assert_eq!(rules.goods[&100001].price, Some([0, 0, 1400]));
    assert_eq!(rules.goods[&80001031].extra, [-1, -1]);
    assert_eq!(rules.recommended.values().map(Vec::len).sum::<usize>(), 343);
    assert_eq!((rules.bonus.len(), rules.max_gift_count), (4, 10));
    assert!(rules.gift_only.contains(&100026));
    assert!(CashShopRules::parse(b"[avatar] 1 2 3 [/avatar]").is_err());
    assert!(CashShopRules::parse(b"[item] 1 2 3 4 5 6 `X` 7 8 [/coin]").is_err());
    Ok(())
}
