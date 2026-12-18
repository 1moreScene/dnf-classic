//! 凯丽、克伦特和异界气息卷轴共用实例检查。客户端只预览，频道负责抽取并提交。
use super::{EquipmentRules, grade_rarity};
use dnf_protocol::{
    inventory::{Item, equipment_bag_slot},
    upgrade::Operation,
};
use dnf_pvf::{
    Archive,
    equipment::{Catalog, Upgrade},
};

#[derive(Clone, Debug, PartialEq)]
pub struct Quote {
    pub operation: Operation,
    pub material: u32,
    pub count: u32,
    pub gold: u32,
    pub failure: u32,
    pub penalty: u8,
    pub downgrade: u8,
    pub ticket: Option<u8>,
    pub grade: i32,
    pub rarity: usize,
    pub options: Vec<(u8, u32, u16)>,
}

impl Quote {
    /// UpgradeRules.FailureResult。保护券仅在本次将损毁时消耗，保留异次元属性。
    pub fn outcome(&self, before: u8, roll: u32, protected: bool) -> (u8, u8) {
        if let Some(level) = self.ticket {
            return (0, level);
        }
        if roll >= self.failure {
            return (0, before + 1);
        }
        match self.penalty {
            3 if protected => (2, 0),
            3 => (3, 0),
            2 => (2, before.saturating_sub(self.downgrade)),
            _ => (1, before),
        }
    }

    /// 净化按非空选项的相对权重抽取，赋予和扭转已由所用卷轴确定唯一选项。
    pub fn option(&self, mut roll: u32) -> Option<(u8, u16)> {
        for &(kind, weight, base) in &self.options {
            if roll < weight {
                return Some((kind, base));
            }
            roll -= weight;
        }
        None
    }

    /// 参考 UpgradeHandlers 的额外结晶。增幅损毁同时结算普通强化的奖励表。
    pub fn bonus(&self, rules: &EquipmentRules, level: u8) -> Vec<(u32, u32)> {
        let mut result = Vec::new();
        let mut add = |t: &Upgrade| {
            let n = f64::from(level.saturating_sub(t.bonus_level));
            let amount = (n * n * f64::from(t.bonus[self.rarity].unwrap_or_default())) as u32;
            if self.grade - t.correction_grade[self.rarity] >= t.bonus_grade && amount > 0 {
                result.push((t.bonus_item, amount));
            }
        };
        if self.operation == Operation::Upgrade(true) {
            add(&rules.amplification.amplified);
        }
        add(&rules.upgrade);
        result
    }
}

impl EquipmentRules {
    /// 费用、失败惩罚和频道公告必须来自同一种操作的 ETC 表。
    pub fn upgrade_table(&self, amplify: bool) -> &Upgrade {
        if amplify {
            &self.amplification.amplified
        } else {
            &self.upgrade
        }
    }

    /// 8B8985 和 4853E0 的材料索引，按编号查表，避免从中文名称猜卷轴效果。
    pub fn option_material(&self, id: u32) -> Option<Operation> {
        let options = &self.amplification.options;
        if id == options.purify[0] {
            return Some(Operation::Purify);
        }
        options
            .materials
            .iter()
            .position(|v| v.iter().any(|r| r.0 == id))
            .map(|i| Operation::Invest(i == 1))
    }

    /// Citris60-Server UpgradeTicketRules 的固定等级券，目录无对应物品时无法作为材料提交。
    pub fn upgrade_ticket(id: u32) -> Option<u8> {
        match id {
            7273 | 7465 => Some(7),
            7274 => Some(10),
            7275 => Some(12),
            2681543 => Some(8),
            2681587 => Some(5),
            _ => None,
        }
    }

    /// 489670、48A230、48AAA4 和 48AC0F 的操作共用装备部位、耐久和实例等级。
    pub fn upgrade_quote(
        &self,
        archive: &Archive,
        catalog: &Catalog,
        item: &Item,
        operation: Operation,
        material: u32,
    ) -> Result<Quote, u8> {
        let equ = catalog.0.get(&item.id).ok_or(4)?;
        if !equipment_bag_slot(item.slot)
            || !matches!(equ.slot, 9 | 11..=18)
            || equ.avatar.is_some()
        {
            return Err(4);
        }
        let fields = catalog.item_info(archive, item.id).map_err(|_| 4)?;
        let (grade, rarity) = grade_rarity(&fields).map_err(|_| 4)?;
        let level = item.attribute & 31;
        let full = i32::from(item.durability) == equ.max_durability.unwrap_or_default();
        let mut q = Quote {
            operation,
            material,
            count: 0,
            gold: 0,
            failure: 0,
            penalty: 1,
            downgrade: 0,
            ticket: None,
            grade,
            rarity,
            options: vec![],
        };
        let options = &self.amplification.options;
        match operation {
            Operation::Upgrade(amp) => {
                if !(if amp {
                    (1..=4).contains(&item.enhance_type)
                } else {
                    item.enhance_type == 0
                }) {
                    return Err(23);
                }
                if fields.args("[impossible contents]").iter().any(|v| {
                    matches!(&**v, "upgrade" | "[upgrade]")
                        || amp && matches!(&**v, "amplify" | "[amplify]")
                }) {
                    return Err(19);
                }
                let t = self.upgrade_table(amp);
                if level >= 31 || t.maximum[rarity].is_some_and(|max| level >= max) {
                    return Err(13);
                }
                let row = t.table.get(usize::from(level)).ok_or(13)?;
                let price = t
                    .costs
                    .get(usize::try_from(grade).map_err(|_| 13)?)
                    .ok_or(13)?;
                let by_type =
                    (f64::from(*price) * f64::from(t.by_type[usize::from(equ.slot - 9)])).round();
                q.gold = (by_type * f64::from(t.by_rarity[rarity])).round() as u32;
                q.failure = row[5] as u32;
                q.penalty = if t.destroy[rarity].is_some_and(|v| level >= v) {
                    3
                } else {
                    row[6] as u8
                };
                q.downgrade = row[7] as u8;
                q.material = row[8] as u32;
                q.count = row[9] as u32;
                if let Some(fixed) = Self::upgrade_ticket(material) {
                    if amp {
                        return Err(23);
                    }
                    if !full {
                        return Err(7);
                    }
                    q.material = material;
                    q.count = 1;
                    q.ticket = Some(fixed);
                    q.gold = 0;
                    q.failure = 0;
                }
            }
            Operation::Purify => {
                if !crate::inventory::is_unpurified(item.enhance_type) {
                    return Err(17);
                }
                if !options.eligible(&fields) {
                    return Err(8);
                }
                [q.material, q.count] = options.purify;
                for &(kind, weight, base) in &options.options {
                    if kind != 0 {
                        q.options.push((
                            kind,
                            weight,
                            (f32::from(base) * options.rarity[rarity]) as u16,
                        ));
                    }
                }
            }
            Operation::Invest(change) => {
                if !full || !options.eligible(&fields) {
                    return Err(8);
                }
                let &(_, count, kind) = options.materials[usize::from(change)]
                    .iter()
                    .find(|e| e.0 == material)
                    .ok_or(22)?;
                if !change && item.enhance_type != 0 {
                    return Err(20);
                }
                if change && !(1..=4).contains(&item.enhance_type) {
                    return Err(21);
                }
                if level != 0 {
                    return Err(18);
                }
                if item.enhance_type == kind {
                    return Err(23);
                }
                let &(_, _, base) = options.options.iter().find(|e| e.0 == kind).ok_or(17)?;
                q.count = count;
                q.options
                    .push((kind, 1, (f32::from(base) * options.rarity[rarity]) as u16));
            }
        }
        if q.count == 0 || q.material == 0 {
            return Err(22);
        }
        Ok(q)
    }
}

/// 抽签边界在十万分比下严格比较，保护券只改变粉碎分支，等级券绕开抽签。
#[test]
fn upgrade_outcomes() {
    let mut q = Quote {
        operation: Operation::Upgrade(false),
        material: 0,
        count: 1,
        gold: 0,
        failure: 50000,
        penalty: 3,
        downgrade: 0,
        ticket: None,
        grade: 57,
        rarity: 2,
        options: vec![(1, 500, 300), (3, 500, 5)],
    };
    assert_eq!(q.outcome(16, 49999, false), (3, 0));
    assert_eq!(q.outcome(16, 49999, true), (2, 0));
    assert_eq!(q.outcome(16, 50000, true), (0, 17));
    q.penalty = 2;
    q.downgrade = 3;
    assert_eq!(q.outcome(8, 0, true), (2, 5));
    q.penalty = 1;
    assert_eq!(q.outcome(5, 0, false), (1, 5));
    q.ticket = Some(7);
    assert_eq!(q.outcome(1, 0, false), (0, 7));
    assert_eq!(q.option(499), Some((1, 300)));
    assert_eq!(q.option(500), Some((3, 5)));
    assert_eq!(q.option(1000), None);
}
