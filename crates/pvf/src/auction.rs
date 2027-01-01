//! 8E9EA0 加载的拍卖行物品目录，保留原始职业顺序和两个名称。
use crate::{
    Archive, appearance,
    script::{Token, TokenKind, integer_value},
};
use anyhow::{Result, ensure};
use std::collections::BTreeMap;

#[derive(Debug, Default)]
pub struct Catalog(pub BTreeMap<u32, Entry>);

#[derive(Debug, Clone)]
pub struct Entry {
    pub rarity: u8,
    pub jobs: [u8; 6],
    pub level: u8,
    pub name: String,
    pub name2: String,
    pub category: u16,
}

impl Catalog {
    /// 966A82 先排除灰色水晶，966A8B..966AB7 对所有其余物品查询登记目录。
    pub fn can_list(&self, item: u32) -> bool {
        item != 4332 && self.0.contains_key(&item)
    }

    /// 44F8AB 使用固定路径。两个名称可含空格，空译名也占一列。
    pub fn load(archive: &Archive) -> Result<Self> {
        Self::parse(&archive.read("etc/iteminfo.dat")?)
    }

    /// 8E9F53..8E9FF9 每行读九个整数、两段字符串及末列分类。
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let tokens = appearance::tokens(raw)?;
        let (rows, tail) = tokens.as_chunks::<12>();
        ensure!(
            !rows.is_empty() && tail.is_empty(),
            "incomplete auction catalog"
        );
        let mut catalog = BTreeMap::new();
        let number = |t: &Token| -> Result<i32> {
            ensure!(t.kind == TokenKind::Atom, "expected auction integer");
            integer_value(&t.value)
        };
        let name = |t: &Token| -> Result<String> {
            ensure!(t.kind == TokenKind::Quoted, "expected auction name");
            Ok(t.value[1..t.value.len() - 1].to_owned())
        };
        for row in rows {
            let id = u32::try_from(number(&row[0])?)?;
            let mut jobs = [0; 6];
            for (flag, t) in jobs.iter_mut().zip(&row[2..8]) {
                *flag = u8::from(number(t)? != 0);
            }
            let entry = Entry {
                rarity: number(&row[1])?.try_into()?,
                jobs,
                level: number(&row[8])?.try_into()?,
                name: name(&row[9])?,
                name2: name(&row[10])?,
                category: number(&row[11])?.try_into()?,
            };
            ensure!(
                id != 0 && catalog.insert(id, entry).is_none(),
                "invalid or duplicate auction id {id}"
            );
        }
        Ok(Self(catalog))
    }
}

/// 966340 和参考服务的点券物品检查。上架选择与事务提交读取同一组物品属性。
pub fn requires_coupon(info: &crate::equipment::ItemFields) -> bool {
    [
        "[cash]",
        "[medal]",
        "[finish point price]",
        "[guild power war point]",
        "[user power war point]",
    ]
    .iter()
    .any(|tag| info.number(tag).unwrap_or(0) != 0)
}

/// AuctionCatalogRules.CategoryRanges 的父节点使用开区间，末级分类按编号相等判断。
pub fn category_matches(requested: u16, actual: u16) -> bool {
    let upper = match requested {
        u16::MAX | 10002 => return true,
        0 => 56,
        1 | 11 | 21 | 31 | 41 | 62 | 71 | 81 | 91 | 101 | 131 | 1000 => requested + 6,
        51 => 55,
        61 => 108,
        111 => 116,
        121 => 130,
        10000 => 10001,
        other => {
            for first in [140, 250, 350, 450, 550, 750] {
                if other == first {
                    return first < actual && actual < first + 98;
                }
                if [1, 16, 31, 46, 61, 76, 87]
                    .iter()
                    .any(|&offset| other == first + offset)
                {
                    return other < actual && actual < other + 10;
                }
            }
            return other == actual;
        }
    };
    requested < actual && actual < upper
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 核对职业数组、空名称、截断行及父分类上下界。
    #[test]
    fn auction_catalog() -> Result<()> {
        let mut c = Catalog::parse(b"16111 2 1 1 1 1 1 1 50 \x60A B\x60 \x60\x60 67")?;
        c.0.insert(4332, c.0[&16111].clone());
        assert!(c.can_list(16111));
        assert!(!c.can_list(4332));
        assert!(!c.can_list(63065));
        let v = &c.0[&16111];
        assert_eq!(
            (&*v.name, &*v.name2, v.level, v.rarity, v.jobs),
            ("A B", "", 50, 2, [1; 6])
        );
        assert!(Catalog::parse(b"16111 2").is_err());
        assert!(category_matches(62, v.category));
        assert!(!category_matches(62, 68));
        assert!(category_matches(837, 846));
        assert!(!category_matches(837, 847));
        Ok(())
    }
}
