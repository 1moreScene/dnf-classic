//! 物品库存实例与分配计划。原类型、槽段、容量及证据边界见 docs/resources/inventory-grant.md。
use anyhow::{Context, Result, bail, ensure};
use dnf_protocol::inventory::{
    ARTIFACT_SLOTS, CREATURE_CONSUMABLE_SLOTS, CREATURE_SLOTS, EQUIPMENT_SLOTS, Item, QUICK_ITEM_SLOTS,
};
mod creature;
pub use creature::{ArtifactBonuses, CreatureConsumable, allows_artifact};
use dnf_pvf::{
    Archive,
    equipment::{Catalog, Equipment, Stackable},
};
use std::collections::BTreeMap;

/// 5956A0 将三种药剂交给同一派生类。面值不在 STK 类型参数中，7518 采用中文版说明。
pub fn fatigue_recovery(id: u32, item: &Stackable) -> Option<u16> {
    match (item.kind.as_str(), id) {
        ("[etc]", 7456) => Some(12),
        ("[etc]", 7518) => Some(10),
        ("[expert town potion]", 2600026) => Some(30),
        _ => None,
    }
}

/// InventoryHandlers 对应的强化秘药编号。
pub const UPGRADE_POTION: u32 = 2600025;

/// InventoryHandlers 的城镇强化药只发送命令 47，效果时长由原服按秒指定。
pub fn upgrade_potion(id: u32, item: &Stackable) -> Option<i32> {
    (item.kind == "[expert town potion]" && id == UPGRADE_POTION).then_some(1_800_000)
}

/// 永久道具和补充复活币使用 32，专业药剂从 47 开始。
pub fn permanent_item(id: u32, item: &Stackable) -> bool {
    permanent_growth(id, item).is_some() || fatigue_recovery(id, item).is_some()
        || upgrade_potion(id, item).is_some()
}

/// PermanentItemRules.Entries 的原始增量。SP、经验取整点，属性石保留紧凑记录的十分位。
pub fn permanent_growth(id: u32, item: &Stackable) -> Option<(dnf_protocol::inventory::IncreaseEffect, u32)> {
    use dnf_protocol::inventory::IncreaseEffect::*;
    if item.kind == "[waste]" {
        return match id {
            42 => Some((RevivalCoin, 1)),
            7180 => Some((EventCoin, 1)),
            7181 => Some((EventCoin, 5)),
            _ => None,
        };
    }
    if item.kind != "[etc]" {
        return None;
    }
    Some(match id {
        // 5958A5 与 596BC7 汇合，PermanentItemRules.Entries 的效果 10。
        3 | 28 | 109 => (SkillReset, 0),
        1031 => (SkillPoints, 5),
        1034 => (Experience, 100),
        1035 => (Experience, 1_000),
        1036 => (Experience, 10_000),
        1037 => (Experience, 100_000),
        1038 => (SkillPoints, 20),
        1039 => (Strength, 50),
        1040 => (Intelligence, 50),
        1041 => (Vitality, 50),
        1042 => (Spirit, 50),
        1043 => (MaxHp, 250),
        1044 => (MaxMp, 250),
        1045 => (MoveSpeed, 10),
        1046 => (AllResistance, 10),
        _ => return None,
    })
}

/// 58A2E2、58A311 的两种城镇外观由频道和本机按同一 STK 转换。
pub fn disguise_target(item: dnf_pvf::equipment::DisguiseItem) -> dnf_protocol::town::Disguise {
    use dnf_protocol::town::Disguise;
    if item.npc { Disguise::Npc(item.target) } else { Disguise::Monster(item.target) }
}

/// 486370 的主背包首堆查找。锁定首堆时不能跳到后一堆。
pub fn permanent_item_source(
    data: &dnf_protocol::player::PlayerData,
    id: u32,
    item: &Stackable,
) -> Option<dnf_protocol::avatar::Cell> {
    let slot = data.inventory.first_stack(id)?.slot;
    checked_source(data, id, item, slot)
}

/// 47D902 → 48A57E → 489129 对补充复活币保留用户选中的槽。5AACD0 的城镇道具仍按首堆。
pub fn increase_status_source(
    data: &dnf_protocol::player::PlayerData,
    id: u32,
    item: &Stackable,
    selected: u16,
) -> Option<dnf_protocol::avatar::Cell> {
    if permanent_growth(id, item).is_some_and(|(effect, _)| effect.is_revival_coin()) {
        checked_source(data, id, item, selected)
    } else {
        permanent_item_source(data, id, item)
    }
}

/// 4C73F0 的公共资格、主背包槽位、道具编号和实例锁在选择来源后统一检查。
fn checked_source(
    data: &dnf_protocol::player::PlayerData,
    id: u32,
    item: &Stackable,
    slot: u16,
) -> Option<dnf_protocol::avatar::Cell> {
    let actor = data.current.as_ref()?;
    let source = data.inventory.item(0, slot)?;
    (source.id == id && source.additional > 0
        && item.meets_level_and_enabled(actor.level.into())
        && item.usable_jobs.get(actor.job as usize) == Some(&true)
        && stackable_destination(item).ok()?.accepts(0, slot)
        && data.item_lock(0, slot).is_none())
        .then_some(dnf_protocol::avatar::Cell { slot, id })
}

/// 绝对到期日与频道库存统一使用 Unix 秒。客户端仅预检，频道仍以自己的时钟为准。
pub fn unix_seconds() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |v| v.as_secs() as i64)
}

/// 背包按槽位顺序跨堆选取额外材料。无限道具保留本体，整个计划共用一份库存快照。
pub fn use_costs(
    bag: &dnf_protocol::inventory::CNRDInventory,
    slot: u16,
    item: &Stackable,
) -> Option<Vec<dnf_protocol::inventory::Material>> {
    use dnf_protocol::inventory::Material;
    let source = bag.item(0, slot)?;
    if source.additional == 0 { return None; }
    let mut rows = Vec::new();
    if item.kind != "[unlimited waste]" {
        rows.push(Material {slot, id:source.id, amount:1});
    }
    if let Some(rule) = &item.consumable {
        for &(id, mut left) in &rule.costs {
            for (&slot, stack) in bag.spaces.get(&0)?.range(3..) {
                if stack.id != id || stack.additional == 0 { continue; }
                let amount = left.min(stack.additional);
                rows.push(Material {slot, id, amount});
                left -= amount;
                if left == 0 { break; }
            }
            if left != 0 { return None; }
        }
    }
    Some(rows)
}

/// 9BD830 的调级材料编号。
pub const KALEIDO: u32 = 15;

/// 58B8CB 和 9BDA96 使用 15。再核对实际注册路径，避免把同名礼盒当作调整箱。
pub fn is_kaleido(catalog: &Catalog, id: u32) -> bool {
    id == KALEIDO && catalog.1.stackables.get(&id).is_some_and(|s|
        s.path.eq_ignore_ascii_case("stackable/cash/box_kaleido.stk"))
}

/// 9BE0BB..9BE13D 检查主背包装备与满耐久。只有重封装模式才另查封装次数。
pub fn item_box_target(catalog: &Catalog, target: &Item) -> Result<(), i32> {
    if !dnf_protocol::inventory::equipment_bag_slot(target.slot) {
        return Err(0x69a);
    }
    let equ = catalog.0.get(&target.id).filter(|e| (9..=18).contains(&e.slot)).ok_or(0x69a)?;
    if equ.max_durability.unwrap_or_default() != i32::from(target.durability) {
        return Err(0x69b);
    }
    Ok(())
}

mod cargo;
pub mod commerce;
pub mod cash_shop;
pub mod convert;
pub use cargo::*;
mod booster;
pub use booster::*;
mod enchant;
pub use enchant::EnchantPlan;

/// 镶嵌只生成待提交的实例和按首次使用排序的堆栈余量，不直接改动库存。
pub struct EmblemPlan {
    pub sockets: Vec<u8>,
    pub remaining: Vec<(u16, u32)>,
    pub overwrite: bool,
}

impl EmblemPlan {
    /// 952980 与 219 共用目标判定。原版比较的是装扮等级，稀有克隆同样可用。
    pub fn drill_sockets(catalog: &Catalog, target: &Item) -> Option<Vec<u8>> {
        let equipment = catalog.0.get(&target.id)?;
        let avatar = equipment.avatar.as_ref()?;
        if target.slot >= 105 || equipment.slot >= 8 || avatar.integers.get("[grade]") != Some(&3)
            || target.avatar_sockets.iter().any(|&v| v != 0)
        {
            return None;
        }
        let plan = avatar.socket_plans().ok()?.into_iter().next()?;
        let sockets = dnf_pvf::equipment::empty_avatar_sockets(plan);
        catalog.1.validate(avatar, target.durability, &sockets).ok()?;
        Some(sockets)
    }

    /// 9A1470 使用主背包中一件生成器，不改变期限、选择属性和外观。
    pub fn drill(catalog: &Catalog, target: &Item, tool: &Item) -> Option<Self> {
        let stk = catalog.1.stackables.get(&tool.id)?;
        if tool.id != dnf_protocol::avatar::AVATAR_DRILL
            || !stackable_destination(stk).ok()?.accepts(0, tool.slot)
            || tool.additional > stack_limit(stk.stack_limit).ok()?
        {
            return None;
        }
        Some(Self {
            sockets: Self::drill_sockets(catalog, target)?,
            remaining: vec![(tool.slot, tool.additional.checked_sub(1)?)],
            overwrite: false,
        })
    }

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

/// 484490 → 4841F0 普通角色的装备等级要求，图标和穿戴共用。
fn meets_equipment_level(equipment: &Equipment, level: u8) -> bool {
    u32::from(level) >= equipment.minimum_level.unwrap_or_default().max(1)
}

/// 488B4F、4C74F4 和 4C760D 的部位、职业与普通等级限制，已穿戴行也复用这些校验。
pub fn check_worn(equipment: &Equipment, slot: u16, job: u8, level: u8) -> Result<()> {
    ensure!(slot == u16::from(equipment.slot), "wrong equipment slot");
    equipment.check_job(job)?;
    ensure!(
        meets_equipment_level(equipment, level),
        "equipment level requirement"
    );
    Ok(())
}

/// 45E2B0 中尚未净化的装备实例标记。
pub const UNPURIFIED: u8 = 0x80;

/// 45E2B0 精确比较实例增幅选项，封装位、增幅基础值与强化等级不参与判断。
pub fn is_unpurified(enhance_type: u8) -> bool {
    enhance_type == UNPURIFIED
}

/// 4C7530..4C757D 本机角色检查所需技能。缺失对象和零级均不满足条件。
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

/// 项目规则：普通装备损坏时禁止新穿入，图标与两端共用。装扮的选择项不作耐久解释。
/// 已穿戴记录仍由 check_worn 校验，损坏后保留原槽供卸下和修理。
pub fn meets_equip_requirements(
    equipment: &Equipment,
    durability: u16,
    level: impl FnOnce(i32) -> Result<Option<i32>>,
) -> Result<bool> {
    if dnf_protocol::inventory::equipment_wear_slot(equipment.slot) && !equipment.usable(durability) {
        return Ok(false);
    }
    meets_required_skill(equipment, level)
}

/// 角色 +45C → 4C73F0 的本机资格和项目的损坏限制。塔限制只作用于 STK，冷却和 +C4 另查。
pub fn meets_item_requirements(
    catalog: &Catalog,
    instance: &Item,
    job: u8,
    level: u8,
    pause: crate::character::state::PauseKind,
    tower: Option<bool>,
    has_creature: bool,
    skill_level: impl FnOnce(i32) -> Option<i32>,
) -> Result<bool> {
    if pause == crate::character::state::PauseKind::Full {
        return Ok(false);
    }
    let id = instance.id;
    if let Some(equipment) = catalog.0.get(&id) {
        return Ok(equipment.allows_job(job)
            && meets_equipment_level(equipment, level)
            && meets_equip_requirements(equipment, instance.durability, |index| Ok(skill_level(index)))?);
    }
    let item = catalog.1.stackables.get(&id).context("unregistered STK")?;
    // 4C7583..4C75EA 未穿戴宠物时排除 CNCreatureFeed 和编号 25 的 CNUsableStackable。
    Ok(dnf_pvf::equipment::meets_tower_item_limit(id, tower)
        && item.meets_level_and_enabled(i32::from(level))
        && item.usable_jobs.get(job as usize) == Some(&true)
        && (has_creature || (item.kind != "[feed]" && id != 25)))
}

#[derive(Clone)]
pub struct Destination {
    pub space: u8,
    pub slots: std::ops::Range<u16>,
    pub stack_limit: u32,
    /// 只有 STK 明示的数量限制才约束随身总数，缺省值仅限制单格。
    pub carry_limit: Option<u32>,
    pub stackable: bool,
    pub extra_stacks: Option<std::ops::Range<u16>>,
}

/// 自助领取目录和频道校验共用页签分类，实际入库仍按原槽段分配。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClaimCategory {
    Equipment,
    Consumable,
    Material,
    ExpertMaterial,
    Avatar,
    Emblem,
    Creature,
    CreatureConsumable,
}

impl ClaimCategory {
    /// 领取窗口和频道共用可输入数量的页签范围，副职材料仍逐件领取。
    pub fn allows_quantity(self) -> bool {
        matches!(self, Self::Consumable | Self::Material | Self::CreatureConsumable)
    }
}

impl Destination {
    /// 在目标空间的有效物品中累计同编号数量。快捷格、锁定和不同期限均占用额度。
    pub fn remaining_capacity<'a>(&self, id: u32, items: impl Iterator<Item = &'a Item>) -> u32 {
        let Some(limit) = self.carry_limit else {
            return u32::MAX;
        };
        items.filter(|item| item.id == id)
            .fold(limit, |left, item| left.saturating_sub(item.additional))
    }

    /// 仅向材料页开放普通地下城明确消耗的任务道具，实际发放仍使用任务栏。
    pub fn claim_category(&self, id: u32, tickets: &std::collections::BTreeSet<u32>) -> Option<ClaimCategory> {
        use ClaimCategory::*;
        // player_frames 中前三个编号对应金币、复活币和胜点，不能写入普通物品行。
        if id < u32::from(QUICK_ITEM_SLOTS.start) {
            return None;
        }
        match (self.space, self.slots.start) {
            (0, 9) => Some(Equipment),
            (0, 41) => Some(Consumable),
            (0, 73) => Some(Material),
            (0, 105) if tickets.contains(&id) => Some(Material),
            (0, 169) => Some(Emblem),
            (0, 137) => Some(ExpertMaterial),
            (1, 0) => Some(Avatar),
            (7, _) if self.slots == CREATURE_SLOTS || self.slots == ARTIFACT_SLOTS => Some(Creature),
            (7, _) if self.slots == CREATURE_CONSUMABLE_SLOTS => Some(CreatureConsumable),
            _ => None,
        }
    }

    /// 486720 的物品分栏与三至八号快捷槽共用真实空间，交换两端均须满足各自的物品类型。
    pub fn accepts(&self, space: u8, slot: u16) -> bool {
        space == self.space
            && (self.slots.contains(&slot) || (space == 0 && QUICK_ITEM_SLOTS.contains(&slot)))
    }
}

/// NPC 分解机与玩家分解商店共用 EQU 绑定、禁用内容及宠物装备限制。
pub fn can_disjoint(fields: &dnf_pvf::equipment::ItemFields, space: u8) -> bool {
    let kind = fields.value("[equipment type]");
    matches!(
        fields.value("[attach type]"),
        "" | "[free]" | "[trade]" | "[sealing]" | "[sealing trade]"
    ) && !kind.is_empty()
        && !fields.args("[impossible contents]").iter()
            .any(|s| matches!(s.as_str(), "disjoint" | "[disjoint]"))
        && (space != 7 || matches!(kind, "[artifact red]" | "[artifact blue]" | "[artifact green]"))
}

/// 483B40 先查 EQU，再查 STK，装扮、普通物品与宠物保持原空间编号。
pub fn template(
    catalog: &Catalog,
    archive: &Archive,
    id: u32,
    additional: u32,
    selection: u16,
) -> Result<(u8, Item)> {
    template_with_sockets(catalog, archive, id, additional, selection, None)
}

/// 单件商品使用实际销售行，礼包与普通发放按永久方案创建。显式无孔与未指定方案分开。
pub fn template_with_sockets(
    catalog: &Catalog,
    archive: &Archive,
    id: u32,
    additional: u32,
    selection: u16,
    sockets: Option<[u16; 5]>,
) -> Result<(u8, Item)> {
    let mut item = Item {
        id,
        ..Default::default()
    };
    if let Some(equ) = catalog.0.get(&id) {
        if let Some(avatar) = &equ.avatar {
            let plan = match sockets {
                Some(plan) => plan,
                None if avatar.integers.get("[usable period]").is_some()
                    || avatar.integers.get("[expiration date]").is_some_and(|&v| v > 0) => [0; 5],
                None => avatar.permanent_socket_plan()?,
            };
            item.avatar_sockets = dnf_pvf::equipment::empty_avatar_sockets(plan);
            catalog.1.validate(avatar, selection, &item.avatar_sockets)?;
            item.durability = selection;
            return Ok((1, item));
        }
        ensure!(selection == 0, "普通装备没有装扮选择属性");
        // CharacterItem.ItemAdditionalInfo 在尚未分配宠物编号时使用单件数量。
        item.additional = if equ.slot == 19 { 1 } else { additional };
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
    let dest = destination(catalog, archive, id)?;
    item.additional = 1;
    Ok((dest.space, item))
}

/// 483B40 的空间与 97276F 的槽段。蛋、本体同栏，孵化时保留原槽号。
pub fn destination(catalog: &Catalog, _archive: &Archive, id: u32) -> Result<Destination> {
    if let Some(equ) = catalog.0.get(&id) {
        let (space, slots) = if equ.avatar.is_some() {
            (1, 0..105)
        } else if (9..19).contains(&equ.slot) {
            (0, EQUIPMENT_SLOTS)
        } else if equ.slot == 19 {
            (7, CREATURE_SLOTS)
        } else if (20..=22).contains(&equ.slot) {
            (7, ARTIFACT_SLOTS)
        } else {
            bail!("未登记的装备槽位 {}", equ.slot);
        };
        return Ok(Destination {
            space,
            slots,
            stack_limit: 1,
            carry_limit: None,
            stackable: false,
            extra_stacks: None,
        });
    }
    stackable_destination(catalog.1.stackables.get(&id).context("unregistered STK")?)
}

/// 发放、拾取和移动共用注册脚本中的主类型和上限，子类型及价格参数不改变分栏。
pub fn stackable_destination(item: &Stackable) -> Result<Destination> {
    let kind = item.kind.as_str();
    let (space, slots) = match kind {
        "[material]" => (0, 73..105),
        "[material expert job]" => (0, 137..169),
        "[quest]" => (0, 105..137),
        "[avatar jewel]" => (0, 169..232),
        "[creature]" | "[feed]" => (7, CREATURE_CONSUMABLE_SLOTS),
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
    // 发放时补充现有堆叠的范围独立于手动拖放。
    let extra_stacks =
        (space == 0 && matches!(slots.start, 41 | 73 | 137)).then_some(QUICK_ITEM_SLOTS);
    let limit = stack_limit(item.stack_limit)?;
    Ok(Destination {
        space,
        slots,
        stack_limit: limit,
        carry_limit: item.stack_limit.map(|_| limit),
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
    try_plan(destination, template, amount, current)?.context("背包空间不足")
}

/// 拾取需要区分容量不足与无效参数。先产生完整变更集，装不下时不交付任何行。
pub fn try_plan(
    destination: &Destination,
    template: &Item,
    amount: u32,
    current: &BTreeMap<u16, Item>,
) -> Result<Option<Vec<Item>>> {
    try_plan_with_merge(destination, template, amount, current, |_| Ok(true))
}

/// 先核对整个目标空间的携带量，再按来源检查能否补堆。不可合并的有效行不能从计数中剔除。
pub fn try_plan_with_merge(
    destination: &Destination,
    template: &Item,
    amount: u32,
    current: &BTreeMap<u16, Item>,
    mut can_merge: impl FnMut(u16) -> Result<bool>,
) -> Result<Option<Vec<Item>>> {
    ensure!(amount > 0, "物品数量必须大于零");
    if amount > destination.remaining_capacity(template.id, current.values()) {
        return Ok(None);
    }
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
            if item == &expected
                && item.additional > 0
                && item.additional < destination.stack_limit
                && can_merge(slot)?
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
    Ok((remaining == 0).then_some(result))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiscardKind {
    Destroy,
    Drop,
}

/// 邮件和副本掉落共用附着类型及封装状态判定。
pub fn transferable(info:&dnf_pvf::equipment::ItemFields,item:&Item)->bool {
    matches!(info.value("[attach type]"), "" | "[free]" | "[sealing trade]")
        || (info.value("[attach type]") == "[sealing]" && item.sealed != 0)
}

/// 9537CE 的普通地下城与塔共用交易和封装检查。频道拒绝的落地不能转成销毁。
pub fn discard_kind(
    catalog: &Catalog,
    archive: &Archive,
    item: &Item,
    dungeon: bool,
) -> Option<DiscardKind> {
    let dest = destination(catalog, archive, item.id).ok()?;
    // FitsMainBagSlot 只接受装备、消耗品、材料和副职业材料占用快捷槽。
    if !dest.accepts(0, item.slot)
        || (QUICK_ITEM_SLOTS.contains(&item.slot) && !matches!(dest.slots.start, 9 | 41 | 73 | 137))
        || matches!(item.id, 0 | 1199)
    {
        return None;
    }
    let info = catalog.item_info(archive, item.id).ok()?;
    // ReadItemCommerce 对未声明附着类型的材料使用 free。
    let attach = match info.value("[attach type]") {
        "" => "[free]",
        value => value,
    };
    if dungeon && transferable(&info, item) {
        // CanDropDungeonItem 允许堆叠品或具有有效类型的非称号装备。
        let allowed = info.number("[rarity]").unwrap_or_default() <= 2
            && (dest.stackable || !matches!(info.value("[equipment type]"), "" | "[title name]"));
        return allowed.then_some(DiscardKind::Drop);
    }
    matches!(attach, "[free]" | "[trade]" | "[sealing]" | "[sealing trade]")
        .then_some(DiscardKind::Destroy)
}
