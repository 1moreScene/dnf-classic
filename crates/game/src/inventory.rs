//! 物品库存实例与分配计划。原类型、槽段、容量及证据边界见 docs/resources/inventory-grant.md。
use anyhow::{Result, bail, ensure};
use dnf_protocol::inventory::Item;
use dnf_pvf::{
    Archive,
    equipment::{Catalog, Equipment},
};
use std::collections::BTreeMap;

/// 镶嵌只生成待提交的实例和按首次使用排序的堆栈余量，不直接改动库存。
pub struct EmblemPlan {
    pub sockets: Vec<u8>,
    pub remaining: Vec<(u16, u32)>,
    pub overwrite: bool,
}

impl EmblemPlan {
    /// 157 号窗与频道事务共用真实装扮、STK 孔色、原孔号和同堆叠数量校验。
    pub fn prepare<'a>(
        catalog: &Catalog,
        target: &Item,
        jewels: &[(dnf_protocol::avatar::Cell, u8)],
        stack: impl Fn(u16) -> Option<&'a Item>,
    ) -> Option<Self> {
        let avatar = catalog.0.get(&target.id)?.avatar.as_ref()?;
        if target.slot >= 105 || jewels.is_empty() || jewels.len() > 5 {
            return None;
        }
        let mut sockets = target.avatar_sockets.clone();
        let mut remaining = Vec::<(u16, u32)>::new();
        let mut used = 0u8;
        let mut overwrite = false;
        for &(cell, index) in jewels {
            let hole = dnf_pvf::equipment::avatar_sockets(&target.avatar_sockets)
                .ok()?
                .nth(index.into())?;
            let jewel = catalog.1.jewels.get(&cell.id)?;
            let item = stack(cell.slot)?;
            if used & (1 << index) != 0
                || hole.mask & jewel.mask == 0
                || hole.jewel == cell.id
                || !(169..232).contains(&cell.slot)
                || item.slot != cell.slot
                || item.id != cell.id
                || item.additional
                    > stack_limit(jewel.numbers.get("[stack limit]").copied()).ok()?
            {
                return None;
            }
            used |= 1 << index;
            overwrite |= hole.jewel != 0;
            let offset = usize::from(index) * 6 + 2;
            sockets[offset..offset + 4].copy_from_slice(&cell.id.to_le_bytes());
            if let Some((_, count)) = remaining.iter_mut().find(|(slot, _)| *slot == cell.slot) {
                *count = count.checked_sub(1)?;
            } else {
                remaining.push((cell.slot, item.additional.checked_sub(1)?));
            }
        }
        catalog
            .1
            .validate(avatar, target.durability, &sockets)
            .ok()?;
        Some(Self {
            sockets,
            remaining,
            overwrite,
        })
    }
}

/// 488B4F、4C74F4 和 4C760D 的部位、职业与普通等级限制，已穿戴行也复用这些校验。
pub fn check_worn(equipment: &Equipment, slot: u16, job: u8, level: u8) -> Result<()> {
    ensure!(slot == u16::from(equipment.slot), "wrong equipment slot");
    equipment.check_job(job)?;
    ensure!(
        u32::from(level) >= equipment.minimum_level.unwrap_or_default().max(1),
        "equipment level requirement"
    );
    Ok(())
}

/// 45E2B0 精确比较实例增幅选项，封装位、增幅基础值与强化等级不参与判断。
pub fn is_unpurified(enhance_type: u8) -> bool {
    enhance_type == 0x80
}

/// 4C7530..4C757D 仅在申请穿入时查询技能。缺失对象和零级均不允许穿入。
pub fn meets_required_skill(
    equipment: &Equipment,
    level: impl FnOnce(i32) -> Result<Option<i32>>,
) -> Result<bool> {
    let Some(id) = equipment.required_skill() else {
        return Ok(true);
    };
    // 4F26D8..4F26EF 拒绝越界编号，不能先转为网络字节而截断成另一个技能。
    Ok(
        (0..dnf_protocol::skill::SKILL_SLOT_COUNT as i32).contains(&id)
            && level(id)?.is_some_and(|value| value != 0),
    )
}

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
        stack_limit: stack_limit(fields.number("[stack limit]"))?,
        stackable: true,
        extra_stacks,
    })
}

/// 8D8DA3 从 [stack limit] 写入 +218；8E6665 的缺省值为一百万。
pub fn stack_limit(declared: Option<i32>) -> Result<u32> {
    let limit = declared.unwrap_or(1_000_000);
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
