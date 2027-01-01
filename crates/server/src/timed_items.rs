//! Citris60-Server character_timed_items。按角色和共用组校验，与消耗共用事务。
use anyhow::Result;
use dnf_protocol::{
    Frame,
    inventory::{COOLTIME_ITEM_INFO, EFFECT_ITEM_INFO},
};
use dnf_pvf::equipment::{Catalog, Stackable};
use crate::db::{Connection, params};

/// ConsumeTimedItem 按组检查。疲劳药由 ConsumeSlotWithTimedState 保存全部非零冷却。
pub(crate) fn activate(
    db: &Connection,
    character: i64,
    id: u32,
    item: &Stackable,
    now: i64,
) -> Result<bool> {
    let cool = item.cool_time;
    let group = cool
        .group
        .map_or(i64::from(id), |g| (1i64 << 32) | i64::from(g as u32));
    if db.query_row("SELECT EXISTS(SELECT 1 FROM character_timed_items WHERE character_id=?1 AND kind=0 AND group_id=?2 AND expires_at>?3)",params![character,group,now],|r|r.get::<_,bool>(0))? {
        return Ok(false)
    }
    let upgrade = dnf_game::inventory::upgrade_potion(id, item);
    let effect = item
        .consumable
        .as_ref()
        .and_then(|r| r.persistent_duration()).or(upgrade);
    for (kind, duration) in [
        (
            0,
            // InventoryHandlers.cs 1103…1122，未写 [cool time] 的 COS 仍按十秒计。
            if (item.disguise.is_some() || item.kind=="[feed]") && cool.duration_ms == 0 {
                10_000
            } else if item.disguise.is_some() || item.kind=="[feed]" || cool.maintenance[2]
                || dnf_game::inventory::CreatureConsumable::kind(id, item) == Some(dnf_game::inventory::CreatureConsumable::Authorize)
                || upgrade.is_some() || dnf_game::inventory::fatigue_recovery(id, item).is_some() {
                cool.duration_ms
            } else {
                0
            },
        ),
        (1, effect.unwrap_or_default()),
    ] {
        if duration <= 0 {
            continue;
        }
        db.execute("INSERT INTO character_timed_items(character_id,item_id,kind,group_id,expires_at) VALUES(?1,?2,?3,?4,?5)
            ON DUPLICATE KEY UPDATE group_id=VALUES(group_id),expires_at=GREATEST(expires_at,VALUES(expires_at))",
            params![character,id,kind,group,now+(i64::from(duration)+999)/1000])?;
    }
    Ok(true)
}

/// LoadTimedItems 的两个种类共用剩余秒数查询，过期边界不再参加结算。
fn active(db: &Connection, character: i64, kind: u8, now: i64) -> Result<Vec<(u32, u32)>> {
    let mut q=db.prepare("SELECT item_id,expires_at-?3 FROM character_timed_items WHERE character_id=?1 AND kind=?2 AND expires_at>?3 ORDER BY item_id")?;
    Ok(q.query_map(params![character, kind, now], |r| {
        Ok((r.get(0)?, r.get(1)?))
    })?
    .collect::<crate::db::Result<_>>()?)
}

/// 437093、437127 的计数加编号、剩余秒数。空表不改变原有登录帧序列。
fn append_snapshot(frames: &mut Vec<Frame>, opcode: u16, rows: Vec<(u32, u32)>) -> Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let mut body = vec![rows.len().try_into()?];
    for (id, left) in rows {
        body.extend(id.to_le_bytes());
        body.extend(left.to_le_bytes());
    }
    frames.push(Frame { kind: 0, opcode, body });
    Ok(())
}

/// 登录及实际消耗时，依次恢复角色冷却和当前出战实例参与的效果。
pub(crate) fn restore(db: &Connection, character: i64, frames: &mut Vec<Frame>) -> Result<()> {
    let now = crate::avatar::now()?;
    db.execute(
        "DELETE FROM character_timed_items WHERE character_id=?1 AND expires_at<=?2",
        params![character, now],
    )?;
    append_snapshot(frames, COOLTIME_ITEM_INFO, active(db, character, 0, now)?)?;
    restore_effects(db, character, frames, false)
}

/// 188 替换整份效果表。换宠时只在新实例仍有饲料效果时重发，保留其它物品的剩余时间。
pub(crate) fn restore_effects(
    db: &Connection,
    character: i64,
    frames: &mut Vec<Frame>,
    changed_creature: bool,
) -> Result<()> {
    let feed = active_feed(db, character)?;
    if changed_creature && feed.is_none() {
        return Ok(());
    }
    let mut rows = active(db, character, 1, crate::avatar::now()?)?;
    rows.extend(feed);
    append_snapshot(frames, EFFECT_ITEM_INFO, rows)
}

/// timedItemExperience 只取当前角色最后一条正倍率，不叠乘，不修改击杀经验。
pub(crate) fn bonus(db: &Connection, catalog: &Catalog, character: i64, now: i64) -> Result<f32> {
    let mut rate = 0.;
    for (id, _) in active(db, character, 1, now)? {
        if let Some(effect) = catalog
            .1
            .stackables
            .get(&id)
            .and_then(|s| s.consumable.as_ref())
            .and_then(|s| s.experience)
        {
            rate = effect.rate;
        }
    }
    Ok(rate)
}

/// 只有当前穿戴实例的饲料剩余秒数随 188 恢复。换下后绝对截止时间仍然推进。
pub(crate) fn active_feed(db:&Connection,id:i64)->Result<Option<(u32,u32)>>{
    use crate::db::OptionalExtension;
    let now=crate::creature::command::unix_ms()?;
    db.query_row("SELECT f.item_id,f.expires_at_ms FROM character_items i JOIN creature_feed_effects f
        ON i.creature_uid=f.creature_uid WHERE i.character_id=?1 AND i.space=3 AND i.slot=19 AND f.expires_at_ms>?2",
        params![id,now], |r|Ok((r.get(0)?,u32::try_from((r.get::<_,i64>(1)?-now+999)/1000)?))).optional()
}
