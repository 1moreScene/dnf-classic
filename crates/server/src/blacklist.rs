//! Citris 账号黑名单与角色黑名单点数。
use crate::db::Connection;
use anyhow::Result;

use crate::db::{OptionalExtension, params};
use dnf_protocol::{blacklist::LIMIT, name_bytes, put_string};

/// 本版 serverparameter.etc 没有 [black list help parameter]，按 GameServices 保留累计点数。
pub(super) fn points(db: &Connection, character: i64) -> Result<u32> {
    Ok(db.query_row("SELECT black_point-offset_point FROM character_blacklist_reputation WHERE character_id=?1", [character], |r| r.get(0)).optional()?.unwrap_or_default())
}

/// 按登记时间、角色号排序，使用数据库本地日期，与原始 tm 记录的年月基准相同。
pub(super) fn list(db: &Connection, account: i64) -> Result<Vec<u8>> {
    let mut query = db.prepare(
        "SELECT c.name, DATE_FORMAT(CONVERT_TZ(FROM_UNIXTIME(b.created_at),@@session.time_zone,'SYSTEM'),'%Y-%m-%d')
        FROM account_blacklist b JOIN characters c ON c.character_id=b.target_character
        WHERE b.account_id=?1 ORDER BY b.created_at,b.target_character",
    )?;
    let rows = query
        .query_map([account], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<crate::db::Result<Vec<_>>>()?;
    anyhow::ensure!(rows.len() <= LIMIT, "blacklist exceeds limit");
    let mut body = vec![1, rows.len() as u8];
    for (name, date) in rows {
        put_string(&mut body, &name_bytes(&name)?);
        let year = date[..4].parse::<i32>()?;
        body.extend([
            (year - 1900).try_into()?,
            date[5..7].parse::<u8>()? - 1,
            date[8..].parse()?,
        ]);
    }
    Ok(body)
}

/// 主动解除与添加好友共用账号记录和声望回退，未登记过的目标不能减少点数。
pub(super) fn unblock(tx: &Connection, account: i64, id: i64) -> Result<()> {
    if tx.execute(
        "DELETE FROM account_blacklist WHERE account_id=?1 AND target_character=?2",
        [account, id],
    )? == 1
    {
        tx.execute("UPDATE character_blacklist_reputation SET black_point=black_point-1 WHERE character_id=?1 AND black_point>offset_point",[id])?;
    }
    Ok(())
}

/// 同账号的增删串行检查十人上限。名单及目标角色点数在同一事务中提交或回滚。
pub(super) fn change(
    tx: &Connection,
    account: i64,
    actor: i64,
    name: &str,
    remove: bool,
) -> Result<u8> {
    let Some((id,gm)) = tx.query_row("SELECT c.character_id,a.gm_enabled FROM characters c JOIN accounts a ON a.account_id=c.account_id
        WHERE c.name=?1 AND EXISTS(SELECT 1 FROM characters WHERE character_id=?2 AND account_id=?3)",
        params![name,actor,account], |r|Ok((r.get::<_,i64>(0)?,r.get::<_,bool>(1)?))).optional()? else {return Ok(76)};
    if id == actor {
        return Ok(76);
    }
    if !remove && gm {
        return Ok(90);
    }
    let (present,count) = tx.query_row("SELECT EXISTS(SELECT 1 FROM account_blacklist WHERE account_id=?1 AND target_character=?2),
        (SELECT COUNT(*) FROM account_blacklist WHERE account_id=?1)",[account,id],|r|Ok((r.get::<_,bool>(0)?,r.get::<_,usize>(1)?)))?;
    if remove {
        if !present {
            return Ok(75);
        }
        unblock(tx, account, id)?;
    } else {
        if present {
            return Ok(74);
        }
        if count >= LIMIT {
            return Ok(78);
        }
        tx.execute("INSERT INTO account_blacklist(account_id,target_character,created_at) VALUES(?1,?2,UNIX_TIMESTAMP())",[account,id])?;
        tx.execute(
            "DELETE FROM character_friends WHERE friend_id=?2 AND character_id IN
             (SELECT character_id FROM characters WHERE account_id=?1)",
            [account, id],
        )?;
        tx.execute(
            "INSERT INTO character_blacklist_reputation(character_id,black_point) VALUES(?1,1)
            ON DUPLICATE KEY UPDATE black_point=black_point+1",
            [id],
        )?;
    }
    tx.execute(
        "UPDATE character_blacklist_reputation SET problem_child_time=UNIX_TIMESTAMP()
        WHERE character_id=?1 AND problem_child_time=0 AND black_point-offset_point>=100",
        [id],
    )?;
    Ok(0)
}

/// CharacterStore.PrivateChatBlocked 同时检查两边账号的名单。GM 例外只作用于被登记的那一方。
pub(super) fn private_chat_blocked(db: &Connection, sender: i64, recipient: i64) -> Result<bool> {
    Ok(db.query_row(
        "SELECT (sa.gm_enabled=0 AND EXISTS(SELECT 1 FROM account_blacklist
                    WHERE account_id=r.account_id AND target_character=s.character_id))
             OR (ra.gm_enabled=0 AND EXISTS(SELECT 1 FROM account_blacklist
                    WHERE account_id=s.account_id AND target_character=r.character_id))
         FROM characters s JOIN accounts sa ON sa.account_id=s.account_id
         JOIN characters r ON r.character_id=?2 JOIN accounts ra ON ra.account_id=r.account_id
         WHERE s.character_id=?1",
        [sender, recipient],
        |r| r.get(0),
    )?)
}
