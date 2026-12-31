//! 装扮加成只从当前穿戴快照重建，透明外观编号不参与属性或套装计数。
use super::{attributes::CharacterAttributes, character_entry::SkillLevelAdjustment};
use anyhow::{Context, Result, ensure};
use dnf_protocol::player::EquippedItem;
use dnf_pvf::{
    character::{ATTRIBUTE_TAGS, STATUS_RESISTANCE_TAGS},
    equipment::{Ability, Catalog, JOBS, SelectAbility},
};
use std::collections::{BTreeMap, BTreeSet};

/// 公共能力的整数与浮点读取入口不同，整数在原加法发生前不能先转成单精度。
#[derive(Debug)]
enum BonusValue {
    Integer(i32),
    Float(f32),
}
impl BonusValue {
    /// 原整数累加保留完整位模式；装扮浮点选择值进入整数槽时使用 CRT 向零截断。
    fn integer(&self) -> i32 {
        match *self {
            Self::Integer(value) => value,
            Self::Float(value) => crate::numeric::truncate_i32(f64::from(value)),
        }
    }
    /// 倍率与浮点属性仍按原单精度参数参与运算。
    fn floating(&self) -> f32 {
        match *self {
            Self::Integer(value) => value as f32,
            Self::Float(value) => value,
        }
    }
}

#[derive(Default, Debug)]
pub struct Bonuses {
    status_control: super::active_status::StatusControl,
    values: Vec<(String, BonusValue)>,
    hit_pause_attack_speed: Vec<f32>,
    pub skills: Vec<SkillLevelAdjustment>,
    pub room_speed: f32,
    pub pieces: BTreeMap<i32, usize>,
    pub full_sets: Vec<u32>,
}
/// 装扮选择字段与固定属性的同义名，说明和实际属性合并共用。
pub fn attribute_key(tag: &str) -> String {
    let key = match tag {
        "[HP_REGENRATE]" => "[hp regen speed]",
        "[MP_REGENRATE]" => "[mp regen speed]",
        "[INVENTORY_MAX_WEIGHT]" => "[inventory limit]",
        "[ACTIVESTATUS_TOLERANCE_ALL]" => "[all activestatus resistance]",
        "[ACTIVESTATUS_TOLERANCE_STUCK]" => "[stuck resistance]",
        "[ELEMENT_TOLERANCE_FIRE]" => "[fire resistance]",
        "[ELEMENT_TOLERANCE_WATER]" => "[water resistance]",
        "[ELEMENT_TOLERANCE_LIGHT]" => "[light resistance]",
        "[ELEMENT_TOLERANCE_DARK]" => "[dark resistance]",
        _ => tag,
    };
    key.to_ascii_lowercase().replace('_', " ")
}
impl Bonuses {
    /// 统一固定属性和选择属性的命名，速度保留千分值直到最终合并。
    pub(super) fn add(&mut self, tag: &str, value: f32) {
        self.values
            .push((attribute_key(tag), BonusValue::Float(value)));
    }
    /// EQU/STK 的整数及已算出的实例整数直接保存，复用同一属性命名和来源顺序。
    pub(super) fn add_integer(&mut self, tag: &str, value: i32) {
        self.values
            .push((attribute_key(tag), BonusValue::Integer(value)));
    }
    /// 保留每条职业编号和原顺序，统一在 4E2F70 对应入口判断是否适用。
    pub(super) fn skill(&mut self, owner: &str, skill: i32, amount: i32) -> Result<()> {
        let job = if owner == "[common]" {
            SkillLevelAdjustment::COMMON_JOB
        } else {
            JOBS.iter()
                .position(|&name| name == owner)
                .context("invalid skill owner")? as i32
        };
        self.skills
            .push(SkillLevelAdjustment { job, skill, amount });
        Ok(())
    }
    /// 单件、镶嵌、成套和计件属性使用同一入口。
    fn ability(&mut self, a: &Ability) -> Result<()> {
        self.ability_values(a)?;
        self.ability_hit_pause(a);
        for (key, range) in [
            ("[equipment physical attack]", a.equipment_physical_attack),
            ("[equipment magical attack]", a.equipment_magical_attack),
            ("[equipment physical defense]", a.equipment_physical_defense),
            ("[equipment magical defense]", a.equipment_magical_defense),
        ] {
            if let Some([lo, hi]) = range {
                ensure!(lo == hi, "variable avatar equipment stat requires quality");
                self.add_integer(key, lo);
            }
        }
        Ok(())
    }
    /// 45BFE5..45C0D1 另写 +358；部位门由收集者判断，保留各来源的 f32 相加顺序。
    pub(super) fn ability_hit_pause(&mut self, a: &Ability) {
        for (key,value) in &a.values {
            self.record_hit_pause_speed(key,*value as f32);
        }
        for (key,value) in &a.floats {
            self.record_hit_pause_speed(key,*value);
        }
    }
    /// 装扮可选属性沿用同一 +C8 消费者；只登记原攻击速度列。
    fn record_hit_pause_speed(&mut self, tag:&str,value:f32) {
        if attribute_key(tag)=="[attack speed]" {self.hit_pause_attack_speed.push(value);}
    }
    /// 普通装备与装扮共用标量、技能等级和城镇速度的属性追加入口。
    pub(super) fn ability_values(&mut self, a: &Ability) -> Result<()> {
        self.status_control.append(&a.status_controls);
        for (k, &v) in &a.values {
            self.add_integer(k, v);
        }
        for (k, &v) in &a.floats {
            self.add(k, v);
        }
        for (owner, id, level) in &a.skill_levelup {
            self.skill(owner, *id, *level)?;
        }
        self.room_speed += a.room_speed.unwrap_or_default();
        Ok(())
    }
    /// 按真实部位去重，主件清单逐编号核对，计件套装逐档累计。
    pub fn collect(catalog: &Catalog, job: u8, worn: &[EquippedItem]) -> Result<Self> {
        ensure!(usize::from(job) < JOBS.len(), "invalid avatar job");
        let mut bonus = Self::default();
        let mut avatars: Vec<_> = worn.iter().filter(|item| item.slot < 9).collect();
        avatars.sort_by_key(|item| item.slot);
        let ids: BTreeSet<_> = avatars.iter().map(|item| item.id).collect();
        let mut slots = BTreeSet::new();
        for item in avatars {
            let equ = catalog.get(item.id)?;
            equ.check_job(job)?;
            ensure!(
                equ.slot == item.slot && slots.insert(equ.slot),
                "invalid worn avatar"
            );
            let a = equ.avatar.as_ref().context("missing avatar")?;
            bonus.ability(&a.ability)?;
            if let Some(option) = a.select_ability.get(usize::from(item.durability)) {
                match option {
                    SelectAbility::SkillLevel { job, skill, level } => {
                        bonus.skill(job, *skill, *level)?
                    }
                    SelectAbility::Status {
                        attribute, value, ..
                    } => {
                        bonus.add(attribute,*value);
                        bonus.record_hit_pause_speed(attribute,*value);
                    },
                }
            }
            if let Some(set) = &a.set_ability
                && !a.set_items.is_empty()
                && a.set_items.iter().all(|id| ids.contains(id))
            {
                bonus.full_sets.push(item.id);
                bonus.ability(set)?;
            }
            for jewel in catalog
                .1
                .validate(a, item.durability, &item.avatar_sockets)?
            {
                bonus.ability(&jewel.enchant)?;
            }
            if let Some(&id) = a.integers.get("[part set index]") {
                let set = catalog.1.sets.get(&id).context("unknown avatar part set")?;
                if set.slots.contains_key(&equ.slot) {
                    *bonus.pieces.entry(id).or_default() += 1;
                }
            }
        }
        for (id, count) in bonus.pieces.clone() {
            for (_, a) in catalog.1.sets[&id].pieces.range(..=count) {
                bonus.ability(a)?;
            }
        }
        Ok(bonus)
    }
    /// 从新装载的 CHR 或网络基础记录起算，百分比和装备防御进入各自的公共字段。
    pub fn apply(&self, a: &mut CharacterAttributes) -> Result<()> {
        a.status_control = self.status_control;
        for value in &self.hit_pause_attack_speed {
            a.attack_hit_pause_attribute=(f64::from(a.attack_hit_pause_attribute)
                +f64::from(*value)*f64::from(0.001_f32)) as f32;
        }
        for (key, value) in &self.values {
            let n = value.floating();
            let integer = value.integer();
            let tag = key.as_str();
            match tag {
                "[hp max]" => a.add_flat_maximum(tag, f64::from(integer))?,
                "[attack speed]" | "[cast speed]" | "[move speed]" => {
                    a.add_multiplier(tag, n, 0.001)?
                }
                "[mp regen speed rate]" => a.add_multiplier("[mp regen speed]", n, 0.01)?,
                "[mp max rate]" => a.add_multiplier("[mp max]", n, 0.01)?,
                "[equipment physical attack]" => a.weapon_attack[0].add_base(integer),
                "[equipment magical attack]" => a.weapon_attack[1].add_base(integer),
                "[anti evil]" => a.exorcism = a.exorcism.wrapping_add(integer),
                "[rigidity]" => a.hit_stun.add_base(integer),
                "[fire attack]" => a.elemental_damage[0].add_base(integer),
                "[water attack]" => a.elemental_damage[1].add_base(integer),
                "[dark attack]" => a.elemental_damage[2].add_base(integer),
                "[light attack]" => a.elemental_damage[3].add_base(integer),
                "[equipment physical defense]" => a.equipment_defense[0].add_base(integer),
                "[equipment magical defense]" => a.equipment_defense[1].add_base(integer),
                "[physical absolute defense]" => a.flat_reduction[0] += n / 100.,
                "[magical absolute defense]" => a.flat_reduction[1] += n / 100.,
                "[physical critical hit]" => a.critical_hit[0] += n,
                "[magical critical hit]" => a.critical_hit[1] += n,
                "[stuck]" => {
                    a.equipment_stuck += n;
                    a.hit_rate -= n;
                }
                "[stuck on attack]" => {
                    a.stuck_on_attack += n;
                    a.hit_rate -= n;
                }
                "[all activestatus resistance]" | "[all elemental resistance]" => {
                    let group = if tag == "[all elemental resistance]" {
                        &ATTRIBUTE_TAGS[6..10]
                    } else {
                        STATUS_RESISTANCE_TAGS
                    };
                    for &t in group {
                        a.add_base(t, integer)?;
                    }
                }
                _ => a.add_base(tag, integer)?,
            }
        }
        Ok(())
    }
}
