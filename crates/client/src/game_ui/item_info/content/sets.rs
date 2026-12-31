//! 119 号 CNRDSetItemInfoWindow。成员标色、计件数量、整套生效是三个不同的判断。
use super::*;

#[cfg(test)]
#[path = "sets/verification_test.rs"]
mod verification;

/// 4F7A10：有最大耐久的物品在当前耐久为零时不点亮成员名。
fn usable(c: &Catalog, worn: &WornItem) -> bool {
    c.0.get(&worn.id).is_some_and(|e| e.usable(worn.durability))
}

/// 9D6B35 比较实例。背包里的同编号副本不等于穿戴实例。
fn wearing(hit: &ItemHover, viewer: &Viewer) -> bool {
    hit.space == 3
        && hit.item.as_ref().is_some_and(|item| {
            viewer
                .equipped
                .iter()
                .any(|w| u16::from(w.slot) == hit.slot && w.id == item.id)
        })
}

/// 465310 先查部位套装，其次取本件的声明或 [set item master] 指向的 EQU。
pub(super) fn build(
    a: &Assets,
    font: &mut Font,
    c: &Catalog,
    f: &ItemFields,
    hit: &ItemHover,
    viewer: &Viewer,
    detailed: bool,
) -> Result<Option<InfoPage>> {
    let mut page = InfoPage::default();
    let mut members = vec![];
    let source;
    let count;
    let mut localized_title = None;
    let set = if let Some(key) = f.number("[part set index]").filter(|&n| n != -1) {
        let group =
            c.1.part_sets
                .get(&key)
                .context("unknown equipment part set")?;
        // 9D3ACA 按相同索引计数。9D70F3 独立按 ETC 列出的槽位取穿戴物并检查耐久。
        let matching = |w: &&WornItem| {
            c.0.get(&w.id)
                .is_some_and(|e| e.part_set_index == Some(key))
        };
        count = viewer.equipped.iter().filter(matching).count();
        // 装扮套装的 EQU 标题是英文常量，中文表在同组 *_name_cap 等键旁保留 *_set_name。
        if c.1.sets.contains_key(&key)
            && let Some((_, dnf_pvf::character::TextValue::Reference { table, key })) = group.slots.first()
            && let Some((prefix, _)) = key.rsplit_once("_name_")
        {
            localized_title = a.optional_script_text(&dnf_pvf::character::TextValue::Reference {
                table: *table,
                key: format!("{prefix}_set_name"),
            })?;
        }
        for (slot, name) in &group.slots {
            let worn = viewer
                .equipped
                .iter()
                .filter(matching)
                .any(|w| w.slot == *slot && usable(c, w));
            members.push((a.script_text(name)?, worn));
        }
        &group.fields
    } else {
        // 普通装备与属性结算共用注册表中的成员和主件。重读原 EQU 只取标题及能力正文。
        let Some(item) = hit.item.as_ref().and_then(|item| c.0.get(&item.id)) else {
            return Ok(None);
        };
        let master = if let Some(p) = &item.parameters {
            p.set
                .shared_master
                .filter(|id| viewer.equipped.iter().any(|w| w.id == *id))
                .or(p.set.master)
        } else {
            item.avatar
                .as_ref()
                .and_then(|a| a.set_master)
                .and_then(|id| id.try_into().ok())
        };
        let root_item = match master {
            Some(id) => c.get(id)?,
            None => item,
        };
        let ids = if let Some(p) = &root_item.parameters {
            &p.set.members
        } else if let Some(avatar) = &root_item.avatar {
            &avatar.set_items
        } else {
            return Ok(None);
        };
        if ids.is_empty() {
            return Ok(None);
        }
        let root = if let Some(id) = master {
            source = c.item_info(&a.pvf, id)?;
            &source
        } else {
            f
        };
        // 9D3B44 只按编号计件；9D6EC5 和 466AC6 对成员和整套效果另做损坏检查。
        let mut matched = 0;
        for &id in ids {
            let name = c.get(id)?.name.as_ref().context("unnamed set item")?;
            let worn = viewer.equipped.iter().find(|w| w.id == id);
            matched += usize::from(worn.is_some());
            members.push((a.script_text(name)?, worn.is_some_and(|w| usable(c, w))));
        }
        count = matched;
        root
    };
    let title = match localized_title {
        Some(name) => name,
        None => text(a, set, "[set name]")?,
    };
    header(&mut page, font, &title, "", GREEN)?;
    for (name, worn) in &members {
        page.wrap(font, name, if *worn { GREEN } else { GRAY })?;
    }
    page.rows += 1;
    // 8DDC17 整套写入键 0；9D72BD 同时要求主件标志已置位和正在查看穿戴实例。
    if let Some(field) = set.field("[set ability]") {
        let active = wearing(hit, viewer) && members.iter().all(|m| m.1);
        let color = if active { BLUE } else { GRAY };
        let ability = &field.children;
        attributes::lines(
            a,
            font,
            &mut page,
            ability,
            viewer,
            color,
            attributes::Section::FullSet,
        )?;
        let line = text(a, ability, "[fullset explain]")?;
        if !line.is_empty() {
            page.wrap(font, &line, color)?;
        } else {
            explain(
                a,
                font,
                &mut page,
                ability,
                ["[fullset basic explain]", "[fullset detail explain]"],
                detailed,
                color,
            )?;
        }
    } else {
        // 9D6910 按件数递增遍历存在的键。标题和效果分别使用两种激活色。
        let mut pieces = std::collections::BTreeMap::new();
        for field in set.0.iter().filter(|f| f.tag == "[piece set ability]") {
            let required: usize = field.values.first().context("missing set count")?.parse()?;
            pieces.insert(required, &field.children);
        }
        for (&required, ability) in pieces.range(1..=members.len()) {
            let active = count >= required;
            let color = if active { BLUE } else { GRAY };
            let label = format!("[{required}]{}", a.strings.getStr(0x4a6c)?);
            page.line(&label, if active { 0xff1eff96 } else { GRAY });
            attributes::lines(
                a,
                font,
                &mut page,
                ability,
                viewer,
                color,
                attributes::Section::Extra,
            )?;
            explain(
                a,
                font,
                &mut page,
                ability,
                ["[parameter basic explain]", "[parameter detail explain]"],
                detailed,
                color,
            )?;
        }
    }
    Ok(Some(page))
}
