//! CreatureSync、CharacterStore.Creatures 的出战宠物。实例编号随物品移动，进化保留原实例。
use crate::Store;
use crate::db::{Connection, OptionalExtension, params};
use anyhow::{Context, Result, ensure};
use dnf_pvf::equipment::CreatureSkillInfo;

mod clock;
pub(crate) mod command;
mod instance;
pub(super) use clock::Clock;

#[derive(Clone, Copy)]
pub(super) struct Creature {
    pub uid: i64,
    pub kind: i32,
    pub level: u8,
    pub(super) item: u32,
    pub(super) exp: u32,
    pub(super) maximum: u8,
    pub(super) fed: bool,
    pub(super) trial: bool,
}
impl Creature {
    /// 接取时保存的实例必须仍在第 19 槽。
    pub fn bound(self, db: &Connection, id: i64, key: u16) -> Result<bool> {
        Ok(db.prepare_cached("SELECT 1 FROM creature_quests WHERE character_id=?1 AND quest_id=?2 AND creature_uid=?3")?.exists(params![id,key,self.uid])?)
    }
}

impl Store {
    /// 读取有效期内的装备，首次出战时按 CRE 的起始等级补齐实例。
    pub(super) fn creature(&self, db: &Connection, id: i64) -> Result<Option<Creature>> {
        let Some((item,mut uid))=db.query_row("SELECT item_id,creature_uid FROM character_items WHERE character_id=?1 AND space=3 AND slot=19 AND (expires_at=0 OR expires_at>UNIX_TIMESTAMP())",[id],|r|Ok((r.get::<_,u32>(0)?,r.get::<_,i64>(1)?))).optional()? else{return Ok(None)};
        let fields = self.equipment.item_info(&self.archive, item)?;
        let Some(kind) = fields.number("[creature species]") else {
            return Ok(None);
        };
        let Some(rule) = CreatureSkillInfo::load(&self.archive, kind.try_into()?)? else {
            return Ok(None);
        };
        let maximum = u8::try_from(rule.maximum)?;
        if uid == 0 {
            uid = self.ensure_creature(db, id, 3, 19, item)?.into();
        }
        let pet=db.query_row("SELECT level,experience,no_charge OR stomach>=1,no_charge FROM character_creatures WHERE creature_uid=?1 AND character_id=?2 AND item_key=?3",params![uid,id,item],|r|Ok(Creature{uid,item,kind,maximum,level:r.get(0)?,exp:r.get(1)?,fed:r.get(2)?,trial:r.get(3)?}))?;
        Ok(Some(pet))
    }

    /// CombatHandler 在消耗疲劳的房间清场时发放一次经验，按当前出战实例累加。
    pub(super) fn grow_creature(
        &self,
        db: &Connection,
        id: i64,
        packets: &mut Vec<dnf_protocol::Frame>,
    ) -> Result<bool> {
        let Some(pet) = self.creature(db, id)? else {
            return Ok(false);
        };
        if !pet.fed || pet.level >= pet.maximum {
            return Ok(false);
        }
        let rule = CreatureSkillInfo::load(&self.archive, pet.kind.try_into()?)?
            .context("missing creature")?;
        let mut bonus = 0.;
        for key in db.prepare_cached("SELECT item_id FROM character_items WHERE character_id=?1 AND space=3 AND slot BETWEEN 20 AND 22 AND (expires_at=0 OR expires_at>UNIX_TIMESTAMP())")?.query_map([id],|r|r.get::<_,u32>(0))? {
            let key = key?;
            if dnf_game::inventory::allows_artifact(&self.equipment,&self.archive,&rule,pet.level,key)?
                && let Some(value)=self.equipment.get(key)?.parameters.as_ref().and_then(|p|p.creature.as_ref()) {
                bonus+=value.experience_amount_rate;
            }
        }
        ensure!(
            bonus.is_finite() && bonus >= 0.,
            "invalid creature exp bonus"
        );
        let exp = pet
            .exp
            .checked_add(1 + (bonus / 100.) as u32)
            .context("creature exp overflow")?;
        let changed = self.set_creature_exp(db, pet, exp)?;
        let level = db.query_row(
            "SELECT level FROM character_creatures WHERE creature_uid=?1",
            [pet.uid],
            |r| r.get::<_, u8>(0),
        )?;
        let mut body = vec![level];
        body.extend(exp.to_le_bytes());
        packets.push(crate::town_presence::notification(
            dnf_protocol::creature::CREATURE_EXPERIENCE,
            body,
        ));
        Ok(changed)
    }

    /// 按当前出战实例的 CRE 等级上限和经验表结算总经验。
    pub(super) fn set_creature_exp(
        &self,
        db: &Connection,
        pet: Creature,
        exp: u32,
    ) -> Result<bool> {
        let level = u8::try_from(
            self.creature_growth
                .thresholds
                .get(..usize::from(pet.maximum))
                .context("missing creature exp threshold")?
                .partition_point(|&n| n <= exp),
        )?;
        db.execute(
            "UPDATE character_creatures SET level=?2,experience=?3 WHERE creature_uid=?1",
            params![pet.uid, level, exp],
        )?;
        Ok(level != pet.level)
    }

    /// QST 声明目标种类，物品编号由原 EQU 的 output index 决定。两者不符时撤销整个交付。
    pub(super) fn evolve(
        &self,
        db: &Connection,
        id: i64,
        pet: Creature,
        target: i32,
    ) -> Result<bool> {
        let Some(next) = self
            .equipment
            .item_info(&self.archive, pet.item)?
            .number("[output index]")
        else {
            return Ok(false);
        };
        let next = u32::try_from(next)?;
        if !self.equipment.0.get(&next).is_some_and(|e| e.slot == 19)
            || self
                .equipment
                .item_info(&self.archive, next)?
                .number("[creature species]")
                != Some(target)
        {
            return Ok(false);
        }
        if db.execute("UPDATE character_items SET item_id=?1 WHERE character_id=?2 AND space=3 AND slot=19 AND creature_uid=?3 AND item_id=?4",params![next,id,pet.uid,pet.item])?!=1{return Ok(false)}
        Ok(db.execute("UPDATE character_creatures SET item_key=?1 WHERE character_id=?2 AND creature_uid=?3 AND item_key=?4",params![next,id,pet.uid,pet.item])?==1)
    }
}
