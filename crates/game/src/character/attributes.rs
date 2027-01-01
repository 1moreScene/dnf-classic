//! CHR 基础属性与等级成长：保留原紧凑记录、换算与最终 getter 的不同精度边界。
use dnf_pvf::equipment::change_status as stat;
use crate::numeric::truncate_i32;
use anyhow::{Context, Result, ensure};
use dnf_pvf::{
    Archive,
    character::{ATTRIBUTE_TAGS, Document},
};
use serde::Serialize;
use std::{borrow::Cow, collections::BTreeMap};

/// CHR 属性键按 ASCII 小写查找。逐帧读取的标准标签可直接借用，外部混合大小写仍按原规则转换。
fn attribute_key(tag: &str) -> Cow<'_, str> {
    if tag.bytes().any(|b| b.is_ascii_uppercase()) {
        Cow::Owned(tag.to_ascii_lowercase())
    } else {
        Cow::Borrowed(tag)
    }
}

#[cfg(test)]
#[path = "attributes_test.rs"]
mod tests;

/// 7A6C10 在角色攻防倍率结算后统一应用的下限。
pub(crate) const MIN_COMBAT_STAT: i32 = -1500;

/// 属性的整数基值和独立单精度倍率；最大 HP 采用 7A6D60 的整数→f32→乘法→CRT 顺序。
#[derive(Clone, Copy, Debug, Serialize)]
pub struct AttributeValue {
    pub base: i32,
    pub multiplier: f32,
}
impl Default for AttributeValue {
    /// 原 7A3330 的普通整数属性重置为基值零、独立倍率一。
    fn default() -> Self {
        Self {
            base: 0,
            multiplier: 1.0,
        }
    }
}
impl AttributeValue {
    /// 7A6C10 的战斗属性下限应用在倍率以后。临时加成只取相对于同一角色的差值。
    pub(crate) fn combat_delta(mut self, amount: i32) -> f32 {
        let base = self.integer().max(MIN_COMBAT_STAT);
        self.add_base(amount);
        self.integer().max(MIN_COMBAT_STAT) as f32 - base as f32
    }

    /// 原 BD3B00 与装备整数安装保留 i32 回绕，直到最终 getter 才转换为单精度。
    pub fn add_base(&mut self, value: i32) {
        self.base = self.base.wrapping_add(value);
    }

    /// 对应原整数属性 getter；乘法不提前写回 f32。
    pub fn integer(self) -> i32 {
        truncate_i32(f64::from(self.base as f32) * f64::from(self.multiplier))
    }
}

/// 全职业共用的属性所有者；初始声明与成长后的运行时值分开，缺省值来自原初始化。
#[derive(Clone, Debug, Serialize)]
pub struct CharacterAttributes {
    pub declarations: BTreeMap<String, f64>,
    pub level: i8,
    pub stamina: u8,
    pub grow_type: u8,
    #[serde(skip)]
    pub(crate) pvp: Option<[f32; 13]>,
    #[serde(skip)]
    dungeon_revision: bool,
    /// 936933、9369A5 的等级来自战场档位上限，独立于角色实际等级及 DGN 的基准等级。
    #[serde(skip)]
    pub(crate) war_room_level: Option<i16>,
    #[serde(skip)]
    reference_scales: [f32; 2],
    /// HP 紧凑记录和已安装的基础部分，不含装备、状态和追加点数。
    #[serde(skip)]
    compact_hp: (i32, i32),
    values: BTreeMap<String, AttributeValue>,
    #[serde(skip)]
    pub(super) status_modifiers: super::active_status::StatusModifiers,
    #[serde(skip)]
    pub(crate) element_tolerances: Vec<dnf_pvf::equipment::ChangeStatus>,
    #[serde(skip)]
    pub(crate) elemental_weak: Vec<crate::action::appendage::elemental_weak::Reduction>,
    #[serde(skip)]
    pub(super) hp_changes: Vec<(dnf_pvf::equipment::HpChange, f32)>,
    #[serde(skip)]
    pub status_control: super::active_status::StatusControl,
    pub jump_speed: i32,
    /// 4BCFA0 读取当前武器 +FC 返回的装备资料，不包括其他部位、强化和临时增益。
    #[serde(skip)]
    pub(super) weapon_attack_speed: i32,
    pub weapon_attack: [AttributeValue; 2],
    /// 5B07B8、5B08BE 写属性组 +360/+370。面板与独立攻击对象分别取值。
    pub attack_bonus_percent: [i32; 2],
    pub equipment_defense: [AttributeValue; 2],
    pub armor_ignore_attack: [i32; 2],
    pub armor_ignore_defense: [i32; 2],
    pub defense_bonus_percent: [i32; 2],
    pub flat_reduction: [f32; 2],
    #[serde(skip)]
    pub back_critical_hit: [f32; 2],
    pub critical_hit: [f32; 2],
    pub hit_rate: f32,
    /// +338 与 +340 分开，前者进入 STUCK 分派，后者是面板命中率。
    pub stuck_on_attack: f32,
    /// 4BD0E0 背击时单独读取 +348，破招状态下的点数则先合入 +150。
    #[serde(skip)]
    pub(crate) back_stuck: f32,
    #[serde(skip)]
    pub(crate) counter_stuck: i32,
    /// 装备 [stuck] 的面板汇总；实际 ATK +108 由装备来源在安装时逐条追加。
    pub equipment_stuck: f32,
    /// 原属性 +358，7A3330 初值一；4DECC0 用二减此值修正正数 ATK 命中停顿。
    /// 字段名仅说明已证实的消费者职责，不代表已恢复原符号名称。
    pub attack_hit_pause_attribute: f32,
    /// 56357D 读取角色能力 +390，在武器、指令和技能修正后乘到最终冷却。
    pub cool_time_multiplier: f32,
    pub elemental_damage: [AttributeValue; 4],
    pub hit_stun: AttributeValue,
    pub exorcism: i32,
    /// 493800 每次按实际装备求值。4FE6FB 按属性来源读取，4E8010 只在入场和复活重设上限。
    #[serde(skip)]
    pub exorcism_multiplier: Option<f32>,
}
impl CharacterAttributes {
    /// B1BB24 登记本人等级，4DE3C0 用满体力重算，4BDF40 在装备和附加状态之前修正四维。
    pub fn from_pvp(
        doc: &Document,
        level: i8,
        growth: u8,
        raw: Option<&[u8]>,
        table: &dnf_pvf::parameter::PvpEqualization,
    ) -> Result<Self> {
        let mut result = Self::from_battle_record(doc, level, growth, raw)?;
        result.register_pvp(table)?;
        Ok(result)
    }

    /// 4DE3ED → 441A70 的模式 4、6 都按满体力装载原始记录。
    fn from_battle_record(doc: &Document, level: i8, growth: u8, raw: Option<&[u8]>) -> Result<Self> {
        use super::attribute_record::AttributeRecord;
        let record = match raw {
            Some(bytes) => AttributeRecord::from_wire(bytes)?,
            None => AttributeRecord::for_level(doc, level, growth)?,
        };
        Self::from_record(doc, level, growth, &record, 100)
    }

    /// 4DE456→44A145 放大基础 HP。4BDF71 和 44AB81 只在模式 4 预乘四维及固定装备上限。
    pub(crate) fn from_war_room(
        doc: &Document, level: i8, growth: u8, raw: Option<&[u8]>,
        table: &dnf_pvf::parameter::PvpEqualization,
    ) -> Result<Self> {
        let mut result = Self::from_battle_record(doc, level, growth, raw)?;
        let row = table.row(level.into());
        result.register_hp_scale(row[2])?;
        result.pvp = Some(row);
        result.war_room_level = Some(table.reference_level.try_into()?);
        Ok(result)
    }

    /// 4DE456 和 44ABC0 共用地下城的角色等级行。只有基础 HP 在重建时预乘。
    pub(crate) fn register_dungeon_revision(&mut self, row: [f32; 13]) -> Result<()> {
        self.register_hp_scale(row[2])?;
        self.pvp = Some(row);
        self.dungeon_revision = true;
        Ok(())
    }

    /// 模式 3、6 的四维倍率在面板与攻击时取值，和模式 4 的预乘路径分开。
    fn equalization_mode(&self) -> i8 {
        if self.dungeon_revision { 3 } else if self.war_room_level.is_some() { 6 }
        else if self.pvp.is_some() { 4 } else { 0 }
    }

    /// B1BB24、B1BC57 在角色和练习 APC 的成长记录已就绪、实际装备尚未叠加时应用天平。
    pub(crate) fn register_pvp(&mut self, table: &dnf_pvf::parameter::PvpEqualization) -> Result<()> {
        ensure!(self.pvp.is_none(), "PVP equalization already applied");
        let row = table.row(self.level.into());
        self.register_hp_scale(row[2])?;
        for (&tag, &scale) in ATTRIBUTE_TAGS[2..6].iter().zip(&row[3..7]) {
            let base = self.get(tag)?.base;
            self.set_base(tag, truncate_i32(f64::from(base as f32) * f64::from(scale)))?;
        }
        self.pvp = Some(row);
        let reference = table.row(table.reference_level);
        self.reference_scales = [reference[2], reference[12]];
        Ok(())
    }

    /// 45B7EE、45E94E 和 5B0EBC、5B0F97 的固定上限追加使用基准等级，百分比另行累加。
    pub(super) fn add_flat_maximum(&mut self, tag: &str, value: f64) -> Result<()> {
        let scale = self.reference_scales[usize::from(tag == "[mp max]")];
        self.add_base(tag, truncate_i32(value * f64::from(scale)))
    }

    /// 44ABC0 未登记决斗等级的对象沿用单位倍率。
    pub fn scaling(&self, column: usize) -> f64 {
        self.pvp.as_ref().map_or(1., |row| f64::from(row[column]))
    }

    /// 旧详情只保留体力，等级和转职取最新进度；普通情况以完整网络记录为准。
    pub fn from_session(
        doc: &dnf_pvf::character::Document,
        character: &dnf_protocol::Character,
        details: &dnf_protocol::player::CharacterDetails,
        stats_outdated: bool,
    ) -> Result<CharacterAttributes> {
        let level = character.level.try_into()?;
        let growth = character.grow_type();
        if stats_outdated {
            let stamina = *details.stats.raw.get(82).context("missing stamina")?;
            CharacterAttributes::from_level_with_stamina(doc, level, growth, stamina)
        } else {
            CharacterAttributes::from_wire(doc, level, growth, &details.stats.raw)
        }
    }


    /// 公共整数能力追加使用同一回绕加法，不经过浮点暂存或读回面板。
    pub fn add_base(&mut self, tag: &str, value: i32) -> Result<()> {
        self.values
            .get_mut(attribute_key(tag).as_ref())
            .with_context(|| format!("unknown character attribute: {tag}"))?
            .add_base(value);
        Ok(())
    }

    /// 读取指定职业的真实 CHR；不按职业名构造属性或套用成长值。
    pub fn load_initial(archive: &Archive, path: &str) -> Result<Self> {
        Self::from_initial(&Document::parse(&archive.read(path)?)?)
    }
    /// 对应初始段装载；不把此入口用作账号等级成长、装备或模式修正。
    pub fn from_initial(document: &Document) -> Result<Self> {
        Self::from_level(document, 1, 0)
    }
    /// 公共等级属性装载；成长在 CHR 原紧凑记录中计算，转职编号不写入职业模块特判。
    pub fn load_level(archive: &Archive, path: &str, level: i8, grow_type: u8) -> Result<Self> {
        Self::from_level(&Document::parse(&archive.read(path)?)?, level, grow_type)
    }
    /// 对应原 4D429E..4D4456→4DD440→4DE3C0；不叠加账号奖励、装备、异常或模式修正。
    pub fn from_level(document: &Document, level: i8, grow_type: u8) -> Result<Self> {
        Self::from_level_with_stamina(document, level, grow_type, 100)
    }
    /// 4D4F64 以修正后的紧凑记录进入与玩家相同的基础属性换算。
    pub(crate) fn from_apc(
        archive: &Archive,
        level: i8,
        profile: &dnf_pvf::monster::ai::character::Profile,
    ) -> Result<Self> {
        Self::from_apc_scaled(archive, level, profile, 1.)
    }

    /// B091AF → 4DE438 取登记时的塔内倍率，在原十分位 HP 上运算。重穿装备时仍从 AIC 开始。
    pub(crate) fn from_apc_scaled(
        archive: &Archive, level: i8, profile: &dnf_pvf::monster::ai::character::Profile, hp_scale: f32,
    ) -> Result<Self> {
        let (_, doc) = Document::for_job(archive, profile.identity.job)?;
        let record = super::attribute_record::AttributeRecord::for_apc(&doc, level, profile)?;
        let mut attributes = Self::from_record(&doc, level, profile.identity.growth, &record, 100)?;
        attributes.register_hp_scale(hp_scale)?;
        // 4BFD7C 在逐件累加装备前调 +374。换装同样从新建的属性记录开始。
        if profile.equipment_status_from_level.unwrap_or_default() != 0 {
            attributes.add_apc_equipment(profile.identity.job, profile.armor_subtype);
        }
        Ok(attributes)
    }

    /// 4DE438 只替换原始 HP 贡献。重入、重新登记等级时不能把已经放大的值再乘一次。
    pub(crate) fn register_hp_scale(&mut self, scale: f32) -> Result<()> {
        let (raw, last) = self.compact_hp;
        let hp = super::attribute_record::AttributeRecord::scale_hp(raw, scale);
        self.add_base("[hp max]", hp.wrapping_sub(last))?;
        self.compact_hp.1 = hp;
        Ok(())
    }

    /// 在更新后的成长记录上应用体力，避免沿用上次收到详情时的旧四维。
    pub fn from_level_with_stamina(
        document: &Document,
        level: i8,
        grow_type: u8,
        stamina: u8,
    ) -> Result<Self> {
        let record =
            super::attribute_record::AttributeRecord::for_level(document, level, grow_type)?;
        Self::from_record(document, level, grow_type, &record, stamina)
    }
    /// 4DE3C0 在普通城镇和地下城读取 USERINFO1 的体力值。
    pub fn from_wire(document: &Document, level: i8, grow_type: u8, raw: &[u8]) -> Result<Self> {
        let record = super::attribute_record::AttributeRecord::from_wire(raw)?;
        Self::from_record(document, level, grow_type, &record, raw[82])
    }
    /// CHR 成长记录和网络安装记录共用同一原换算，不另造 UI 属性公式。
    fn from_record(
        document: &Document,
        level: i8,
        grow_type: u8,
        record: &super::attribute_record::AttributeRecord,
        stamina: u8,
    ) -> Result<Self> {
        ensure!(stamina <= 100, "invalid stamina");
        let declarations = document
            .initial
            .as_ref()
            .context("CHR initial attributes missing")?
            .values
            .clone();
        let values = ATTRIBUTE_TAGS
            .iter()
            .enumerate()
            .map(|(index, &tag)| {
                let base = record.base(index, stamina);
                (
                    tag.to_owned(),
                    AttributeValue {
                        base,
                        multiplier: 1.0,
                    },
                )
            })
            .collect();
        Ok(Self {
            declarations,
            pvp: None,
            war_room_level: None,
            dungeon_revision: false,
            reference_scales: [1.; 2],
            compact_hp: (record.raw_hp(), record.base(0, stamina)),
            stamina,
            status_modifiers: Default::default(),
            element_tolerances: Vec::new(),
            elemental_weak: Vec::new(),
            hp_changes: Vec::new(),
            status_control: Default::default(),
            level,
            grow_type,
            values,
            jump_speed: document.jump_speed.context("CHR jump speed missing")?,
            weapon_attack_speed: 0,
            // 原 7A3330 重置 +A8..E0、+268、+2A8..350；这些不是 CHR 四维字段。
            weapon_attack: Default::default(),
            attack_bonus_percent: [0; 2],
            equipment_defense: Default::default(),
            armor_ignore_attack: [0; 2],
            armor_ignore_defense: [0; 2],
            defense_bonus_percent: [0; 2],
            flat_reduction: [0.; 2],
            back_critical_hit: [0.; 2],
            critical_hit: [0.; 2],
            hit_rate: 0.,
            stuck_on_attack: 0.,
            back_stuck: 0.,
            counter_stuck: 0,
            equipment_stuck: 0.,
            attack_hit_pause_attribute: 1.,
            cool_time_multiplier: 1.,
            elemental_damage: Default::default(),
            hit_stun: Default::default(),
            exorcism: 0,
            exorcism_multiplier: None,
        })
    }
    /// 4DE6BC 和 4DE746 以最终上限乘当前体力，再按有符号整数除百。
    pub fn stamina_value(&self, maximum: i32) -> i32 {
        maximum.wrapping_mul(i32::from(self.stamina)) / 100
    }

    /// 按真实标签读取属性；未知属性不能静默退化成零。
    pub fn get(&self, tag: &str) -> Result<AttributeValue> {
        let key = attribute_key(tag);
        let key = key.as_ref();
        let mut value = self
            .values
            .get(key)
            .copied()
            .with_context(|| format!("unknown character attribute: {tag}"))?;
        for (rule, rate) in &self.hp_changes {
            if rule.attribute == key {
                value.multiplier += rate;
            }
        }
        value = self.status_modifiers.apply(key, value);
        if let Some(element)=["[fire resistance]","[water resistance]","[dark resistance]","[light resistance]"].iter().position(|s|*s==key) {
            // 5AD820 按元素或全部元素处理固定量和倍率，独立类别不反写装备基础值。
            for change in &self.element_tolerances {
                if change.kind==stat::FIRE_RESISTANCE+element as i32 || change.kind==stat::ALL_ELEMENT_RESISTANCE {
                    if change.percent {value.multiplier+=change.value*0.01_f32;}
                    else {value.add_base(crate::numeric::truncate_i32(f64::from(change.value)));}
                }
            }
            for change in &self.elemental_weak {change.apply(element,&mut value);}
        }
        Ok(value)
    }
    /// 动作、HP、MP 等消费者共用同一个整数 getter。
    pub fn integer(&self, tag: &str) -> Result<i32> {
        Ok(self.get(tag)?.integer())
    }
    /// 原 4C43D0/4C4440/4F3110/4F3180 的四维公共读取，下界在消费者读取时钳制。
    pub fn primary_stats(&self) -> Result<[i32; 4]> {
        Ok([
            self.integer("[physical attack]")?.max(MIN_COMBAT_STAT),
            self.integer("[magical attack]")?.max(MIN_COMBAT_STAT),
            self.integer("[physical defense]")?.max(MIN_COMBAT_STAT),
            self.integer("[magical defense]")?.max(MIN_COMBAT_STAT),
        ])
    }
    /// 原 4C94B0/4C4570/4C9520 的动作速度下限一，面板百分比另读同一倍率字段。
    pub fn action_speed(&self, tag: &str) -> Result<i32> {
        Ok(self.integer(tag)?.max(1))
    }
    /// 4C8EEA → +4C8(3) → 4BCFA0。只扣除武器自身攻速，原倍率先写回单精度再乘基值。
    pub(crate) fn attack_speed_without_weapon(&self) -> Result<i32> {
        let speed = self.get("[attack speed]")?;
        let multiplier = (f64::from(speed.multiplier)
            - f64::from(self.weapon_attack_speed) * f64::from(0.001_f32)) as f32;
        Ok(truncate_i32(f64::from(speed.base) * f64::from(multiplier)).max(1))
    }
    /// 原 4BCCC0 的普通面板攻击与 +2E8/+300 无视防御追加分别消费，禁止重复乘四维。
    pub fn panel_attack(
        &self,
        kind: usize,
        rules: &crate::combat::damage::DamageRules,
    ) -> Result<i32> {
        ensure!(kind < 2, "attack kind outside native pair");
        Ok(self
            .normal_attack_power(kind as i32, self.weapon_attack[kind].integer(), rules)?
            .wrapping_add(self.armor_ignore_attack[kind]))
    }
    /// 原 4BCE20 → 936960 的同等级说明使用公共减伤消费者，模式追加由所属场景提供。
    pub fn defense_reduction(
        &self,
        kind: usize,
        rules: &crate::combat::damage::DamageRules,
    ) -> Result<crate::combat::defense::DefenseReduction> {
        ensure!(kind < 2, "defense kind outside native pair");
        Ok(crate::combat::defense::DefenseContext {
            attack_type: kind as i32,
            mode: self.equalization_mode(),
            defender_level: self.level,
            mode6_level: self.war_room_level.unwrap_or_default(),
            mode7_level: 0,
            physical_defense: self.equipment_defense[0].integer().max(MIN_COMBAT_STAT),
            magical_defense: self.equipment_defense[1].integer().max(MIN_COMBAT_STAT),
            physical_defense_bonus: self.defense_bonus_percent[0],
            magical_defense_bonus: self.defense_bonus_percent[1],
            physical_flat_reduction: self.flat_reduction[0],
            magical_flat_reduction: self.flat_reduction[1],
            physical_level_coefficient: rules.physical_defense_level_coefficient,
            magical_level_coefficient: rules.magical_defense_level_coefficient,
            double_level_term: false,
            defense_scaling: self.scaling(1),
        }
        .resolve())
    }
    /// 原 4BBFE0 将公共减伤率反算为面板防御，最大 0.99，449F70 在 f32 写回后四舍五入。
    pub fn panel_defense(
        &self,
        kind: usize,
        rules: &crate::combat::damage::DamageRules,
    ) -> Result<i32> {
        let reduction = self.defense_reduction(kind, rules)?;
        let rate = (reduction.defense_rate + reduction.flat_reduction).min(0.99_f32);
        let coefficient = if kind == 0 {
            rules.physical_defense_level_coefficient
        } else {
            rules.magical_defense_level_coefficient
        };
        let value = (f64::from(self.level) * f64::from(rate) * f64::from(coefficient)
            / (1.0 - f64::from(rate))) as f32;
        Ok(truncate_i32(f64::from(value).round()).wrapping_add(self.armor_ignore_defense[kind]))
    }
    /// 原 4BCCC0 的普通模式、无攻击追加路径；基础攻击由对象属性来源提供，不在此装载装备。
    /// 结果只供攻击力消费者，伤害链仍读取基础攻击与四维，不能再输入本结果而重复计算四维。
    pub fn normal_attack_power(
        &self,
        attack_type: i32,
        base_attack: i32,
        rules: &crate::combat::damage::DamageRules,
    ) -> Result<i32> {
        let stats = self.primary_stats()?;
        Ok(crate::combat::attack_power::AttackPowerContext {
            attack_type,
            mode: self.equalization_mode(),
            base_attack: base_attack.max(MIN_COMBAT_STAT),
            primary_stat: if attack_type == 0 { stats[0] } else { stats[1] },
            stat_divisor: if attack_type == 0 {
                rules.physical_strength_divisor
            } else {
                rules.magical_intelligence_divisor
            },
            bonus: self.attack_bonus_percent[usize::from(attack_type != 0)],
            // 原 CF6C70 把公共百分比除数 +108C9A8 初始化为单精度 100。
            bonus_divisor: 100.0,
            stat_scaling: self.scaling(if attack_type == 0 { 3 } else { 5 }),
            base_scaling: self.scaling(0),
        }
        .resolve())
    }
    /// 属性来源发生变化时替换同一份基础值；所有派生消费者随后读取本所有者，禁止缓存另一份四维。
    pub fn set_base(&mut self, tag: &str, base: i32) -> Result<()> {
        self.values
            .get_mut(attribute_key(tag).as_ref())
            .with_context(|| format!("unknown character attribute: {tag}"))?
            .base = base;
        Ok(())
    }
    /// 45BD25..45C1B7 读取原倍率，按单精度常量换算，每条来源相加后写回单精度。
    pub(crate) fn add_multiplier(&mut self, tag: &str, amount: f32, unit: f32) -> Result<()> {
        let current = self
            .values
            .get(attribute_key(tag).as_ref())
            .context("missing base attribute")?
            .multiplier;
        self.set_multiplier(
            tag,
            (f64::from(current) + f64::from(amount) * f64::from(unit)) as f32,
        )
    }
    /// 5ACBDB 按 +E8 起的八字节行寻址，5ACC0A 在当前值的位表示上做整数加法。
    /// 第 17 行恰与 4BD22B 读取的 +170 首个单精度倍率相同，不能解释成另一项整数抗性。
    pub(crate) fn add_resistance_row(&mut self, index: usize, amount: i32) -> Result<()> {
        use dnf_pvf::character::STATUS_RESISTANCE_TAGS;
        const COUNT: usize = STATUS_RESISTANCE_TAGS.len();
        const _: () = assert!(COUNT == (0x170 - 0xe8) / 8);
        ensure!(index <= COUNT, "invalid resistance row");
        if index < COUNT {
            return self.add_base(STATUS_RESISTANCE_TAGS[index], amount);
        }
        let tag = STATUS_RESISTANCE_TAGS[0];
        let bits = self.values.get(tag).context("missing resistance")?.multiplier.to_bits();
        self.set_multiplier(tag, f32::from_bits(bits.wrapping_add_signed(amount)))
    }

    /// 原属性记录拥有独立倍率；调用者必须提供已由所属机制求出的值。
    pub fn set_multiplier(&mut self, tag: &str, multiplier: f32) -> Result<()> {
        ensure!(
            multiplier.is_finite(),
            "non-finite character attribute multiplier"
        );
        self.values
            .get_mut(attribute_key(tag).as_ref())
            .with_context(|| format!("unknown character attribute: {tag}"))?
            .multiplier = multiplier;
        Ok(())
    }
    /// 原 7A3330 重置属性存储：基值零、倍率一，移动/攻击/施放速度基值一千。
    /// 保留脚本声明和独立的跳跃速度；此操作不修改当前 HP 或死亡标记。
    pub fn reset_values(&mut self) {
        self.hp_changes.clear();
        self.status_control = Default::default();
        self.status_modifiers = Default::default();
        self.element_tolerances.clear();
        self.elemental_weak.clear();
        self.weapon_attack_speed = 0;
        self.weapon_attack = Default::default();
        self.attack_bonus_percent = [0; 2];
        self.equipment_defense = Default::default();
        self.armor_ignore_attack = [0; 2];
        self.armor_ignore_defense = [0; 2];
        self.defense_bonus_percent = [0; 2];
        self.flat_reduction = [0.; 2];
        self.back_critical_hit = [0.; 2];
        self.critical_hit = [0.; 2];
        self.hit_rate = 0.;
        self.stuck_on_attack = 0.;
        self.back_stuck = 0.;
        self.counter_stuck = 0;
        self.equipment_stuck = 0.;
        self.attack_hit_pause_attribute = 1.;
        self.elemental_damage = Default::default();
        self.hit_stun = Default::default();
        self.exorcism = 0;
        self.exorcism_multiplier = None;
        for value in self.values.values_mut() {
            *value = AttributeValue {
                base: 0,
                multiplier: 1.0,
            };
        }
        for tag in ["[move speed]", "[attack speed]", "[cast speed]"] {
            self.values
                .get_mut(tag)
                .expect("initialized speed attribute")
                .base = 1000;
        }
    }
    /// 重新装入同一真实初始声明；HP 是否重置由 HP 所有者决定，不在属性读取中回满。
    pub fn reload_initial(&mut self, archive: &Archive, path: &str) -> Result<()> {
        *self = Self::load_initial(archive, path)?;
        Ok(())
    }
}

/// 原 899610→乘十→f32→8FE040；正负半值均远离零，不能直接截断原声明。
pub fn declaration_storage(value: f64) -> i32 {
    let scaled = (value as f32 * 10.0) as f64;
    truncate_i32(if scaled < 0.0 {
        scaled - 0.5
    } else {
        scaled + 0.5
    })
}

impl CharacterAttributes {
    /// 4CF8A0 从实际职业、等级和模板防具类型追加攻防。4CE440 和 4CE740 建两张独立的系数表。
    fn add_apc_equipment(&mut self, job: u8, armor: i32) {
        let level = f64::from(self.level);
        // 4CE680、4CE6E0 在加常数前把等级乘积存回单精度。魔法师两列的权重互换。
        let rates = if i32::from(job) == crate::jobs::constants::job::MAGE { [0.9_f32, 1.] } else { [1., 0.9_f32] };
        for (attack, rate) in self.weapon_attack.iter_mut().zip(rates) {
            let growth = (f64::from(rate) * 8. * level) as f32;
            attack.add_base(truncate_i32(20. + f64::from(growth)));
        }
        // 4CEBF0、4CF9A1…4CFB65 按部位分别截断。防具类型越界时只保留首饰。
        let parts = [0.3_f32, 0.2, 0.25, 0.15, 0.1, 0.5, 0.3, 0.2];
        let armor_rates = [0.1_f32, 0.2, 0.3, 0.4, 0.5];
        for (i, weight) in parts.into_iter().enumerate() {
            let (kind, rate, base) = if i < 5 {
                let Some(&rate) = armor_rates.get(armor as usize) else { continue };
                (0, rate, 400.)
            } else {
                (1, 0.2_f32, 800.)
            };
            self.equipment_defense[kind].add_base(truncate_i32(f64::from(rate * weight) * base * level));
        }
    }
}
