//! 914425、914679 的两项配置由本地控制台和个人战点账户使用。判罚与主动退出各用自己的时钟。
use super::{POWER_WAR_BAN_ABUSER, rule};
use crate::{
    Shared, Store,
    avatar::now,
    db::{Connection, OptionalExtension, params},
    town_presence::notification,
};
use anyhow::{Result, ensure};

/// 按东八区自然日计数，不能复用疲劳的六点刷新。
pub(super) fn day(at: i64) -> i64 {
    (at + 8 * 3600).div_euclid(86400)
}

/// 同一事务中的余额和日期必须一起推进。首次升级不追扣历史，回拨也不能重复扣。
fn adjust(db: &Connection, id: i64, today: i64, amount: u32) -> Result<(u32, i64)> {
    let Some((points, last, banned_until)) =
        db.query_row_for_update(ACCOUNT, [id], account).optional()?
    else {
        return Ok((0, 0));
    };
    if last >= today {
        return Ok((points, banned_until));
    }
    let days = if last <= 0 {
        0
    } else {
        u32::try_from(today - last).unwrap_or(u32::MAX)
    };
    let remaining = points.saturating_sub(amount.saturating_mul(days));
    if points != remaining {
        db.execute(
            "UPDATE character_power SET points=?2 WHERE character_id=?1",
            params![id, remaining],
        )?;
    }
    db.execute(
        "INSERT INTO character_power_status(character_id,points_day) VALUES(?1,?2)
         ON DUPLICATE KEY UPDATE points_day=VALUES(points_day)",
        [id, today],
    )?;
    Ok((remaining, banned_until))
}

const ACCOUNT: &str = "SELECT p.points,COALESCE(s.points_day,0),COALESCE(s.banned_until,0)
    FROM character_power p LEFT JOIN character_power_status s ON s.character_id=p.character_id
    WHERE p.character_id=?1";

/// 单次查询同时取个人余额、上次结算日和处罚截止秒。
fn account(row: &crate::db::Row) -> crate::db::Result<(u32, i64, i64)> {
    Ok((row.get(0)?, row.get(1)?, row.get(2)?))
}

/// 资料与副本准入先走普通读取。跨日时以加锁后的当前余额为准。
fn current(db: &Connection, id: i64, today: i64, amount: u32) -> Result<u32> {
    let Some((points, last, _)) = db.query_row(ACCOUNT, [id], account).optional()? else {
        return Ok(0);
    };
    if last >= today {
        return Ok(points);
    }
    let tx = db.unchecked_transaction()?;
    let (points, _) = adjust(&tx, id, today, amount)?;
    tx.commit()?;
    Ok(points)
}

/// 登录、换频道、开战、发奖和查询共用同一日界和原表的扣点量。
pub(super) fn amount(store: &Store) -> Result<u32> {
    rule(store, "[decrease powerwar point per day]")
}

/// 243、USERINFO3 及南部溪谷准入均使用已结算的余额，协议字段为无符号短整数。
pub(crate) fn balance(store: &Store, id: i64) -> Result<u16> {
    let points = current(&store.database, id, day(now()?), amount(store)?)?;
    Ok(u16::try_from(points).unwrap_or(u16::MAX))
}

/// 已在参战或发奖事务内，先扣旧余额，再读判罚或入账新奖励。
pub(super) fn settle(db: &Connection, id: i64, at: i64, amount: u32) -> Result<i64> {
    Ok(adjust(db, id, day(at), amount)?.1)
}

/// 上线首日给旧角色建立基准，随后每日结算离线账户。默认零扣点只推进日期，不改余额。
fn rollover(db: &Connection, today: i64, amount: u32) -> Result<()> {
    if amount == 0 {
        db.execute(
            "UPDATE character_power_status SET points_day=?1 WHERE points_day<?1",
            [today],
        )?;
    }
    let ids = db
        .prepare(
            "SELECT p.character_id FROM character_power p LEFT JOIN character_power_status s
         ON s.character_id=p.character_id WHERE s.points_day IS NULL OR s.points_day<?1",
        )?
        .query_map([today], |row| row.get::<_, i64>(0))?
        .collect::<crate::db::Result<Vec<_>>>()?;
    for id in ids {
        let tx = db.unchecked_transaction()?;
        adjust(&tx, id, today, amount)?;
        tx.commit()?;
    }
    Ok(())
}

/// 每个自然日由全服唯一计时线程触发一次，MySQL 独立连接不持有频道锁。
pub(super) fn daily(shared: &Shared, today: i64, amount: u32) -> Result<()> {
    rollover(&Connection::from_pool(shared.pool.clone()), today, amount)
}

/// 判罚只能来自本机控制台。持久化先于摘除租约，避免换频道时旧处罚丢失。
pub(super) fn moderate(shared: &Shared, name: &str, ban: bool) -> Result<String> {
    ensure!(!name.is_empty(), "缺少角色名");
    // 通过在线路由等待该角色或队伍尚在结算的事务，不能用旧快照覆盖退场后的身份。
    let online = shared
        .world
        .private_recipient(name, 0, 0)
        .and_then(|(id, _, _)| shared.world.recipient(id))
        .map(|(actor, channel, _)| (actor, channel));
    let mut store = match online {
        Some((actor, channel)) => shared.actor_store(channel, actor)?,
        None => shared.lane(crate::channel::OPEN[0]).store.lock().unwrap(),
    };
    let until = if ban {
        now()? + i64::from(rule(&store, "[abuser ban time]")?) * 60
    } else {
        0
    };
    let tx = store.database.unchecked_transaction()?;
    let id: i64 = tx.query_row(
        "SELECT character_id FROM characters WHERE name=?1",
        [name],
        |row| row.get(0),
    )?;
    tx.execute(
        "INSERT INTO character_power_status(character_id,banned_until) VALUES(?1,?2)
         ON DUPLICATE KEY UPDATE banned_until=VALUES(banned_until)",
        [id, until],
    )?;
    let ghost = ban && tx.execute("DELETE FROM power_war_ghosts WHERE character_id=?1", [id])? != 0;
    tx.commit()?;
    store.database.release();
    if ban && let Some((actor, channel, _)) = shared.world.recipient(id) {
        if online != Some((actor, channel)) {
            // 路由可能在按名字定位后发生切换，不同时持有两个频道锁。
            drop(store);
            store = shared.actor_store(channel, actor)?;
        }
        store.eject_power(id, channel, ghost)?;
    }
    Ok(format!("character={id} banned_until={until}"))
}

impl Store {
    /// 只撤销被判罚者的参战资格。突袭按中断收场，保留已得战绩和其他成员的资格。
    fn eject_power(&mut self, id: i64, channel: u8, ghost: bool) -> Result<()> {
        let Some((actor, current)) = self.parties.connected_character(id) else {
            return Ok(());
        };
        if current != channel {
            return Ok(());
        }
        // 重登后可能只有幽灵状态，未重新申请参战也要恢复客户端与在线名册。
        if ghost {
            self.parties.revive_assault_player(channel, actor);
        }
        if self.world.fighters.lock().unwrap().remove(&id).is_none() {
            return Ok(());
        }
        self.parties.exit_pvp(actor)?;
        self.parties.leave(actor)?;
        let member = self.parties.online.get_mut(&actor).unwrap();
        let identity = crate::player_store::update_public_profile(actor, &member.identity, |p| {
            p.join_power = false
        })?;
        member.assault_hp = None;
        member.identity = identity.clone();
        member.growth_pending = true;
        member.out.queue(&identity);
        member
            .out
            .queue(&notification(POWER_WAR_BAN_ABUSER, vec![]));
        self.town.update_identity(actor, &identity);
        self.town.send_to_area(actor, &identity);
        self.publish_power_counts(channel);
        Ok(())
    }
}

/// 独立角色库验证首次建账、零额推进、东八区日界、离线多日和先扣后发。脚本仅改测试内存。
#[test]
fn power_penalty_daily() -> Result<()> {
    use dnf_pvf::{Archive, KeyMaterial, power::PowerRules};
    let pvf = Archive::open(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )?;
    let mut rules = PowerRules::load(&pvf)?;
    let key = "[decrease powerwar point per day]";
    assert_eq!(rules.values[key], [0]);
    assert_eq!(rules.values["[abuser ban time]"], [15]);
    let fixture = crate::db::TestDatabase::new()?;
    let db = fixture.connect(&[1, 2, 3])?;
    db.execute(
        "INSERT INTO character_power(character_id,points) VALUES(1,11),(2,13)",
        [],
    )?;
    db.execute(
        "INSERT INTO character_power_status(character_id,banned_until) VALUES(2,55)",
        [],
    )?;
    let midnight = 20_000 * 86400 - 8 * 3600;
    let first = day(midnight);
    assert_eq!(day(midnight - 1), first - 1);
    assert_eq!(day(midnight + 86399), first);
    rollover(&db, first, rules.values[key][0].try_into()?)?;
    rollover(&db, first + 8, rules.values[key][0].try_into()?)?;
    assert_eq!(db.query_row(ACCOUNT, [2], account)?, (13, first + 8, 55));
    rules.values.get_mut(key).unwrap()[0] = 3;
    let n = rules.values[key][0].try_into()?;
    assert_eq!(current(&db, 1, first + 9, n)?, 8);
    assert_eq!(current(&db, 1, first + 9, n)?, 8);
    assert_eq!(current(&db, 1, first + 8, n)?, 8);
    assert_eq!(current(&db, 3, first + 9, n)?, 0);
    rollover(&db, first + 11, n)?;
    assert_eq!(db.query_row(ACCOUNT, [2], account)?, (4, first + 11, 55));
    assert_eq!(db.query_row(ACCOUNT, [1], account)?, (2, first + 11, 0));
    let tx = db.unchecked_transaction()?;
    assert_eq!(settle(&tx, 2, midnight + 12 * 86400, n)?, 55);
    tx.rollback()?;
    assert_eq!(db.query_row(ACCOUNT, [2], account)?, (4, first + 11, 55));
    let tx = db.unchecked_transaction()?;
    settle(&tx, 1, midnight + 12 * 86400, n)?;
    tx.execute(
        "UPDATE character_power SET points=points+1 WHERE character_id=1",
        [],
    )?;
    tx.commit()?;
    assert_eq!(current(&db, 1, first + 12, n)?, 1);
    rollover(&db, first + 14, u32::MAX)?;
    assert_eq!(db.query_row(ACCOUNT, [2], account)?, (0, first + 14, 55));
    Ok(())
}
