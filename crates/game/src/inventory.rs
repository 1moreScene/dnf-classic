//! 物品库存实例与分配计划。原类型、槽段、容量及证据边界见 docs/resources/inventory-grant.md。
use anyhow::{Result, bail, ensure};
use dnf_protocol::inventory::Item;
use dnf_pvf::{
    Archive,
    equipment::{Catalog, ItemFields},
};
use std::collections::BTreeMap;

pub struct Destination {
    pub space: u8,
    pub slots: std::ops::Range<u16>,
    pub stack_limit: u32,
    pub stackable: bool,
    pub extra_stacks: Option<std::ops::Range<u16>>,
}

impl Destination {
    /// 486720 的物品分栏与三至八号快捷槽共用真实空间，交换两端均须满足各自的物品类型。
    pub fn accepts(&self, space: u8, slot: u16) -> bool {
        space == self.space
            && (self.slots.contains(&slot)
                || self
                    .extra_stacks
                    .as_ref()
                    .is_some_and(|range| range.contains(&slot)))
    }
}

/// 483B40 先查 EQU，再查 STK，装扮、普通物品与宠物保持原空间编号。
pub fn template(
    catalog: &Catalog,
    archive: &Archive,
    id: u32,
    additional: u32,
    selection: u16,
) -> Result<(u8, Item)> {
    let mut item = Item {
        id,
        ..Default::default()
    };
    if let Some(equ) = catalog.0.get(&id) {
        if let Some(avatar) = &equ.avatar {
            catalog.1.validate(avatar, selection, &[])?;
            item.durability = selection;
            return Ok((1, item));
        }
        ensure!(selection == 0, "普通装备没有装扮选择属性");
        item.additional = additional;
        item.durability = equ.max_durability.unwrap_or_default().try_into()?;
        let fields = catalog.item_info(archive, id)?;
        item.sealed = u8::from(matches!(
            fields.value("[attach type]"),
            "[sealing]" | "[sealing trade]"
        ));
        return Ok((if equ.slot >= 19 { 7 } else { 0 }, item));
    }
    ensure!(
        selection == 0 && additional == 0,
        "堆叠物品不使用装备品质和选择属性"
    );
    let fields = catalog.item_info(archive, id)?;
    item.additional = 1;
    Ok((
        if matches!(fields.value("[stackable type]"), "[creature]" | "[feed]") {
            7
        } else {
            0
        },
        item,
    ))
}

/// 只接入已有证据的物品槽段；未知类型与宠物实例生命周期不以消耗品回退。
pub fn destination(catalog: &Catalog, archive: &Archive, id: u32) -> Result<Destination> {
    if let Some(equ) = catalog.0.get(&id) {
        let (space, slots) = if equ.avatar.is_some() {
            (1, 0..105)
        } else if (9..19).contains(&equ.slot) {
            (0, 9..41)
        } else if (20..=22).contains(&equ.slot) {
            (7, 140..189)
        } else {
            bail!("宠物本体发放需要宠物实例及专用通知支持");
        };
        return Ok(Destination {
            space,
            slots,
            stack_limit: 1,
            stackable: false,
            extra_stacks: None,
        });
    }
    let fields = catalog.item_info(archive, id)?;
    let kind = fields.value("[stackable type]");
    let (space, slots) = match kind {
        "[material]" => (0, 73..105),
        "[material expert job]" => (0, 137..169),
        "[quest]" => (0, 105..137),
        "[avatar jewel]" => (0, 169..232),
        "[creature]" | "[feed]" => (7, 189..238),
        "[waste]"
        | "[recipe]"
        | "[throw]"
        | "[set]"
        | "[legacy]"
        | "[stackable legacy]"
        | "[etc]"
        | "[upgradable legacy]"
        | "[cera package]"
        | "[cera booster]"
        | "[booster]"
        | "[booster random]"
        | "[unlimited waste]"
        | "[quest receive]"
        | "[unlimited etc]"
        | "[disguise]"
        | "[expert town potion]"
        | "[global effect]"
        | "[contract]" => (0, 41..73),
        _ => bail!("未证实的背包分栏 {kind}，不能发放此物品"),
    };
    let extra_stacks = (space == 0 && matches!(slots.start, 41 | 73 | 137)).then_some(3..9);
    Ok(Destination {
        space,
        slots,
        stack_limit: stack_limit(&fields)?,
        stackable: true,
        extra_stacks,
    })
}

/// 8D8DA3 从 [stack limit] 写入 +218；8E6665 的缺省值为一百万。
fn stack_limit(fields: &ItemFields) -> Result<u32> {
    let limit = fields.number("[stack limit]").unwrap_or(1_000_000);
    ensure!(limit > 0, "无效的 [stack limit]");
    Ok(limit.try_into()?)
}

/// 先填同类型、同实例字段且未满的堆叠，再按 486720 的升序寻找空格；容量不足不产生部分计划。
pub fn plan(
    destination: &Destination,
    template: &Item,
    amount: u32,
    current: &BTreeMap<u16, Item>,
) -> Result<Vec<Item>> {
    ensure!(amount > 0, "物品数量必须大于零");
    let mut remaining = amount;
    let mut result = Vec::new();
    if destination.stackable {
        for (&slot, item) in current.iter().filter(|(slot, _)| {
            destination.slots.contains(slot)
                || destination
                    .extra_stacks
                    .as_ref()
                    .is_some_and(|range| range.contains(slot))
        }) {
            let expected = Item {
                slot,
                additional: item.additional,
                ..template.clone()
            };
            if item == &expected && item.additional > 0 && item.additional < destination.stack_limit
            {
                let count = remaining.min(destination.stack_limit - item.additional);
                result.push(Item {
                    additional: item.additional + count,
                    ..item.clone()
                });
                remaining -= count;
                if remaining == 0 {
                    break;
                }
            }
        }
    }
    for slot in destination.slots.clone() {
        if remaining == 0 {
            break;
        }
        if current.contains_key(&slot) {
            continue;
        }
        let count = remaining.min(destination.stack_limit);
        result.push(Item {
            slot,
            additional: if destination.stackable {
                count
            } else {
                template.additional
            },
            ..template.clone()
        });
        remaining -= count;
    }
    ensure!(remaining == 0, "背包空间不足");
    Ok(result)
}
