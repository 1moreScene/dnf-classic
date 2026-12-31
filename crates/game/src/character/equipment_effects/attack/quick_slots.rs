//! 5A5210、5A3270、5A5250。快捷栏变更只登记一次，战斗帧在原检查时刻消费最后一份快照。
use dnf_pvf::equipment::change_status as stat;
use super::{AttackInstances, Class};
use crate::numeric::truncate_i32;
use dnf_protocol::{
    inventory::{CNRDInventory, QUICK_ITEM_SLOTS},
    player::EquippedItem,
};
use dnf_pvf::equipment::{Catalog, ChangeStatus};

const SLOTS: usize = (QUICK_ITEM_SLOTS.end - QUICK_ITEM_SLOTS.start) as usize;

#[derive(Debug)]
pub(super) struct QuickSlots {
    slot: u8,
    item: u32,
    additional: u32,
    ids: [u32; SLOTS],
    count: u8,
    checked: i32,
    dirty: bool,
}

impl QuickSlots {
    /// 5A5213 将间隔写入 +808。重复详情不重置时钟，同编号另一品质的武器重新挂接。
    pub(super) fn install(previous: Option<Self>, item: &EquippedItem, now: i32) -> Self {
        previous
            .filter(|v| (v.slot, v.item, v.additional) == (item.slot, item.id, item.additional))
            .unwrap_or(Self {
                slot: item.slot,
                item: item.id,
                additional: item.additional,
                ids: [0; SLOTS],
                count: 0,
                checked: now,
                dirty: false,
            })
    }

    /// 仅在库存提交时比较六个编号。跳过无变动的时段，不在每个间隔重查 EQU。
    fn inventory_changed(&mut self, inventory: &CNRDInventory) {
        let bag = inventory.spaces.get(&0);
        let mut ids = [0; SLOTS];
        for (id, slot) in ids.iter_mut().zip(QUICK_ITEM_SLOTS) {
            *id = bag.and_then(|b| b.get(&slot)).map_or(0, |item| item.id);
        }
        if self.ids == ids {
            return;
        }
        self.ids = ids;
        self.dirty = true;
    }

    /// 5A32D1 转 CNRDEquipment，按 +18 返回值的 +4C 和 +F8 的 +4 去重，不检查部位和耐久。
    fn count_types(&self, catalog: &Catalog) -> u8 {
        let mut kinds = [0; SLOTS];
        let mut n = 0;
        for id in self.ids {
            let Some(equ) = catalog.0.get(&id).filter(|v| v.allows_job(0)) else {
                continue;
            };
            // 8CAD16 缺省为零。装扮和宠物不在主背包快捷栏。
            let kind = equ
                .parameters
                .as_ref()
                .and_then(|p| p.sub_type)
                .unwrap_or_default();
            // 5A5290 只比较鬼剑士的子类型零，重复的短剑分别计格。
            if self.item == 27115 {
                n += usize::from(equ.slot == 9 && kind == 0);
            } else if !kinds[..n].contains(&kind) {
                kinds[n] = kind;
                n += 1;
            }
        }
        n as u8
    }

    /// 5A3439 只读实际武器 +FC 的 +90。先整型乘种数，再乘 D1CAE4 的单精度 0.1，向零截断。
    pub(super) fn changes(&self, physical: i32, changes: &mut Vec<ChangeStatus>) {
        let rate = if self.item == 27115 {
            0.05_f32
        } else {
            0.1_f32
        };
        let product = physical.wrapping_mul(i32::from(self.count));
        let value = truncate_i32(f64::from(product) * f64::from(rate));
        if value != 0 {
            changes.push(crate::global::status::CreateChangeStatus(stat::PHYSICAL_ATTACK, false, value as f32));
        }
        // 按万剑之王的说明，每把短剑固定增加 0.5 个百分点。10 的固定单位为千分之一。
        if self.item == 27115 && self.count != 0 {
            changes.push(crate::global::status::CreateChangeStatus(
                stat::ATTACK_SPEED,
                false,
                5. * f32::from(self.count),
            ));
        }
    }

    /// 只在生效格数变化时通知投影与组队通道。
    fn set_count(&mut self, count: u8) -> bool {
        std::mem::replace(&mut self.count, count) != count
    }
}

impl AttackInstances {
    /// 装备工厂同时供属性采集与运行时挂接使用，避免另建编号表。
    pub(crate) fn uses_quick_slots(id: u32) -> bool {
        matches!(
            Class::factory(id),
            Some(Class::SelectionOfSoldoros | Class::KingOfSwords)
        )
    }

    /// 背包通知、首次登录和穿戴重建共用。未穿戴对应装备时不访问库存。
    pub fn inventory_changed(&mut self, inventory: &CNRDInventory) {
        self.guard_rejected = false;
        if let Some(effect) = &mut self.quick_slots {
            effect.inventory_changed(inventory);
        }
    }

    /// 只消费待处理的变动。同种换位与同档替换不重装属性，也不产生对等消息。
    pub fn apply_quick_slots(&mut self, catalog: &Catalog, now: i32) -> bool {
        let Some(effect) = &mut self.quick_slots else {
            return false;
        };
        // 459E1B 从实际到期帧重新计时。空闲期只推进时钟，避免掉帧时提前套用下一次变更。
        if now.wrapping_sub(effect.checked) < 500 {
            return false;
        }
        effect.checked = now;
        if !std::mem::take(&mut effect.dirty) {
            return false;
        }
        let count = effect.count_types(catalog);
        effect.set_count(count)
    }

    /// 只发送实际穿戴来源和生效种类数，未到生效时刻的库存变化不能提前发送。
    pub fn quick_slot_state(&self) -> Option<(u8, u32, u32, u8)> {
        self.quick_slots
            .as_ref()
            .map(|v| (v.slot, v.item, v.additional, v.count))
    }

    /// 组队端用自己的穿戴记录重算，拒绝已换掉的实例、重复状态和超过实际格数的输入。
    pub fn receive_quick_slots(&mut self, slot: u8, item: u32, additional: u32, count: u8) -> bool {
        let Some(effect) = &mut self.quick_slots else {
            return false;
        };
        if (effect.slot, effect.item, effect.additional) != (slot, item, additional)
            || usize::from(count) > SLOTS
            || effect.count == count
        {
            return false;
        }
        effect.set_count(count)
    }
}
