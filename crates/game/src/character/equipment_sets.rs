//! 465390、4669D0、46B8CC 的普通装备套装实例计件与属性来源选择。
use anyhow::{Context, Result, ensure};
use dnf_protocol::player::EquippedItem;
use dnf_pvf::equipment::{Catalog, Equipment, EquipmentSet, SetAbility};
use serde::Serialize;

/// 保留实际承担档位的穿戴实例；拆除或损坏后从新快照重新选择。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SetAbilitySelection {
    pub item: u32,
    pub slot: u8,
    pub part_set: Option<i32>,
    pub count: usize,
}

/// 4F7A10：无最大耐久的装备不因当前耐久为零而损坏。
pub fn usable(equipment: &Equipment, item: &EquippedItem) -> bool {
    equipment.usable(item.durability)
}

/// 466AB7 的清单/主件资格只影响编号套装，不影响部位套装。
fn member(equipment: &Equipment) -> bool {
    equipment
        .parameters
        .as_ref()
        .is_some_and(|p| p.set.is_member())
        || equipment
            .avatar
            .as_ref()
            .is_some_and(|a| !a.set_items.is_empty() || a.set_master.is_some_and(|id| id != -1))
}

/// 以档位的原始来源查能力，不经主件说明查询替换成员本身的运行时表。
impl SetAbilitySelection {
    /// 套装更新和属性消费借用注册表；品质、强化不会改动套装声明。
    pub fn ability<'a>(&self, catalog: &'a Catalog) -> Result<&'a SetAbility> {
        let set = if let Some(id) = self.part_set {
            &catalog
                .1
                .part_sets
                .get(&id)
                .context("unknown equipment part set")?
                .set
        } else {
            &catalog
                .get(self.item)?
                .parameters
                .as_ref()
                .context("missing equipment parameters")?
                .set
        };
        set.abilities
            .get(&self.count)
            .context("missing selected set ability")
    }
}

/// 按实例计算整套和精确计件键；多个部件的原声明自然形成累计，不另行遍历所有低档。
pub fn collect(catalog: &Catalog, worn: &[EquippedItem]) -> Result<Vec<SetAbilitySelection>> {
    collect_sources(catalog, worn, false)
}

/// 46EC40 → 4F7960 使用套装类别和精确键，不读取常驻属性的 +77C 生效标志。
pub fn skill_data(catalog: &Catalog, worn: &[EquippedItem]) -> Result<Vec<SetAbilitySelection>> {
    collect_sources(catalog, worn, true)
}

/// 共用成员计数，分别保留 46B8CC 和 46EC40 两个原消费者的门条件。
fn collect_sources(
    catalog: &Catalog,
    worn: &[EquippedItem],
    skill_data: bool,
) -> Result<Vec<SetAbilitySelection>> {
    let mut slots = std::collections::BTreeSet::new();
    for item in worn {
        ensure!(
            slots.insert(item.slot),
            "duplicate equipment slot {}",
            item.slot
        );
        ensure!(
            catalog.get(item.id)?.slot == item.slot,
            "equipment slot mismatch"
        );
    }
    let mut selected = Vec::new();
    for item in worn.iter().filter(|item| (9..=18).contains(&item.slot)) {
        let equipment = catalog.get(item.id)?;
        if !skill_data && !usable(equipment, item) {
            continue;
        }
        let parameters = equipment
            .parameters
            .as_ref()
            .context("missing equipment parameters")?;
        let part_set = equipment.part_set_index.filter(|&id| id != -1);
        let (set, parts): (&EquipmentSet, Option<&dnf_pvf::equipment::EquipmentPartSet>) =
            if let Some(id) = part_set {
                let part = catalog
                    .1
                    .part_sets
                    .get(&id)
                    .context("unknown equipment part set")?;
                (&part.set, Some(part))
            } else {
                (&parameters.set, None)
            };
        if set.abilities.is_empty() {
            continue;
        }
        let full = set.abilities.contains_key(&0);
        if let Some(part) = parts {
            // 46A5E8：键零存在时只有 ETC 首部位承担整套；计件表则每件独立承担精确档位。
            if full && part.slots.first().is_none_or(|p| p.0 != item.slot) {
                continue;
            }
        } else if set.members.is_empty() {
            continue;
        }
        if skill_data && full {
            selected.push(SetAbilitySelection {
                item: item.id,
                slot: item.slot,
                part_set,
                count: 0,
            });
            continue;
        }
        let start = if full { 0 } else { item.slot };
        let usable_worn = worn
            .iter()
            .filter(|other| other.slot >= start)
            .filter_map(|other| {
                let e = &catalog.0[&other.id];
                usable(e, other).then_some((other, e))
            })
            .collect::<Vec<_>>();
        let (count, total) = if let Some(part) = parts {
            let count = part
                .slots
                .iter()
                .filter(|(slot, _)| {
                    usable_worn
                        .iter()
                        .any(|(other, e)| other.slot == *slot && e.part_set_index == part_set)
                })
                .count();
            (count, part.slots.len())
        } else {
            let count = set
                .members
                .iter()
                .filter(|&&id| {
                    usable_worn
                        .iter()
                        .any(|(other, e)| other.id == id && member(e))
                })
                .count();
            (count, set.members.len())
        };
        let key = if full {
            if count != total {
                continue;
            }
            0
        } else {
            count
        };
        if set.abilities.contains_key(&key) {
            selected.push(SetAbilitySelection {
                item: item.id,
                slot: item.slot,
                part_set,
                count: key,
            });
        }
    }
    selected.sort_by_key(|s| s.slot);
    Ok(selected)
}

#[cfg(test)]
include!("equipment_sets_test.rs");
