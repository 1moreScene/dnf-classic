//! 4DEBA0、46BC10、46B7D0 的职业默认装备、实例属性和穿戴追加。
use crate::global::object::getJob;
mod gravity;
mod repair;
pub use repair::RepairQuote;
pub use super::mastery::ArmorChange;
pub mod upgrade;
use super::{
    attributes::CharacterAttributes, avatar::Bonuses, equipment_attack::EquipmentAttackAbility,
};
use crate::{item::StatRandomVariation, numeric::truncate_i32};
use anyhow::{Context, Result, ensure};
use dnf_protocol::{default_weapon, player::EquippedItem};
use dnf_pvf::{
    Archive,
    character::Document,
    equipment::{Ability, AmplifyItem, Catalog, ItemFields, JOBS, Upgrade},
};

use super::item_cool_time::ItemCoolTime;
use super::weapon::WeaponSubType;
pub(crate) mod wear;
#[cfg(test)]
mod weapon_tests;

/// 4F7AB0、4D2CA9 按部位保存持续时间和截止时刻。背包换位和同部位的另一件装备共用记录。
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct EquipmentCoolTimes(std::collections::BTreeMap<u16, ItemCoolTime>);

impl EquipmentCoolTimes {
    /// 487849..48795D 只有成功穿入才计时。普通副本的部位十经 48793E 写零。
    pub fn start(&mut self, slot: u16, duration: i32, now: i32) {
        if slot == 10 || duration == 0 {
            self.0.remove(&slot);
        } else {
            self.0.insert(slot, ItemCoolTime::start(duration, now));
        }
    }

    /// 48BEE0 使用有符号时间差，结束动画仍需要已经越过零点的差值。
    pub fn time(&self, slot: u16, now: i32) -> Option<[i32; 2]> {
        Some(self.0.get(&slot)?.time(now))
    }

    /// 48BEC0、4D2080 严格大于零才拒绝，恰好到期即可再次穿脱。
    pub fn cooling(&self, slot: u16, now: i32) -> bool {
        self.time(slot, now).is_some_and(|[_, left]| left > 0)
    }
}

/// 同一份 PVF 的实例抽取与强化表，角色和物品说明共享，实例种子仍逐件传入。
pub struct EquipmentRules {
    pub variation: StatRandomVariation,
    upgrade: Upgrade,
    pub amplification: Amplification,
}

/// 45FDF0 使用的两张表，穿戴属性和物品说明共用同一计算。
pub struct Amplification {
    amplified: Upgrade,
    options: AmplifyItem,
}

/// 469016..4693EA 生成的单件强化属性，按物理、魔法排列，百分比保留原表单位。
#[derive(Clone, Copy, Default, PartialEq)]
pub struct UpgradeBonuses {
    pub ignore_attack: [i32; 2],
    pub ignore_defense: [i32; 2],
    pub flat_reduction: [f32; 2],
}

#[derive(Default, Debug)]
pub struct EquipmentBonuses {
    /// 5A5590 的实时无视物理攻击已计入 ignore_attack，库存变更时只应用差值。
    gravity_attack: i32,
    mastery: super::mastery::EquipmentMastery,
    job: u8,
    pub common: Bonuses,
    /// 4DCBD0 读当前槽位。尚未装入任何实例时保留空值，子类型零是有效值。
    current_weapon_sub_type: Option<i32>,
    /// 4BCFB3、4BCFE1 按当前第九槽读取，独立于损坏后的属性替身。
    weapon_attack_speed: i32,
    /// 46B7D0 属性计算使用的武器及其子类型。动作和技能请调用 weapon。
    pub weapon_kind: usize,
    pub weapon_id: u32,
    /// 实际第九槽 +FC 的 +90，只含本件品质，不含附魔、强化、套装及其他属性来源。
    pub weapon_physical: i32,
    weapon_strength: i32,
    wear_slots: u32,
    worn_ids: [u32; 23],
    /// 4DC350 从实际穿戴部位的 +FC 取值，与损坏后的攻防替身分开。
    axis_modifiers: [f32; 2],
    skill_damage: Option<(i32, f32)>,
    pub ignore_attack: [i32; 2],
    pub ignore_defense: [i32; 2],
    pub flat_reduction: [f32; 2],
    pub sets: Vec<super::equipment_sets::SetAbilitySelection>,
    pub modifiers: [crate::skill::SkillModifierSlot; 23],
    pub attacks: Vec<EquipmentAttackAbility>,
    pub effects: Vec<super::equipment_effects::EffectSource>,
    hp_changes: Vec<dnf_pvf::equipment::HpChange>,
    hidden_layers:std::collections::BTreeSet<i32>,
}

impl EquipmentRules {
    /// 706660 读取 +1DD4 的第九槽原件，损坏回退只涉及攻击来源，不替换 +18 整数表和 +F8 声表。
    pub fn install_worn_weapon_data<'a>(
        catalog: &'a Catalog,
        worn: &[EquippedItem],
        player: &mut crate::jobs::player::PlayerCharacter,
    ) -> Result<Option<&'a dnf_pvf::equipment::EquipmentParameters>> {
        let weapon = worn
            .iter()
            .find(|item| item.slot == 9)
            .map(|item| catalog.get(item.id))
            .transpose()?
            .and_then(|equ| equ.parameters.as_deref());
        // 4DC3D0 为空槽补上默认装备。7640C7 取 +1DD4 原件，不经过过滤默认装备的 +44C。
        // 45AFD0 的 +8 是强化等级，+28 是增幅选项。耐久归零只切换能力来源，仍以原件构造离手外观。
        let (id, upgrade, amplification, kind) = if let Some(item) = worn.iter().find(|item| item.slot == 9) {
            (item.id, item.attribute & 31, item.enhance_type, weapon.and_then(|p| p.sub_type))
        } else {
            let id = default_weapon(getJob(&player.skill_environment).try_into()?)?;
            (id, 0, 0, catalog.get(id)?.parameters.as_deref().and_then(|p| p.sub_type))
        };
        player.runtime.resources.worn_weapon = kind.and_then(|value| {
            Some((id, upgrade, amplification, usize::try_from(value).ok()?))
        });
        player.install_weapon_data(weapon.map_or(&[], |p| p.int_data.as_slice()));
        player.confirm_projectile_equipment()?;
        Ok(weapon)
    }

    /// 469CF7 的常规强化表和 485470 的增幅资料各自装载。
    pub fn load(archive: &Archive) -> Result<Self> {
        Ok(Self {
            variation: StatRandomVariation::load(archive)?,
            upgrade: Upgrade::load(archive, false)?,
            amplification: Amplification::load(archive)?,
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
            job,
            axis_modifiers: [1.; 2],
            common: Bonuses::collect(catalog, job, worn)?,
            sets: super::equipment_sets::collect(catalog, worn)?,
            ..Default::default()
        };
        // 4C7E30 只查前十一槽的原层号；临时 EQU 不加入穿戴槽，也不提供额外隐藏来源。
        for item in worn.iter().filter(|item|item.slot<=10) {
            let visual=catalog.visual(item.id,item.look,job)?;
            if let Some(avatar)=&visual.avatar {result.hidden_layers.extend(avatar.hide_layer.iter().copied());}
        }
        // 4BEBD0 先遍历装扮部位；46B550 的第三轮按实际孔序追加徽章 enchant。
        let mut avatars: Vec<_> = worn.iter().filter(|item| item.slot < 9).collect();
        avatars.sort_by_key(|item| item.slot);
        for item in avatars {
            let avatar = catalog
                .get(item.id)?
                .avatar
                .as_ref()
                .context("missing worn avatar")?;
            result.attacks.push(EquipmentAttackAbility::from_ability(
                item.slot,
                &avatar.ability,
            ));
            if result.common.full_sets.contains(&item.id)
                && let Some(ability) = &avatar.set_ability
            {
                result
                    .attacks
                    .push(EquipmentAttackAbility::from_ability(item.slot, ability));
            }
            for jewel in catalog
                .1
                .validate(avatar, item.durability, &item.avatar_sockets)?
            {
                result.attacks.push(EquipmentAttackAbility::from_ability(
                    item.slot,
                    &jewel.enchant,
                ));
            }
        }
        // 562450 的 +FC 直接读取实际穿戴物，不能复用攻防的损坏默认装备回退。
        let mut axis_y = [0_f32; 23];
        for item in worn {
            let equipment = catalog.get(item.id)?;
            if item.slot == 9
                && let Some(p) = &equipment.parameters
            {
                // 4DCBD0 读 +1DD4 指向的原件。46B821 的损坏回退不替换这个槽位。
                result.current_weapon_sub_type =
                    Some(p.sub_type.context("missing worn weapon sub type")?);
                result.skill_damage =
                    super::equipment_effects::attack::AttackInstances::skill_damage(
                        job,
                        item.id,
                        &p.int_data,
                    );
            }
            let ability = equipment
                .parameters
                .as_ref()
                .map(|p| &p.ability)
                .or_else(|| equipment.avatar.as_ref().map(|a| &a.ability))
                .context("missing equipment ability")?;
            let slot = &mut result.modifiers[usize::from(item.slot)];
            slot.item_index = Some(item.id);
            slot.equipment = ability.skill_data_up.clone();
            axis_y[usize::from(item.slot)] = ability.y_move_dash_speed.unwrap_or_default();
        }
        // 4DC394 按部位升序逐次写回单精度。步行、起跳、奔跑都调用同一个 +450。
        for y in axis_y {
            result.axis_modifiers[1] += y;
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
            let equ = catalog.get(id)?;
            if instance.is_some() { result.worn_ids[slot as usize] = id; }
            if instance.is_some() && equ.max_durability.unwrap_or_default() > 0 {
                result.wear_slots |= 1 << slot;
            }
            let mut fields = catalog.item_info(archive, id)?;
            if slot == 9 {
                result.mastery.broken_weapon = item.is_some() && instance.is_none();
                result.weapon_id = id;
                let kind = equ
                    .parameters
                    .as_ref()
                    .and_then(|p| p.sub_type)
                    .context("missing weapon sub type")?;
                result.weapon_kind = kind.try_into()?;
                // 4DC3D0 只给空槽装入职业默认件。
                result.current_weapon_sub_type.get_or_insert(kind);
                result.weapon_attack_speed = catalog.get(item.map_or(id, |i| i.id))?
                    .parameters.as_ref().and_then(|p| p.ability.values.get("[attack speed]"))
                    .copied().unwrap_or_default();
            }
            if (11..=15).contains(&slot) && let Some(piece) = instance {
                let kind = usize::try_from(fields.number("[sub type]").context("missing armor type")?)?;
                let grade = fields.number("[grade]").context("missing armor grade")?;
                result.mastery.weights.get_mut(kind).context("invalid armor type")?
                    .add(slot, grade, piece.attribute & 31);
            }
            // 4DEC0E..4DEC20 默认实例的 additional 为零，不在背包生成虚构记录。
            self.variation
                .apply(&mut fields, id, slot, instance.map_or(0, |i| i.additional))?;
            let ability = Ability::from_fields(&fields)?;
            if slot == 9 && let Some(actual) = item {
                if instance.is_some() {
                    result.weapon_strength=ability.values.get("[physical attack]").copied().unwrap_or_default();
                    result.weapon_physical = ability.equipment_physical_attack.map_or(0, |row| row[0]);
                } else if super::equipment_effects::attack::AttackInstances::uses_quick_slots(actual.id)
                    || worn.iter().any(|v| v.slot==18 && v.id==24081) {
                    // 4DEB40 只过滤默认实例。46B821 的破损替身不改写 +1DB0 所指的原件。
                    let mut original = catalog.item_info(archive, actual.id)?;
                    self.variation.apply(&mut original, actual.id, slot, actual.additional)?;
                    result.weapon_strength=original.number("[physical attack]").unwrap_or_default();
                    result.weapon_physical = original.number("[equipment physical attack]").unwrap_or_default();
                }
            }
            let mut attack = EquipmentAttackAbility::from_ability(slot, &ability);
            if let Some(p) = &equ.parameters {
                result.hp_changes.extend_from_slice(&p.hp_changes);
            }
            if let Some(name) = equ
                .parameters
                .as_ref()
                .and_then(|p| p.attack_info.as_deref())
            {
                let path = dnf_pvf::passive_object::relative(&equ.path, name)?;
                let info = crate::attack::AttackInfo::from_script(&archive.read(&path)?)
                    .with_context(|| format!("equipment {id}: {path}"))?;
                // 夕阳骑士的说明为 2% 削减当前 HP 的 20%。共享 ATK 的旧版 31095 保留原表。
                attack.weakness = Some(if id == 31115 { [2., 20.] } else { info.weakness });
            }
            result.attacks.push(attack);
            result.common.add_equipment(&ability,slot)?;
            if let Some(item) = instance {
                self.upgrade_item(archive, catalog, item, &fields, &mut result)?;
            }
            for source in result.sets.iter().filter(|source| source.slot == slot) {
                let ability = &source.ability(catalog)?.ability;
                result
                    .attacks
                    .push(EquipmentAttackAbility::from_ability(slot, ability));
                result.common.add_equipment(ability,slot)?;
            }
            // 46B743、46BA23、4F14D9 在本件及套装之后取实际可用实例的附魔。
            if let Some(item) = instance
                && let Some(card) = catalog.1.enchanter.resolve(slot, item.enchant)?
            {
                result.common.add_equipment(card,slot)?;
                result.attacks.push(EquipmentAttackAbility::from_ability(slot, card));
            }
        }
        result.effects =
            super::equipment_effects::EffectSource::collect(catalog, worn, &result.sets)?;
        Ok(result)
    }

    /// 469016、8B376C 先取强化等级减一的表行，再以单精度应用等级和品级权重。
    fn upgrade_values(&self, fields: &ItemFields, attribute: u8, group: usize) -> Result<(f32, f32)> {
        let level = usize::from(attribute & 31);
        if level == 0 {
            return Ok((0., 0.));
        }
        let (grade, rarity) = grade_rarity(fields)?;
        if !(0..100).contains(&grade) {
            return Ok((0., 0.));
        }
        let row = self.upgrade.table.get(level - 1).context("upgrade level outside table")?;
        let weight = self.upgrade.stat_weights[rarity];
        let rate = (f64::from(grade) / f64::from(self.upgrade.level[group]) + 1.) as f32;
        let column = (2 * group).saturating_sub(1);
        let percent = if group == 0 { 0. } else { row[column + 1] * weight };
        Ok((rate * row[column] * weight, percent))
    }

    /// 469073..4691BC 按武器允许的首个职业和子类型计算两种无视攻击，穿戴和说明共用。
    pub fn weapon_upgrade_attack(
        &self,
        archive: &Archive,
        catalog: &Catalog,
        id: u32,
        fields: &ItemFields,
        attribute: u8,
    ) -> Result<[i32; 2]> {
        let (value, _) = self.upgrade_values(fields, attribute, 0)?;
        if value == 0. {
            return Ok([0; 2]);
        }
        let equ = catalog.get(id)?;
        let kind = equ.parameters.as_ref().and_then(|p| p.sub_type)
            .context("missing weapon sub type")?;
        let owner = (0..JOBS.len())
            .find(|&j| equ.check_job(j as u8).is_ok())
            .context("weapon has no owner")?;
        let (_, doc) = Document::for_job(archive, owner as u8)?;
        let rates = doc.upgrade_weapon_attack_power_rate.context("missing CHR upgrade rates")?;
        let pair = rates.get(usize::try_from(kind)?).context("invalid weapon kind")?;
        let mut attack = [0; 2];
        for (i, tag) in ["[equipment physical attack]", "[equipment magical attack]"]
            .iter().enumerate()
        {
            if fields.number(tag).unwrap_or_default() != 0 {
                attack[i] = truncate_i32(f64::from(value) * f64::from(pair[i] as f32));
            }
        }
        Ok(attack)
    }

    /// 469073、469218、469277 依部位生成实例属性，穿戴结算和物品说明共用。
    pub fn upgrade_bonuses(
        &self,
        archive: &Archive,
        catalog: &Catalog,
        id: u32,
        slot: u8,
        fields: &ItemFields,
        attribute: u8,
    ) -> Result<UpgradeBonuses> {
        let mut bonus = UpgradeBonuses::default();
        match slot {
            9 => {
                bonus.ignore_attack = self.weapon_upgrade_attack(archive, catalog, id, fields, attribute)?;
            }
            11..=18 => {
                let i = usize::from(slot >= 16);
                let (value, percent) = self.upgrade_values(fields, attribute, i + 1)?;
                bonus.ignore_defense[i] = truncate_i32(f64::from(value));
                bonus.flat_reduction[i] = percent;
            }
            _ => {}
        }
        Ok(bonus)
    }

    /// 45FE55 的增幅常量使用未减一的级别，和无视攻击、减伤分别累加。
    fn upgrade_item(
        &self,
        archive: &Archive,
        catalog: &Catalog,
        item: &EquippedItem,
        fields: &ItemFields,
        result: &mut EquipmentBonuses,
    ) -> Result<()> {
        let bonus = self.upgrade_bonuses(archive, catalog, item.id, item.slot, fields, item.attribute)?;
        for i in 0..2 {
            result.ignore_attack[i] += bonus.ignore_attack[i];
            result.ignore_defense[i] += bonus.ignore_defense[i];
            result.flat_reduction[i] += bonus.flat_reduction[i];
        }
        let option = item.enhance_type;
        let amplified = matches!(option, 1..=4);
        if amplified {
            let (tag, value) = self.amplification.bonus(
                fields,
                item.slot,
                item.attribute,
                option,
                item.enhance_value,
            )?;
            result.common.add_integer(tag, value);
        }
        Ok(())
    }
}

/// 读取强化和增幅共用的装备等级及稀有度。
fn grade_rarity(fields: &ItemFields) -> Result<(i32, usize)> {
    let grade = fields
        .number("[grade]")
        .context("missing equipment grade")?;
    let rarity = usize::try_from(
        fields
            .number("[rarity]")
            .context("missing equipment rarity")?,
    )?;
    ensure!(rarity < 6, "invalid equipment rarity");
    Ok((grade, rarity))
}

impl Amplification {
    /// 485470 装载增幅常量与等级、稀有度、部位倍率。
    pub fn load(archive: &Archive) -> Result<Self> {
        Ok(Self {
            amplified: Upgrade::load(archive, true)?,
            options: AmplifyItem::load(archive)?,
        })
    }

    /// 45FDF0 按实际强化等级索引，保留两次向零截断，最后加上实例基础值。
    pub fn bonus(
        &self,
        fields: &ItemFields,
        slot: u8,
        attribute: u8,
        option: u8,
        base: u16,
    ) -> Result<(&str, i32)> {
        ensure!((9..=18).contains(&slot), "invalid amplification slot");
        ensure!((1..=4).contains(&option), "invalid amplification option");
        let (grade, rarity) = grade_rarity(fields)?;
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
            .get(usize::from(attribute & 31))
            .context("invalid amplification level")?[usize::from(option - 1)];
        let delta = grade - self.amplified.correction_grade[rarity] - self.options.equip_level;
        let rate = f64::from(delta) * f64::from(self.options.by_level) + 1.;
        let scaled =
            truncate_i32(rate * f64::from(self.options.rarity[rarity]) * f64::from(constant));
        let bonus = truncate_i32(
            f64::from(scaled) * f64::from(self.options.by_type[usize::from(slot - 9)]),
        );
        Ok((tag, i32::from(base).wrapping_add(bonus)))
    }
}

impl Bonuses {
    /// 45B7C0 的直接属性只从当前作用域取值，不将条件效果、附魔说明或套装预览当作常驻属性。
    fn add_equipment(&mut self, ability: &Ability, slot:u8) -> Result<()> {
        self.ability_values(ability)?;
        // 45BFE5 的 +124 部位门：武器固有攻速只改动作速度，不写停顿属性 +358。
        if slot!=9 {self.ability_hit_pause(ability);}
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
                self.add_integer(tag, base);
            }
        }
        Ok(())
    }
}

impl EquipmentBonuses {
    /// 46EDF0 按当前第九槽的 EQU、LAY 和 CHR 同号动作建立武器 ANI，战斗判交不依赖绘制器先执行。
    pub fn install_motion_layers(&self,archive:&Archive,catalog:&Catalog,resources:&mut super::runtime_resources::CharacterResources)->Result<()> {
        use dnf_pvf::appearance::{EquipmentAppearance,LayerDocument};
        use std::sync::Arc;
        let weapon=catalog.get(self.weapon_id)?;
        let appearance=EquipmentAppearance::for_job(&archive.read(&weapon.path)?,self.job)?;
        let sources=appearance.layers.iter().map(|layer|Ok((layer.folder.as_str(),LayerDocument::parse(&archive.read(&layer.include)?)?)))
            .collect::<Result<Vec<_>>>()?;
        let motions=resources.motions.body_motions().map(|(key,_)|key).collect::<Vec<_>>();
        let frames = crate::animation::bounds::BodyFrames::default();
        for key in motions {
            if resources.motions.independent_layers(key).is_some() {continue;}
            let (tag,index)=key.declaration();
            let mut clips=Vec::new();
            let measure = resources.motions.needs_weapon_frame(key);
            let mut layers=Vec::new();
            for (folder,layer) in &sources {
                let motion=layer.motion_at(tag,folder,index)?;
                let path=dnf_pvf::character::resolve_path(&weapon.path,&motion)?.context("empty weapon motion")?;
                let source = dnf_pvf::ani::Animation::parse(&archive.read(&path)?)?;
                let clip=crate::animation::AnimationClip::from_animation(&source)?;
                clips.push(Arc::new(clip));
                if measure { layers.push(source); }
            }
            resources.motions.install_weapon_bodies(key,clips)?;
            if !measure { continue; }
            resources.motions.measure_weapon_layers(key, |layer, index| {
                let variation = appearance.variation.context("missing weapon variation")?;
                frames.weapon(archive, &layers[layer], variation, index)
            })?;
        }
        Ok(())
    }
    /// IRDCharacter 虚表 +644 → 4DCBD0。只读当前武器，空指针返回 -1。
    pub fn weapon_sub_type(&self) -> i32 {
        self.current_weapon_sub_type.unwrap_or(-1)
    }

    /// 按角色职业解释当前子类型，空槽和未定义编号均不匹配已知武器。
    pub fn weapon(&self) -> Option<WeaponSubType> {
        WeaponSubType::from_native(self.job, self.weapon_sub_type())
    }

    /// 只有该职业已定义的子类型能用于选择职业表。
    pub fn weapon_index(&self) -> Result<usize> {
        Ok(self.weapon().context("invalid weapon sub type")?.native_code() as usize)
    }

    /// 4E8584、4E858E 先结算技能，再查询当前装备对应的精通。返回是否需要重建基础属性。
    pub fn refresh_mastery(&mut self, player: &mut crate::jobs::player::PlayerCharacter) -> Result<bool> {
        self.mastery.refresh(
            self.job,
            self.weapon(),
            &player.runtime.skills,
            &mut player.skill_environment.modifier,
        )
    }

    /// 穿脱及耐久刷新替换后续攻击的来源；正在使用的攻击副本不累加新旧快照。
    pub fn install_attacks(&self, resources: &mut super::runtime_resources::CharacterResources) {
        resources.motions.temporary_equipment.set_hidden_layers(self.hidden_layers.clone());
        resources.attributes.axis_modifiers = self.axis_modifiers;
        resources.worn_ids = self.worn_ids;
        resources.equipment_attacks.clone_from(&self.attacks);
        resources.weapon_mastery = self.mastery.weapon;
        let mut damage =
            super::equipment_effects::damage::HitConditions::collect(&self.effects, self.job);
        damage.skill_damage = self.skill_damage;
        damage.specific = super::equipment_effects::specific::Specific::new(
            &self.worn_ids, &self.sets, self.weapon_physical, self.weapon_strength, self.job,
        );
        if self.worn_ids[18]==24081 {
            damage.counter_weapon=Some([self.weapon_physical,self.weapon_strength]);
        }
        damage.specific.bullet_guard=self.worn_ids[16]==20115 && resources.equipment_damage.specific.bullet_guard;
        resources.equipment_damage = damage;
    }

    /// 穿脱仅替换装备来源，角色职业、当前模式及 AI 修正仍属于原所有者。
    pub fn install_modifiers(&self, modifier: &mut crate::skill::SkillModifierChain) {
        modifier.slots.clone_from(&self.modifiers);
    }

    /// 45B8B5..45B964 的独立追加量不随四维二次放大。
    pub fn apply(&self, attributes: &mut CharacterAttributes) -> Result<()> {
        self.common.apply(attributes)?;
        attributes.weapon_attack_speed = self.weapon_attack_speed;
        attributes.hp_changes = self.hp_changes.iter().cloned().map(|r| (r, 0.)).collect();
        for i in 0..2 {
            attributes.armor_ignore_attack[i] += self.ignore_attack[i];
            attributes.armor_ignore_defense[i] += self.ignore_defense[i];
            attributes.flat_reduction[i] += self.flat_reduction[i];
        }
        self.mastery.apply(attributes)
    }
}

impl CharacterAttributes {
    /// 5A9E10 先撤销原效果，再按当前 HP 重新计算。只保存独立增量，反复跨阈值不会累积误差。
    pub(super) fn update_hp_changes(&mut self, hp: i32) -> bool {
        if self.hp_changes.is_empty() {
            return false;
        }
        let maximum = self.integer("[hp max]").expect("initialized HP attribute");
        let mut changed = false;
        for (rule, rate) in &mut self.hp_changes {
            let next = hp_change_rate(hp, maximum, rule.points);
            changed |= next != *rate;
            *rate = next;
        }
        changed
    }
}

/// 5A9F68 严格低于第一端点才挂接。45A2F0 单精度保存百分比和斜率，最后由 5B0D33 等乘百分之一。
fn hp_change_rate(hp: i32, maximum: i32, [[x0, y0], [x1, y1]]: [[f32; 2]; 2]) -> f32 {
    if maximum <= 0 || hp <= 0 || f64::from(hp as f32) / f64::from(maximum) * 100. >= f64::from(x0)
    {
        return 0.;
    }
    let x = (f64::from(hp) / f64::from(maximum) * 100.) as f32;
    let value = if x0 <= x1 {
        y0
    } else if x < x1 {
        y1
    } else {
        let slope = ((f64::from(y1) - f64::from(y0)) / (f64::from(x1) - f64::from(x0))) as f32;
        ((f64::from(y0) - f64::from(slope) * f64::from(x0)) + f64::from(slope) * f64::from(x))
            as f32
    };
    value * 0.01
}

/// 原 45BFE5 的武器旁路经实际装备来源收集器验收，护甲与装扮沿用同一字段消费者。
#[cfg(test)]
#[test]
fn noirpera_fighter_equipment_attack_pause_attribute()->Result<()> {
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf=Archive::open(root.join("dnf-client/Script.pvf"),&dnf_pvf::KeyMaterial::default())?;
    let evidence:serde_json::Value=serde_json::from_slice(&std::fs::read(root.join("docs/pvf-script/evidence/fighter-melee.json"))?)?;
    let actor=crate::jobs::player::PlayerCharacter::load_job(&pvf,1,[0.;3],0,0,60,2)?;
    for row in evidence["equipment_hit_pause"].as_array().context("missing native equipment rows")? {
        let mut ability=Ability::default();
        ability.values.insert("[attack speed]".into(),row["amount"].as_i64().unwrap() as i32);
        let mut bonuses=Bonuses::default();
        bonuses.add_equipment(&ability,row["slot"].as_u64().unwrap() as u8)?;
        let mut attributes=actor.runtime.attributes.clone();attributes.reset_values();
        bonuses.apply(&mut attributes)?;
        assert_eq!(attributes.attack_hit_pause_attribute,(row["result"].as_f64().unwrap() as f32),"{row}");
    }
    Ok(())
}

#[cfg(test)]
impl EquipmentRules {
    /// 测试共用实际部位、耐久和套装检查。只提供编号，所有属性从当前 EQU 读取。
    pub(crate) fn test_gear(
        &self,
        a: &Archive,
        catalog: &Catalog,
        job: u8,
        ids: &[u32],
    ) -> Result<EquipmentBonuses> {
        let mut items = Vec::new();
        for &id in ids {
            let e = catalog.get(id)?;
            items.push(EquippedItem {
                id,
                slot: e.slot,
                additional: 0,
                attribute: 0,
                durability: e.max_durability.unwrap_or(1).try_into()?,
                look: 0,
                enchant: 0,
                enhance_type: 0,
                enhance_value: 0,
                avatar_sockets: vec![],
            });
        }
        self.collect(a, catalog, job, &items)
    }
}
