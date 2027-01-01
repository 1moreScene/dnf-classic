//! Citris60-Server 的入场收费、体力时钟与退出结算。所有操作都在角色租约和 Store 锁内完成。
use crate::{
    Session, Shared, Store,
    avatar::now,
    party::Run,
    town_presence::{identity, notification},
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::{
    Frame,
    town::{self, Fatigue},
};
use crate::db::{Connection, params};

/// GameDayAt 的 UTC+8 每日六点分界。
pub(super) fn day(time: i64) -> i64 {
    (time + 7200).div_euclid(86400)
}

/// 疲劳与每日补发使用同一个东八区六点边界，返回下个游戏日开始的 UTC 秒。
pub(super) fn next_day(time: i64) -> i64 {
    (day(time) + 1) * 86400 - 7200
}

/// 按账号权益和每个角色的上次生效标记调平，重复检查不再补发二十点。
fn reconcile(db: &Connection, account: i64, time: i64) -> Result<i64> {
    db.execute(
        "UPDATE characters SET used_fatigue=0,cumulative_fatigue=0,fatigue_buff=0,fatigue_day=?2
        WHERE account_id=?1 AND fatigue_day<?2",
        params![account, day(time)],
    )?;
    let expires: i64 = db.query_row(
        "SELECT coalesce(max(expires_at),0) FROM account_premiums
        WHERE account_id=?1 AND service_id=256 AND expires_at>?2",
        params![account, time],
        |r| r.get(0),
    )?;
    if expires > 0 {
        db.execute("UPDATE characters SET used_fatigue=GREATEST(0,188-LEAST(188,GREATEST(0,max_fatigue-used_fatigue)+20)),max_fatigue=188
            WHERE account_id=?1 AND NOT EXISTS(SELECT 1 FROM character_premium_effects e
            WHERE e.character_id=characters.character_id AND e.service_id=256 AND e.active=1)",[account])?;
    } else {
        db.execute(
            "UPDATE characters SET used_fatigue=LEAST(used_fatigue,156),max_fatigue=156
            WHERE account_id=?1 AND (max_fatigue<>156 OR used_fatigue>156)",
            [account],
        )?;
    }
    db.execute("INSERT INTO character_premium_effects(character_id,service_id,active)
        SELECT character_id,256,?2 FROM characters WHERE account_id=?1
        ON DUPLICATE KEY UPDATE active=VALUES(active)",params![account,expires>0])?;
    Ok(expires)
}

/// 从角色记录生成选角、回城和队伍邀请共用的疲劳快照。
pub(super) fn fatigue(db: &Connection, id: i64) -> Result<Fatigue> {
    Ok(db.query_row("SELECT used_fatigue,max_fatigue,cumulative_fatigue,fatigue_buff FROM characters WHERE character_id=?1",[id],|r|
        Ok(Fatigue{used:r.get(0)?,maximum:r.get(1)?,cumulative:r.get(2)?,buff:r.get(3)?}))?)
}

/// RecoverFatigue 与扣药共用事务，仅回退已用值，累计消耗、上限和增益均不抵扣。
pub(super) fn recover_fatigue(
    tx: &crate::db::Transaction<'_>,
    account: i64,
    id: i64,
    amount: u16,
    time: i64,
) -> Result<(Fatigue, u16)> {
    reconcile(tx, account, time)?;
    let mut value = fatigue(tx, id)?;
    let used = value.used.min(value.maximum);
    let gained = used.min(amount);
    ensure!(gained > 0, "fatigue already full");
    value.used = used - gained;
    ensure!(
        tx.execute(
            "UPDATE characters SET used_fatigue=?2 WHERE character_id=?1 AND account_id=?3",
            params![id, value.used, account],
        )? == 1,
        "missing fatigue owner"
    );
    Ok((value, gained))
}

/// 首房全员都需有余额；新房允许最后一点用完后继续，累计量独立封顶。返回首个疲劳不足的席位。
pub(super) fn charge(
    db: &Connection,
    rules: &dnf_pvf::guild::GuildRules,
    world: &crate::world::World,
    members: &[Option<(u16, i64)>; 4],
    entry: bool,
) -> Result<Option<u8>> {
    let tx = db.unchecked_transaction()?;
    let failed = charge_in(&tx, rules, world, members, entry)?;
    if failed.is_none() {
        tx.commit()?;
    }
    Ok(failed)
}

/// 首次入场与门票共用调用方事务，换房由 charge 单独提交。
pub(super) fn charge_in(
    tx: &Connection,
    rules: &dnf_pvf::guild::GuildRules,
    world: &crate::world::World,
    members: &[Option<(u16, i64)>; 4],
    entry: bool,
) -> Result<Option<u8>> {
    let time = now()?;
    // ChargeDungeonEntry / AddUsedFatigue / ChargePartyRoom 均在无限疲劳活动中跳过师徒贡献。
    let unlimited = tx.prepare_cached(
        "SELECT 1 FROM dnf_event_log WHERE event_type=1 AND start_time<=?1 AND end_time=0",
    )?.exists([time])?;
    for (slot, member) in members.iter().enumerate() {
        let Some((_, id)) = member else { continue };
        if !charge_character(tx, rules, *id, entry, 1, time)? {
            return Ok(Some(slot as u8));
        }
        if !unlimited {
            world.record_mentor_contribution(tx, *id, 0, 1)?;
        }
    }
    Ok(None)
}

/// 普通地图每次一点，战场一次结清 DGN 指定的疲劳。扣量与所有公会贡献同事务提交。
pub(super) fn charge_character(
    tx: &Connection,
    rules: &dnf_pvf::guild::GuildRules,
    id: i64,
    entry: bool,
    amount: u16,
    time: i64,
) -> Result<bool> {
    if amount == 0 { return Ok(true) }
    let account = tx.query_row(
        "SELECT account_id FROM characters WHERE character_id=?1",
        [id],
        |r| r.get(0),
    )?;
    reconcile(tx, account, time)?;
    if tx.execute(
        "UPDATE characters SET used_fatigue=LEAST(used_fatigue+?3,max_fatigue),
        cumulative_fatigue=LEAST(cumulative_fatigue+?3,65535)
        WHERE character_id=?1 AND (?2=0 OR used_fatigue+?3<=max_fatigue)",
        params![id, entry, amount],
    )? != 1
    {
        return Ok(false);
    }
    for point in 0..amount {
        crate::guild::charge(tx, rules, id, entry && point == 0)?;
    }
    Ok(true)
}

/// 恢复只计完整周期，在线保留余秒，选角、退图和离线时重设起点。
fn recover(value: u8, updated: i64, time: i64, offline: bool) -> (u8, i64) {
    let (interval, gain) = if offline { (6, 1) } else { (60, 9) };
    if updated <= 0 || value == 100 {
        return (value, time);
    }
    let steps = (time - updated).max(0) / interval;
    let result = (i64::from(value) + steps * gain).min(100) as u8;
    (
        result,
        if result == 100 {
            time
        } else {
            updated + steps * interval
        },
    )
}

/// 挑战已建房即表示入场事务已提交，通关以通知 31 的产生为界。
fn penalty(level: u8, black: bool, cleared: bool, exempt: bool) -> bool {
    level >= 18 && !black && !cleared && !exempt
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Phase {
    Login,
    Transfer(Transfer),
    Town,
    Dungeon,
    Logout,
    Finish { cleared: bool, exempt: bool },
}

/// 同一连接切换决斗频道时保留未满一分钟的在线恢复进度。其他登录仍按离线规则计算。
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Transfer {
    id: i64,
    pvp: bool,
    value: u8,
    stamp: i64,
    online_since: i64,
}
impl Transfer {
    /// 只允许原角色连续换入或换出决斗频道时沿用在线时钟。
    pub(super) fn phase(self, id: i64, pvp: bool) -> Phase {
        if self.id == id && (self.pvp || pvp) {
            Phase::Transfer(self)
        } else {
            Phase::Login
        }
    }
}

pub(super) struct Status {
    pub fatigue: Fatigue,
    pub expires: i64,
    pub stamina: u8,
    changed: bool,
    transfer: Option<Transfer>,
    applied: bool,
    pub next: i64,
}

impl Status {
    /// 城镇恢复、单人退出和团灭回城共用疲劳、虚弱及身份的通知顺序。决斗场保留频道属性。
    pub(super) fn packets(
        &self,
        returning: bool,
        previous: Option<&Fatigue>,
        pvp: bool,
        load_identity: impl FnOnce() -> Result<Frame>,
    ) -> Result<Vec<Frame>> {
        let mut frames = vec![];
        if returning || previous != Some(&self.fatigue) {
            frames.push(notification(town::FATIGUE, self.fatigue.body()));
        }
        if !pvp && (self.changed || (returning && (self.stamina < 100 || self.applied))) {
            let opcode = if self.applied {
                town::CITRIS_NOTIFICATION_33
            } else {
                town::CITRIS_NOTIFICATION_4
            };
            frames.push(notification(opcode, vec![self.stamina]));
            frames.push(load_identity()?);
        }
        Ok(frames)
    }
}

impl Store {
    /// 用同一份体力事务中的角色资料刷新公开身份，私有详情不广播。
    pub(super) fn stamina_identity(
        &self,
        tx: &crate::db::Transaction<'_>,
        actor: u16,
        row: &crate::Stored,
    ) -> Result<Frame> {
        let data = self.character_frames(
            tx,
            row,
            actor,
            &self.character_documents[&row.character.job],
            false,
        )?;
        identity(&data).context("missing identity").cloned()
    }
}

/// 比对原值及时钟后写回。地下城内不恢复，退出被豁免时也不能把整段战斗时间算成城镇时间。
pub(super) fn update(db: &Connection, id: i64, phase: Phase, time: i64) -> Result<Status> {
    let (account,value,updated,level):(i64,u8,i64,u8)=db.query_row(
        "SELECT account_id,stamina,stamina_updated_at,level FROM characters JOIN character_progress USING(character_id) WHERE character_id=?1",
        [id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))?;
    ensure!(value <= 100, "invalid stored stamina");
    let expires = reconcile(db, account, time)?;
    let clock = time.max(updated);
    let applied =
        matches!(phase,Phase::Finish{cleared,exempt} if penalty(level,expires>0,cleared,exempt));
    let (stamina, stamp) = match phase {
        Phase::Transfer(t) if value == t.value && updated == t.stamp => {
            recover(value, t.online_since, clock, false)
        }
        Phase::Login | Phase::Transfer(_) => (recover(value, updated, clock, true).0, clock),
        Phase::Town => recover(value, updated, clock, false),
        Phase::Dungeon => (value, updated),
        Phase::Logout => (recover(value, updated, clock, false).0, clock),
        Phase::Finish { .. } => (if applied { 10 } else { value }, clock),
    };
    if (stamina, stamp) != (value, updated) {
        ensure!(
            db.execute(
                "UPDATE character_progress SET stamina=?2,stamina_updated_at=?3
            WHERE character_id=?1 AND stamina=?4 AND stamina_updated_at=?5",
                params![id, stamina, stamp, value, updated]
            )? == 1,
            "stamina conflict"
        );
    }
    let mut next = next_day(time);
    if expires > 0 {
        next = next.min(expires);
    }
    if stamina < 100 && phase != Phase::Dungeon {
        next = next.min(stamp + 60);
    }
    Ok(Status {
        fatigue: fatigue(db, id)?,
        expires,
        stamina,
        changed: value != stamina,
        transfer: (phase == Phase::Logout && stamina < 100).then(|| Transfer {
            id,
            pvp: false,
            value: stamina,
            stamp,
            online_since: recover(value, updated, clock, false).1,
        }),
        applied,
        next,
    })
}

impl Session {
    /// 获取本人这一次挑战，组队取共享通关状态，不用个人翻牌或首领剩余血量代替。
    fn challenge(&self, store: &Store) -> Option<Phase> {
        let (entry, combat) = if let Some(instance) = &self.dungeon {
            (&instance.entry, &instance.combat)
        } else if let Some(Run::Dungeon { entry, combat, .. }) = store.parties.run(self.actor_id) {
            (entry.as_ref(), combat.as_ref())
        } else {
            return None;
        };
        Some(Phase::Finish {
            cleared: combat.cleared(),
            exempt: entry.is_tutorial() || entry.script().weakness_exempt(),
        })
    }

    /// 回城、退选角及连接析构共用同一结算，在释放队伍或单人挑战之前执行。
    pub(super) fn finish_stamina(
        &mut self,
        store: &Store,
        returning: bool,
    ) -> Result<Option<Status>> {
        let phase = self.challenge(store).unwrap_or(Phase::Logout);
        self.commit_stamina(store, returning, phase)
    }

    /// 持有名册时先取得挑战状态，离线写回时只访问本人的数据库记录。
    fn commit_stamina(
        &mut self,
        store: &Store,
        returning: bool,
        phase: Phase,
    ) -> Result<Option<Status>> {
        let Some(row) = &self.selected else {
            return Ok(None);
        };
        ensure!(store.leases.contains(&row.id), "missing character lease");
        let tx = store.database.unchecked_transaction()?;
        // 断线时保留模块 30 的实际进度，由下次选角决定是否重进。
        if returning && self.in_tutorial() {
            crate::tutorial::finish(&tx, row.id)?;
        }
        let removed=crate::dungeon::clear_tower_items(&tx,row.id)?;
        let status = update(&tx, row.id, phase, now()?)?;
        tx.commit()?;
        for frame in removed{
            if let Some(data)=self.loading_data.as_mut(){data.receive(frame.opcode,&frame.body)?;}
            if returning && let Some(out)=&self.outbox{out.queue(&frame);}
        }
        self.next_status = status.next;
        self.stamina_transfer = status.transfer.map(|mut t| {
            t.pvp = store.channels.pvp(self.channel);
            t
        });
        Ok(Some(status))
    }

    /// 离场写回期间仍保留租约和席位，断线即便写回失败也必须继续移除名册。
    pub(super) fn depart<'a>(
        &mut self,
        shared: &'a crate::Shared,
        store: std::sync::MutexGuard<'a, Store>,
        returning: bool,
    ) -> Result<std::sync::MutexGuard<'a, Store>> {
        if self.selected.is_none() {
            return Ok(store);
        }
        let phase = self.challenge(&store).unwrap_or(Phase::Logout);
        let save = |s: &mut Self, db: &Store| -> Result<()> {
            if returning
                && s.pending_entry.is_some()
                && let Some(row) = &s.selected
                && crate::tutorial::pending(&db.database, row.id)?
            {
                crate::tutorial::complete(&db.database, row.id)?;
            }
            let position = s.flush_area(db);
            if returning {
                position?;
            } else if let Err(e) = position {
                server_error!("位置保存失败 {e:#}");
            }
            // 提交失败也要独立结清师徒贡献、撤销在线地址。保留正常离场的体力和公会写回顺序。
            let status = s.commit_stamina(db, returning, phase);
            // 账号租约在清理完本频道的队伍与视野后释放。
            s.mentor_depart(db)?;
            status?;
            Ok(())
        };
        let worker = store.detached();
        let (store, _, result) = self.outside(
            shared,
            store,
            &[self.actor_id],
            worker,
            "depart",
            |s, db| Ok(save(s, db)),
        )?;
        if returning {
            result?;
        } else if let Err(e) = result {
            server_error!("离线写回失败 {e:#}");
        }
        Ok(store)
    }

    /// 同步身份、队伍资料及加载快照，避免虚弱后下一次进图仍使用旧属性。
    fn status_frames(
        &mut self,
        store: &mut Store,
        status: Status,
        returning: bool,
    ) -> Result<Vec<Frame>> {
        let frames = status.packets(
            returning,
            self.loading_data.as_ref().and_then(|d| d.fatigue.as_ref()),
            store.channels.pvp(self.channel),
            || {
                let row = self.selected.as_ref().context("missing actor")?;
                let tx = store.database.unchecked_transaction()?;
                let frame = store.stamina_identity(&tx, self.actor_id, row)?;
                tx.commit()?;
                Ok(frame)
            },
        )?;
        self.install_updates(store, &frames)?;
        Ok(frames)
    }

    /// DungeonSelectionHandler 先确认 75，悬停不离场。只有队长可以提交整队动作。
    pub(super) fn eplp_command(&mut self, store: &mut Store, phase: u8, action: u8) -> Result<()> {
        let actor = self.actor_id;
        let party = store.parties.find(actor);
        let combat = if let Some(instance) = &self.dungeon {
            &instance.combat
        } else if let Some(Run::Dungeon { combat, .. }) = store.parties.run(actor) {
            combat.as_ref()
        } else {
            return Ok(());
        };
        if !matches!(phase, 1 | 2)
            || action > 2
            || !combat.finished_cards(party.map_or([Some(actor), None, None, None], |p| p.members))
            || party.is_some_and(|p| p.host() != actor)
        {
            return Ok(());
        }
        let frame = Frame {
            kind: 1,
            opcode: dnf_protocol::dungeon::EPLP_COMMAND,
            body: vec![1, phase, action],
        };
        if let Some(p) = party {
            if phase == 1 && matches!(store.parties.run(actor),Some(Run::Dungeon{entry,..}) if entry.tower_floor().is_some()){
                let tx=store.database.unchecked_transaction()?;
                let mut changed=vec![];
                for id in p.actors(){
                    let (member,data)=store.parties.participant(id)?;
                    let packets=crate::dungeon::clear_tower_items(&tx,member.id)?;
                    let mut updated=data.clone();
                    for f in &packets{updated.receive(f.opcode,&f.body)?;}
                    changed.push((id,member.clone(),updated,packets));
                }
                tx.commit()?;
                for (id,member,data,packets) in changed{
                    store.parties.publish_progress(id,member,data,&packets,&mut store.town);
                }
            }
            store.parties.broadcast(p, &frame);
            if phase == 1 {
                store.parties.restore_area(p, &mut store.town, true)?;
            }
        } else {
            store.parties.whisper(actor, &frame);
            if phase == 1 {
                self.giveup_game(store)?;
            }
        }
        Ok(())
    }

    /// 先脱离副本并恢复原区域，再发本人状态和虚弱通知。队内旧通知必须先于回城帧抵达。
    pub(super) fn giveup_game(&mut self, store: &mut Store) -> Result<()> {
        if self.challenge(store).is_none() {
            return Ok(());
        }
        let actor = self.actor_id;
        let area = store.parties.return_area(actor)?;
        let status = self
            .finish_stamina(store, true)?
            .context("missing player")?;
        store.parties.leave_challenge(actor, &mut store.town)?;
        self.dungeon = None;
        self.selecting_dungeon = None;
        self.area = Some(area.clone());
        let updates = self.status_frames(store, status, true)?;
        let mut frames = Vec::new();
        self.enter_area(store, area, &mut frames)?;
        frames.push(crate::town_presence::user_state(actor));
        frames.extend(updates);
        let out = self.outbox.as_ref().context("missing town outbox")?;
        for f in frames {
            ensure!(out.queue(&f), "town queue full");
        }
        Ok(())
    }

    /// Handle_RECOVER_STAMINA 只允许当前城镇角色。先算自然恢复，再原子扣金币和补满体力。
    pub(super) fn buy_stamina(
        &mut self,
        store: &mut Store,
        body: &[u8],
        frames: &mut Vec<Frame>,
    ) -> Result<Vec<u8>> {
        let denied = vec![0, 19];
        let Some(id) = self.selected.as_ref().map(|row| row.id) else {
            return Ok(denied);
        };
        if !body.is_empty()
            || store.channels.pvp(self.channel)
            || !store.leases.contains(&id)
            || self.area.is_none()
            || self.dungeon.is_some()
            || self.selecting_dungeon.is_some()
            || store.parties.run(self.actor_id).is_some()
            || self
                .loading_data
                .as_ref()
                .and_then(|d| d.inventory.currency(0))
                .is_none()
        {
            return Ok(denied);
        }
        let time = now()?;
        let tx = store.database.unchecked_transaction()?;
        let mut status = update(&tx, id, Phase::Town, time)?;
        let mut reply = vec![0, 18];
        if status.stamina < 100 {
            let (level, gold, stamp): (u8, u32, i64) = tx.query_row(
                "SELECT level,gold,stamina_updated_at FROM characters JOIN character_progress USING(character_id) WHERE character_id=?1",
                [id], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
            let cost = dnf_pvf::stamina::StaminaRecoveryCost::load(&store.archive)?
                .cost(level, status.stamina)?;
            reply = vec![0, 22];
            if let Some(balance) = gold.checked_sub(cost)
                && tx.execute(
                    "UPDATE character_progress SET gold=?2,stamina=100,stamina_updated_at=?3
                    WHERE character_id=?1 AND gold=?4 AND stamina=?5 AND stamina_updated_at=?6",
                    params![id, balance, time.max(stamp), gold, status.stamina, stamp],
                )? == 1
            {
                status = update(&tx, id, Phase::Town, time)?;
                status.changed = true;
                reply = vec![1];
                reply.extend(balance.to_le_bytes());
            }
        }
        tx.commit()?;
        if let [1, a, b, c, d] = reply.as_slice() {
            self.loading_data
                .as_mut()
                .context("missing player")?
                .inventory
                .set_gold(u32::from_le_bytes([*a, *b, *c, *d]))?;
        }
        self.next_status = status.next;
        frames.extend(self.status_frames(store, status, false)?);
        Ok(reply)
    }

    /// 空闲轮询只比较下一个完整恢复周期、黑钻失效和游戏日边界，未到期不访问数据库。
    pub(super) fn tick_status(&mut self, shared: &Shared) -> Result<()> {
        if self.next_status == 0 || now()? < self.next_status {
            return Ok(());
        }
        let mut store = shared.actor_store(self.channel,self.actor_id)?;
        store.parties.sync_progress(self);
        let id = self.selected.as_ref().context("missing player")?.id;
        let in_room = self.challenge(&store).is_some();
        let tx = store.database.unchecked_transaction()?;
        let status = update(
            &tx,
            id,
            if in_room { Phase::Dungeon } else { Phase::Town },
            now()?,
        )?;
        tx.commit()?;
        self.next_status = status.next;
        if !in_room {
            let frames = self.status_frames(&mut store, status, false)?;
            let out = self.outbox.as_ref().context("missing channel queue")?;
            for f in frames {
                ensure!(out.queue(&f), "recovery queue full");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "stamina_test.rs"]
mod tests;
