//! STK 的材料、副职业材料与任务物品。文字由 ItemFields 解析，卡片能力由 Enchanter 注册。
use super::*;

#[derive(Debug, Default, Serialize)]
pub struct MaterialItem {
    pub usable_jobs: Vec<String>,
    pub attach_type: Option<String>,
    pub item_group_name: Option<String>,
    pub icon_mark: Option<Icon>,
    pub numbers: SortedMap<i32>,
    pub need_material: Option<(u32, u32)>,
    pub summon_apc: Option<[i32; 5]>,
}

impl MaterialItem {
    /// 8D8BB7、8D8BC2 按编号和数量保留兑换条件，不在持有或移动时执行扣料。
    pub(super) fn read(fields: &ItemFields) -> Result<Self> {
        let mut item = Self::default();
        let mut seen = BTreeSet::new();
        for f in &fields.0 {
            let tag = f.tag.as_str();
            ensure!(seen.insert(tag), "duplicate material field {tag}");
            let mut r = f.reader();
            match tag {
                "[name]" | "[name2]" | "[flavor text]" | "[explain]" => {
                    ensure!(f.text.is_some(), "missing text {tag}");
                }
                "[grade]"
                | "[rarity]"
                | "[weight]"
                | "[minimum level]"
                | "[price]"
                | "[value]"
                | "[finish point price]"
                | "[sub type]" => {
                    item.numbers.insert(tag.into(), r.integer()?);
                }
                "[attach type]" => item.attach_type = Some(r.string()?),
                "[item group name]" => item.item_group_name = Some(r.string()?),
                "[icon mark]" => item.icon_mark = Some(icon(&mut r)?),
                "[usable job]" => {
                    ensure!(f.closed && r.more(), "missing usable jobs");
                    while r.more() {
                        item.usable_jobs.push(job(&mut r, "[all]")?);
                    }
                }
                "[need material]" => {
                    let pair = (number(&mut r)?, number(&mut r)?);
                    ensure!(pair.0 > 0 && pair.1 > 0, "invalid material cost");
                    item.need_material = Some(pair);
                }
                "[summon apc]" => item.summon_apc = Some(r.integers()?),
                "[int data]" | "[string data]" | "[enchant]" => {
                    ensure!(
                        f.closed && fields.field("[enchant]").is_some(),
                        "invalid card section"
                    );
                    continue;
                }
                "[stackable type]" | "[icon]" | "[field image]" | "[stack limit]"
                | "[expiration date]" | "[move wav]" | "[cool time]" | "[cooltime group]" => {
                    continue;
                }
                _ => bail!("unsupported material field {tag}"),
            }
            ensure!(
                !r.more() && f.children.0.is_empty(),
                "invalid material field {tag}"
            );
        }
        ensure!(
            seen.contains("[name]") && !item.usable_jobs.is_empty(),
            "incomplete material"
        );
        Ok(item)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 缺失数量、字符串替代编号、重复字段和未闭合段都不能变成可入包的材料。
    #[test]
    fn malformed_material_declarations() -> Result<()> {
        let base = "[name] `test` [usable job] `[all]` [/usable job] [icon] `item.img` 0
                    [move wav] `SOUND` [stackable type] `[material]` 1";
        for suffix in [
            "[need material] 123",
            "[need material] `123` 2",
            "[need material] 123 0",
            "[need material] 123 1 [need material] 123 2",
            "[stack limit] -1",
            "[expiration date] `1`",
            "[summon apc] 1 2 3",
            "[string data] `[weapon]`",
        ] {
            let fields = ItemFields::parse(format!("{base} {suffix}").as_bytes())?;
            assert!(Stackable::read(String::new(), &fields).is_err(), "{suffix}");
        }
        Ok(())
    }
}
