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
    load_for_mode(pvf, job, id, 0)
}

/// 通过装备等非学习来源读取时，同样按场景选择 SKL 的模式表。
pub(crate) fn load_for_mode(pvf: &Archive, job: u8, id: u8, mode: usize) -> Result<SkillDataTables> {
    let lists = numbered_paths(&pvf.read("skill/skilllist.lst")?)?;
    let list = lists.get(&u32::from(job)).context("unknown job")?;
    let skills = numbered_paths(&pvf.read(&format!("skill/{list}"))?)?;
    let path = skills.get(&u32::from(id)).context("unknown skill")?;
    let doc = SkillDocument::parse(&pvf.read(&format!("skill/{path}"))?)?;
    SkillDataTables::from_document(&doc, usize::from(job), mode)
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

/// 学习和 GM 设级均按当前转职与觉醒阶段读取 SKL 上限。
pub fn maximum(data: &SkillDataTables, id: u8, actor: &Character) -> Result<i32, i32> {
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
                .saturating_add(if id < 200 { allowance } else { 0 }),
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

/// 98B768 普通导师与阿尔伯特按不同的适用转职筛选，同一技能的本职价格不受影响。
#[test]
fn swordman_steal_learning() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let mut c = Character {
        slot: 0,
        name: String::new(),
        job: 0,
        growth: 0x11,
        level: 60,
        pvp_grade: 0,
        appearance: vec![],
    };
    let mut info = SkillInfo {
        sp: 100,
        ..Default::default()
    };
    for (id, cap, need, cost) in [
        (31, 10, 24, 59),
        (32, 5, 24, 59),
        (41, 5, 24, 59),
        (50, 10, 29, 49),
    ] {
        let data = load(&pvf, 0, id)?;
        assert_eq!(steal_offered(&pvf, 0, id)?, id != 32);
        assert_eq!(steal_limit(&data, c.growth), Some(cap));
        assert_eq!(teacher_limit(&data, c.growth), None);
        assert_eq!(student_level(&data, c.growth, 0), Some(need));
        assert_eq!(price(&data, &c, 0), Some(cost));
        c.level = need as u8 - 1;
        assert_eq!(prepare(&data, id, &c, &info), Err(1250));
        c.level += 1;
        if id == 41 {
            assert_eq!(prepare(&data, id, &c, &info), Err(13060));
            info.skills.push([0, 25, 5]);
        }
        assert_eq!(prepare(&data, id, &c, &info).unwrap().sp, 100 - cost);
    }
    let native = load(&pvf, 0, 7)?;
    assert_eq!(steal_limit(&native, 1), None);
    assert_eq!(price(&native, &c, 0), Some(30));
    Ok(())
}
