//! 43359C 和 CreatureSync.syncCreatureInventory。背包与穿戴表使用同一个实例。
use super::*;
use crate::{Stored, town_presence::notification};
use dnf_protocol::{
    Frame,
    creature::{self, Record},
    inventory::CREATURE_SLOTS,
};

impl Store {
    /// 只有宠物本体绑定 UID。蛋与胶囊同在宠物栏，尚无可写的饱食度和成长记录。
    pub(crate) fn ensure_creature(
        &self,
        db: &Connection,
        id: i64,
        space: u8,
        slot: u16,
        item: u32,
    ) -> Result<u32> {
        ensure!(
            (space == 3 && slot == 19) || (space == 7 && CREATURE_SLOTS.contains(&slot)),
            "invalid creature cell"
        );
        ensure!(
            self.equipment.get(item)?.slot == 19,
            "invalid creature equipment"
        );
        let fields = self.equipment.item_info(&self.archive, item)?;
        match fields.number("[sub type]") {
            Some(0) => {}
            Some(1 | 2) if space == 7 => return Ok(0),
            _ => anyhow::bail!("invalid creature subtype"),
        }
        let uid:u32=db.query_row("SELECT creature_uid FROM character_items WHERE character_id=?1 AND space=?2 AND slot=?3 AND item_id=?4 AND additional=1 AND (expires_at=0 OR expires_at>UNIX_TIMESTAMP())",
            params![id,space,slot,item],|r|r.get(0))?;
        if uid != 0 {
            ensure!(db.prepare_cached("SELECT 1 FROM character_creatures WHERE character_id=?1 AND creature_uid=?2 AND item_key=?3")?.exists(params![id,uid,item])?, "mismatched creature instance");
            return Ok(uid);
        }
        let kind = fields
            .number("[creature species]")
            .context("missing creature species")?;
        let rule = CreatureSkillInfo::load(&self.archive, kind.try_into()?)?
            .context("unknown creature")?;
        let level = u8::try_from(rule.start)?;
        ensure!(
            level > 0
                && rule.start <= rule.maximum
                && rule.maximum as usize <= self.creature_growth.thresholds.len(),
            "invalid creature level"
        );
        let exp = self.creature_growth.thresholds[usize::from(level - 1)];
        db.execute("INSERT INTO character_creatures(character_id,item_key,level,experience,stomach) VALUES(?1,?2,?3,?4,?5)",params![id,item,level,exp,self.creature_growth.maximum_fill])?;
        let uid = u32::try_from(db.last_insert_id())?;
        ensure!(uid>0 && uid<=i32::MAX as u32 && db.execute("UPDATE character_items SET creature_uid=?5 WHERE character_id=?1 AND space=?2 AND slot=?3 AND item_id=?4 AND creature_uid=0",params![id,space,slot,item,uid])?==1,"creature changed");
        Ok(uid)
    }

    /// 进入角色前补齐旧存档缺失的 UID，先发实例表，再发引用这些 UID 的两种库存行。
    pub(crate) fn ensure_creature_inventory(
        &self,
        db: &Connection,
        id: i64,
    ) -> Result<Option<Frame>> {
        let rows=db.prepare_cached("SELECT space,slot,item_id FROM character_items WHERE character_id=?1 AND ((space=7 AND slot BETWEEN 0 AND 139) OR (space=3 AND slot=19)) AND (expires_at=0 OR expires_at>UNIX_TIMESTAMP()) ORDER BY space,slot")?
            .query_map([id],|r|Ok((r.get::<_,u8>(0)?,r.get::<_,u16>(1)?,r.get::<_,u32>(2)?)))?.collect::<crate::db::Result<Vec<_>>>()?;
        let mut any = false;
        for (space, slot, item) in rows {
            any |= self.ensure_creature(db, id, space, slot, item)? != 0;
        }
        if !any {
            return Ok(None);
        }
        Ok(Some(self.creature_list(db, id)?))
    }

    /// 列表只序列化当前角色仍持有的有效实例，避免孤立记录和其他角色的同号物品。
    pub(crate) fn creature_list(&self, db: &Connection, id: i64) -> Result<Frame> {
        let rows = db
            .prepare_cached(
                "SELECT c.creature_uid,c.stomach,c.experience,c.level,c.name,c.no_charge
            FROM character_creatures c JOIN character_items i ON i.creature_uid=c.creature_uid
            AND i.character_id=c.character_id AND i.item_id=c.item_key WHERE c.character_id=?1
            AND ((i.space=7 AND i.slot BETWEEN 0 AND 139) OR (i.space=3 AND i.slot=19))
            AND (i.expires_at=0 OR i.expires_at>UNIX_TIMESTAMP()) ORDER BY c.creature_uid",
            )?
            .query_map([id], |r| {
                Ok(Record {
                    uid: r.get(0)?,
                    stomach: r.get::<_, f64>(1)? as u8,
                    experience: r.get(2)?,
                    level: r.get(3)?,
                    name: r.get(4)?,
                    no_charge: r.get(5)?,
                })
            })?
            .collect::<crate::db::Result<Vec<_>>>()?;
        Ok(notification(
            creature::CREATURE_ITEM_LIST,
            creature::list_body(&rows)?,
        ))
    }

    /// USERINFO0 的名称与本次穿戴快照属于同一实例。
    pub(crate) fn creature_name(&self, db: &Connection, pet: Option<Creature>) -> Result<String> {
        let Some(pet) = pet else {
            return Ok(String::new());
        };
        db.query_row(
            "SELECT name FROM character_creatures WHERE creature_uid=?1",
            [pet.uid],
            |r| r.get(0),
        )
    }

    /// 在原槽替换单件蛋、解除封装并分配新的 UID。所有验证和更新参加外层物品事务。
    pub(super) fn hatch(
        &self,
        db: &Connection,
        row: &Stored,
        slot: u16,
        item: u32,
    ) -> Result<Option<i64>> {
        if !self.equipment.0.get(&item).is_some_and(|e| e.slot == 19) {
            return Ok(None);
        }
        let source = self.equipment.item_info(&self.archive, item)?;
        let Some(output) = source
            .number("[output index]")
            .and_then(|v| u32::try_from(v).ok())
        else {
            return Ok(None);
        };
        if source.number("[sub type]") != Some(1)
            || !self.equipment.0.get(&output).is_some_and(|e| e.slot == 19)
        {
            return Ok(None);
        }
        let target = self.equipment.item_info(&self.archive, output)?;
        if target.number("[sub type]") != Some(0)
            || target.number("[creature species]").is_none()
            || target.number("[creature species]") != source.number("[creature species]")
        {
            return Ok(None);
        }
        let now = crate::avatar::now()?;
        let end = self.grant_deadline(output, now, 0)?;
        if end != 0 && end <= now {
            return Ok(None);
        }
        if db.execute("UPDATE character_items SET item_id=?4,sealed=0,acquired_at=?5,expires_at=?6
            WHERE character_id=?1 AND space=7 AND slot=?2 AND item_id=?3 AND additional=1 AND creature_uid=0 AND (expires_at=0 OR expires_at>?5)",
            params![row.id,slot,item,output,now,end])?!=1 {return Ok(None)}
        self.ensure_creature(db, row.id, 7, slot, output)?;
        Ok(Some(end))
    }
}
