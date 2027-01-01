//! 拍卖行三层分类与两个搜索入口。目录名称同时保留 DAT 中的两个原名和本地词条。
use super::*;
use dnf_pvf::auction::{Catalog, category_matches};

#[derive(Debug, Clone, Default)]
pub(super) struct Conditions {
    pub name: String,
    pub level: [String; 2],
    pub enhance: [String; 2],
    pub group: [Option<u16>; 3],
    pub rarity: Option<u8>,
    pub category_chosen: bool,
    pub rarity_chosen: bool,
}

/// 95FD20、95F140。编号为原目录键，词条由跳表 95F7B8 → 95F690 映射。
pub(super) fn categories(parent: Option<u16>, root: bool) -> Vec<(u16, i32)> {
    if root {
        return vec![
            (0, 866),
            (61, 6282),
            (111, 6283),
            (121, 1040),
            (140, 21086),
            (250, 42154),
            (350, 42155),
            (450, 42156),
            (1000, 42054),
            (131, 3150),
            (10000, 40024),
        ];
    }
    let Some(key) = parent else { return vec![] };
    let sequence = |ids: &[i32]| {
        ids.iter()
            .enumerate()
            .map(|(i, &id)| (key + i as u16 + 1, id))
            .collect()
    };
    match key {
        0 => vec![(1, 5350), (11, 5351), (21, 5352), (31, 5353), (41, 5354)],
        1 => sequence(&[1004, 1005, 1006, 1007, 1009]),
        11 => sequence(&[1010, 1011, 1012, 1013, 1015]),
        21 => sequence(&[1016, 1017, 1018, 1019, 1020]),
        31 => sequence(&[1021, 1022, 1023, 1024, 1025]),
        41 => sequence(&[3580, 3581, 3582, 3583, 3584]),
        61 => vec![(62, 1026), (71, 1027), (81, 1028), (91, 1029), (101, 1030)],
        62 | 71 | 81 | 91 | 101 => sequence(&[996, 997, 998, 999, 23034]),
        111 => sequence(&[1001, 1003, 1002, 995]),
        121 => sequence(&[1040, 1046, 1047, 42153, 1048, 1049, 21513, 40024]),
        131 => sequence(&[3150, 42159, 42160, 42161, 42162]),
        1000 => sequence(&[42108, 42109, 42110, 42111, 42112]),
        140 | 250 | 350 | 450 => [5350, 5351, 5352, 5353, 5354, 42158]
            .into_iter()
            .enumerate()
            .map(|(i, id)| (key + 1 + i as u16 * 15, id))
            .collect(),
        _ if [140, 250, 350, 450]
            .iter()
            .any(|&k| key > k && key <= k + 76 && (key - k - 1) % 15 == 0) =>
        {
            sequence(&[
                23031, 23030, 23032, 23028, 23029, 23035, 42157, 23034, 23036,
            ])
        }
        _ => vec![],
    }
}

#[derive(Debug)]
pub(super) struct Directory {
    pub items: Catalog,
    names: std::collections::BTreeMap<u32, String>,
}

impl Directory {
    /// 按实际 EQU/STK 注册表加载，引用中文包的名称与物品说明共用。未翻译的保留原 DAT 名。
    pub fn load(assets: &Assets) -> Result<Self> {
        let items = Catalog::load(&assets.pvf)?;
        let cat = assets.equipped_catalog()?;
        let mut names = std::collections::BTreeMap::new();
        for (&id, entry) in &items.0 {
            let source = cat
                .0
                .get(&id)
                .and_then(|e| e.name.as_ref())
                .or_else(|| cat.1.stackables.get(&id).and_then(|s| s.name.as_ref()));
            let localized = source
                .map(|v| assets.optional_script_text(v))
                .transpose()?
                .flatten();
            let name = item_info::creature_text(assets, id, "name")?
                .or(localized)
                .unwrap_or_default();
            names.insert(
                id,
                format!("{}\n{}\n{}", name, entry.name, entry.name2).to_lowercase(),
            );
        }
        Ok(Self { items, names })
    }
}

impl Conditions {
    /// 上层选择变化时只清下级，避免把旧职业的第二级分类送去检索。
    pub fn options(&self, depth: usize) -> Vec<(u16, i32)> {
        categories(depth.checked_sub(1).and_then(|i| self.group[i]), depth == 0)
    }
    /// 下拉列表的第一项是全部，值由层级目录解析。
    pub fn select(&mut self, depth: usize, index: i32) {
        let selected = usize::try_from(index - 1)
            .ok()
            .and_then(|i| self.options(depth).get(i).copied());
        if depth == 0 {
            self.category_chosen = true;
        }
        self.group[depth..].fill(None);
        self.group[depth] = selected.map(|p| p.0);
    }
    /// 960400、960560 先将编辑框重写成十进制，等级的零值还会被清空。
    /// 等级按目录与 197 的字段类型读取，不再按当前版本封顶。强化保留原版范围。
    fn range(fields: &mut [String; 2], level: bool) -> Result<[Option<u8>; 2], i32> {
        let error = if level { 60100 } else { 60101 };
        let mut values = [None; 2];
        for (field, slot) in fields.iter_mut().zip(&mut values) {
            if field.is_empty() {
                continue;
            }
            let value = field.parse::<u8>().map_err(|_| error)?;
            if level && value == 0 {
                field.clear();
            } else {
                *field = value.to_string();
                *slot = Some(value);
            }
        }
        if let [lo, Some(hi)] = values
            && (lo.is_some_and(|v| v > hi) || (!level && hi > 99))
        {
            return Err(error);
        }
        Ok(values)
    }
    /// 有关键字的命令 196 只传物品键和强化、分类；其余条件必须先在目录过滤。
    pub fn search(&mut self, dir: &Directory) -> Result<Search, i32> {
        // 9603A0 和 96552D 以宽字符计数，长度不足两个时只能使用分类搜索。
        let term = if self.name.encode_utf16().count() >= 2 {
            self.name.to_lowercase()
        } else if self.group[0].is_some() {
            String::new()
        } else {
            return Err(60099);
        };
        let [lo, hi] = Self::range(&mut self.level, true)?;
        let [min, max] = Self::range(&mut self.enhance, false)?;
        let min_enhance = min.unwrap_or(0).min(31);
        let max_enhance = max.unwrap_or(31).min(31);
        let mut query = Search {
            min_enhance,
            max_enhance,
            ..Default::default()
        };
        if let Some(category) = self.group.iter().rev().flatten().next() {
            query.category = *category;
        }
        if let Some(rarity) = self.rarity {
            query.rarity = rarity;
        }
        if term.is_empty() {
            // 197 只在两端都留空时使用默认的 (0, 0)。显式上界要保留，仅填下界时覆盖协议全范围。
            if lo.is_some() || hi.is_some() {
                query.min_level = lo.unwrap_or(1);
                query.max_level = hi.unwrap_or(u8::MAX);
            }
        } else {
            // 196 只传物品键，由 9601B0 对应的目录筛选直接检查用户填写的两端。
            for (&id, item) in &dir.items.0 {
                if (query.rarity == 6 || item.rarity == query.rarity)
                    && lo.is_none_or(|l| item.level >= l)
                    && hi.is_none_or(|h| item.level <= h)
                    && category_matches(query.category, item.category)
                    && dir.names[&id].contains(&term)
                {
                    query.keys.push(id);
                    if query.keys.len() > MAX_KEYS {
                        return Err(60103);
                    }
                }
            }
            if query.keys.is_empty() {
                return Err(60102);
            }
        }
        Ok(query)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 分类查询区分不限等级和显式上界，检查 197 的实际收发字节。
    #[test]
    fn category_level_bounds() {
        let dir = Directory {
            items: Catalog::default(),
            names: Default::default(),
        };
        let mut form = Conditions::default();
        form.select(0, 1);
        for (values, expected) in [
            (["", ""], (0, 0)),
            (["000", "060"], (1, 60)),
            (["", "61"], (1, 61)),
            (["61", ""], (61, u8::MAX)),
            (["100", "255"], (100, 255)),
        ] {
            form.level = values.map(String::from);
            let search = form.search(&dir).unwrap();
            assert_eq!((search.min_level, search.max_level), expected);
            let request = Request::Search(search);
            let (opcode, body) = request.wire().unwrap();
            assert_eq!(opcode, AUCTION_SEARCH_BY_NO_ITEM_KEY);
            assert_eq!(Request::parse(opcode, &body).unwrap(), request);
        }
        for values in [["61", "60"], ["256", ""], ["", "256"]] {
            form.level = values.map(String::from);
            assert_eq!(form.search(&dir), Err(60100));
        }
    }

    /// 用独立目录验证高等级物品在名称检索中也按闭区间取键，不改正式 PVF。
    #[test]
    fn keyword_level_bounds() {
        let items = Catalog::parse(
            b"1 0 0 0 0 0 0 0 60 `item` `` 2
              2 0 0 0 0 0 0 0 61 `item` `` 2
              3 0 0 0 0 0 0 0 255 `item` `` 2",
        )
        .unwrap();
        let names = items
            .0
            .iter()
            .map(|(&id, e)| (id, e.name.clone()))
            .collect();
        let dir = Directory { items, names };
        let mut form = Conditions {
            name: "item".into(),
            ..Default::default()
        };
        for (values, keys) in [
            (["", ""], vec![1, 2, 3]),
            (["", "60"], vec![1]),
            (["", "61"], vec![1, 2]),
            (["61", ""], vec![2, 3]),
            (["255", "255"], vec![3]),
        ] {
            form.level = values.map(String::from);
            assert_eq!(form.search(&dir).unwrap().keys, keys);
        }
    }
}
