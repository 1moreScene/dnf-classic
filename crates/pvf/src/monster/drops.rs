//! 904BB8…905159 的物品区段。参考服 ReadDropSections 保留同名段与嵌套列表的顺序。
use super::MonsterDocument;
use anyhow::{Context, Result, ensure};

#[derive(Debug, Default)]
pub struct DropChoices(pub Vec<(u32, u32)>);

impl DropChoices {
    /// DropRules.SelectDrop 的累积区间不含右端点，权重不足时允许落空。
    pub fn select(&self, mut roll: u64) -> Option<u32> {
        for &(id, weight) in &self.0 {
            if roll < u64::from(weight) {
                return Some(id);
            }
            roll -= u64::from(weight);
        }
        None
    }

    /// 独立列表按权重和抽取，不套用普通物品的固定上限。
    pub fn total(&self) -> u64 {
        self.0.iter().map(|&(_, weight)| u64::from(weight)).sum()
    }
}

#[derive(Debug)]
pub struct IndependentDrop {
    pub item: u32,
    pub probability: [u32; 4],
    pub trials: [u32; 4],
    pub limit: u32,
    pub choices: Option<DropChoices>,
}

#[derive(Debug, Default)]
pub struct MonsterDrops {
    pub items: DropChoices,
    pub common_champion: DropChoices,
    pub super_champion: DropChoices,
    pub boss: DropChoices,
    pub specific: Option<(u32, DropChoices)>,
    pub death_tower: DropChoices,
    pub independent: Vec<IndependentDrop>,
}

/// DropNumber 用双精度读取非负值，检查范围后向零截断。
fn number(raw: &str) -> Option<u32> {
    let n = raw.parse::<f64>().ok()?;
    (0.0..=f64::from(u32::MAX)).contains(&n).then_some(n as u32)
}

/// DropNumbers 与 DropChoices 遇到非数字或奇数列时放弃整表，越界时跳过该对。
fn pairs(values: &[&str]) -> DropChoices {
    let (rows, tail) = values.as_chunks::<2>();
    if !tail.is_empty()
        || values
            .iter()
            .any(|x| !x.parse::<f64>().is_ok_and(f64::is_finite))
    {
        return DropChoices::default();
    }
    DropChoices(
        rows.iter()
            .filter_map(|[id, w]| Some((number(id)?, number(w)?)))
            .collect(),
    )
}

impl MonsterDocument {
    /// 904DD3、904F19 的嵌套表。闭合 list 后的值仍属于独立掉落，下一行可再次带表。
    fn independent_drops(&self) -> Result<Vec<IndependentDrop>> {
        let mut result = Vec::new();
        let mut rows = self.0.iter().peekable();
        while let Some(mut header) = rows.next() {
            if header.tag != "[independent drop]" {
                continue;
            }
            loop {
                let (groups, tail) = header.values.as_chunks::<11>();
                ensure!(
                    tail.is_empty(),
                    "incomplete independent drop at line {}",
                    header.line
                );
                for (i, group) in groups.iter().enumerate() {
                    let mut row = [0; 11];
                    for (dest, src) in row.iter_mut().zip(group) {
                        *dest = number(src).with_context(|| {
                            format!("invalid drop {src} at line {}", header.line)
                        })?;
                    }
                    let [item, a, b, c, d, one, two, three, four, limit, list] = row;
                    let choices = if list != 0 {
                        ensure!(
                            i + 1 == groups.len(),
                            "missing list after line {}",
                            header.line
                        );
                        let table = rows
                            .next_if(|r| r.tag == "[list]")
                            .with_context(|| format!("missing list after line {}", header.line))?;
                        let choices =
                            pairs(&table.values.iter().map(String::as_str).collect::<Vec<_>>());
                        ensure!(
                            choices.0.len() * 2 == table.values.len() && choices.total() > 0,
                            "invalid list at line {}",
                            table.line
                        );
                        header = rows
                            .next_if(|r| r.tag == "[/list]" || r.tag == "[list]")
                            .context("unclosed independent drop list")?;
                        Some(choices)
                    } else {
                        None
                    };
                    result.push(IndependentDrop {
                        item,
                        probability: [a, b, c, d],
                        trials: [one, two, three, four],
                        limit,
                        choices,
                    });
                }
                if groups.last().is_none_or(|g| number(&g[10]) == Some(0)) {
                    break;
                }
            }
        }
        Ok(result)
    }

    /// 参考服对同名普通表先拼接再成对读取，专用分母覆盖普通及怪物类型的抽取。
    pub fn drops(&self) -> Result<MonsterDrops> {
        let values = |tag: &str| {
            self.0
                .iter()
                .filter(|d| d.tag == tag)
                .flat_map(|d| d.values.iter().map(String::as_str))
                .collect::<Vec<_>>()
        };
        let special = values("[specific gen rate item]");
        let specific = match special.as_slice() {
            [bound, rest @ ..]
                if rest.len() >= 2
                    && rest
                        .iter()
                        .all(|x| x.parse::<f64>().is_ok_and(f64::is_finite)) =>
            {
                number(bound).filter(|n| *n > 0).map(|n| (n, pairs(rest)))
            }
            _ => None,
        };
        Ok(MonsterDrops {
            items: pairs(&values("[item]")),
            common_champion: pairs(&values("[common champion drop item]")),
            super_champion: pairs(&values("[super champion drop item]")),
            boss: pairs(&values("[boss drop item]")),
            death_tower: pairs(&values("[death tower item]")),
            specific,
            independent: self.independent_drops()?,
        })
    }
}
