//! CNRDSkill 的公共数据、消耗及冷却消费者；职业模块只读取技能参数和请求状态。
use crate::global::skill::{GetIntData, GetLevelData, GetSkill};
/// 保持先做 32 位回绕乘法再有符号整除。职业在这一步之后追加倍率或累加固定值。
pub(crate) fn normalized_power(percent: i32, fixed: i32) -> Option<i32> {
    fixed.wrapping_mul(100).checked_div(percent)
}

/// 职业技能表从一开始，动作容器使用零表示没有选中技能。
pub(crate) const NO_SKILL: i32 = 0;

/// +22B4 尚无当前攻击技能，普通攻击和重新进入状态使用同一个空值。
pub(crate) const NO_ATTACK_SKILL: i32 = -1;

pub mod commands;
mod declarations;
mod documents;
pub use documents::SkillDocuments;
use declarations::extend_levels;
pub use declarations::{SkillDescription, SkillLearning};
pub mod input;
mod manager;
mod load;
pub use load::CNSkillLoad;
pub use input::CNRDSkillManager;
pub mod learning;
mod equalization;
pub mod slots;
use crate::{character::character_entry::SkillLevelAdjustment, numeric::truncate_i32};
use anyhow::{Result, bail, ensure};
use commands::SkillCommandBindings;
pub use dnf_pvf::skill::{SkillDataSource, SkillModification};
use dnf_pvf::skill::{SkillDocument, SkillValue};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// 所有者按原装备、附加效果、AI 数据的顺序修正数值；具体容器由对象层提供。
pub trait SkillValueModifier {
    /// 对应原 562450；索引保持数据表的原索引，不随技能等级变化。
    fn modify(&mut self, value: i32, index: i32, source: SkillDataSource, skill: i32) -> i32;
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillModifierSlot {
    /// 4E9D40 使用 +1DB0 的实际装备。破损后的攻防替身与外观编号不替换此项。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_index: Option<u32>,
    pub equipment: Vec<SkillModification>,
    pub appendage: Vec<SkillModification>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillModifierChain {
    pub job: i32,
    pub mode: i32,
    /// 原 562450 固定按槽位 0..22 读取，槽内先 +FC 再 +138。
    pub slots: [SkillModifierSlot; 23],
    pub ai: Option<Vec<SkillModification>>,
}

/// 被动对象在首次更新、命中和状态通知时，按来源的当前有效等级与装备重新读技能。
pub struct SkillSource<'a> {
    pub skills: &'a SkillCollection,
    pub modifier: &'a mut SkillModifierChain,
}

impl SkillSource<'_> {
    /// 562690 普通等级列。未学习时仍由技能本身处理零级。
    pub(crate) fn level(&mut self, skill: i32, column: i32) -> i32 {
        GetSkill(self.skills, skill)
            .map_or(0, |s| GetLevelData(s, column, s.level, Some(self.modifier)))
    }

    /// 72D990、72DA60 均由 FE81F8 取精通，只有已学习的 0 类技能能应用伤害加成。
    fn mastery_damage_rate(&mut self, group: usize, skill: i32) -> Option<i32> {
        use crate::jobs::constants::mage;
        let passive = [
            mage::FIRE_MASTERY,
            mage::WATER_MASTERY,
            mage::DARK_MASTERY,
            mage::LIGHT_MASTERY,
        ].get(group)?;
        GetSkill(self.skills, skill).filter(|s| s.level > 0 && s.isSkillClassType(CNRDSkill::ELEMENTAL_SKILL_CLASS))?;
        let mastery = GetSkill(self.skills, *passive).filter(|s| s.level > 0)?;
        Some(GetLevelData(mastery, 1, mastery.level, Some(self.modifier)))
    }

    /// 72D990 固定攻击力用 D15FF4 的单精度常数求增量并截断，再与原值相加。
    pub(crate) fn element_mastery_fixed(&mut self,group:usize,skill:i32,fixed:i32)->i32 {
        crate::global::skill::GetPowerWithPassive(fixed, self.mastery_damage_rate(group, skill))
    }

    /// 72DA60 百分比修正输入为扣除 100 之后的相对倍率。
    pub(crate) fn element_mastery(&mut self,group:usize,skill:i32,bonus:i32)->i32 {
        crate::global::skill::GetBonusRateWithPassive(bonus, self.mastery_damage_rate(group, skill))
    }

}
impl SkillModifierChain {
    /// 原 562220/562330 的相同记录处理；每条百分比记录分别截断，保持声明顺序。
    fn apply_records(
        &self,
        records: &[SkillModification],
        mut value: i32,
        index: i32,
        source: SkillDataSource,
        skill: i32,
    ) -> i32 {
        /// 89C293 遍历 FEB5BC 未命中时保存职业表长度，562220 允许该记录匹配任一职业。
        const UNMATCHED_JOB: i32 = dnf_pvf::equipment::JOBS.len() as i32;
        for rule in records {
            let mode_matches = rule.mode == 14
                || rule.mode == self.mode
                || (rule.mode == 13 && matches!(self.mode, 4 | 9 | 6));
            if rule.source != source
                || rule.skill != skill
                || rule.index != index
                || (rule.job != UNMATCHED_JOB && rule.job != self.job)
                || !mode_matches
            {
                continue;
            }
            value = if rule.operation == 0 {
                value.wrapping_add(rule.amount)
            } else {
                let value = f64::from(value as f32);
                truncate_i32(f64::from(rule.amount) * f64::from(0.01_f32) * value + value)
            };
        }
        value
    }
}
impl SkillValueModifier for SkillModifierChain {
    /// 与只读角色快照共用 562450，避免每次读取召唤者的技能列都复制全部装备记录。
    fn modify(&mut self, value:i32, index:i32, source:SkillDataSource, skill:i32)->i32 {
        (&*self).modify(value,index,source,skill)
    }
}
impl SkillValueModifier for &SkillModifierChain {
    /// 原 562450 完整数值顺序；AI 的参数修正在全部 23 个槽位之后。
    fn modify(&mut self, mut value: i32, index: i32, source: SkillDataSource, skill: i32) -> i32 {
        for slot in &self.slots {
            value = self.apply_records(&slot.equipment, value, index, source, skill);
            value = self.apply_records(&slot.appendage, value, index, source, skill);
        }
        if let Some(records) = &self.ai {
            value = self.apply_records(records, value, index, source, skill);
        }
        value
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(i32)]
pub enum WeaponEffectType {
    None = 0,
    Physical = 1,
    Magical = 2,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[repr(i32)]
pub enum SkillType {
    #[default]
    Active = 0,
    Passive = 1,
}

/// 原所有者 566160、虚接口 +6D4 及属性 +390 提供的值，不在技能中假定武器倍率。
pub struct SkillOwner<'a> {
    pub skill_mp_multiplier: f32,
    /// 依次为物理 MP、物理冷却、魔法 MP、魔法冷却倍率。
    pub weapon_multipliers: [f32; 4],
    pub cool_time_multiplier: f32,
    pub modifier: &'a mut dyn SkillValueModifier,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsumeItem {
    pub item: i32,
    pub first_level_amount: i32,
    pub maximum_level_amount: i32,
}

/// 563D60 生成的按等级数据；输入已经完成模式筛选，原始 SKL 声明仍由 PVF 文档保留。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SkillDataTables {
    #[serde(default)]
    pub maximum_level: i32,
    #[serde(skip)]
    pub learning: Box<SkillLearning>,
    #[serde(skip)]
    pub description: Box<SkillDescription>,
    #[serde(skip)]
    pub preloading_images: Vec<dnf_pvf::character::TextValue>,
    #[serde(default)]
    pub maintain_mp: Vec<f32>,
    #[serde(default)]
    pub start_cool_time: Vec<i32>,
    #[serde(default)]
    pub durability_decrease_rate: Option<i32>,
    #[serde(default)]
    pub shake_screen: Option<[i32; 2]>,
    #[serde(default)]
    pub seal_enable: Option<bool>,
    #[serde(default)]
    pub is_linked_blast: Option<i32>,
    #[serde(default)]
    pub linked_blast_add_point: Option<i32>,
    #[serde(default)]
    pub linked_blast_dec_point: Option<i32>,
    /// 原 +220/+224 对应的普通及禁用图标，同一次 SKL 装载中保留相应路径和帧。
    #[serde(skip)]
    pub icons: Option<[(String, i32); 2]>,
    /// 未声明分类的脚本按参考服的技能编号分段。
    #[serde(skip)]
    pub skill_class: Option<u8>,
    #[serde(default)]
    pub skill_type: SkillType,
    pub static_data: Vec<i32>,
    /// 外层是数据列，内层是等级；对应原 +240，不把列索引误当技能等级。
    pub level_info: Vec<Vec<i32>>,
    pub consume_mp: Vec<i32>,
    #[serde(default)]
    pub casting_time: Vec<i32>,
    pub cool_time: Vec<i32>,
    pub consume_items: Vec<ConsumeItem>,
    pub linked_cooltime_skills: Vec<i32>,
    pub weapon_effect_type: WeaponEffectType,
    pub command_cool_time_reduction: i32,
    pub command_mp_reduction: i32,
    /// 原 +1BC 的逐等级原表；与 MP/冷却不同，不插值，也不钳制越界等级。
    #[serde(default)]
    pub limit_count: Vec<i32>,
    /// 原 +1C8 的保护整数；零关闭自动次数减少，其它值保留为启用。
    #[serde(default = "enabled_flag")]
    pub auto_limit_count_reduce: i32,
    /// 原 +200；接收链仅对一调用 +750、对 -1 调用 +754，其它值不发起这两种冷却操作。
    #[serde(default = "enabled_flag")]
    pub auto_cooltime_apply: i32,
    /// 原 4F31F0 仅把值一判作禁止参加联赛，不能把所有非零值当作一。
    #[serde(default)]
    pub league_ban: i32,
}
/// 原 4F6290 在基类偏移 +1C0、+1F8 写入一，实际技能对象还带八字节前缀。
fn enabled_flag() -> i32 {
    1
}
impl SkillDataTables {
    /// 按 91D720/563D60 装入公共数值表；job 为原六职业或公共技能编号 6，mode 独立传入。
    pub fn from_document(document: &SkillDocument, job: usize, mode: usize) -> Result<Self> {
        ensure!(job <= SkillLevelAdjustment::COMMON_JOB as usize, "skill job outside native table");
        let mut maximum = 0;
        let mut mp_range = [0.0_f32; 2];
        let mut maintain = [0.0_f32; 2];
        let mut start = [0.0_f32; 2];
        let mut casting_range = [0.0_f32; 2];
        let mut cool_range = [0.0_f32; 2];
        let mut result = Self {
            maximum_level: 0,
            learning: Box::default(),
            description: Box::default(),
            preloading_images: Vec::new(),
            maintain_mp: Vec::new(),
            start_cool_time: Vec::new(),
            durability_decrease_rate: None,
            shake_screen: None,
            seal_enable: None,
            is_linked_blast: None,
            linked_blast_add_point: None,
            linked_blast_dec_point: None,
            icons: None,
            skill_class: None,
            skill_type: SkillType::Active,
            static_data: Vec::new(),
            level_info: Vec::new(),
            consume_mp: Vec::new(),
            casting_time: Vec::new(),
            cool_time: Vec::new(),
            consume_items: Vec::new(),
            linked_cooltime_skills: Vec::new(),
            weapon_effect_type: WeaponEffectType::None,
            command_cool_time_reduction: 0,
            command_mp_reduction: 0,
            limit_count: Vec::new(),
            auto_limit_count_reduce: 1,
            auto_cooltime_apply: 1,
            league_ban: 0,
        };
        let learning = &mut result.learning;
        let description = &mut result.description;
        for declaration in document.declarations_for_mode(mode)? {
            match (declaration.tag.as_str(), &declaration.value) {
                ("[name]", SkillValue::Text(v)) => description.name = Some(v.clone()),
                ("[name2]", SkillValue::Text(v)) => description.name2 = Some(v.clone()),
                ("[explain]", SkillValue::Text(v)) => description.explain = Some(v.clone()),
                ("[basic explain]", SkillValue::Text(v)) => {
                    description.basic_explain = Some(v.clone())
                }
                ("[command key explain]", SkillValue::Text(v)) => {
                    description.command_key_explain = Some(v.clone())
                }
                ("[basic property]", SkillValue::Property(p)) => {
                    description.install_property(p, true)
                }
                ("[level property]", SkillValue::Property(p)) => {
                    description.install_property(p, false)
                }
                ("[skill preloading image]", SkillValue::Texts(v)) => {
                    result.preloading_images.extend_from_slice(v)
                }
                ("[purchase cost]", SkillValue::Integers(v)) => {
                    learning.purchase_cost.clone_from(v)
                }
                ("[purchase gsp]", SkillValue::Integers(v)) => learning.purchase_gsp.clone_from(v),
                ("[purchase gold]", SkillValue::Integers(v)) => {
                    learning.purchase_gold.clone_from(v)
                }
                ("[required level]", SkillValue::Integers(v)) => {
                    learning.required_level = Some(v[0])
                }
                ("[required level range]", SkillValue::Integers(v)) => {
                    learning.required_level_range = Some(v[0])
                }
                ("[required guild level]", SkillValue::Integers(v)) => {
                    learning.required_guild_level = Some(v[0])
                }
                ("[required guild level range]", SkillValue::Integers(v)) => {
                    learning.required_guild_level_range = Some(v[0])
                }
                ("[pre required skill]", SkillValue::Integers(v)) => {
                    learning.pre_required_skill = v.as_chunks::<2>().0.to_vec()
                }
                ("[steel learning skill]", SkillValue::Integers(v)) => {
                    learning.steel_learning_skill = Some((v[0] == 1, [v[1], v[2], v[3]]));
                }
                ("[growtype fitness]", SkillValue::Integers(v)) => {
                    learning.growtype_fitness = Some(v.as_slice().try_into()?)
                }
                ("[growtype maximum level]", SkillValue::Integers(v)) => {
                    learning.growtype_maximum_level = Some(v.as_slice().try_into()?)
                }
                ("[second growtype fitness]", SkillValue::Integers(v)) => {
                    learning.second_growtype_fitness = Some(v.as_chunks::<2>().0.try_into()?)
                }
                ("[second growtype maximum level]", SkillValue::Integers(v)) => {
                    learning.second_growtype_maximum_level = Some(v.as_chunks::<2>().0.try_into()?)
                }
                ("[skill fitness growtype]", SkillValue::Integers(v)) => {
                    learning.skill_fitness_growtype.clone_from(v)
                }
                ("[skill fitness second growtype]", SkillValue::Integers(v)) => {
                    learning.skill_fitness_second_growtype.clone_from(v)
                }
                ("[durability decrease rate]", SkillValue::Integers(v)) => {
                    result.durability_decrease_rate = Some(v[0])
                }
                ("[shake screen]", SkillValue::Integers(v)) => {
                    result.shake_screen = Some(v.as_slice().try_into()?)
                }
                ("[seal enable]", SkillValue::Integers(v)) => result.seal_enable = Some(v[0] != 0),
                ("[is linked blast]", SkillValue::Integers(v)) => {
                    result.is_linked_blast = Some(v[0])
                }
                ("[linked blast add point]", SkillValue::Integers(v)) => {
                    result.linked_blast_add_point = Some(v[0])
                }
                ("[linked blast dec point]", SkillValue::Integers(v)) => {
                    result.linked_blast_dec_point = Some(v[0])
                }
                ("[maintain mp]", SkillValue::Floats(v)) => maintain.copy_from_slice(v),
                ("[start cool time]", SkillValue::Integers(v)) => {
                    let pair: [i32; 2] = v.as_slice().try_into()?;
                    start = pair.map(|n| n as f32);
                }
                // 指令绑定由 SkillCommandBindings 使用同一模式及逻辑键表单独注册。
                ("[command]", SkillValue::Command(_)) => {}
                ("[icon]", SkillValue::Icon(icon)) => {
                    result.icons = Some([
                        (icon.normal.literal()?.into(), icon.normal_frame),
                        (icon.disabled.literal()?.into(), icon.disabled_frame),
                    ]);
                }
                ("[skill class]", SkillValue::Integers(values)) => {
                    result.skill_class = u8::try_from(values[0]).ok().filter(|&n| n <= 4);
                }
                ("[type]", SkillValue::Text(value)) => match value.literal()? {
                    "[active]" => result.skill_type = SkillType::Active,
                    "[passive]" => result.skill_type = SkillType::Passive,
                    _ => {}
                },
                ("[maximum level]", SkillValue::Integers(values)) => maximum = values[0],
                ("[consume mp]", SkillValue::Floats(values)) => {
                    mp_range.copy_from_slice(values);
                    if job == SkillLevelAdjustment::COMMON_JOB as usize {
                        // 原 91D720 的 consume MP 分支对公共技能用 D2B214 的单精度 0.9 修正，并非按模式判断。
                        mp_range =
                            mp_range.map(|value| (f64::from(value) * f64::from(0.9_f32)) as f32);
                    }
                }
                ("[casting time]", SkillValue::Integers(values)) => {
                    casting_range = [values[0] as f32, values[1] as f32]
                }
                ("[cool time]", SkillValue::Integers(values)) => {
                    cool_range = [values[0] as f32, values[1] as f32]
                }
                ("[static data]", SkillValue::Integers(values)) => {
                    result.static_data.clone_from(values)
                }
                ("[level info]", SkillValue::LevelInfo { width, rows }) => {
                    result.level_info = (0..*width)
                        .map(|index| rows.iter().map(|row| row[index]).collect())
                        .collect();
                }
                ("[consume item]", SkillValue::Integers(values)) => {
                    result.consume_items = values
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .map(|row| ConsumeItem {
                            item: row[0],
                            first_level_amount: row[1],
                            maximum_level_amount: row[2],
                        })
                        .collect();
                }
                ("[skill under cooltime effect]", SkillValue::Integers(values)) => {
                    result.linked_cooltime_skills.clone_from(values)
                }
                ("[weapon effect type]", SkillValue::Text(value)) => match value.literal()? {
                    "[none]" => result.weapon_effect_type = WeaponEffectType::None,
                    "[physical]" => result.weapon_effect_type = WeaponEffectType::Physical,
                    "[magical]" => result.weapon_effect_type = WeaponEffectType::Magical,
                    // 原未知枚举保持已有值；不把词典外的文本认作新类型。
                    _ => {}
                },
                ("[skill command advantage]", SkillValue::Integers(values)) => {
                    result.command_cool_time_reduction = values[0];
                    result.command_mp_reduction = values[1];
                }
                ("[limit count]", SkillValue::Integers(values)) => {
                    result.limit_count.clone_from(values)
                }
                ("[auto limit count reduce]", SkillValue::Integers(values)) => {
                    result.auto_limit_count_reduce = values[0]
                }
                ("[auto cooltime apply]", SkillValue::Integers(values)) => {
                    result.auto_cooltime_apply = values[0]
                }
                ("[league ban]", SkillValue::Integers(values)) => result.league_ban = values[0],
                (tag, _) => bail!(
                    "line {}: unsupported SKL declaration {tag}",
                    declaration.line
                ),
            }
        }
        // 91ED31..91EE75 只比较五个一次转职上限，不采用二次转职表。
        if let Some(levels) = learning.growtype_maximum_level {
            maximum = levels.into_iter().fold(maximum, i32::max);
        }
        ensure!(maximum >= 0, "negative SKL maximum level");
        result.maximum_level = maximum;
        extend_levels(&mut learning.purchase_cost, maximum);
        extend_levels(&mut learning.purchase_gsp, maximum);
        extend_levels(&mut learning.purchase_gold, maximum);
        extend_levels(&mut result.limit_count, maximum);
        result.start_cool_time = integer_level_table(start, maximum)?;
        result.maintain_mp = (1..=maximum)
            .map(|level| {
                interpolate_level(maintain[0], maintain[1], level, maximum).map(|v| v as f32)
            })
            .collect::<Result<_>>()?;
        result.consume_mp = integer_level_table(mp_range, maximum)?;
        result.casting_time = integer_level_table(casting_range, maximum)?;
        result.cool_time = integer_level_table(cool_range, maximum)?;
        Ok(result)
    }
}

/// 原 BC7400 的端点顺序；maximum == 1 时直接选择第二个端点，不能除零或改选第一项。
pub fn interpolate_level(first: f32, last: f32, level: i32, maximum: i32) -> Result<f64> {
    ensure!(
        first.is_finite() && last.is_finite(),
        "non-finite skill range"
    );
    let position = level.wrapping_sub(1);
    let length = maximum.wrapping_sub(1);
    Ok(if length <= position {
        f64::from(last)
    } else if position < 1 {
        f64::from(first)
    } else {
        (f64::from(last) - f64::from(first)) * f64::from(position) / f64::from(length)
            + f64::from(first)
    })
}

/// 根据原生成器逐等级插值并执行 CRT 截断；MP、冷却等整数表共用。
pub fn integer_level_table(range: [f32; 2], maximum: i32) -> Result<Vec<i32>> {
    (1..=maximum)
        .map(|level| interpolate_level(range[0], range[1], level, maximum).map(truncate_i32))
        .collect()
}

/// 4044A0 的两个读取位置。界面和说明窗口共享同一份等级快照。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct SkillLevels {
    pub learned_level: i32,
    pub level: i32,
}

impl SkillLevels {
    /// 561C95 只在实际等级严格大于所学等级时使用加成数字。
    pub fn boosted(self) -> bool {
        self.level > self.learned_level
    }
}

/// 60 版的等级重算步骤。只描述本版已有的写入来源，不使用后期技能等级记录下标。
enum SkillLevelChange {
    RestoreLearned,
    Adjustment { amount: i32, maximum: i32 },
    PassiveBonus,
    SaveEquipment,
    RestoreEquipment,
}

/// RTTI 确认的原类名；此对象持有每个实例的等级、指令优惠标志及冷却时钟。
#[derive(Clone, Debug)]
pub struct CNRDSkill {
    pub index: i32,
    /// 实际施放者登记的等级和场景表，不改变学习等级或技能说明的原表。
    pvp: Option<(i32, std::sync::Arc<dnf_pvf::parameter::PvpEqualization>)>,
    learned_level: i32,
    equipment_level: i32,
    /// +31C，技能参数、消耗、命令与绘制的当前生效等级。
    pub level: i32,
    pub data: SkillDataTables,
    /// 原 +3C8，影响 MP/冷却优惠；不是 SKL [auto cooltime apply]。
    pub command_advantage: bool,
    /// 754200 经技能 +6D4 登记的 MP 消耗倍率，重算职业被动时替换。
    pub(crate) mp_cost_rate: f32,
    /// 原 +328，状态入口控制是否允许查询本技能输入；使用入口本身不重复检查此标记。
    pub enabled_for_state: bool,
    /// 原 +330，禁止指令匹配时保持既有指令优惠标记，不擅自清零。
    pub command_blocked: bool,
    /// 原 +338，允许封印的被动技能单独使用，不等同于 +330 的指令锁定。
    pub sealed: bool,
    /// 只引用公共检查器中的实际指令记录，技能不另存匹配状态副本。
    pub command_bindings: SkillCommandBindings,
    pub cool_time_duration_ms: i32,
    pub cool_time_end_ms: i32,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct CoolTimeRequest {
    pub level: i32,
    pub multiplier: f32,
    /// None 或 -1 对应原 -1：由公共冷却数值消费者计算；其它值保留原位模式。
    pub duration_override_ms: Option<i32>,
    pub now_ms: i32,
}

impl CoolTimeRequest {
    /// 5635D0 普通冷却沿用技能表时长。等级为 -1 时仍在查询时解析当前等级。
    pub(crate) fn standard(level: i32, now_ms: i32) -> Self {
        Self { level, multiplier: 1., duration_override_ms: None, now_ms }
    }
}

/// 566160 的所有者倍率按技能编号保存，预览沿用同一角色的数据，不携带战斗时钟和指令优惠。
#[derive(Default, Debug)]
pub struct SkillMpRates(Vec<(i32, f32)>);

impl SkillMpRates {
    /// 仅保留存在修正的项。HUD 数值未变时不分配，也不使当前说明失效。
    pub fn sync(&mut self, skills: &SkillCollection) -> bool {
        let rates = skills.skills.iter().filter_map(|(&id, s)| {
            (s.mp_cost_rate != 1.).then_some((id, s.mp_cost_rate))
        });
        if rates.clone().eq(self.0.iter().copied()) {
            return false;
        }
        self.0.clear();
        self.0.extend(rates);
        true
    }

    /// 9D995F 和 9D999B 均以当前预览技能号查所有者，切换类别只更换技能表。
    pub fn apply(&self, skill: &mut CNRDSkill) {
        skill.mp_cost_rate = self.0.binary_search_by_key(&skill.index, |&(id, _)| id)
            .map_or(1., |i| self.0[i].1);
    }
}

/// 公共技能对象集合；职业代码不分别保存 MP、时钟或关联冷却副本。
#[derive(Clone, Debug, Default)]
pub struct SkillCollection {
    pub skills: BTreeMap<i32, CNRDSkill>,
    // 只为首次创建时读取静态列的常驻附加对象分配，停用期间仍由同一角色保留。
    initial_passives: BTreeMap<i32, Box<[i32]>>,
    // 70B4B5 读取每个目标的已有倍率再相乘。保留上一轮实际写入的项，避免撤掉改装的独立写入。
    passive_mp_rates: BTreeMap<i32, (f32, f32)>,
}
impl SkillCollection {
    /// 791B85 非空时跳过初始化，重新挂接不再执行 562570。
    pub(crate) fn initialize_passive(&mut self, id: i32, owner: &mut impl SkillValueModifier) {
        if let Some(skill) = self.skills.get(&id).filter(|s| s.level > 0) {
            self.initial_passives.entry(id).or_insert_with(|| {
                (0..crate::global::skill::GetCustomIntDataSize(skill))
                    .map(|i| GetIntData(skill, i as i32, Some(owner)))
                    .collect()
            });
        }
    }

    /// 791C3B 有效等级归零时撤下附加能力，首次读取的数据跟随角色生命周期。
    pub(crate) fn passive_values(&self, id: i32) -> Option<&[i32]> {
        GetSkill(self, id).filter(|s| s.level > 0)?;
        self.initial_passives.get(&id).map(Box::as_ref)
    }

    /// 4F0E10 先恢复学习等级，依次消费穿戴来源，最后消费动作临时记录。
    pub(crate) fn recalculate_with_passives(
        &mut self,
        job: i32,
        maximums: &BTreeMap<i32, i32>,
        equipment: &[SkillLevelAdjustment],
        temporary: &[SkillLevelAdjustment],
        passives: impl FnOnce(&mut Self),
    ) {
        for skill in self.skills.values_mut() {
            skill.setLevel(SkillLevelChange::RestoreLearned);
        }
        self.apply_level_adjustments(job, maximums, equipment);
        // 职业被动在穿戴调整之后、保存快照之前生效，清临时等级时不丢失。
        passives(self);
        for skill in self.skills.values_mut() {
            skill.setLevel(SkillLevelChange::SaveEquipment);
        }
        self.apply_level_adjustments(job, maximums, temporary);
    }

    /// 70B4B5 只撤销仍能确认来源的倍率，保留改装等后续独立更新。
    pub(crate) fn restore_passive_mp_rates(&mut self) {
        for (target, (base, applied)) in std::mem::take(&mut self.passive_mp_rates) {
            if let Some(skill) = self.skills.get_mut(&target)
                && skill.mp_cost_rate == applied
            {
                skill.mp_cost_rate = base;
            }
        }
    }

    /// 同一技能可在原表出现多次，每列继续乘算，只记首个基值和最后一次写入值。
    pub(crate) fn apply_passive_mp_rate(&mut self, target: i32, rate: f32) {
        if let Some(skill) = self.skills.get_mut(&target) {
            let base = skill.mp_cost_rate;
            skill.mp_cost_rate = (base * rate).max(0.);
            self.passive_mp_rates.entry(target).or_insert((base, base)).1 = skill.mp_cost_rate;
        }
    }

    /// 792700、70B370 逐列提高已学习目标的等级。保留原列顺序及重复的目标编号。
    pub(crate) fn apply_passive_bonus(&mut self, source: i32, modifier: &mut SkillModifierChain) {
        if let Some(skill) = GetSkill(self, source).filter(|s| s.level > 0) {
            // 792767、792827 逐列传入施法者，允许同一装备或 AI 链修改目标编号。
            for column in 0..crate::global::skill::GetCustomIntDataSize(skill) {
                let target = GetIntData(&self.skills[&source], column as i32, Some(modifier));
                if let Some(s) = self.skills.get_mut(&target) {
                    s.setLevel(SkillLevelChange::PassiveBonus);
                }
            }
        }
    }

    /// 4E2F70 忽略其它职业、缺失和未学习的技能，逐条应用有符号调整。
    pub(crate) fn apply_level_adjustments(
        &mut self,
        job: i32,
        maximums: &BTreeMap<i32, i32>,
        rows: &[SkillLevelAdjustment],
    ) {
        for row in rows {
            if (row.job == job || row.job == SkillLevelAdjustment::COMMON_JOB)
                && let Some(skill) = self.skills.get_mut(&row.skill)
            {
                // 4E2F70 每条记录分别限幅，不能先对同一技能求和。
                let Some(&max) = maximums.get(&row.skill) else {
                    continue;
                };
                skill.setLevel(SkillLevelChange::Adjustment {
                    amount: row.amount,
                    maximum: max,
                });
            }
        }
    }
    /// 4E9A43 清空动作临时表后恢复同次穿戴结算，保留冷却和指令状态。
    pub fn clear_temporary_levels(&mut self) {
        for skill in self.skills.values_mut() {
            skill.setLevel(SkillLevelChange::RestoreEquipment);
        }
    }

    /// 561F10、5635D0 共用关联表顺序。保留自身、重复关联和缺失项，不递归展开。
    fn apply_cool_time(
        &mut self,
        index: i32,
        duration: i32,
        mut clock: impl FnMut() -> i32,
    ) -> Result<()> {
        let skill = self.skills.get_mut(&index)
            .ok_or_else(|| anyhow::anyhow!("unknown skill {index}"))?;
        skill.set_cool_time(duration, clock());
        // 只在存在关联时分配，避免同时持有同一集合中可能重叠的可变引用。
        let linked = skill.data.linked_cooltime_skills.clone();
        for index in linked {
            if let Some(skill) = self.skills.get_mut(&index) {
                skill.set_cool_time(duration, clock());
            }
        }
        Ok(())
    }

    /// 561F10 自身和每个存在的关联技能分别读时钟并锁定。这与训练场归零不同。
    pub fn reset_cool_time(&mut self, index: i32, clock: &mut impl FnMut() -> i32) -> Result<()> {
        self.apply_cool_time(index, CNRDSkill::LOCKED_COOL_TIME, clock)
    }

    /// 原 5635D0：计算一次时长，再给所有已存在的关联技能设置同一时长；不存在项跳过。
    pub fn start_cool_time(
        &mut self,
        index: i32,
        request: CoolTimeRequest,
        owner: Option<&mut SkillOwner<'_>>,
    ) -> Result<i32> {
        ensure!(
            request.multiplier.is_finite(),
            "non-finite cool time multiplier"
        );
        let skill = GetSkill(self, index)
            .ok_or_else(|| anyhow::anyhow!("unknown skill {index}"))?;
        let duration = skill.cool_time_duration(request, owner)?;
        self.apply_cool_time(index, duration, || request.now_ms)?;
        Ok(duration)
    }
}
#[allow(non_snake_case)]
impl CNRDSkill {
    /// 72DAA2 元素精通和 754200 的消耗修正要求来源技能声明为元素类。
    pub(crate) const ELEMENTAL_SKILL_CLASS: u8 = 0;
    /// 6D9240 走火入魔只检查念气类技能。
    pub(crate) const NEN_SKILL_CLASS: u8 = 1;

    /// A238 读取原技能实例的 [skill class]。缺列时不能用面板槽位推定分类。
    pub(crate) fn isSkillClassType(&self, class: u8) -> bool {
        self.data.skill_class == Some(class)
    }

    /// 561440 持续时间为负一时始终处于冷却，不能按已过期处理。
    const LOCKED_COOL_TIME: i32 = -1;

    /// A248 4F0E10、4E2F70。学习值不随装备、临时调整和被动增级改变。
    fn setLevel(&mut self, change: SkillLevelChange) {
        match change {
            SkillLevelChange::RestoreLearned => self.level = self.learned_level,
            SkillLevelChange::Adjustment { amount, maximum } => {
                if self.learned_level != 0 {
                    self.level = self.level.wrapping_add(amount).min(maximum).max(1);
                }
            }
            SkillLevelChange::PassiveBonus => {
                if self.level > 0 && self.level < self.data.maximum_level {
                    self.level += 1;
                }
            }
            SkillLevelChange::SaveEquipment => self.equipment_level = self.level,
            SkillLevelChange::RestoreEquipment => self.level = self.equipment_level,
        }
    }

    /// 5609F0 的公共震屏参数：-1 使用原 SKL 时长，其余值只替换本次时长。
    pub fn shake_screen(&self,duration_override:i32)->Option<[i32;2]> {
        self.data.shake_screen.map(|[amount,duration]|[amount,if duration_override == -1 {duration}else{duration_override}])
    }
    /// 学习表是 +314 的唯一来源，重装时同步清除上一份派生值。
    pub fn set_learned_level(&mut self, level: i32) {
        self.learned_level = level;
        self.setLevel(SkillLevelChange::RestoreLearned);
        self.setLevel(SkillLevelChange::SaveEquipment);
    }
    /// 同时读取 +314 和 +31C，避免依赖另一个网络通知的到达时序。
    pub fn levels(&self) -> SkillLevels {
        SkillLevels {
            learned_level: self.learned_level,
            level: self.level,
        }
    }

    /// 562990、562DC0 共用属性参数。直接取原等级列或在两项静态数据间插值，最后才写回单精度。
    pub fn property_value(
        &self,
        arg: &dnf_pvf::skill::PropertyArgument,
        maximum: i32,
    ) -> Result<f32> {
        let value = if arg.source == -1 {
            f64::from(GetLevelData(self, arg.index, self.level, None))
        } else {
            interpolate_level(
                GetIntData(self, arg.source, None) as f32,
                GetIntData(self, arg.index, None) as f32,
                self.level,
                maximum,
            )?
        };
        Ok((value * f64::from(arg.scale)) as f32)
    }
    /// 562520 读取逐级施法时间，按来源五经过角色修正链。
    pub fn casting_time(&self, owner: &mut impl SkillValueModifier) -> i32 {
        owner.modify(
            self.table_value(&self.data.casting_time, self.level),
            0,
            SkillDataSource::CastingTime,
            self.index,
        )
    }
    /// 原 5639D0 将等级、优惠及冷却字段清零，声明数据由加载器提供。
    pub fn new(index: i32, data: SkillDataTables) -> Self {
        Self {
            index,
            pvp: None,
            learned_level: 0,
            equipment_level: 0,
            level: 0,
            data,
            command_advantage: false,
            mp_cost_rate: 1.,
            enabled_for_state: true,
            command_blocked: false,
            sealed: false,
            command_bindings: SkillCommandBindings::default(),
            cool_time_duration_ms: 0,
            cool_time_end_ms: 0,
        }
    }
    /// 原 4F3340：空表为零；非空表直接按等级读取，原非法内存访问显式返回错误。
    pub fn limit_count(&self, level: i32) -> Result<i32> {
        if self.data.limit_count.is_empty() {
            return Ok(0);
        }
        let level = if level == -1 { self.level } else { level };
        usize::try_from(level.wrapping_sub(1))
            .ok()
            .and_then(|index| self.data.limit_count.get(index))
            .copied()
            .ok_or_else(|| anyhow::anyhow!("native limit-count level outside table"))
    }
    /// 原 562570；越界立即返回零，不调用所有者修正链。
    pub fn static_data(&self, index: i32, modifier: Option<&mut dyn SkillValueModifier>) -> i32 {
        let Some(value) = usize::try_from(index)
            .ok()
            .and_then(|index| self.data.static_data.get(index))
        else {
            return 0;
        };
        modifier.map_or(*value, |owner| {
            owner.modify(*value, index, SkillDataSource::StaticData, self.index)
        })
    }
    /// 原 5635A0 调用 562690 的普通读取方式：等级从一开始，无效列或等级返回零。
    pub fn level_data(
        &self,
        index: i32,
        level: i32,
        modifier: Option<&mut dyn SkillValueModifier>,
    ) -> i32 {
        let value = usize::try_from(index)
            .ok()
            .and_then(|index| self.data.level_info.get(index))
            .and_then(|column| {
                usize::try_from(level.wrapping_sub(1))
                    .ok()
                    .and_then(|l| column.get(l))
            });
        let Some(value) = value else { return 0 };
        modifier.map_or(*value, |owner| {
            owner.modify(*value, index, SkillDataSource::LevelInfo, self.index)
        })
    }
    /// 原 5631F0 的整数表等级钳制；-1 表示当前等级，过高等级选择最后一项。
    fn table_value<T: Copy + Default>(&self, table: &[T], level: i32) -> T {
        let level = if level == -1 { self.level } else { level };
        let level = (level as u32).min(table.len() as u32) as usize;
        level
            .checked_sub(1)
            .and_then(|index| table.get(index))
            .copied()
            .unwrap_or_default()
    }
    /// 561F90 的开场冷却只按等级取原表，不应用普通冷却倍率和指令优惠。
    pub fn start_cool_time_ms(&self, level: i32) -> i32 {
        self.table_value(&self.data.start_cool_time, level)
    }
    /// 563340 保留无所有者的单精度值；有所有者时按来源 3 修正，不减指令优惠。
    pub fn maintain_mp(&self, level: i32, owner: Option<&mut SkillOwner<'_>>) -> Result<f32> {
        let base = self.table_value(&self.data.maintain_mp, level);
        let Some(owner) = owner else { return Ok(base) };
        if self.data.maintain_mp.is_empty() || (if level == -1 { self.level } else { level }) == 0 {
            return Ok(0.0);
        }
        let rate = self.mp_multiplier(owner, None);
        ensure!(rate.is_finite(), "non-finite skill MP multiplier");
        Ok(owner.modifier.modify(
            truncate_i32(f64::from(base) * f64::from(rate)),
            0,
            SkillDataSource::ConsumeMp,
            self.index,
        ) as f32)
    }
    /// 5631F0 和 563340 都先将技能倍率与武器 MP 倍率的乘积写回单精度。
    fn mp_multiplier(&self, owner: &SkillOwner<'_>, reduction: Option<i32>) -> f32 {
        // 761BC0…761BDC 临时改变被取消技能的原倍率，在乘武器倍率之前仅作一次单精度写回。
        let skill_rate = reduction.map_or(self.mp_cost_rate, |percent| {
            // 72B425…72B43D 将临时倍率的负值归零。
            ((f64::from(100_i32.wrapping_sub(percent))
                * f64::from(self.mp_cost_rate)
                * f64::from(0.01_f32)) as f32).max(0.)
        });
        let weapon = match self.data.weapon_effect_type {
            WeaponEffectType::None => 1.,
            WeaponEffectType::Physical => owner.weapon_multipliers[0],
            WeaponEffectType::Magical => owner.weapon_multipliers[2],
        };
        owner.skill_mp_multiplier * skill_rate * weapon
    }
    /// 原 5631F0：技能自身 MP 倍率、武器倍率、指令优惠、整数截断、所有者修正依次执行。
    pub fn mp_cost(&self, level: i32, owner: Option<&mut SkillOwner<'_>>) -> Result<i32> {
        self.getSpendMp(level, owner, None)
    }
    /// A245 761B00 与 5631F0。折扣以临时值传入，成功、失败和预检均不改动持久倍率。
    pub(crate) fn getSpendMp(
        &self,
        level: i32,
        owner: Option<&mut SkillOwner<'_>>,
        reduction: Option<i32>,
    ) -> Result<i32> {
        let base = self.table_value(&self.data.consume_mp, level);
        let Some(owner) = owner else { return Ok(base) };
        if self.data.consume_mp.is_empty() || (if level == -1 { self.level } else { level }) == 0 {
            return Ok(0);
        }
        let mut rate = self.mp_multiplier(owner, reduction);
        if self.command_advantage && self.data.command_mp_reduction > 0 {
            rate = (f64::from(rate) - f64::from(self.data.command_mp_reduction) * 0.001_f64) as f32;
        }
        ensure!(rate.is_finite(), "non-finite skill MP multiplier");
        Ok(owner.modifier.modify(
            truncate_i32(f64::from(base) * f64::from(rate)),
            0,
            SkillDataSource::ConsumeMp,
            self.index,
        ))
    }
    /// 原 563460：武器冷却及指令优惠先截断，附加效果修正后再乘属性冷却倍率并截断。
    pub fn cool_time(&self, level: i32, owner: Option<&mut SkillOwner<'_>>) -> Result<i32> {
        match owner {
            Some(owner) => self.getCoolTime(level, owner),
            None => Ok(self.table_value(&self.data.cool_time, level)),
        }
    }

    /// A250 563460 使用实际所有者修正。说明窗口无所有者时另读原表。
    pub fn getCoolTime(&self, level: i32, owner: &mut SkillOwner<'_>) -> Result<i32> {
        let base = self.table_value(&self.data.cool_time, level);
        ensure!(
            !self.data.cool_time.is_empty() && (if level == -1 { self.level } else { level }) != 0,
            "cool time requested for an unlearned or empty skill"
        );
        let mut rate = match self.data.weapon_effect_type {
            WeaponEffectType::None => 1.0,
            WeaponEffectType::Physical => owner.weapon_multipliers[1],
            WeaponEffectType::Magical => owner.weapon_multipliers[3],
        };
        if self.command_advantage && self.data.command_cool_time_reduction > 0 {
            rate = (f64::from(rate) - f64::from(self.data.command_cool_time_reduction) * 0.001_f64)
                as f32;
        }
        ensure!(
            rate.is_finite() && owner.cool_time_multiplier.is_finite(),
            "non-finite skill cool time multiplier"
        );
        let value = owner.modifier.modify(
            truncate_i32(f64::from(base) * f64::from(rate)),
            0,
            SkillDataSource::CoolTime,
            self.index,
        );
        Ok(truncate_i32(
            f64::from(value) * f64::from(owner.cool_time_multiplier),
        ))
    }
    /// 原 5636D0：物品数使用整数插值和有符号除法；保留零项、重复物品及声明顺序。
    pub fn consume_items(
        &self,
        level: i32,
        maximum: i32,
        mut modifier: Option<&mut dyn SkillValueModifier>,
    ) -> Result<Vec<(i32, i32)>> {
        self.data
            .consume_items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let difference = item
                    .maximum_level_amount
                    .wrapping_sub(item.first_level_amount);
                let amount = difference
                    .wrapping_mul(level.wrapping_sub(1))
                    .checked_div(maximum.wrapping_sub(1))
                    .ok_or_else(|| anyhow::anyhow!("native consume-item division is undefined"))?
                    .wrapping_add(item.first_level_amount);
                let amount = modifier.as_mut().map_or(amount, |owner| {
                    owner.modify(
                        amount,
                        index as i32,
                        SkillDataSource::ConsumeItem,
                        self.index,
                    )
                });
                Ok((item.item, amount))
            })
            .collect()
    }
    /// 5635D0 只有缺省和负一覆盖才读实际冷却；显式零同样绕过所有者修正。
    fn cool_time_duration(&self, request: CoolTimeRequest, owner: Option<&mut SkillOwner<'_>>) -> Result<i32> {
        let duration = match request.duration_override_ms {
            None | Some(-1) => self.cool_time(request.level, owner)?,
            Some(value) => value,
        };
        Ok(truncate_i32(f64::from(duration) * f64::from(request.multiplier)))
    }

    /// A244 60 版显式归零只作用于正在计时的本技能。保留锁定以及到期动画的负时间。
    pub fn resetCurrentCoolTime(&mut self, now_ms: i32) {
        if self.remaining_cool_time(now_ms) > 0 {
            self.set_cool_time(0, now_ms);
        }
    }

    /// 原 5613A0 同时保存持续时间和绝对结束时间，保留 32 位时钟回绕。
    pub fn set_cool_time(&mut self, duration_ms: i32, now_ms: i32) {
        self.cool_time_duration_ms = duration_ms;
        self.cool_time_end_ms = now_ms.wrapping_add(duration_ms);
    }
    /// A241 561440 由持有者传入同一帧的时钟，不把负一当作到期后的负时间。
    pub fn isInCoolTime(&self, now_ms: i32) -> bool {
        self.cool_time_duration_ms == Self::LOCKED_COOL_TIME || self.remaining_cool_time(now_ms) > 0
    }
    /// 560C40 保留到期后的负毫秒，供 483A20 选择冷却结束动画的帧。
    pub fn remaining_cool_time(&self, now_ms: i32) -> i32 {
        if self.cool_time_duration_ms == Self::LOCKED_COOL_TIME {
            Self::LOCKED_COOL_TIME
        } else {
            self.cool_time_end_ms.wrapping_sub(now_ms)
        }
    }
}

#[cfg(test)]
#[path = "skill/members_test.rs"]
mod members_test;
