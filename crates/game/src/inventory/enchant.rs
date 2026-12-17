//! 个人附魔只使用本人背包的装备和配方材料，预览和频道按同一快照重新检查。
use dnf_protocol::inventory::{CNRDInventory, Material, equipment_bag_slot};
use dnf_pvf::equipment::Catalog;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnchantPlan {
    pub recipe: u32,
    pub slot: u16,
    pub equipment: u32,
    pub previous: u32,
    pub card: u32,
    pub materials: Vec<Material>,
    pub rate: [i32; 4],
}

impl EnchantPlan {
    /// 58AAA0 取配方怪物卡片，A36900 以 EXJ 等级差取成功率。材料可以跨多个堆叠。
    pub fn prepare(
        catalog: &Catalog,
        inventory: &CNRDInventory,
        recipe: u32,
        slot: u16,
        exp: u32,
    ) -> Option<Self> {
        let table = &catalog.1.enchanter;
        let fields = table.recipes.get(&recipe)?;
        let card = table.items.get(&recipe)?[1];
        let target = inventory.item(0, slot)?;
        let equ = catalog.0.get(&target.id)?;
        if !equipment_bag_slot(slot)
            || !table.can_learn(recipe, exp)
            || !table.cards.get(&card)?.slots.contains(&equ.slot)
        {
            return None;
        }
        let bag = inventory.spaces.get(&0)?;
        let mut materials = Vec::<Material>::new();
        for &(id, mut count) in &fields.materials {
            for (&index, item) in bag.range(3..) {
                if item.id != id || index == slot {
                    continue;
                }
                let row = if let Some(row) = materials.iter_mut().find(|r| r.slot == index) {
                    row
                } else {
                    materials.push(Material {
                        slot: index,
                        id,
                        amount: 0,
                    });
                    materials.last_mut()?
                };
                let amount = count.min(item.additional.checked_sub(row.amount)?);
                count -= amount;
                row.amount += amount;
                if count == 0 {
                    break;
                }
            }
            if count != 0 {
                return None;
            }
        }
        Some(Self {
            recipe,
            slot,
            equipment: target.id,
            previous: target.enchant,
            card,
            materials,
            rate: *table.rate(recipe, exp).ok()?,
        })
    }
}
