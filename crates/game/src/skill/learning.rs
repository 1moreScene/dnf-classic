//! 562000 与 CharacterGrowthAndSkillRules 的单树普通学习规则。
use crate::jobs::constants::common;
use super::{SkillDataTables, slots::allocate_slot};
use anyhow::{Context, Result};
use dnf_protocol::{
    Character,
    skill::{Learned, SKILL_SLOT_COUNT, SkillInfo},
};
use dnf_pvf::Archive;
use super::SkillDocuments;

/// 只读取当前职业的技能注册表，公会技能由独立机制使用。
pub fn load(pvf: &Archive, job: u8, id: u8) -> Result<SkillDataTables> {
    load_batch(pvf, job)(id)
}

/// 5658E0 以非玩家来源读取指定职业的原始技能，实例编号和加载的 SKL 必须一致。
pub(crate) fn load_skill(pvf: &Archive, job: i32, id: i32) -> Result<super::CNRDSkill> {
    let data = load(pvf, job.try_into()?, id.try_into()?)?;
    Ok(super::CNRDSkill::new(id, data))
}

/// 同一次学习或授予只查询一次职业表。全部是旧技能时不访问归档，单项失败仍由调用方决定是否继续。
pub fn load_batch(pvf: &Archive, job: u8) -> impl FnMut(u8) -> Result<SkillDataTables> + '_ {
    batch_for_mode(pvf, job, 0)
}

/// 缓存限定在当前归档、职业和模式，失败的技能不妨碍读取同表其余项。
fn batch_for_mode(pvf: &Archive, job: u8, mode: usize) -> impl FnMut(u8) -> Result<SkillDataTables> + '_ {
    let mut cached = None;
    move |id| {
        let docs = match &mut cached {
            Some(docs) => docs,
            None => cached.insert(SkillDocuments::for_job(pvf, job.into())?.context("unknown job")?),
        };
        SkillDataTables::from_document(docs.get(i32::from(id))?, usize::from(job), mode)
    }
}

/// 通过装备等非学习来源读取时，同样按场景选择 SKL 的模式表。
pub(crate) fn load_for_mode(pvf: &Archive, job: u8, id: u8, mode: usize) -> Result<SkillDataTables> {
    batch_for_mode(pvf, job, mode)(id)
}

/// 98B55D..98B794 按适用转职选择上限。普通转职不匹配时才查觉醒表。
pub fn teacher_limit(data: &SkillDataTables, growth: u8) -> Option<i32> {
    let rules = &data.learning;
    let grow = growth & 15;
    let second = (growth >> 4) & 7;
    if rules.skill_fitness_growtype.contains(&i32::from(grow)) {
        return rules
            .growtype_maximum_level?
            .get(usize::from(grow))
            .copied();
    }
    if rules
        .skill_fitness_second_growtype
        .contains(&i32::from(second))
    {
        return rules
            .second_growtype_maximum_level?
            .get(usize::from(grow))?
            .get(usize::from(second.checked_sub(1)?))
            .copied();
    }
    None
}

/// A710CB 阿尔伯特只在任务完成后提供技能，名单仍取 NPC 脚本。
pub const STEAL_TEACHER: u32 = 27;
pub const STEAL_QUEST: u16 = 355;

/// 98B768..98B794 类型三只显示允许偷学且不属于本转职的技能，沿用该转职自己的上限。
pub fn steal_limit(data: &SkillDataTables, growth: u8) -> Option<i32> {
    let (enabled, _) = data.learning.steel_learning_skill?;
    if !enabled || teacher_limit(data, growth).is_some() {
        return None;
    }
    data.learning
        .growtype_maximum_level?
        .get(usize::from(growth & 15))
        .copied()
        .filter(|&n| n > 0)
}

/// 98A2FE、98A938 在正常等级公式之后加上第四个声明参数。
pub fn student_level(data: &SkillDataTables, growth: u8, level: u8) -> Option<i64> {
    let need = required_level(data, level)?;
    if steal_limit(data, growth).is_some() {
        return Some(need + i64::from(data.learning.steel_learning_skill?.1[2]));
    }
    Some(need)
}

/// 频道核对阿尔伯特实际列出的本职业技能。声明有偷学参数不代表本版 NPC 教授该技能。
pub fn steal_offered(pvf: &Archive, job: u8, id: u8) -> Result<bool> {
    let teacher = dnf_pvf::npc::Npc::load(pvf, STEAL_TEACHER)?;
    let Some(job) = dnf_pvf::equipment::JOBS.get(usize::from(job)) else {
        return Ok(false);
    };
    Ok(teacher
        .skills
        .iter()
        .any(|(tag, ids)| tag.eq_ignore_ascii_case(job) && ids.contains(&i32::from(id))))
}

/// 技能学习窗口只显示可继续学习的公会技能价格。
pub fn guild_price(data: &SkillDataTables, actor: &Character, old: u8) -> Option<(i64, u16, u32)> {
    let purchase = prepare_guild_skill(data, actor, old).ok()?;
    Some((i64::from(purchase.required_level), purchase.points, purchase.gold))
}

/// SocialAndGuildRules.PrepareGuildSkill 生成本次扣费记录，个人 SP 不参与。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GuildSkillPurchase {
    pub required_level: u16,
    pub points: u16,
    pub gold: u32,
}

/// 565DB0 以 [required level] 和 [required level range] 推导下一级条件。
/// 上限由转职与觉醒决定，已到上限和无效声明对应不同的 BUY_SKILL 错误。
pub fn prepare_guild_skill(
    data: &SkillDataTables,
    actor: &Character,
    old: u8,
) -> Result<GuildSkillPurchase, u8> {
    const INVALID: u8 = 0x15;
    let l = &data.learning;
    let grow = usize::from(actor.grow_type());
    let awakening = usize::from(actor.awakening_type());
    if data.skill_class != Some(4) || grow >= 5 || awakening > 2
        || l.required_level.is_none_or(|n| n < 1)
        || l.required_level_range.is_none_or(|n| n < 0)
        || l.purchase_gsp.is_empty() || l.purchase_gold.is_empty()
    {
        return Err(INVALID);
    }
    let mut maximum = u8::try_from(l.growtype_maximum_level.ok_or(INVALID)?[grow])
        .map_err(|_| INVALID)?;
    if awakening != 0 && let Some(rows) = &l.second_growtype_maximum_level {
        maximum = maximum.max(u8::try_from(rows[grow][awakening - 1]).map_err(|_| INVALID)?);
    }
    if old >= maximum {
        return Err(0x12);
    }
    let cost = |v: &[i32]| v[usize::from(old).min(v.len() - 1)];
    Ok(GuildSkillPurchase {
        required_level: required_level(data, old).ok_or(INVALID)?.try_into().map_err(|_| INVALID)?,
        points: cost(&l.purchase_gsp).try_into().map_err(|_| INVALID)?,
        gold: cost(&l.purchase_gold).try_into().map_err(|_| INVALID)?,
    })
}

/// 学习和 GM 设级均按当前转职与觉醒阶段读取 SKL 上限。
pub fn maximum(data: &SkillDataTables, id: u8, actor: &Character) -> Result<i32, i32> {
    let l = &data.learning;
    let grow = usize::from(actor.grow_type());
    let awakening = usize::from(actor.awakening_type());
    if matches!(i32::from(id), common::ENCHANT | common::DOLL_MAKING | common::ALCHEMY | common::OPEN_DISJOINT_SHOP)
        || id >= dnf_protocol::skill::GUILD_SKILL_FIRST
        || grow >= 5 || awakening > 2 || data.skill_class.is_none()
    {
        return Err(1250);
    }
    let mut max = l.growtype_maximum_level.ok_or(1250)?[grow];
    if awakening > 0
        && let Some(second) = l.second_growtype_maximum_level
    {
        max = max.max(second[grow][awakening - 1]);
    }
    Ok(max)
}

/// 98AA15 的等级、前置技能、SP 三种提示保留到客户端。频道只返回协议错误码。
pub fn prepare(
    data: &SkillDataTables,
    id: u8,
    actor: &Character,
    info: &SkillInfo,
) -> Result<Learned, i32> {
    prepare_with_allowance(data, id, actor, info, 0)
}

/// 56208C 的达人之契约只放宽普通技能的学习等级，价格、职业与前置仍按原角色计算。
pub fn prepare_with_allowance(
    data: &SkillDataTables,
    id: u8,
    actor: &Character,
    info: &SkillInfo,
    allowance: u8,
) -> Result<Learned, i32> {
    let max = maximum(data, id, actor)?;
    let old = info.skills.iter().find(|v| v[1] == id);
    let level = old.map_or(0, |v| v[2]);
    if max <= i32::from(level)
        || max > 255
        || i64::from(
            actor
                .level
                .saturating_add(if id < dnf_protocol::skill::GUILD_SKILL_FIRST { allowance } else { 0 }),
        ) < student_level(data, actor.growth, level).ok_or(1250)?
    {
        return Err(1250);
    }
    if !has_prereqs(data, info) {
        return Err(13060);
    }
    let sp = info
        .sp
        .checked_sub(price(data, actor, level).ok_or(1250)?)
        .ok_or(770)?;
    let slot = if let Some(row) = old {
        row[0]
    } else {
        let mut occupied = [false; SKILL_SLOT_COUNT];
        for row in &info.skills {
            occupied[usize::from(row[0])] = true;
        }
        allocate_slot(id, data, &occupied).map_err(|_| 1250)?
    };
    Ok(Learned {
        sp,
        slot,
        id,
        level: level + 1,
    })
}

/// 98A6C2 的等级要求取当前已学等级对应的下一档。
pub fn required_level(data: &SkillDataTables, level: u8) -> Option<i64> {
    let need = data.learning.required_level.unwrap_or(1);
    let interval = data.learning.required_level_range.unwrap_or(0);
    (need >= 0 && interval >= 0).then_some(i64::from(need) + i64::from(level) * i64::from(interval))
}

/// 98A6FE 调用 561660，缺少任一前置技能或等级不足时显示提示。
pub fn has_prereqs(data: &SkillDataTables, info: &SkillInfo) -> bool {
    data.learning.pre_required_skill.iter().all(|&[id, n]| {
        info.skills
            .iter()
            .any(|v| i32::from(v[1]) == id && i32::from(v[2]) >= n)
    })
}

/// 学习栏预览和频道扣点共用转职修正。超过费用表末项时继续用末项。
pub fn price(data: &SkillDataTables, actor: &Character, level: u8) -> Option<u16> {
    let l = &data.learning;
    let cost = *l
        .purchase_cost
        .get(usize::from(level))
        .or_else(|| l.purchase_cost.last())?;
    let grow = usize::from(actor.grow_type());
    let reduction = l
        .growtype_fitness
        .as_ref()
        .map_or(Some(0), |f| f.get(grow).copied())?;
    if cost < 0 || !(0..=100).contains(&reduction) {
        return None;
    }
    let cost = i64::from(cost) * i64::from(100 - reduction) / 100;
    if steal_limit(data, actor.growth).is_some() {
        // 91D180 先读 D15FF4 的单精度常量，乘法留在 x87 中，最后由 C5C294 截断。
        let percent = data.learning.steel_learning_skill?.1[1];
        let amount = f64::from(percent) * f64::from(0.01f32) * cost as f64;
        return u16::try_from(crate::numeric::truncate_i32(amount.max(1.))).ok();
    }
    u16::try_from(cost).ok()
}

#[cfg(test)]
include!("learning_test.rs");
