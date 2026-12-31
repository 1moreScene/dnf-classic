//! CNEquipmentGravity 的实例加成，和全套常驻能力独立。
use super::EquipmentBonuses;
use crate::inventory::item_grams;
use anyhow::Result;
use dnf_protocol::player::PlayerData;
use dnf_pvf::equipment::Catalog;

/// 597059 的工厂跳转到 59C29E 的已注册装备。名字中有 gravity 的项链没有进入此类。
fn gravity(id: u32) -> bool {
    matches!(
        id,
        10889
            | 10917
            | 12889
            | 12912
            | 14880
            | 14907
            | 16879
            | 16902
            | 18886
            | 18910
            | 27549
            | 27569
            | 29095
            | 29117
            | 32291
            | 32310
            | 33058
            | 33078
            | 35654
            | 35673
    )
}

/// 5A55E9 按部位顺序判断之前的防具，武器不参与防具的首件判定。
fn contribution(kg: i32, slot: u8, earlier: bool) -> i32 {
    let numerator = match slot {
        9 => 8,
        11..=15 if earlier => 1,
        11..=15 => 6,
        _ => 0,
    };
    kg * numerator / 10
}

/// 486980 按实例封顶，穿戴总重单独封顶。5A5590 分别舍去两空间不足一千克的余量。
fn attack(catalog: &Catalog, data: &PlayerData) -> Result<i32> {
    let Some(details) = data.local_details() else {
        return Ok(0);
    };
    if !details.equipment.iter().any(|i| gravity(i.id)) {
        return Ok(0);
    }
    let mut grams = [0_i32; 2];
    for (index, space) in [0, 2].into_iter().enumerate() {
        if let Some(bag) = data.inventory.spaces.get(&space) {
            for item in bag.values() {
                if space == 0 && item.slot < dnf_protocol::inventory::QUICK_ITEM_SLOTS.start {
                    continue;
                }
                grams[index] += item_grams(catalog, item.id, item.additional)?.min(6000);
            }
        }
    }
    let mut worn = 0;
    let mut pieces = [false; 16];
    let mut usable = [false; 16];
    for item in &details.equipment {
        let equ = catalog.get(item.id)?;
        worn += equ.weight;
        if gravity(item.id)
            && let Some(piece) = pieces.get_mut(item.slot as usize)
        {
            *piece = true;
            usable[item.slot as usize] = equ.usable(item.durability);
        }
    }
    let kg = (grams[0] + worn.min(6000)) / 1000 + grams[1] / 1000;
    Ok((9..=15)
        .filter(|&i| usable[i])
        .map(|i| contribution(kg, i as u8, i > 11 && pieces[11..i].iter().any(|v| *v)))
        .sum())
}

impl EquipmentBonuses {
    /// 仅在本人库存快照或穿戴替换时调用，战斗逐击复用角色攻击资料。
    pub fn refresh_gravity(&mut self, catalog: &Catalog, data: &PlayerData) -> Result<i32> {
        let value = attack(catalog, data)?;
        let delta = value - self.gravity_attack;
        self.gravity_attack = value;
        self.ignore_attack[0] += delta;
        Ok(delta)
    }
}

#[cfg(test)]
include!("gravity_test.rs");
