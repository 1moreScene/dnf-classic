//! 9A9870、45A600、459C30。报价不修改角色，只有成功回包才应用。
use super::{Catalog, EquipmentRules};
use dnf_protocol::{
    inventory::{RepairChange, RepairTarget},
    player::PlayerData,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepairQuote {
    pub target: RepairTarget,
    pub cost: u32,
    pub changes: Vec<RepairChange>,
}

/// 459C47 先按整数除十，D1F810 为单精度 0.1，每件独立截断再求和。
fn price(base: i32, grade: i32, current: u16, maximum: u16, rate: f32) -> Option<u32> {
    if maximum == 0 || maximum == current {
        return Some(0);
    }
    if grade < 0 || base < 0 {
        return None;
    }
    let product = base.checked_mul(grade.checked_add(5)?)?;
    let amount = f64::from(product / 10) * f64::from(0.1_f32) / f64::from(maximum)
        * f64::from(maximum.checked_sub(current)?)
        * f64::from(rate);
    (0.0..=f64::from(i32::MAX))
        .contains(&amount)
        .then_some(amount as u32)
}

impl EquipmentRules {
    /// 装备取本人 USERINFO1，快捷栏和背包取库存。实例的 additional 是品质种子。
    pub fn repair_quote(
        &self,
        catalog: &Catalog,
        data: &PlayerData,
        target: RepairTarget,
    ) -> Result<RepairQuote, u8> {
        let mut quote = RepairQuote {
            target,
            cost: 0,
            changes: vec![],
        };
        let mut found = false;
        let mut add = |space, slot, id, before, attribute| -> Result<(), u8> {
            let address = RepairTarget { space, slot };
            if !target.includes(address) {
                return Ok(());
            }
            let Some(equ) = catalog.0.get(&id) else {
                return Ok(());
            };
            let maximum = u16::try_from(equ.max_durability.unwrap_or_default()).map_err(|_| 17)?;
            if maximum == 0 || equ.avatar.is_some() {
                return Ok(());
            }
            found = true;
            if before == maximum {
                return Ok(());
            }
            let params = equ.parameters.as_ref().ok_or(17)?;
            let rate = self
                .upgrade
                .repair_rates
                .get(usize::from(attribute & 31))
                .copied()
                .unwrap_or(1.);
            let amount = price(
                params.repair_price.ok_or(17)?,
                params.grade.unwrap_or_default(),
                before,
                maximum,
                rate,
            )
            .ok_or(17)?;
            quote.cost = quote
                .cost
                .checked_add(amount)
                .filter(|&n| n <= i32::MAX as u32)
                .ok_or(10)?;
            quote.changes.push(RepairChange {
                target: address,
                id,
                before,
                maximum,
                attribute,
            });
            Ok(())
        };
        for i in &data.local_details().ok_or(19)?.equipment {
            add(3, u16::from(i.slot), i.id, i.durability, i.attribute)?;
        }
        if let Some(items) = data.inventory.spaces.get(&0) {
            for i in items.values() {
                add(0, i.slot, i.id, i.durability, i.attribute)?;
            }
        }
        if !found && target.slot != u16::MAX {
            return Err(17);
        }
        Ok(quote)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 各项边界与固定版 459C30 的离线执行样本一致，乘法越界拒绝交易。
    #[test]
    fn repair_arithmetic() {
        assert_eq!(price(12345, 25, 10, 40, 1.5), Some(4166));
        assert_eq!(price(50, 1, 34, 35, 1.), Some(0));
        assert_eq!(price(1000, 5, 0, 20, 1.), Some(100));
        assert_eq!(price(1000, 5, 20, 20, 1.), Some(0));
        assert_eq!(price(1000, 5, 21, 20, 1.), None);
        assert_eq!(price(i32::MAX, 5, 0, 1, 1.), None);
    }
}
