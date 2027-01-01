//! 公会基地与势力归属由公会持有。只在申请角色的城镇租约和公会身份均有效时修改。
use crate::{
    Session, Store,
    guild::{membership, notice},
};
use anyhow::{Context, Result};
use dnf_protocol::{Frame, Reader, guild::*, inventory::Item};
use crate::db::{OptionalExtension, params};

/// 576790 建立的基地初始阶段为一。选角或入会时对已升级基地补发 205。
pub(super) fn agit_info(db: &crate::db::Connection, id: i64) -> Result<Option<Frame>> {
    let stage = db.query_row(
        "SELECT a.stage FROM guild_agit a JOIN guild_members m USING(guild_id)
         WHERE m.character_id=?1 AND a.stage>1",
        [id], |row| row.get::<_, u8>(0),
    ).optional()?;
    Ok(stage.map(|n| crate::town_presence::notification(GUILD_AGIT_INFO, vec![n])))
}

impl Store {
    /// 创建、升级基地和扩容公会仓库共用扣点、扣券、扣金币。外层任何拒绝都撤回整笔账。
    pub(crate) fn charge_facility(
        &self, tx: &crate::db::Transaction<'_>, id: i64, guild: i64,
        data: &dnf_protocol::player::PlayerData, [cost, points, tickets]: [u32; 3],
    ) -> Result<Result<Vec<Item>, u8>> {
        if points != 0 && tx.execute(
            "UPDATE guild_power SET points=points-?2 WHERE guild_id=?1 AND points>=?2",
            params![guild, points],
        )? != 1 {
            return Ok(Err(178));
        }
        let mut items = Vec::new();
        if tickets != 0 {
            let Some(rows) = self.pay_material(
                tx, id, data, dnf_pvf::guild::GuildRules::POWER_TICKET, tickets,
            )? else {
                return Ok(Err(184));
            };
            items = rows;
        }
        if cost != 0 {
            if tx.execute(
                "UPDATE character_progress SET gold=gold-?2 WHERE character_id=?1 AND gold>=?2",
                params![id, cost],
            )? != 1 {
                return Ok(Err(185));
            }
            let balance = tx.query_row(
                "SELECT gold FROM character_progress WHERE character_id=?1",
                [id], |r| r.get(0),
            )?;
            items.push(Item { additional: balance, ..Default::default() });
        }
        Ok(Ok(items))
    }

    /// 过门时按当前成员关系取基地，客户端不能指定公会或地图阶段。
    pub(super) fn member_agit(&self, id: i64) -> Result<Option<(i64, u8)>> {
        Ok(self.database.query_row(
            "SELECT a.guild_id,a.stage FROM guild_agit a JOIN guild_members m ON m.guild_id=a.guild_id WHERE m.character_id=?1 AND m.grade<>0",
            [id], |row| Ok((row.get(0)?,row.get(1)?))
        ).optional()?)
    }
}

impl Session {
    /// 187、188、241、242、244 的成功通知在同一事务内生成，失败路径不发布部分扣款。
    pub(super) fn guild_service(
        &mut self,
        store: &mut Store,
        frame: &Frame,
        updates: &mut Vec<Frame>,
    ) -> Result<Vec<u8>> {
        let mut input = Reader::new(&frame.body);
        let donation = if frame.opcode == DONATE_POWER_WAR_POINT {
            let Ok(points) = input.u32() else {return Ok(vec![0, 1])};
            points
        } else { 0 };
        let choice = match frame.opcode {
            JOIN_POWER | UPGRADE_GUILD_AGIT => match input.u8() {
                Ok(n) if frame.opcode == UPGRADE_GUILD_AGIT || matches!(n, 1 | 2) => n,
                _ => return Ok(vec![0, 1]),
            },
            _ => 0,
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
        let base = matches!(frame.opcode, CREATE_GUILD_AGIT | DELETE_GUILD_AGIT | UPGRADE_GUILD_AGIT | DONATE_POWER_WAR_POINT);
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
        tx.insert_if_absent(
            "INSERT INTO guild_power(guild_id) VALUES(?1)",
            [guild],
        )?;
        // 先取下月一日再加原月的日偏移，保留月末跨到后一个月的冷却边界。
        let (power, waiting): (u8, bool) = tx.query_row(
            "SELECT power,
                    COALESCE(UNIX_TIMESTAMP(DATE_ADD(DATE_ADD(FROM_UNIXTIME(seceded_at),
                        INTERVAL (1-DAYOFMONTH(FROM_UNIXTIME(seceded_at))) DAY), INTERVAL 1 MONTH))
                        + (DAYOFMONTH(FROM_UNIXTIME(seceded_at))-1)*86400 > UNIX_TIMESTAMP(), 0)
             FROM guild_power WHERE guild_id=?1",
            [guild],
            |r| Ok((r.get(0)?, r.get(1)?)),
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
                if store.world.fighters.lock().unwrap().values().any(|f| f.guild == guild) {
                    return Ok(vec![0, 125]);
                }
                if power == 0 {
                    return Ok(vec![0, 128]);
                }
                tx.execute(
                    "UPDATE guild_power SET power=0,seceded_at=UNIX_TIMESTAMP() WHERE guild_id=?1",
                    [guild],
                )?;
            }
            DONATE_POWER_WAR_POINT => {
                // 21477 要求全部捐赠。锁定会长和进度后复核整笔报价，拒绝时事务回滚。
                let (master, current_level, experience): (i64, u8, u32) = tx.query_row_for_update(
                    "SELECT master,level,experience FROM guild_state WHERE guild_id=?1",
                    [guild], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?)),
                )?;
                if master != id {return Ok(vec![0, 36]);}
                if donation == 0 || tx.execute(
                    "UPDATE guild_power SET points=0 WHERE guild_id=?1 AND points=?2",
                    params![guild, donation],
                )? != 1 {
                    return Ok(vec![0, 183]);
                }
                let Some(gain) = store.guild_rules.donation_experience(current_level, experience, donation)
                    else { return Ok(vec![0, 1]); };
                if !crate::guild::add_experience(&tx, &store.guild_rules, guild, current_level.into(), gain)? {
                    return Ok(vec![0, 1]);
                }
            }
            CREATE_GUILD_AGIT | UPGRADE_GUILD_AGIT => {
                // 576750 只提交目标阶段。旧报价、重复提交和越级都在扣款前拒绝。
                let current = tx.query_row(
                    "SELECT stage FROM guild_agit WHERE guild_id=?1",
                    [guild], |row| row.get::<_, u8>(0),
                ).optional()?;
                let creating = frame.opcode == CREATE_GUILD_AGIT;
                let current = match (creating, current) {
                    (true, Some(_)) => return Ok(vec![0, 179]),
                    (true, None) => 0,
                    (false, None) => return Ok(vec![0, 180]),
                    (false, Some(n)) => n,
                };
                if level < store.guild_rules.agit_level {
                    return Ok(vec![0, if creating { 181 } else { 1 }]);
                }
                let Some([stage, cost, required, tickets]) = store.guild_rules.agit_upgrade(current) else {
                    return Ok(vec![0, 186]);
                };
                if !creating && stage != u32::from(choice) {
                    return Ok(vec![0, 186]);
                }
                items = match store.charge_facility(&tx, id, guild, data, [cost, required, tickets])? {
                    Ok(items) => items,
                    Err(code) => return Ok(vec![0, code]),
                };
                if creating {
                    tx.execute(
                        "INSERT INTO guild_agit(guild_id,stage) VALUES(?1,?2)",
                        params![guild, stage],
                    )?;
                    frames.push(crate::town_presence::notification(GUILD_AGIT_CREATED, vec![]));
                } else {
                    if tx.execute(
                        "UPDATE guild_agit SET stage=?2 WHERE guild_id=?1 AND stage=?3",
                        params![guild, stage, current],
                    )? != 1 {
                        return Ok(vec![0, 186]);
                    }
                    frames.push(crate::town_presence::notification(GUILD_AGIT_INFO, vec![choice]));
                }
            }
            DELETE_GUILD_AGIT => {
                if !crate::guild::storage::empty(&tx, guild)? {
                    return Ok(vec![0, 1]);
                }
                if tx.execute("DELETE FROM guild_agit WHERE guild_id=?1", [guild])? != 1 {
                    return Ok(vec![0, 180]);
                }
                // 基地重建后须重新购买空仓，保留旧流水和版本，原窗口不能复用。
                tx.execute(
                    "UPDATE guild_storage SET stage=0,revision=revision+1 WHERE guild_id=?1",
                    [guild],
                )?;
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
                return Ok(vec![0, 35]);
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
        // 其它成员由 publish_guild_event 更新身份，申请人单独同步自己的 USERINFO0。
        if matches!(frame.opcode, JOIN_POWER | SECEDE_POWER) {
            frames.extend(self.guild_identity(&crate::player_store::public_guild(&tx, id)?)?);
        }
        frames.push(notice(&tx, id)?.context("guild disappeared")?);
        tx.commit()?;
        self.install_updates(store, &frames)?;
        let event = frames
            .iter()
            .find(|f| matches!(f.opcode, GUILD_AGIT_CREATED | GUILD_AGIT_DELETED | GUILD_AGIT_INFO));
        store.publish_guild_event(id, Some(id), false, event)?;
        updates.extend(frames);
        Ok(reply)
    }
}
