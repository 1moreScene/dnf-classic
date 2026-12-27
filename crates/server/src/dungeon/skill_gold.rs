//! 4EEE22 的 [consume item] 零号项是主背包金币，和材料共用 487D50 的原因二请求。
use crate::Store;
use anyhow::Result;
use dnf_game::{
    character::equipment::EquipmentBonuses,
    skill::{CNRDSkill, SkillCollection, SkillModifierChain, learning},
};
use dnf_protocol::{Character, player::PlayerData};
use dnf_pvf::Archive;
use std::collections::BTreeMap;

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
    let equipment = store.equipment_rules.collect(
        &store.archive,
        &store.equipment,
        actor.job,
        &details.equipment,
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
    let mut modifier = SkillModifierChain {
        job: job.into(),
        mode: 3,
        slots: Default::default(),
        ai: None,
    };
    equipment.install_modifiers(&mut modifier);
    let mut skills = SkillCollection::default();
    let mut maximums = BTreeMap::new();
    for &[_, id, level] in learned {
        if level == 0 {
            continue;
        }
        let Ok(table) = learning::load(a, job, id) else {
            continue;
        };
        if !table.consume_items.iter().any(|c| c.item == 0) {
            continue;
        }
        let index = i32::from(id);
        maximums.insert(index, table.maximum_level);
        let mut skill = CNRDSkill::new(index, table);
        skill.set_learned_level(level.into());
        skills.skills.insert(index, skill);
    }
    skills.recalculate_levels(
        job.into(),
        &maximums,
        &equipment.common.skills,
        &[],
        &mut modifier,
    );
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

/// 验证召唤桑德尔一级实际扣费、未学习、余额不足、恰好用尽和错误金额。
#[test]
fn summoner_sandor_gold() -> Result<()> {
    use dnf_protocol::inventory::{CNRDInventory, Item, Material};
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&a)?;
    let rules = dnf_game::character::equipment::EquipmentRules::load(&a)?;
    let b = rules.collect(&a, &catalog, 3, &[])?;
    let skill = [[0, 44, 1]];
    assert!(matches_cost(&a, 3, &skill, &b, 110)?);
    assert!(!matches_cost(&a, 3, &skill, &b, 109)?);
    assert!(!matches_cost(&a, 3, &[], &b, 110)?);
    let rod = dnf_protocol::player::EquippedItem {
        slot: 9,
        id: 33655,
        additional: 0,
        attribute: 0,
        durability: 1,
        look: 0,
        enchant: 0,
        enhance_type: 0,
        enhance_value: 0,
        avatar_sockets: vec![],
    };
    let equipped = rules.collect(&a, &catalog, 3, &[rod])?;
    assert!(matches_cost(&a, 3, &skill, &equipped, 120)?);
    assert!(!matches_cost(&a, 3, &skill, &equipped, 110)?);
    assert!(matches_cost(&a, 3, &[[0, 44, 20]], &b, 300)?);
    let mut inv = CNRDInventory::default();
    inv.spaces.entry(0).or_default().insert(
        0,
        Item {
            slot: 0,
            id: 0,
            additional: 110,
            ..Default::default()
        },
    );
    let cost = Material {
        slot: 0,
        id: 0,
        amount: 110,
    };
    let list = Material::remaining(&[cost.clone()], &inv)?;
    inv.apply(&list.body(false)?, false)?;
    assert_eq!(inv.spaces[&0][&0].additional, 0);
    assert!(Material::remaining(&[cost], &inv).is_err());
    Ok(())
}

/// 由原 487D50 编解码到真实库存表，检查同批物品冲突回滚、精确扣款和旧快照重放。
#[test]
fn summoner_material_transaction() -> Result<()> {
    use dnf_protocol::inventory::{Item, Material};
    let mut db = crate::db::Connection::open_in_memory()?;
    db.execute_batch(
        "CREATE TABLE characters(character_id INTEGER PRIMARY KEY);
        INSERT INTO characters VALUES(1);",
    )?;
    crate::player_store::schema(&db)?;
    db.execute_batch("INSERT INTO character_progress(character_id,gold) VALUES(1,110);")?;
    let mut data = PlayerData::default();
    let gold = Material {
        slot: 0,
        id: 0,
        amount: 110,
    };
    let cube = Material {
        slot: 169,
        id: 3037,
        amount: 1,
    };
    for item in [&gold, &cube] {
        data.inventory.spaces.entry(0).or_default().insert(
            item.slot,
            Item {
                slot: item.slot,
                id: item.id,
                additional: item.amount,
                ..Default::default()
            },
        );
    }
    for (rows, accepted, balance) in [
        (vec![gold.clone(), cube], false, 110u32),
        (vec![gold.clone()], true, 0),
        (vec![gold], false, 0),
    ] {
        let (parsed, _) = Material::parse(&Material::body(&rows, 0)?)?;
        let _ = Material::remaining(&parsed, &data.inventory)?;
        {
            let tx = db.transaction()?;
            let ok = consume(&tx, 1, &data, &parsed)?;
            assert_eq!(ok, accepted);
            if ok {
                tx.commit()?;
            }
        }
        let left = db.query_row(
            "SELECT gold FROM character_progress WHERE character_id=?1",
            [1i64],
            |row| row.get::<_, u32>(0),
        )?;
        assert_eq!(left, balance);
    }
    Ok(())
}
