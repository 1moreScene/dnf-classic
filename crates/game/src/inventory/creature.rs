//! 532330..53243A 先读主人的普通穿戴，再检查宠物装备的颜色和最低等级。
use super::{Archive, Catalog};
use anyhow::{Result, ensure};
use dnf_protocol::player::EquippedItem;
use dnf_pvf::equipment::CreatureSkillInfo;

/// 595723 对 25 安装改名入口。26 和饲料均经 48A57E 走通用堆叠品使用请求。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreatureConsumable {
    Feed,
    Rename,
    Authorize,
}

impl CreatureConsumable {
    /// 4C75E6 和 A8F455 分别按物品编号区分两张同类型的卡。
    pub fn kind(id: u32, stack: &dnf_pvf::equipment::Stackable) -> Option<Self> {
        match (stack.kind.as_str(), stack.type_parameter, id) {
            ("[feed]", _, _) => Some(Self::Feed),
            ("[creature]", 1, 25) => Some(Self::Rename),
            ("[creature]", 1, 26) => Some(Self::Authorize),
            _ => None,
        }
    }

    /// 8D8DE1 的 STK 最低等级检查出战宠物。试用标记属于实例，与物品到期日相互独立。
    pub fn permits(self, fields: &dnf_pvf::equipment::ItemFields, level: u8, trial: bool) -> bool {
        (self != Self::Authorize || trial)
            && i32::from(level) >= fields.number("[creature minimum level]").unwrap_or_default()
    }
}

/// 穿戴请求与切换宠物后的属性重算共用。已穿装备可留在原槽，不合资格时不生效。
pub fn allows_artifact(
    catalog: &Catalog,
    _archive: &Archive,
    creature: &CreatureSkillInfo,
    level: u8,
    artifact: u32,
) -> Result<bool> {
    let equ = catalog.get(artifact)?;
    let Some(index) = equ.slot.checked_sub(20).map(usize::from) else {
        return Ok(false);
    };
    let minimum = equ
        .parameters
        .as_ref()
        .and_then(|p| p.creature.as_ref())
        .map_or(0, |v| v.minimum_level);
    Ok(creature.artifact_slots.get(index) == Some(&true) && i32::from(level) >= minimum)
}

/// 46A91D..46B3AF 生成的 1..=10 号能力。装备等级是资格限制，不能累加。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ArtifactBonuses {
    pub physical_attack: i32,
    pub magical_attack: i32,
    pub skill_consume_mp_rate: f32,
    pub skill_charge_time_rate: f32,
    pub skill_over_charge_time_rate: f32,
    pub experience_amount_rate: f32,
    pub physical_critical_hit: f32,
    pub magical_critical_hit: f32,
    pub stuck: f32,
    pub piercing: i32,
}

impl ArtifactBonuses {
    /// 532321 清空旧表。按槽升序逐条加到 +6F0，19 号宠物自身的属性另由主人读取。
    pub fn collect(
        catalog: &Catalog,
        archive: &Archive,
        creature: &CreatureSkillInfo,
        level: u8,
        wear: &[EquippedItem],
    ) -> Result<Self> {
        Self::collect_slots(catalog, archive, creature, level, wear.iter().map(|i| (i.slot, i.id)))
    }

    /// 说明窗与技能结算共用 532330 的加成表。这里只读取真实槽号和物品号。
    pub fn collect_slots(
        catalog: &Catalog,
        archive: &Archive,
        creature: &CreatureSkillInfo,
        level: u8,
        wear: impl IntoIterator<Item = (u8, u32)>,
    ) -> Result<Self> {
        let mut slots = [None; dnf_pvf::equipment::TYPES.len()];
        for (slot, id) in wear {
            let equ = catalog.get(id)?;
            ensure!(slot == equ.slot, "creature bonus slot mismatch");
            let slot = &mut slots[usize::from(equ.slot)];
            ensure!(
                slot.replace(id).is_none(),
                "duplicate creature bonus slot"
            );
        }
        let mut bonus = Self::default();
        for (slot, item) in slots.into_iter().enumerate() {
            let Some(id) = item else { continue };
            if slot == 19
                || (slot >= 20 && !allows_artifact(catalog, archive, creature, level, id)?)
            {
                continue;
            }
            let Some(value) = catalog
                .get(id)?
                .parameters
                .as_ref()
                .and_then(|p| p.creature.as_ref())
            else {
                continue;
            };
            bonus.physical_attack += value.physical_attack;
            bonus.magical_attack += value.magical_attack;
            bonus.skill_consume_mp_rate += value.skill_consume_mp_rate;
            bonus.skill_charge_time_rate += value.skill_charge_time_rate;
            bonus.skill_over_charge_time_rate += value.skill_over_charge_time_rate;
            bonus.experience_amount_rate += value.experience_amount_rate;
            bonus.physical_critical_hit += value.physical_critical_hit;
            bonus.magical_critical_hit += value.magical_critical_hit;
            bonus.stuck += value.stuck;
            bonus.piercing += value.piercing;
        }
        Ok(bonus)
    }
}

#[cfg(test)]
#[path = "creature_test.rs"]
mod tests;
