//! 个人金库与各背包分栏之间的存取，复用公共的逐堆上限和实例比较。
use super::*;
use dnf_protocol::avatar::Cell;

/// SpecialRewardGrantRules.CargoRewardCapacity 使用绝对档位，重复奖励不累加。
pub fn cargo_reward_capacity(id: u32) -> Option<u16> {
    match id {
        50 => Some(24),
        57..=62 => Some(40 + (id as u16 - 57) * 16),
        68 => Some(72),
        110 => Some(40),
        415 => Some(56),
        _ => None,
    }
}

/// A27140 按容量选档，初始八格，后续每档增加十六格。
pub fn cargo_tier(capacity: u16) -> Option<u16> {
    let delta = capacity.checked_sub(8)?;
    (capacity <= 120 && delta.is_multiple_of(16)).then_some(delta / 16)
}

/// CharacterStore.Cargo 排除已绑定实例的宠物。未孵化的蛋仍能按 EQU 分栏存取。
pub fn cargo_item(catalog: &Catalog, archive: &Archive, id: u32) -> Option<Destination> {
    let rule = destination(catalog, archive, id).ok()?;
    (matches!(rule.space, 0 | 7)
        && !(rule.space == 7 && rule.slots == CREATURE_SLOTS
            && !matches!(catalog.0.get(&id)?.parameters.as_ref()?.sub_type, Some(1 | 2)))
        && rule.slots.start != 105
        && !dnf_pvf::equipment::is_tower_temporary_item(id))
        .then_some(rule)
}

/// 公会仓库跨角色转移要同时符合交易和金库规则。可交易装扮保留整段镶嵌数据，宠物仅允许交易用的蛋。
pub fn guild_cargo_item(catalog: &Catalog, archive: &Archive, item: &Item) -> Option<Destination> {
    if !transferable(&catalog.item_info(archive, item.id).ok()?, item) {
        return None;
    }
    let rule = destination(catalog, archive, item.id).ok()?;
    if rule.space == 1 {
        return (item.avatar_sockets.len() == 30).then_some(rule);
    }
    if rule.space == 7 && rule.slots == CREATURE_SLOTS
        && catalog.0.get(&item.id)?.parameters.as_ref()?.sub_type != Some(1)
    {
        return None;
    }
    cargo_item(catalog, archive, item.id)
}

/// 486980 实例重量。装备的 additional 是品质，堆叠物才乘数量。
pub fn item_grams(catalog: &Catalog, id: u32, amount: u32) -> Result<i32> {
    if let Some(equ) = catalog.0.get(&id) {
        return Ok(equ.weight);
    }
    let item = catalog
        .1
        .stackables
        .get(&id)
        .context("unknown weighted item")?;
    Ok(i32::try_from(i64::from(item.weight) * i64::from(amount))?)
}

pub const INITIAL_CARGO_LIMIT: i32 = 8000;

/// CFC78F 的首档上限八千克，后续档位使用有符号整数上限。
pub fn cargo_excess<'a>(
    catalog: &Catalog,
    capacity: u16,
    items: impl Iterator<Item = &'a Item>,
    incoming: u32,
    count: u32,
) -> Result<i64> {
    let limit = if capacity == 8 {
        INITIAL_CARGO_LIMIT
    } else {
        i32::MAX
    };
    let mut total = i64::from(item_grams(catalog, incoming, count)?);
    for item in items {
        total += i64::from(item_grams(catalog, item.id, item.additional)?);
    }
    Ok((total - i64::from(limit)).max(0))
}

impl Destination {
    /// 目标空间的自动分配范围。取出沿用分栏规则补充已有快捷堆，不向空快捷格发放。
    pub fn cargo_target(mut self, to: u8, capacity: u16) -> Option<Self> {
        if to == 2 {
            self.space = 2;
            self.carry_limit = None;
            self.slots = 0..capacity;
            self.extra_stacks = None;
        } else if self.space != to {
            return None;
        }
        Some(self)
    }

    /// 优先使用落点。余量再按原分栏补堆、寻找空格，仓库内部移动不影响第三格。
    pub fn cargo_plan(
        &self,
        source: &Item,
        amount: u32,
        dest: Cell,
        current: &BTreeMap<u16, Item>,
        internal: bool,
    ) -> Result<Option<Vec<Item>>> {
        if !self.accepts(self.space, dest.slot)
            || amount == 0
            || (!internal && amount > self.remaining_capacity(source.id, current.values()))
            || current.get(&dest.slot).map_or(0, |i| i.id) != dest.id
        {
            return Ok(None);
        }
        let mut first = Item {
            slot: dest.slot,
            ..source.clone()
        };
        let count = if let Some(target) = current.get(&dest.slot) {
            first.additional = target.additional;
            if !self.stackable || &first != target {
                return Ok(None);
            }
            amount.min(self.stack_limit.saturating_sub(target.additional))
        } else {
            if !self.stackable {
                return Ok((amount == 1).then_some(vec![first]));
            }
            first.additional = 0;
            amount.min(self.stack_limit)
        };
        if count == 0 {
            return Ok(None);
        }
        first.additional += count;
        let mut rows = vec![first];
        if amount > count {
            if internal {
                return Ok(None);
            }
            let mut used = current.clone();
            used.insert(dest.slot, rows[0].clone());
            let Some(rest) = try_plan(self, source, amount - count, &used)? else {
                return Ok(None);
            };
            rows.extend(rest);
        }
        Ok(Some(rows))
    }
}
