//! 562000 与 CharacterGrowthAndSkillRules 的单树普通学习规则。
use super::{SkillDataTables, slots::allocate_slot};
use anyhow::{Context, Result};
use dnf_protocol::{
    Character,
    skill::{Learned, SKILL_SLOT_COUNT, SkillInfo},
};
use dnf_pvf::{Archive, appearance::numbered_paths, skill::SkillDocument};

/// 只读取当前职业的技能注册表，公会技能由独立机制使用。
pub fn load(pvf: &Archive, job: u8, id: u8) -> Result<SkillDataTables> {
    let lists = numbered_paths(&pvf.read("skill/skilllist.lst")?)?;
    let list = lists.get(&u32::from(job)).context("unknown job")?;
    let skills = numbered_paths(&pvf.read(&format!("skill/{list}"))?)?;
    let path = skills.get(&u32::from(id)).context("unknown skill")?;
    let doc = SkillDocument::parse(&pvf.read(&format!("skill/{path}"))?)?;
    SkillDataTables::from_document(&doc, usize::from(job), 0)
}

/// PrepareGuildSkill 用公会等级和公会点数，转职与觉醒上限仍取角色自己的 SKL。
pub fn guild_price(data: &SkillDataTables, actor: &Character, old: u8) -> Option<(i64, u16, u32)> {
    if data.skill_class != Some(4) {
        return None;
    }
    let l = &data.learning;
    let grow = usize::from(actor.grow_type());
    let mut max = *l.growtype_maximum_level.as_ref()?.get(grow)?;
    if let Some(i) = actor.awakening_type().checked_sub(1)
        && let Some(rows) = l.second_growtype_maximum_level.as_ref()
    {
        max = max.max(*rows.get(grow)?.get(usize::from(i))?);
    }
    if max > 255 || max <= i32::from(old) {
        return None;
    }
    Some((
        required_level(data, old)?,
        (*l.purchase_gsp.get(usize::from(old))?).try_into().ok()?,
        (*l.purchase_gold.get(usize::from(old))?).try_into().ok()?,
    ))
}

/// 98AA15 的等级、前置技能、SP 三种提示保留到客户端。频道只返回协议错误码。
pub fn prepare(
    data: &SkillDataTables,
    id: u8,
    actor: &Character,
    info: &SkillInfo,
) -> Result<Learned, i32> {
    let l = &data.learning;
    let grow = usize::from(actor.grow_type());
    let awakening = usize::from(actor.awakening_type());
    if matches!(id, 191..=194 | 200..) || grow >= 5 || awakening > 2 || data.skill_class.is_none() {
        return Err(1250);
    }
    let mut max = l.growtype_maximum_level.ok_or(1250)?[grow];
    if awakening > 0
        && let Some(second) = l.second_growtype_maximum_level
    {
        max = max.max(second[grow][awakening - 1]);
    }
    let old = info.skills.iter().find(|v| v[1] == id);
    let level = old.map_or(0, |v| v[2]);
    if max <= i32::from(level)
        || max > 255
        || i64::from(actor.level) < required_level(data, level).ok_or(1250)?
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
    u16::try_from(i64::from(cost) * i64::from(100 - reduction) / 100).ok()
}
