//! 4EEE22 的 [consume item] 零号项是主背包金币，和材料共用 487D50 的原因二请求。
use crate::Store;
use anyhow::Result;
use dnf_game::{
    character::equipment::EquipmentBonuses,
    skill::{CNRDSkill, SkillDocuments, SkillDataTables},
};
use dnf_protocol::{Character, player::PlayerData};
use dnf_pvf::Archive;

/// DELETE_ITEM 不带技能号。只允许本人的已学技能经当前装备结算后实际声明的正数金额。
pub(super) fn accepts(
    store: &Store,
    actor: &Character,
    data: &PlayerData,
    amount: u32,
) -> Result<bool> {
    let (Some(info), Some(details)) = (&data.skill_info, data.local_details()) else {
        return Ok(false);
    };
    let equipment = store.equipment_rules.collect_with_creature(
        &store.archive,
        &store.equipment,
        actor.job,
        &details.equipment,
        data.active_creature().is_some_and(|record| record.alive()),
    )?;
    matches_cost(&store.archive, actor.job, &info.skills, &equipment, amount)
}

/// 按客户端的普通职业等级表、装备等级加成和消耗列重新核算。无关技能跳过，不能由提交方指定等级。
fn matches_cost(
    a: &Archive,
    job: u8,
    learned: &[[u8; 3]],
    equipment: &EquipmentBonuses,
    amount: u32,
) -> Result<bool> {
    // 未学习或无可用职业表时仍按原规则拒绝。单条资料缺失不影响其他合法消耗。
    if !learned.iter().any(|row| row[2] > 0) {
        return Ok(false);
    }
    let Ok(Some(mut docs)) = SkillDocuments::for_job(a, job.into()) else {
        return Ok(false);
    };
    let costs = learned.iter().filter_map(|&[_, id, level]| {
        if level == 0 {
            return None;
        }
        let index = i32::from(id);
        let table = SkillDataTables::from_document(docs.get(index).ok()?, job.into(), 0).ok()?;
        table.consume_items.iter().any(|c| c.item == 0)
            .then(|| (CNRDSkill::new(index, table), level))
    });
    let (skills, mut modifier) = super::equipped_skills(job, equipment, costs);
    for s in skills.skills.values() {
        if s.level <= 0 {
            continue;
        }
        if s.consume_items(s.level, s.data.maximum_level, Some(&mut modifier))?
            .into_iter()
            .any(|(id, n)| id == 0 && n > 0 && n as u32 == amount)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// 只处理已经通过原因二和整批库存核对的请求。金币与同批物品共用事务，任一快照过期则整批回滚。
pub(super) fn consume(
    tx: &crate::db::Transaction<'_>,
    id: i64,
    data: &PlayerData,
    rows: &[dnf_protocol::inventory::Material],
) -> Result<bool> {
    let Some(i) = rows.iter().position(|m| m.slot == 0 && m.id == 0) else {
        return super::consume_stacks(tx, id, data, rows);
    };
    let old = data.inventory.spaces[&0][&0].additional;
    let Some(next) = old.checked_sub(rows[i].amount) else {
        return Ok(false);
    };
    if tx.execute(
        "UPDATE character_progress SET gold=?1 WHERE character_id=?2 AND gold=?3",
        crate::db::params![next, id, old],
    )? != 1
    {
        return Ok(false);
    }
    Ok(super::consume_stacks(tx, id, data, &rows[..i])?
        && super::consume_stacks(tx, id, data, &rows[i + 1..])?)
}

#[cfg(test)]
include!("skill_gold_test.rs");
