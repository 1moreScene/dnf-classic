//! 公会基地与势力归属由公会持有。只在申请角色的城镇租约和公会身份均有效时修改。
use crate::{
    Session, Store,
    guild::{membership, notice},
};
use anyhow::{Context, Result};
use dnf_protocol::{Frame, Reader, guild::*, inventory::Item};
use crate::db::{OptionalExtension, params};

impl Store {
    /// 过门时按当前成员关系取基地，客户端不能指定公会或地图阶段。
    pub(super) fn member_agit(&self, id: i64) -> Result<Option<(i64, u8)>> {
        Ok(self.database.query_row(
            "SELECT a.guild_id,a.stage FROM guild_agit a JOIN guild_members m ON m.guild_id=a.guild_id WHERE m.character_id=?1 AND m.grade<>0",
            [id], |row| Ok((row.get(0)?,row.get(1)?))
        ).optional()?)
    }
}

impl Session {
    /// 187、188、241、242 的成功通知在同一事务内生成，失败路径不发布部分扣款。
    pub(super) fn guild_service(
        &mut self,
        store: &mut Store,
        frame: &Frame,
        updates: &mut Vec<Frame>,
    ) -> Result<Vec<u8>> {
        let mut input = Reader::new(&frame.body);
        let choice = if frame.opcode == JOIN_POWER {
            let Ok(n @ 1..=2) = input.u8() else {
                return Ok(vec![0, 1]);
            };
            n
        } else {
            0
        };
        if input.padding().is_err() {
            return Ok(vec![0, 1]);
        }
        let Some(id) = self.item_owner(store) else {
            return Ok(vec![0, 100]);
        };
        let data = self.loading_data.as_ref().context("missing player")?;
        let tx = store.database.unchecked_transaction()?;
        let Some((guild, grade)) = membership(&tx, id)? else {
            return Ok(vec![0, 100]);
        };
        let base = matches!(frame.opcode, CREATE_GUILD_AGIT | DELETE_GUILD_AGIT);
        let (owner, level): (i64, u32) = tx.query_row(
            "SELECT master,level FROM guild_state WHERE guild_id=?1",
            [guild],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if base && (owner != id || grade != 1) {
            return Ok(vec![0, 36]);
        }
        if !base && !matches!(grade, 1 | 2) {
            return Ok(vec![0, 86]);
        }
        tx.execute(
            "INSERT OR IGNORE INTO guild_power(guild_id) VALUES(?1)",
            [guild],
        )?;
        let (power, points, waiting): (u8, u32, bool) = tx.query_row(
            "SELECT power, points,
                    COALESCE(unixepoch(seceded_at,'unixepoch','+1 month') > unixepoch(), 0)
             FROM guild_power WHERE guild_id=?1",
            [guild],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let mut reply = vec![1];
        let mut items = vec![];
        let mut frames = vec![];
        let mut gold = 0;
        match frame.opcode {
            JOIN_POWER => {
                if power != 0 {
                    return Ok(vec![0, 129]);
                }
                if waiting {
                    return Ok(vec![0, 127]);
                }
                let rule = &store.power_rules;
                if level < rule.guild_level {
                    return Ok(vec![0, 34]);
                }
                if rule.quest != 0
                    && !tx.prepare(
                        "SELECT 1 FROM character_completed_quests WHERE character_id=?1 AND quest_id=?2"
                    )?.exists(params![id, rule.quest])?
                {
                    return Ok(vec![0, 1]);
                }
                gold = rule.cost;
                // 5814BC、5814E9 的应答分别为 3 和 4，未参战前保持申请状态。
                tx.execute(
                    "UPDATE guild_power SET power=?2 WHERE guild_id=?1",
                    params![guild, choice + 2],
                )?;
                reply.push(choice + 2);
            }
            SECEDE_POWER => {
                if power == 0 {
                    return Ok(vec![0, 128]);
                }
                tx.execute(
                    "UPDATE guild_power SET power=0,seceded_at=unixepoch() WHERE guild_id=?1",
                    [guild],
                )?;
            }
            CREATE_GUILD_AGIT => {
                if tx
                    .prepare("SELECT 1 FROM guild_agit WHERE guild_id=?1")?
                    .exists([guild])?
                {
                    return Ok(vec![0, 179]);
                }
                if level < store.guild_rules.agit_level {
                    return Ok(vec![0, 181]);
                }
                let &[stage, cost, required, tickets] = store
                    .guild_rules
                    .agit
                    .first()
                    .context("missing guild agit costs")?;
                if points < required {
                    return Ok(vec![0, 178]);
                }
                let Some(rows) = store.pay_material(
                    &tx,
                    id,
                    data,
                    dnf_pvf::guild::GuildRules::POWER_TICKET,
                    tickets,
                )?
                else {
                    return Ok(vec![0, 184]);
                };
                items = rows;
                gold = cost;
                tx.execute(
                    "UPDATE guild_power SET points=points-?2 WHERE guild_id=?1",
                    params![guild, required],
                )?;
                tx.execute(
                    "INSERT INTO guild_agit(guild_id,stage) VALUES(?1,?2)",
                    params![guild, stage],
                )?;
                frames.push(Frame {
                    kind: 0,
                    opcode: GUILD_AGIT_CREATED,
                    body: vec![],
                });
            }
            DELETE_GUILD_AGIT => {
                if tx.execute("DELETE FROM guild_agit WHERE guild_id=?1", [guild])? != 1 {
                    return Ok(vec![0, 180]);
                }
                frames.push(Frame {
                    kind: 0,
                    opcode: GUILD_AGIT_DELETED,
                    body: vec![],
                });
            }
            _ => return Ok(vec![0, 1]),
        }
        if gold != 0 {
            if tx.execute(
                "UPDATE character_progress SET gold=gold-?2 WHERE character_id=?1 AND gold>=?2",
                params![id, gold],
            )? != 1
            {
                return Ok(vec![0, if base { 185 } else { 35 }]);
            }
            let balance = tx.query_row(
                "SELECT gold FROM character_progress WHERE character_id=?1",
                [id],
                |r| r.get(0),
            )?;
            items.push(Item {
                additional: balance,
                ..Default::default()
            });
        }
        if !items.is_empty() {
            frames.push(crate::avatar::changed(0, items)?)
        }
        frames.push(notice(&tx, id)?.context("guild disappeared")?);
        tx.commit()?;
        self.install_updates(store, &frames)?;
        let event = frames
            .iter()
            .find(|f| matches!(f.opcode, GUILD_AGIT_CREATED | GUILD_AGIT_DELETED));
        store.publish_guild_event(id, Some(id), false, event)?;
        updates.extend(frames);
        Ok(reply)
    }
}
