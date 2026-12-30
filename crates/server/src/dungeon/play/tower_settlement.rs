//! TowerSettlementHandler 的排行、翻牌、剩余门票及自动回城。队伍共用一份进度，发放在同一事务完成。
use super::*;
use crate::db::{Connection, params};
use std::time::Duration;

#[derive(Clone, Default)]
pub(super) struct TowerSettlement {
    pub(super) floor_start: u32,
    pub(super) deadline: Option<Instant>,
    phase: u8,
    seats: [Vec<(u32, u32)>; 4],
    pending: BTreeMap<u16, (u32, Vec<Frame>)>,
}
impl TowerSettlement {
    /// 阶段三以后才接受 EPLP_COMMAND。
    pub(super) fn finished(&self) -> bool {
        self.phase == 3
    }
    /// 全灭以刚进入本层时的时间计，记录层号最低为一。
    fn record(&self, floor: u16, elapsed: u32, failed: bool) -> (u16, u32) {
        if failed {
            (floor.saturating_sub(1).max(1), self.floor_start)
        } else {
            (floor, elapsed)
        }
    }
}
impl Combat {
    /// 阶段二末层或团灭才启动等待。重复上报不延后，复活后撤销本次到期事件。
    pub(super) fn tower_deadline(
        &mut self,
        entry: &DungeonEntry,
        seats: [Option<u16>; 4],
        now: Instant,
    ) -> Option<Instant> {
        let (floor, total) = entry.tower_floor()?;
        if self.tower_result.phase != 0 {
            return None;
        }
        let dead = seats.iter().flatten().all(|a| self.dead.contains(a));
        if !dead && !(self.tower_stage == 2 && floor == total && self.alive.is_empty()) {
            if self.tower_result.deadline.take().is_some() && self.tower_stage != 2 {
                self.started = Some(now);
            }
            return None;
        }
        if self.tower_result.deadline.is_some() {
            return None;
        }
        self.stop_clock();
        let at =
            if dead { self.revival_deadline } else { None }.unwrap_or(now + Duration::from_secs(5));
        self.tower_result.deadline = Some(at);
        Some(at)
    }
}

/// 按楼层优先、同层耗时短优先。名次统计排除当前角色的历史成绩。
fn board(db: &Connection, dungeon: u16, id: i64, floor: u16, ms: u32) -> Result<TowerRanking> {
    let mut b = TowerRanking {
        floor: floor.into(),
        milliseconds: ms,
        rank: 1,
        ..Default::default()
    };
    let mut query=db.prepare_cached("SELECT c.character_id,c.name,c.job,c.grow_type,r.floor,r.milliseconds FROM tower_records r JOIN characters c ON c.character_id=r.character_id WHERE r.dungeon=?1 ORDER BY r.floor DESC,r.milliseconds,c.character_id")?;
    for (i, row) in query
        .query_map([dungeon], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, u8>(2)?,
                r.get::<_, u8>(3)?,
                r.get::<_, u16>(4)?,
                r.get::<_, u32>(5)?,
            ))
        })?
        .enumerate()
    {
        let (owner, name, job, grow, f, t) = row?;
        let mut record = TowerRecord {
            floor: f,
            milliseconds: t,
            rank: (i + 1).try_into()?,
            ..Default::default()
        };
        record.members[0] = (name, job, grow);
        if i < 5 {
            b.top[i] = record.clone();
        }
        if owner == id {
            b.best = Some(record);
        } else if better(f, t, floor, ms) {
            b.rank += 1;
        }
    }
    Ok(b)
}

/// BetterTowerRecord 的等时记录不算破纪录。
fn better(a: u16, t: u32, b: u16, u: u32) -> bool {
    a > b || a == b && t < u
}

/// 只在当前事务首次认领奖励时允许写入。失败回滚后保留旧纪录。
fn claim(db: &Connection, run: i64, id: i64, dungeon: u16, floor: u16, ms: u32) -> Result<()> {
    ensure!(db.execute("UPDATE tower_reward_runs SET awarded=1 WHERE run=?1 AND character_id=?2 AND dungeon=?3 AND awarded=0",params![run,id,dungeon])?==1,"duplicate tower settlement");
    if db.execute("UPDATE tower_records SET floor=?3,milliseconds=?4 WHERE character_id=?1 AND dungeon=?2 AND (floor<?3 OR (floor=?3 AND milliseconds>?4))",params![id,dungeon,floor,ms])?==0{
        db.execute("INSERT INTO tower_records(character_id,dungeon,floor,milliseconds) SELECT ?1,?2,?3,?4 WHERE NOT EXISTS (SELECT 1 FROM tower_records WHERE character_id=?1 AND dungeon=?2)",params![id,dungeon,floor,ms])?;
    }
    Ok(())
}

/// 按空间和槽位回收塔内物品，延用 UPDATE_ITEM_LIST 的删除标记。
pub(crate) fn cleanup(db: &Connection, id: i64) -> Result<Vec<Frame>> {
    let mut out = vec![];
    for space in [0u8, 3] {
        let mut query=db.prepare_cached("SELECT slot FROM character_items WHERE character_id=?1 AND space=?2 AND item_id>=6500 AND item_id<7000 ORDER BY slot")?;
        let items = query
            .query_map(params![id, space], |r| {
                Ok(dnf_protocol::inventory::Item {
                    slot: r.get(0)?,
                    id: u32::MAX,
                    ..Default::default()
                })
            })?
            .collect::<crate::db::Result<Vec<_>>>()?;
        if !items.is_empty() {
            ensure!(db.execute("DELETE FROM character_items WHERE character_id=?1 AND space=?2 AND item_id>=6500 AND item_id<7000",params![id,space])?==items.len(),"tower inventory changed");
            out.push(crate::avatar::changed(space, items)?);
        }
    }
    Ok(out)
}

impl Session {
    /// 任一仍在场的席位可唤醒同一批结算。只有队长处理到期自动回城。
    pub(super) fn tick_tower(&mut self, store: &mut Store, deadline: Instant) -> Result<()> {
        let actor = self.actor_id;
        let party = store.parties.find(actor);
        let seats = party.map_or([Some(actor), None, None, None], |p| p.members);
        let (entry, state) = if let Some(p) = party {
            store.parties.battle(p).context("missing tower party")?
        } else {
            let run = self.dungeon.as_mut().context("missing tower")?;
            (&mut run.entry, &mut run.combat)
        };
        if state.tower_result.deadline != Some(deadline) || Instant::now() < deadline {
            return Ok(());
        }
        let (floor, total) = entry.tower_floor().context("not a tower")?;
        let dungeon = entry.dungeon_index().context("missing dungeon")?;
        let ticket = entry.script().required_item;
        let now = Instant::now();
        let next = match state.tower_result.phase {
            0 => {
                let dead = seats.iter().flatten().all(|a| state.dead.contains(a));
                if !dead && !(state.tower_stage == 2 && floor == total && state.alive.is_empty()) {
                    state.tower_deadline(entry, seats, now);
                    return Ok(());
                }
                let (record_floor, ms) = state.tower_result.record(floor, state.elapsed, dead);
                let revivals = state.revivals;
                let difficulty = entry.difficulty();
                let mut rules = state.rules.clone().context("missing tower rules")?;
                let mut result = state.tower_result.clone();
                let entry_copy = entry.script().clone();
                let script = &store.channels.script;
                let percent =
                    script.clear_rate(script.channel(crate::SERVER_GROUP, self.channel)?, dungeon);
                let tx = store.database.unchecked_transaction()?;
                let mut staged = vec![];
                // 同队本次的首位、个人纪录奖励都与入账前的同一张榜比较。
                let mut previous = std::collections::BTreeMap::new();
                for id in seats.into_iter().flatten() {
                    let (row, _) = store.parties.participant(id)?;
                    previous.insert(id, board(&tx, dungeon, row.id, record_floor, ms)?);
                }
                for (seat, id) in seats.into_iter().enumerate() {
                    let Some(id) = id else { continue };
                    let (row, data) = store.parties.participant(id)?;
                    let (mut row, mut data) = (row.clone(), data.clone());
                    let prev = previous.remove(&id).context("missing tower participant")?;
                    let personal = prev
                        .best
                        .is_some_and(|old| better(record_floor, ms, old.floor, old.milliseconds));
                    let top = &prev.top[0];
                    let first =
                        top.floor != 0 && better(record_floor, ms, top.floor, top.milliseconds);
                    let flags = if dead {
                        0
                    } else {
                        usize::from(personal) + 2 * usize::from(first)
                    };
                    let (exp, cards) = rules.tower_prize(
                        &store.archive,
                        &entry_copy,
                        row.character.level,
                        record_floor,
                        flags,
                        percent,
                        &mut rand::rng(),
                    )?;
                    tx.execute(
                        "INSERT INTO tower_reward_runs(character_id,dungeon) VALUES(?1,?2)",
                        params![row.id, dungeon],
                    )?;
                    claim(
                        &tx,
                        tx.last_insert_rowid(),
                        row.id,
                        dungeon,
                        record_floor,
                        ms,
                    )?;
                    let mut changes = vec![];
                    for &(item, info) in &cards {
                        if item != u32::MAX && (item != 0 || info != 0) {
                            let (_, frame) = grant_item(&tx, row.id, &rules, item, info)?
                                .context("tower prize inventory full")?;
                            changes.push(frame);
                        }
                    }
                    result.seats[seat] = cards;
                    let (award, progress) =
                        store.stage_experience(&tx, &mut row, id, exp, 0, None)?;
                    changes.extend(progress);
                    if !dead {
                        store.advance_quests(
                            &tx,
                            &row,
                            dnf_pvf::quest::QuestEvent::Cleared(dnf_pvf::quest::ClearResult {
                                dungeon,
                                difficulty,
                                members: seats.iter().flatten().count().try_into()?,
                                elapsed_ms: ms.into(),
                                revivals: Some(revivals),
                                hits: None,
                                technique: None,
                                style: None,
                                rank: None,
                            }),
                            &mut changes,
                        )?;
                    }
                    for f in &changes {
                        data.receive(f.opcode, &f.body)?;
                    }
                    LoadingValues::from_player(&data)?;
                    result.pending.insert(id, (award.gained, changes));
                    staged.push((id, row, data, personal));
                }
                let mut ready = vec![];
                for (id, row, data, personal) in staged {
                    let mut rank = board(&tx, dungeon, row.id, record_floor, ms)?;
                    rank.new_best = personal;
                    ready.push((
                        id,
                        row,
                        data,
                        notification(DEATHTOWER_RANKING, rank.body()?),
                    ));
                }
                tx.commit()?;
                let combat = self.clear_state(store)?;
                combat.clear = Some((ms, seats.iter().flatten().count()));
                combat.tower_result = result;
                combat.tower_result.phase = 1;
                for (id, row, data, frame) in ready {
                    store
                        .parties
                        .publish_progress(id, row, data, &[frame], &mut store.town);
                }
                now + Duration::from_secs(1)
            }
            1 => {
                let result = &mut state.tower_result;
                let mut cards = result.seats.clone();
                for (seat, id) in seats.iter().enumerate() {
                    if id.is_none() {
                        cards[seat].clear()
                    }
                }
                let notices = seats
                    .iter()
                    .flatten()
                    .map(|&id| {
                        Ok((
                            id,
                            notification(
                                DEATHTOWER_REWARD,
                                TowerRewards {
                                    experience: result.pending[&id].0,
                                    seats: cards.clone(),
                                }
                                .body()?,
                            ),
                        ))
                    })
                    .collect::<Result<Vec<_>>>()?;
                result.phase = 2;
                for (id, frame) in notices {
                    store.parties.whisper(id, &frame);
                }
                now + Duration::from_secs(5)
            }
            2 => {
                let packets = std::mem::take(&mut state.tower_result.pending);
                state.tower_result.phase = 3;
                for &id in seats.iter().flatten() {
                    let (_, data) = store.parties.participant(id)?;
                    let allowed = ticket.is_none_or(|[key, n, _]| {
                        data.inventory
                            .spaces
                            .get(&0)
                            .into_iter()
                            .flat_map(|s| s.values())
                            .filter(|i| i.id == key as u32)
                            .map(|i| u64::from(i.additional))
                            .sum::<u64>()
                            >= n as u64
                    });
                    store
                        .parties
                        .whisper(id, &notification(DEATHTOWER_EPLP, vec![allowed.into()]));
                    for frame in &packets[&id].1 {
                        store.parties.whisper(id, frame);
                    }
                }
                now + Duration::from_secs(60)
            }
            _ => {
                if party.is_none_or(|p| p.host() == actor) {
                    self.eplp_command(store, 1, 2)?;
                }
                return Ok(());
            }
        };
        self.clear_state(store)?.tower_result.deadline = Some(next);
        store.parties.schedule_tower(seats, next);
        Ok(())
    }
}

/// 用隔离 MySQL 验证跨塔隔离、重复交付、成绩排序和旧记录保留。
#[test]
fn tower_records_mysql() -> Result<()> {
    let fixture = crate::db::TestDatabase::new()?;
    let db = fixture.connect(&[1, 3])?;
    let tx = db.unchecked_transaction()?;
    for (id, floor, ms) in [(1, 20, 12000), (3, 21, 23000), (1, 20, 8000), (1, 19, 100)] {
        tx.execute(
            "INSERT INTO tower_reward_runs(character_id,dungeon) VALUES(?1,11000)",
            [id],
        )?;
        let run = tx.last_insert_rowid();
        claim(&tx, run, id, 11000, floor, ms)?;
        assert!(claim(&tx, run, id, 11000, floor, ms).is_err());
    }
    let rank = board(&tx, 11000, 1, 20, 8000)?;
    assert_eq!(rank.top[0].floor, 21);
    assert_eq!(rank.rank, 2);
    assert_eq!(rank.best.as_ref().unwrap().milliseconds, 8000);
    assert_eq!(TowerRanking::parse(&rank.body()?)?, rank);
    assert!(board(&tx, 11001, 1, 20, 8000)?.best.is_none());
    assert_eq!(
        TowerSettlement {
            floor_start: 419,
            ..Default::default()
        }
        .record(3, 900, true),
        (2, 419)
    );
    Ok(())
}
