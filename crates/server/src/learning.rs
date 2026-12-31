//! 单技能树 BUY_SKILL 一次学习一级，频道使用自身持有的资料重算 SP。
use crate::{Session, Store};
use anyhow::Result;
use dnf_protocol::{Reader, skill::Learned};
use crate::db::params;
impl Session {
    /// 只有原等级、原 SP 和槽位都仍相符才提交，首次学习自动分配可用位置。
    pub(super) fn buy_skill(&mut self, store: &mut Store, body: &[u8]) -> Result<Vec<u8>> {
        let denied = vec![0, 0x15];
        let mut r = Reader::new(body);
        let Ok(skill) = r.u8() else { return Ok(denied) };
        if r.padding().is_err() || skill >= dnf_protocol::skill::GUILD_SKILL_FIRST {
            return Ok(denied);
        }
        let (Some(id), Some(stored), Some(data)) =
            (self.item_owner(store), &self.selected, &self.loading_data)
        else {
            return Ok(denied);
        };
        let Some(info) = &data.skill_info else {
            return Ok(denied);
        };
        let Ok(table) =
            dnf_game::skill::learning::load(&store.archive, stored.character.job, skill)
        else {
            return Ok(denied);
        };
        // BUY_SKILL 只携带技能号。由频道根据转职、NPC 声明和任务完成记录复核偷学资格。
        if dnf_game::skill::learning::steal_limit(&table, stored.character.growth).is_some() {
            use dnf_game::skill::learning::{STEAL_QUEST, steal_offered};
            if !steal_offered(&store.archive, stored.character.job, skill)?
                || !store.database.query_row(
                    "SELECT EXISTS(SELECT 1 FROM character_completed_quests WHERE character_id=?1 AND quest_id=?2)",
                    params![id, STEAL_QUEST], |row| row.get::<_, bool>(0),
                )? {
                return Ok(denied);
            }
        }
        let tx = store.database.transaction()?;
        let allowance=if crate::premium::active(&tx,id,dnf_pvf::equipment::EXPERT)?{store.equipment.1.premium.skill_allowance}else{0};
        let learned =
            match dnf_game::skill::learning::prepare_with_allowance(&table, skill, &stored.character, info,allowance) {
                Ok(value) => value,
                Err(code) => return Ok(vec![0, if code == 770 { 0x16 } else { 0x12 }]),
            };
        let Learned {
            sp, slot, level, ..
        } = learned;
        let mut next = data.clone();
        learned.install(&mut next)?;
        if tx.execute(
            "UPDATE character_progress SET skill_points=?1
             WHERE character_id=?2 AND skill_points=?3 AND EXISTS(
               SELECT 1 FROM characters WHERE character_id=?2 AND level=?4 AND grow_type=?5)",
            params![
                sp,
                id,
                info.sp,
                stored.character.level,
                stored.character.growth
            ],
        )? != 1
        {
            return Ok(denied);
        }
        if level == 1 {
            if tx.execute(
                "INSERT OR IGNORE INTO character_skills(character_id,skill_id,level) VALUES(?1,?2,1)",
                params![id, skill],
            )? != 1 || tx.execute(
                "INSERT OR IGNORE INTO character_skill_slots(character_id,skill_id,slot_index) VALUES(?1,?2,?3)",
                params![id, skill, slot],
            )? != 1 {
                return Ok(denied);
            }
        } else if tx.execute(
            "UPDATE character_skills SET level=?1
             WHERE character_id=?2 AND skill_id=?3 AND level=?4 AND EXISTS(
               SELECT 1 FROM character_skill_slots WHERE character_id=?2 AND skill_id=?3 AND slot_index=?5)",
            params![level, id, skill, level - 1, slot],
        )? != 1 {
            return Ok(denied);
        }
        if let Some(required) =
            dnf_game::skill::learning::student_level(&table, stored.character.growth, level - 1)
            && required > i64::from(stored.character.level)
        {
            tx.execute(
                "INSERT INTO character_premium_skills VALUES(?1,?2,?3,?4,?5)",
                params![id, skill, level, required, info.sp - sp],
            )?;
        }
        tx.commit()?;
        store.parties.slots_changed(self.actor_id, &next);
        self.loading_data = Some(next);
        let mut result = vec![1];
        result.extend(sp.to_le_bytes());
        result.extend([slot, skill, level]);
        Ok(result)
    }
}
