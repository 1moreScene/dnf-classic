//! 4E24F0 的五类防具和 5C13F0 的职业武器精通。数值来自当前角色的技能表。
use crate::character::active_status::ActiveStatus;
use crate::jobs::constants::{common, fighter, gunner, job, mage, priest, swordman};
use crate::global::skill::{GetLevelData, GetSkill, GetSkillLevel};
#[cfg(test)]
#[path = "mastery/mastery_test.rs"]
mod tests;
use super::attributes::CharacterAttributes;
use super::weapon::{FighterWeapon, GunnerWeapon, MageWeapon, PriestWeapon, SwordmanWeapon, WeaponSubType};
use crate::{
    attack::AttackInfo,
    numeric::truncate_i32,
    skill::{SkillCollection, SkillModifierChain},
};
use anyhow::{Context, Result};

/// 5BCD60 的单精度表按 11 至 15 遍历。两路按防具子类型独立累计。
#[derive(Debug, Default, Clone, Copy)]
pub(super) struct ArmorWeight {
    weight: f32,
    grade: f32,
}

impl ArmorWeight {
    /// 5BC2C0 只访问可用件。45A8C0 的强化等级先按整数除以三，再参与加权。
    pub(super) fn add(&mut self, slot: u8, grade: i32, upgrade: u8) {
        let part = [0.30_f32, 0.20, 0.25, 0.15, 0.10][usize::from(slot - 11)];
        self.weight += part;
        self.grade = (f64::from(self.grade)
            + f64::from(part) * f64::from(grade + i32::from(upgrade / 3)))
            as f32;
    }
}

/// D46468 和 4E255C..4E298F。先取职业技能，最后再试通用技能。男女枪按各自的技能表取值。
fn candidates(job: u8, kind: usize) -> &'static [i32] {
    match (kind, i32::from(job)) {
        (0, job::SWORDMAN) => &[swordman::SOUL_BENDER_CLOTH_MASTERY, common::ARMOR_MASTERY_CLOTH],
        (0, job::FIGHTER) => &[fighter::NEN_MASTER_CLOTH_MASTERY, common::ARMOR_MASTERY_CLOTH],
        (0, job::GUNNER | job::AT_GUNNER) => &[
            gunner::MECHANIC_CLOTH_MASTERY,
            common::ARMOR_MASTERY_CLOTH,
        ],
        (0, job::MAGE) => &[
            mage::ELEMENTALIST_CLOTH_MASTERY,
            mage::SUMMONER_CLOTH_MASTERY,
            common::ARMOR_MASTERY_CLOTH,
        ],
        (0, job::PRIEST) => &[priest::EXORCIST_CLOTH_MASTERY, common::ARMOR_MASTERY_CLOTH],
        (0, _) => &[common::ARMOR_MASTERY_CLOTH],
        (1, job::GUNNER | job::AT_GUNNER) => &[
            gunner::RANGER_LEATHER_MASTERY,
            gunner::SPITFIRE_LEATHER_MASTERY,
            common::ARMOR_MASTERY_LEATHER,
        ],
        (1, job::MAGE) => &[
            mage::BATTLE_MAGE_LEATHER_MASTERY,
            mage::WITCH_LEATHER_MASTERY,
            common::ARMOR_MASTERY_LEATHER,
        ],
        (1, _) => &[common::ARMOR_MASTERY_LEATHER],
        (2, job::SWORDMAN) => &[
            swordman::WEAPON_MASTER_LIGHT_MASTERY,
            common::ARMOR_MASTERY_LIGHT,
        ],
        (2, job::FIGHTER) => &[
            fighter::STRIKER_LIGHT_MASTERY,
            fighter::GRAPPLER_LIGHT_MASTERY,
            common::ARMOR_MASTERY_LIGHT,
        ],
        (2, job::PRIEST) => &[priest::MONK_LIGHT_MASTERY, common::ARMOR_MASTERY_LIGHT],
        (2, _) => &[common::ARMOR_MASTERY_LIGHT],
        (3, job::SWORDMAN) => &[swordman::BERSERKER_HEAVY_MASTERY, common::ARMOR_MASTERY_HEAVY],
        (3, job::FIGHTER) => &[fighter::BRAWLER_HEAVY_MASTERY, common::ARMOR_MASTERY_HEAVY],
        (3, job::GUNNER | job::AT_GUNNER) => &[
            gunner::LAUNCHER_HEAVY_MASTERY,
            common::ARMOR_MASTERY_HEAVY,
        ],
        (3, job::PRIEST) => &[priest::EXORCIST_HEAVY_MASTERY, common::ARMOR_MASTERY_HEAVY],
        (3, _) => &[common::ARMOR_MASTERY_HEAVY],
        (4, job::SWORDMAN) => &[swordman::ASURA_PLATE_MASTERY, common::ARMOR_MASTERY_PLATE],
        (4, job::PRIEST) => &[
            priest::CRUSADER_PLATE_MASTERY,
            priest::EXORCIST_PLATE_MASTERY,
            common::ARMOR_MASTERY_PLATE,
        ],
        (4, _) => &[common::ARMOR_MASTERY_PLATE],
        _ => &[],
    }
}

/// 4E24F0 按技能实际等级选取，未掌握的重甲、板甲使用通用惩罚列。
fn select_armor(job: u8, kind: usize, has: impl Fn(i32) -> bool) -> Option<(i32, bool)> {
    let ids = candidates(job, kind);
    if let Some(&id) = ids.iter().find(|&&id| has(id)) {
        return Some((id, true));
    }
    (kind >= 3).then_some((*ids.last()?, false))
}

/// 5BE160 按同类防具合计后截断点数，9C1750 则保留单件的小数。
#[derive(Debug, Default, Clone, PartialEq)]
pub struct ArmorChange<T = i32> {
    pub mp_regen: f32,
    pub cast: f32,
    pub mp_rate: f32,
    pub intelligence: T,
    pub spirit: T,
    pub magic_critical: f32,
    pub movement: f32,
    pub attack: f32,
    pub critical: f32,
    pub strength: T,
    pub recovery: T,
    pub defense: T,
    pub vitality: T,
    pub hp: T,
    pub stuck: f32,
    pub mp: T,
}

impl ArmorChange<f32> {
    /// 9CC204..9CC264 只传入悬停件的部位、子类型和强化后等级。倍率保持脚本单位。
    pub fn for_item(
        pvf: &dnf_pvf::Archive,
        job: u8,
        slot: u8,
        fields: &dnf_pvf::equipment::ItemFields,
        attribute: u8,
        has: impl Fn(i32) -> bool,
    ) -> Result<Option<(Option<i32>, Self)>> {
        anyhow::ensure!((11..=15).contains(&slot), "invalid armor slot");
        let kind = usize::try_from(fields.number("[sub type]").context("missing armor type")?)?;
        let Some((id, active)) = select_armor(job, kind, has) else {
            return Ok(None);
        };
        let table = crate::skill::learning::load(pvf, job, id.try_into()?)?;
        let mut w = ArmorWeight::default();
        w.add(
            slot,
            fields.number("[grade]").context("missing armor grade")?,
            attribute & 31,
        );
        let learned = active.then_some(id);
        Ok(Some((
            learned,
            Self::project(
                job,
                kind,
                w,
                learned,
                &table.static_data,
                |v| v as f32,
                |v, _| v as f32,
            ),
        )))
    }
}

impl<T: Default> ArmorChange<T> {
    /// 5BCF30 和 5BDE50 共用静态列。单件说明和实际属性只在数值单位和取整时机上有区别。
    fn project(
        job: u8,
        kind: usize,
        w: ArmorWeight,
        learned: Option<i32>,
        data: &[i32],
        points: impl Fn(f64) -> T,
        scale: impl Fn(f64, f32) -> f32,
    ) -> Self {
        let mut r = Self::default();
        let value = |i: usize| data.get(i).copied().unwrap_or_default() as f32;
        let weighted = |i| f64::from(value(i)) * f64::from(w.weight);
        let rate = |i, unit| scale(weighted(i), unit);
        let base = |i| points(weighted(i));
        let graded = |i| {
            points(
                f64::from(value(i) * w.weight) + f64::from(value(i + 1) / 10.) * f64::from(w.grade),
            )
        };
        let critical = |i| (value(i) / 10.) * w.weight;
        let Some(index) = learned else {
            // 5BDE50：未掌握重甲或板甲时，仍从该职业的 SKL 取得三项惩罚。
            let i = if kind == 3 { 1 } else { 6 };
            r.mp_regen = rate(i, 0.01);
            r.cast = rate(i + 1, 0.001);
            r.attack = rate(i + 2, 0.001);
            return r;
        };
        match kind {
            0 => {
                r.mp_regen = rate(0, 0.01);
                r.cast = rate(1, 0.001);
                r.mp_rate = rate(2, 0.01);
                r.intelligence = graded(4);
                r.spirit = graded(6);
            }
            1 => {
                r.attack = rate(0, 0.001);
                r.critical = critical(1);
            }
            2 => {
                r.strength = graded(0);
                r.recovery = base(2);
            }
            3 | 4 => {
                r.defense = points(f64::from(value(0) / 10.) * f64::from(w.grade));
                if kind == 4 {
                    r.vitality = graded(1);
                    r.mp_regen = rate(3, 0.01);
                    r.cast = rate(4, 0.001);
                    r.attack = rate(5, 0.001);
                }
            }
            _ => unreachable!(),
        }
        match (i32::from(job), index) {
            (job::SWORDMAN, swordman::BERSERKER_HEAVY_MASTERY) => r.hp = graded(1),
            (job::SWORDMAN, swordman::ASURA_PLATE_MASTERY) => {
                r.intelligence = graded(6);
                r.mp = graded(8);
                r.spirit = graded(10);
            }
            (job::SWORDMAN, swordman::SOUL_BENDER_CLOTH_MASTERY) | (job::MAGE, mage::SUMMONER_CLOTH_MASTERY) => r.movement = rate(8, 0.001),
            (job::SWORDMAN, swordman::WEAPON_MASTER_LIGHT_MASTERY) | (job::PRIEST, priest::MONK_LIGHT_MASTERY) => r.vitality = graded(3),
            (job::FIGHTER, fighter::STRIKER_LIGHT_MASTERY) => r.critical = critical(3),
            (job::FIGHTER, fighter::GRAPPLER_LIGHT_MASTERY) => {
                r.defense = points(f64::from(value(3) / 10.) * f64::from(w.grade));
                r.vitality = graded(4);
                r.spirit = graded(6);
            }
            (job::FIGHTER, fighter::BRAWLER_HEAVY_MASTERY) => {
                r.strength = graded(1);
                r.intelligence = graded(3);
                r.spirit = graded(5);
            }
            (job::GUNNER | job::AT_GUNNER, gunner::RANGER_LEATHER_MASTERY) => r.strength = graded(4),
            (job::GUNNER | job::AT_GUNNER, gunner::SPITFIRE_LEATHER_MASTERY) => {
                r.strength = graded(4);
                r.intelligence = graded(6);
                r.cast = rate(8, 0.001);
            }
            (job::GUNNER | job::AT_GUNNER, gunner::LAUNCHER_HEAVY_MASTERY) => {
                r.strength = graded(1);
                r.stuck = critical(3);
            }
            (job::MAGE, mage::BATTLE_MAGE_LEATHER_MASTERY) => {
                r.strength = graded(4);
                r.intelligence = graded(6);
                r.mp_regen = rate(8, 0.01);
                r.cast = rate(9, 0.001);
            }
            (job::MAGE, mage::WITCH_LEATHER_MASTERY) => {
                r.strength = graded(2);
                r.intelligence = graded(4);
                r.mp_regen = rate(6, 0.01);
                r.magic_critical = critical(7);
                r.cast = rate(8, 0.001);
            }
            (job::MAGE, mage::ELEMENTALIST_CLOTH_MASTERY) => r.magic_critical = critical(8),
            (job::PRIEST, priest::CRUSADER_PLATE_MASTERY) => {
                r.hp = graded(6);
                r.mp = graded(8);
                r.spirit = graded(10);
                r.intelligence = graded(12);
            }
            (job::PRIEST, priest::EXORCIST_HEAVY_MASTERY) => {
                r.strength = graded(1);
                r.vitality = graded(3);
                r.hp = graded(5);
            }
            (job::PRIEST, priest::EXORCIST_PLATE_MASTERY) => {
                r.hp = graded(6);
                r.strength = graded(8);
            }
            _ => {}
        }
        r
    }
}

impl ArmorChange {
    /// 5BE160 使用当前角色的静态技能表，按同类的累计权重和等级计算。
    fn read(job: u8, kind: usize, w: ArmorWeight, skills: &SkillCollection) -> Result<Self> {
        let Some((id, active)) = select_armor(job, kind, |id| {
            GetSkillLevel(skills, id) > 0
        }) else {
            return Ok(Self::default());
        };
        let s = GetSkill(skills, id).context("missing armor skill")?;
        Ok(Self::project(
            job,
            kind,
            w,
            active.then_some(id),
            &s.data.static_data,
            truncate_i32,
            |v, unit| (v * f64::from(unit)) as f32,
        ))
    }

    /// 基础、倍率和攻击时 STUCK 走原字段，临时增益在此结果之上投影。
    fn apply(&self, a: &mut CharacterAttributes) -> Result<()> {
        // 5BE366 与 5BE38E 分别写 +240 和 +358；后者由 ATK 命中停顿安装消费。
        a.attack_hit_pause_attribute += self.attack;
        for (tag, n) in [
            ("[mp regen speed]", self.mp_regen),
            ("[cast speed]", self.cast),
            ("[mp max]", self.mp_rate),
            ("[move speed]", self.movement),
            ("[attack speed]", self.attack),
        ] {
            if n != 0. {
                a.add_multiplier(tag, n, 1.)?;
            }
        }
        for (tag, n) in [
            ("[physical attack]", self.strength),
            ("[physical defense]", self.vitality),
            ("[magical attack]", self.intelligence),
            ("[magical defense]", self.spirit),
            ("[hp max]", self.hp),
            ("[mp max]", self.mp),
            ("[hit recovery]", self.recovery),
        ] {
            if n != 0 {
                a.add_base(tag, n)?;
            }
        }
        a.equipment_defense[0].add_base(self.defense);
        a.critical_hit[0] += self.critical;
        a.critical_hit[1] += self.magic_critical;
        a.stuck_on_attack -= self.stuck;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct WeaponMastery {
    power: [f32; 2],
    attack_speed: f32,
    pub(crate) draw_rate: Option<f32>,
    accuracy: f32,
    critical: f32,
    bleeding: Option<[i32; 4]>,
}

/// 鬼剑士的 +644 子类型与 5C13F0 对应的精通编号，职业攻击与属性共用。
pub(crate) fn sword_skill(kind: SwordmanWeapon) -> Option<i32> {
    match kind {
        SwordmanWeapon::ShortSword => Some(swordman::SHORT_SWORD_MASTERY),
        SwordmanWeapon::Katana => Some(swordman::BLADE_MASTERY),
        SwordmanWeapon::Blunt => Some(swordman::BLUNT_MASTERY),
        SwordmanWeapon::GreatSword => Some(swordman::HEAVY_SWORD_MASTERY),
        SwordmanWeapon::LightSword => Some(swordman::LIGHT_SWORD_MASTERY),
        SwordmanWeapon::Sword => None,
    }
}

impl WeaponMastery {
    /// 5C13F0 的类型向量和等级列。5C10B0、5C11D0 先拒绝损坏实例，再按实际子类型匹配。
    fn read(
        weapon: WeaponSubType,
        skills: &SkillCollection,
        modifier: &mut SkillModifierChain,
    ) -> Self {
        use WeaponSubType::*;
        let mut r = Self::default();
        let id = match weapon {
            Swordman(kind) => match sword_skill(kind) {
                Some(id) => id,
                None => return r,
            },
            Fighter(FighterWeapon::Claw) => fighter::CLAW_MASTERY,
            Gunner(GunnerWeapon::HandCannon) => gunner::HAND_CANNON_MASTERY,
            Mage(MageWeapon::Spear) => mage::SPEAR_MASTERY,
            Mage(MageWeapon::Pole) => mage::POLE_MASTERY,
            Priest(PriestWeapon::Scythe) => priest::SCYTHE_MASTERY,
            Priest(PriestWeapon::BattleAxe) => priest::BATTLE_AXE_MASTERY,
            _ => return r,
        };
        let Some(s) = GetSkill(skills, id).filter(|s| s.level > 0) else {
            return r;
        };
        let v = |i| GetLevelData(s, i, s.level, None);
        let rate = |i| v(i) as f32 * 0.001;
        let percent = |i| v(i) as f32 * 0.1;
        match weapon {
            Swordman(kind) => {
                r.power = [rate(0), rate([8, 9, 9, 10, 0, 13][kind.index()])];
                r.accuracy = percent(1);
            }
            Fighter(_) => {
                r.power = [rate(2), rate(3)];
                r.bleeding = Some([v(0), v(1), v(4), v(5)]);
            }
            Gunner(_) => {
                r.power[0] = rate(1);
                // 70B14F..70B183 拔枪另取有所有者的第零列，手炮攻击倍率仍按无所有者的原列。
                let draw = GetLevelData(s, 0, s.level, Some(modifier));
                r.draw_rate = Some((1. + f64::from(draw) * f64::from(0.001_f32)) as f32);
            }
            Mage(kind) => {
                r.attack_speed = rate(0);
                r.power[0] = rate(1);
                if kind == MageWeapon::Spear {
                    r.critical = percent(2);
                } else {
                    r.accuracy = percent(2);
                }
            }
            Priest(PriestWeapon::Scythe) => r.critical = percent(1),
            Priest(_) => r.accuracy = percent(1),
        }
        r
    }

    /// 5C11D0 只修改本次允许应用武器的 ATK。按遇到的首个空槽或同类槽追加。
    pub(crate) fn install(self, attack: &mut AttackInfo) {
        if !attack.weapon_damage_apply {
            return;
        }
        attack.stuck -= self.accuracy;
        attack.critical_hit += self.critical;
        if let Some([chance, level, duration, damage]) = self.bleeding
            && let Some(slot) = attack
                .active_status
                .iter_mut()
                .find(|s| s.is_empty() || s.status == ActiveStatus::Bleeding as i32)
        {
            if slot.is_empty() {
                *slot = crate::attack::AttackActiveStatus {
                    status: ActiveStatus::Bleeding as i32,
                    ..Default::default()
                };
            }
            slot.probability += chance as f32 * 0.1;
            slot.level = slot.level.wrapping_add(level);
            slot.duration = slot.duration.wrapping_add(duration);
            slot.parameters.clear();
            slot.parameters.push(damage);
        }
    }
}

/// 职业常驻抗性和条件回避分别投影到普通属性与命中判定，不能把背击加成计入常态面板。
#[derive(Debug, Default, PartialEq)]
pub(crate) struct PassiveDefense {
    pub resistances: Vec<(&'static str, i32)>,
    pub back_stuck: f32,
    pub counter_stuck: i32,
}

#[derive(Debug, Default)]
pub(super) struct EquipmentMastery {
    pub weights: [ArmorWeight; 5],
    pub broken_weapon: bool,
    armor: Vec<ArmorChange>,
    critical: [f32; 4],
    guild: [i32; 4],
    defense: PassiveDefense,
    pub weapon: WeaponMastery,
}

impl EquipmentMastery {
    /// 4E3E10 在技能等级重算之后重新选取附加能力，重复快照不会把上次的加成带回。
    pub fn refresh(
        &mut self,
        job: u8,
        weapon: Option<WeaponSubType>,
        skills: &SkillCollection,
        modifier: &mut SkillModifierChain,
    ) -> Result<bool> {
        let mut armor = vec![];
        for (i, &w) in self.weights.iter().enumerate() {
            if w.weight != 0. {
                armor.push(ArmorChange::read(job, i, w, skills)?);
            }
        }
        // 5C110E..5C1126 的 -1 不匹配任何武器精通，其他被动仍须重算。
        let weapon = weapon
            .filter(|_| !self.broken_weapon)
            .map(|w| WeaponMastery::read(w, skills, modifier))
            .unwrap_or_default();
        // 4E6EC1..4E7240。普通暴击与背击暴击分开保存，公会能力按原列序读出。
        let mut level_data = |id, column| GetSkill(skills, id).filter(|s| s.level > 0)
            .map_or(0, |s| GetLevelData(s, column, s.level, Some(modifier)));
        let critical = [
            common::PHYSICAL_CRITICAL_HIT_UP,
            common::MAGICAL_CRITICAL_HIT_UP,
            common::PHYSICAL_BACK_ATTACK_CRITICAL,
            common::MAGICAL_BACK_ATTACK_CRITICAL,
        ].map(|id| level_data(id, 0) as f32 * 0.1);
        let guild = [0, 1, 2, 3].map(|column| level_data(common::GUILD_STATUS_UP, column));
        let defense = match i32::from(job) {
            job::SWORDMAN => crate::jobs::swordman::passive_defense(skills, modifier),
            job::FIGHTER => {
                let mut defense = crate::jobs::fighter::nen_buff::passive_defense(skills, modifier);
                crate::jobs::fighter::brawler::passive_defense(skills, modifier, &mut defense);
                defense
            }
            _ => PassiveDefense::default(),
        };
        let changed = weapon != self.weapon || armor != self.armor
            || self.critical != critical || self.guild != guild || self.defense != defense;
        self.defense = defense;
        self.critical = critical;
        self.guild = guild;
        self.weapon = weapon;
        self.armor = armor;
        Ok(changed)
    }

    /// 5C10B0 先加武器独立倍率，5BE160 再依布、皮、轻、重、板顺序合入防具。
    pub fn apply(&self, a: &mut CharacterAttributes) -> Result<()> {
        for (field, rate) in a.weapon_attack.iter_mut().zip(self.weapon.power) {
            field.multiplier += rate;
        }
        if self.weapon.attack_speed != 0. {
            a.add_multiplier("[attack speed]", self.weapon.attack_speed, 1.)?;
        }
        for i in 0..2 {
            a.critical_hit[i] += self.critical[i];
            a.back_critical_hit[i] += self.critical[i + 2];
        }
        for (tag, n) in ["[physical attack]", "[physical defense]", "[magical attack]", "[magical defense]"].into_iter().zip(self.guild) {
            if n != 0 { a.add_base(tag, n)?; }
        }
        for change in &self.armor {
            change.apply(a)?;
        }
        for &(tag, value) in &self.defense.resistances {
            a.add_base(tag, value)?;
        }
        a.back_stuck += self.defense.back_stuck;
        a.counter_stuck = a.counter_stuck.wrapping_add(self.defense.counter_stuck);
        Ok(())
    }
}

#[cfg(test)]
include!("mastery_test.rs");
