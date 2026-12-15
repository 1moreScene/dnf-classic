//! CNRDSkill 的公共数据、消耗及冷却消费者；职业模块只读取技能参数和请求状态。
pub mod commands;
pub mod input;
pub mod slots;
use crate::{character::character_entry::SkillLevelAdjustment, numeric::truncate_i32};
use anyhow::{Result, ensure};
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
        for rule in records {
            let mode_matches = rule.mode == 14
                || rule.mode == self.mode
                || (rule.mode == 13 && matches!(self.mode, 4 | 9 | 6));
            if rule.source != source
                || rule.skill != skill
                || rule.index != index
                || (rule.job != 6 && rule.job != self.job)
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillDataTables {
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
        ensure!(job <= 6, "skill job outside native table");
        let mut maximum = 0;
        let mut mp_range = [0.0_f32; 2];
        let mut casting_range = [0.0_f32; 2];
        let mut cool_range = [0.0_f32; 2];
        let mut result = Self {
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
        for declaration in document.declarations_for_mode(mode)? {
            match (declaration.tag.as_str(), &declaration.value) {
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
                    if job == 6 {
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
                _ => {}
            }
        }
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

/// RTTI 确认的原类名；此对象持有每个实例的等级、指令优惠标志及冷却时钟。
#[derive(Clone, Debug)]
pub struct CNRDSkill {
    pub index: i32,
    learned_level: i32,
    equipment_level: i32,
    /// +31C，技能参数、消耗、命令与绘制的当前生效等级。
    pub level: i32,
    pub data: SkillDataTables,
    /// 原 +3C8，影响 MP/冷却优惠；不是 SKL [auto cooltime apply]。
    pub command_advantage: bool,
    /// 原 +328，状态入口控制是否允许查询本技能输入；使用入口本身不重复检查此标记。
    pub enabled_for_state: bool,
    /// 原 +330，禁止指令匹配时保持既有指令优惠标记，不擅自清零。
    pub command_blocked: bool,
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

/// 公共技能对象集合；职业代码不分别保存 MP、时钟或关联冷却副本。
#[derive(Clone, Debug, Default)]
pub struct SkillCollection {
    pub skills: BTreeMap<i32, CNRDSkill>,
}
impl SkillCollection {
    /// 4F0E10 先恢复学习等级，依次消费穿戴来源，最后消费动作临时记录。
    pub fn recalculate_levels(
        &mut self,
        job: i32,
        maximums: &BTreeMap<i32, i32>,
        equipment: &[SkillLevelAdjustment],
        temporary: &[SkillLevelAdjustment],
    ) {
        for skill in self.skills.values_mut() {
            skill.level = skill.learned_level;
        }
        self.apply_level_adjustments(job, maximums, equipment);
        for skill in self.skills.values_mut() {
            skill.equipment_level = skill.level;
        }
        self.apply_level_adjustments(job, maximums, temporary);
    }

    /// 4E2F70 忽略其它职业、缺失和未学习的技能，逐条应用有符号调整。
    fn apply_level_adjustments(
        &mut self,
        job: i32,
        maximums: &BTreeMap<i32, i32>,
        rows: &[SkillLevelAdjustment],
    ) {
        for row in rows {
            if (row.job == job || row.job == SkillLevelAdjustment::COMMON_JOB)
                && let Some(skill) = self.skills.get_mut(&row.skill)
                && skill.learned_level != 0
            {
                // 4E2F70 每条记录分别限幅，不能先对同一技能求和。
                let Some(&max) = maximums.get(&row.skill) else {
                    continue;
                };
                skill.level = skill.level.wrapping_add(row.amount).min(max).max(1);
            }
        }
    }
    /// 4E9A43 清空动作临时表后恢复同次穿戴结算，保留冷却和指令状态。
    pub fn clear_temporary_levels(&mut self) {
        for skill in self.skills.values_mut() {
            skill.level = skill.equipment_level;
        }
    }

    /// 原 561F10：自身和每个存在的关联技能分别读取时钟并写入 -1，保留重复关联及写入顺序。
    pub fn reset_cool_time(&mut self, index: i32, clock: &mut impl FnMut() -> i32) -> Result<()> {
        let skill = self
            .skills
            .get_mut(&index)
            .ok_or_else(|| anyhow::anyhow!("unknown skill {index}"))?;
        skill.set_cool_time(-1, clock());
        let linked = skill.data.linked_cooltime_skills.clone();
        for index in linked {
            if let Some(skill) = self.skills.get_mut(&index) {
                skill.set_cool_time(-1, clock());
            }
        }
        Ok(())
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
        let skill = self
            .skills
            .get_mut(&index)
            .ok_or_else(|| anyhow::anyhow!("unknown skill {index}"))?;
        let duration =
            if let Some(duration) = request.duration_override_ms.filter(|value| *value != -1) {
                duration
            } else {
                skill.cool_time(request.level, owner)?
            };
        let duration = truncate_i32(f64::from(duration) * f64::from(request.multiplier));
        skill.set_cool_time(duration, request.now_ms);
        let linked = skill.data.linked_cooltime_skills.clone();
        for index in linked {
            if let Some(skill) = self.skills.get_mut(&index) {
                skill.set_cool_time(duration, request.now_ms);
            }
        }
        Ok(duration)
    }
}
impl CNRDSkill {
    /// 学习表是 +314 的唯一来源，重装时同步清除上一份派生值。
    pub fn set_learned_level(&mut self, level: i32) {
        self.learned_level = level;
        self.equipment_level = level;
        self.level = level;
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
            f64::from(self.level_data(arg.index, self.level, None))
        } else {
            interpolate_level(
                self.static_data(arg.source, None) as f32,
                self.static_data(arg.index, None) as f32,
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
            learned_level: 0,
            equipment_level: 0,
            level: 0,
            data,
            command_advantage: false,
            enabled_for_state: true,
            command_blocked: false,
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
    fn table_value(&self, table: &[i32], level: i32) -> i32 {
        let level = if level == -1 { self.level } else { level };
        let level = (level as u32).min(table.len() as u32) as usize;
        level
            .checked_sub(1)
            .and_then(|index| table.get(index))
            .copied()
            .unwrap_or(0)
    }
    /// 原 5631F0：技能自身 MP 倍率、武器倍率、指令优惠、整数截断、所有者修正依次执行。
    pub fn mp_cost(&self, level: i32, owner: Option<&mut SkillOwner<'_>>) -> Result<i32> {
        let base = self.table_value(&self.data.consume_mp, level);
        let Some(owner) = owner else { return Ok(base) };
        if self.data.consume_mp.is_empty() || (if level == -1 { self.level } else { level }) == 0 {
            return Ok(0);
        }
        let mut rate = owner.skill_mp_multiplier;
        if let Some(index) = match self.data.weapon_effect_type {
            WeaponEffectType::None => None,
            WeaponEffectType::Physical => Some(0),
            WeaponEffectType::Magical => Some(2),
        } {
            rate = (f64::from(rate) * f64::from(owner.weapon_multipliers[index])) as f32;
        }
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
        let base = self.table_value(&self.data.cool_time, level);
        let Some(owner) = owner else { return Ok(base) };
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
    /// 原 5613A0 同时保存持续时间和绝对结束时间，保留 32 位时钟回绕。
    pub fn set_cool_time(&mut self, duration_ms: i32, now_ms: i32) {
        self.cool_time_duration_ms = duration_ms;
        self.cool_time_end_ms = now_ms.wrapping_add(duration_ms);
    }
    /// 原 561440：持续时间 -1 始终冷却；其它值按绝对结束时间减当前时钟判断。
    pub fn is_in_cool_time(&self, now_ms: i32) -> bool {
        self.cool_time_duration_ms == -1 || self.remaining_cool_time(now_ms) > 0
    }
    /// 560C40 保留到期后的负毫秒，供 483A20 选择冷却结束动画的帧。
    pub fn remaining_cool_time(&self, now_ms: i32) -> i32 {
        if self.cool_time_duration_ms == -1 {
            -1
        } else {
            self.cool_time_end_ms.wrapping_sub(now_ms)
        }
    }
}
