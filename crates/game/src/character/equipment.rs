//! 4DEBA0、46BC10、46B7D0 的职业默认装备、实例属性和穿戴追加。
use super::{attributes::CharacterAttributes, avatar::Bonuses};
use crate::{item::StatRandomVariation, numeric::truncate_i32};
use anyhow::{Context, Result, ensure};
use dnf_protocol::{default_weapon, player::EquippedItem};
use dnf_pvf::{
    Archive,
    character::Document,
    equipment::{Ability, AmplifyItem, Catalog, ItemFields, JOBS, Upgrade},
};

/// 同一份 PVF 的实例抽取与强化表，随活动角色持有，刷新详情不重复解析。
pub struct EquipmentRules {
    pub variation: StatRandomVariation,
    upgrade: Upgrade,
    amplified: Upgrade,
    options: AmplifyItem,
}

#[derive(Default, Debug)]
pub struct EquipmentBonuses {
    pub common: Bonuses,
    pub weapon_kind: usize,
    pub weapon_id: u32,
    pub ignore_attack: [i32; 2],
    pub ignore_defense: [i32; 2],
    pub flat_reduction: [f32; 2],
    pub sets: Vec<super::equipment_sets::SetAbilitySelection>,
    pub modifiers: [crate::skill::SkillModifierSlot; 23],
}

impl EquipmentRules {
    /// 469CF7 的常规强化表和 485470 的增幅资料各自装载。
    pub fn load(archive: &Archive) -> Result<Self> {
        Ok(Self {
            variation: StatRandomVariation::load(archive)?,
            upgrade: Upgrade::load(archive, false)?,
            amplified: Upgrade::load(archive, true)?,
            options: AmplifyItem::load(archive)?,
        })
    }

    /// 4F7A10、46B7F0：有耐久且耐久耗尽时由角色 +638 取该部位默认装备。
    pub fn collect(
        &self,
        archive: &Archive,
        catalog: &Catalog,
        job: u8,
        worn: &[EquippedItem],
    ) -> Result<EquipmentBonuses> {
        let mut result = EquipmentBonuses {
            common: Bonuses::collect(catalog, job, worn)?,
            sets: super::equipment_sets::collect(catalog, worn)?,
            ..Default::default()
        };
        // 562450 的 +FC 直接读取实际穿戴物，不能复用攻防的损坏默认装备回退。
        for item in worn {
            let equipment = catalog.get(item.id)?;
            let ability = equipment
                .parameters
                .as_ref()
                .map(|p| &p.ability)
                .or_else(|| equipment.avatar.as_ref().map(|a| &a.ability))
                .context("missing equipment ability")?;
            result.modifiers[usize::from(item.slot)].equipment = ability.skill_data_up.clone();
        }
        // 46EC40 的附加资料表独立于 46B8CC 的常驻属性生效标志。
        for source in super::equipment_sets::skill_data(catalog, worn)? {
            result.modifiers[usize::from(source.slot)].appendage =
                source.ability(catalog)?.ability.skill_data_up.clone();
        }
        for slot in 9..=18 {
            let mut items = worn.iter().filter(|v| v.slot == slot);
            let item = items.next();
            ensure!(items.next().is_none(), "duplicate equipment slot {slot}");
            let instance = if let Some(item) = item {
                let equ = catalog.get(item.id)?;
                ensure!(equ.slot == slot, "equipment slot mismatch");
                equ.check_job(job)?;
                equ.usable(item.durability).then_some(item)
            } else {
                None
            };
            let id = match instance {
                Some(item) => item.id,
                None if slot == 9 => default_weapon(job)?,
                None => continue,
            };
            let mut fields = catalog.item_info(archive, id)?;
            if slot == 9 {
                result.weapon_id = id;
                result.weapon_kind = fields
                    .number("[sub type]")
                    .context("missing weapon sub type")?
                    .try_into()?;
            }
            // 4DEC0E..4DEC20 默认实例的 additional 为零，不在背包生成虚构记录。
            self.variation
                .apply(&mut fields, id, slot, instance.map_or(0, |i| i.additional))?;
            result.common.add_equipment(&fields)?;
            if let Some(item) = instance {
                self.upgrade_item(archive, catalog, item, &fields, &mut result)?;
            }
            for source in result.sets.iter().filter(|source| source.slot == slot) {
                result
                    .common
                    .add_equipment(&source.ability(catalog)?.fields)?;
            }
        }
        Ok(result)
    }

    /// 469016 用强化级别减一选择行。45FE55 的增幅常量使用未减一的级别。
    fn upgrade_item(
        &self,
        archive: &Archive,
        catalog: &Catalog,
        item: &EquippedItem,
        fields: &ItemFields,
        result: &mut EquipmentBonuses,
    ) -> Result<()> {
        let level = usize::from(item.attribute & 31);
        let option = item.enhance_type;
        let amplified = matches!(option, 1..=4);
        if level == 0 && !amplified {
            return Ok(());
        }
        let grade = fields
            .number("[grade]")
            .context("missing equipment grade")?;
        let rarity = usize::try_from(
            fields
                .number("[rarity]")
                .context("missing equipment rarity")?,
        )?;
        ensure!(rarity < 6, "invalid equipment rarity");
        if level != 0 && (0..100).contains(&grade) {
            let row = self
                .upgrade
                .table
                .get(level - 1)
                .context("upgrade level outside table")?;
            let weight = self.upgrade.stat_weights[rarity];
            // 8B376C..8B3857 先保存等级倍率，再依次乘表项和稀有度并写回单精度。
            let value = |column: usize, group: usize| {
                let rate = (f64::from(grade) / f64::from(self.upgrade.level[group]) + 1.) as f32;
                rate * row[column] * weight
            };
            match item.slot {
                9 => {
                    // 469073 取装备允许的首个职业，同一把枪供男女神枪手使用。
                    let equ = catalog.get(item.id)?;
                    let owner = (0..JOBS.len())
                        .find(|&j| equ.check_job(j as u8).is_ok())
                        .context("weapon has no owner")?;
                    let (_, doc) = Document::for_job(archive, owner as u8)?;
                    let rates = doc
                        .upgrade_weapon_attack_power_rate
                        .context("missing CHR upgrade rates")?;
                    let pair = rates
                        .get(result.weapon_kind)
                        .context("invalid weapon kind")?;
                    for (i, tag) in ["[equipment physical attack]", "[equipment magical attack]"]
                        .iter()
                        .enumerate()
                    {
                        if fields.number(tag).unwrap_or_default() != 0 {
                            result.ignore_attack[i] +=
                                truncate_i32(f64::from(value(0, 0)) * f64::from(pair[i] as f32));
                        }
                    }
                }
                11..=18 => {
                    let i = usize::from(item.slot >= 16);
                    result.ignore_defense[i] += truncate_i32(f64::from(value(1 + i * 2, i + 1)));
                    result.flat_reduction[i] += row[2 + i * 2] * weight;
                }
                _ => {}
            }
        }
        if amplified {
            let tag = &self
                .options
                .mapping
                .iter()
                .find(|v| v.0 == option)
                .context("missing amplification option")?
                .1;
            let constant = self
                .amplified
                .amplification
                .get(level)
                .context("invalid amplification level")?[usize::from(option - 1)];
            let delta = grade - self.amplified.correction_grade[rarity] - self.options.equip_level;
            let rate = f64::from(delta) * f64::from(self.options.by_level) + 1.;
            let scaled =
                truncate_i32(rate * f64::from(self.options.rarity[rarity]) * f64::from(constant));
            let bonus = truncate_i32(
                f64::from(scaled) * f64::from(self.options.by_type[usize::from(item.slot - 9)]),
            );
            result
                .common
                .add(tag, (i32::from(item.enhance_value) + bonus) as f32);
        }
        Ok(())
    }
}

impl Bonuses {
    /// 45B7C0 的直接属性只从当前作用域取值，不将条件效果、附魔说明或套装预览当作常驻属性。
    fn add_equipment(&mut self, fields: &ItemFields) -> Result<()> {
        let ability = Ability::from_fields(fields)?;
        self.ability_values(&ability)?;
        // 466FB0 的实例基础攻防读取首项，第二项保留在声明中，不另造一次随机抽取。
        for (tag, pair) in [
            (
                "[equipment physical attack]",
                ability.equipment_physical_attack,
            ),
            (
                "[equipment magical attack]",
                ability.equipment_magical_attack,
            ),
            (
                "[equipment physical defense]",
                ability.equipment_physical_defense,
            ),
            (
                "[equipment magical defense]",
                ability.equipment_magical_defense,
            ),
        ] {
            if let Some([base, _]) = pair {
                self.add(tag, base as f32);
            }
        }
        Ok(())
    }
}

impl EquipmentBonuses {
    /// 穿脱仅替换装备来源，角色职业、当前模式及 AI 修正仍属于原所有者。
    pub fn install_modifiers(&self, modifier: &mut crate::skill::SkillModifierChain) {
        modifier.slots.clone_from(&self.modifiers);
    }

    /// 45B8B5..45B964 的独立追加量不随四维二次放大。
    pub fn apply(&self, attributes: &mut CharacterAttributes) -> Result<()> {
        self.common.apply(attributes)?;
        for i in 0..2 {
            attributes.armor_ignore_attack[i] += self.ignore_attack[i];
            attributes.armor_ignore_defense[i] += self.ignore_defense[i];
            attributes.flat_reduction[i] += self.flat_reduction[i];
        }
        Ok(())
    }
}
