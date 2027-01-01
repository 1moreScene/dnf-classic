//! Citris60-Server 的 PvpBattleAndSettlement.Settle。所有队伍都按开局等级计算。
use super::*;
use crate::town_presence::TownPresence;
use anyhow::ensure;
use dnf_protocol::player::CurrentCharacterInfo;
use crate::db::params;

/// ConvertedGrade 把级位、段位和更高等级换算成对局权重。
fn converted_grade(grade: u8) -> i32 {
    match grade {
        0..=9 => 0,
        10..=20 => i32::from(grade) - 9,
        _ => 20,
    }
}

/// Expectation 先以双精度计算，再按单精度累计。胜方在级位时有独立的初段分支。
fn expectation(left: u8, right: u8, context: Option<u8>) -> f32 {
    let (a, b) = (converted_grade(left), converted_grade(right));
    let difference = match (a, b) {
        (1, 0) | (0, 1) if context.is_none_or(|grade| grade > 9) => {
            i32::from(left) - i32::from(right)
        }
        _ if a == b => return 0.5,
        (0, _) => return 0.0,
        (_, 0) => return 1.0,
        _ => a - b,
    };
    (f64::from(difference) * 0.024 + 0.5) as f32
}

/// Accumulate 按座位依次累加双方期望值。仅胜方人数较多时补算对空位的期望。
fn accumulate(winners: &[u8], losers: &[u8]) -> f32 {
    let (mut a, mut b) = (0.0, 0.0);
    for &grade in winners {
        for &other in losers {
            a += expectation(grade, other, Some(grade));
        }
    }
    for &grade in losers {
        for &other in winners {
            b += expectation(grade, other, None);
        }
    }
    for _ in losers.len()..winners.len() {
        for &grade in winners {
            a += expectation(grade, 0, None);
        }
    }
    if a + b <= 0.0 {
        return 0.0;
    }
    (winners.len() + losers.len()) as f32 * b / (a + b)
}

/// 每个败方只和胜方比较一次。个人战每席各成一队，胜者累加所有对手。
fn scores(teams: &[Vec<u8>; 8], winner: u8, category: u8) -> [f32; 8] {
    let mut result = [0.0; 8];
    if winner == OPEN || (category <= 16 && (1u32 << category) & 0x166A0 != 0) {
        return result;
    }
    let first = usize::from(winner);
    for (i, other) in teams.iter().enumerate() {
        if i != first && !other.is_empty() {
            let value = accumulate(&teams[first], other);
            result[first] += value;
            result[i] = -value / other.len() as f32;
        }
    }
    result[first] /= teams[first].len() as f32;
    result
}

/// 先截断原始经验，再折算失败扣除。初段至六段跌穿下限时保留该级下限加一。
fn progress(mut record: PvpRecord, score: f32, rules: &Rules) -> Result<PvpRecord> {
    let mut delta = (score * 1000.0) as i32;
    if delta < 0 {
        delta = if record.grade <= 9 {
            0
        } else {
            (delta as f32 * 0.9) as i32
        };
    }
    record.experience = record
        .experience
        .saturating_add_signed(delta)
        .min(i32::MAX as u32);
    if (10..=15).contains(&record.grade) && record.experience < record.lower {
        record.experience = record.lower + 1;
    }
    record.grade = rules.grade(record.experience);
    (record.lower, record.upper) = rules.bounds(record.grade).context("invalid PVP grade")?;
    Ok(record)
}

impl PartyRegistry {
    /// ResetBattle 在全员确认或期限到达时执行一次。平局或胜席已离开时保留现任房主。
    pub(super) fn reset_battle(&mut self, id: u16) {
        let Some(room) = self.rooms.get_mut(&id) else { return };
        let Phase::Result { winner, .. } = room.phase else { return };
        if room.info.seats.changes.get(usize::from(winner)).is_some_and(|s| s.actor != EMPTY) {
            room.info.state.host = winner;
        }
        room.reset();
        let room = &self.rooms[&id];
        // 44 只发房间，43 和 42 按参考端 Publish(false)、BuildPvpRoomState 的次序更新频道。
        for seat in room.info.seats.changes.iter().filter(|s| s.actor != EMPTY) {
            self.room_send(room, &notification(READY, vec![seat.seat, 0]));
        }
        self.broadcast_channel(room.channel, &notification(PVP_SEATS, room.info.seats.body()));
        self.broadcast_channel(room.channel, &notification(PVP_ROOM_STATE, room.info.state.body()));
    }

    /// 死亡和超时共享此入口。全员的经验、等级和战绩成功提交后才更新在线身份并通知房间。
    pub(super) fn finish_pvp(
        &mut self,
        room: &mut Room,
        winner_team: u8,
        rules: &Rules,
        db: &mut Connection,
        category: u8,
        town: &mut TownPresence,
    ) -> Result<()> {
        let Phase::Fighting(fight) = &room.phase else {
            return Ok(());
        };
        let mut teams: [Vec<u8>; 8] = Default::default();
        // CheckWinner 第二次遍历保留胜队最小席号，已阵亡但仍在房内的队员同样有资格。
        let mut winner = OPEN;
        for seat in room.fighters() {
            let team = room.side(seat);
            teams[usize::from(team)].push(self.online[&seat.actor].record.grade);
            if team == winner_team {
                winner = winner.min(seat.seat);
            }
        }
        ensure!(winner_team == OPEN || winner != OPEN, "unknown PVP winner");
        let scores = scores(&teams, winner_team, category);
        let mut result = PvpResult {
            winner,
            medal: 0,
            rank: 0,
            experience_delta: 0,
            players: vec![],
            top_actor: 0,
            all_killer: EMPTY,
            experience: 0,
            flag: winner == OPEN,
        };
        let mut deltas = [0; 8];
        let mut updates = Vec::new();
        let tx = db.transaction()?;
        for seat in room.fighters() {
            let id = seat.actor;
            let i = usize::from(seat.seat);
            let m = &self.online[&id];
            let team = room.side(seat);
            let won = team == winner_team;
            let mut score = scores[usize::from(team)];
            // 组队胜者超过初段且对方全员未入段时，本人不加经验。
            if room.teams() && won && m.record.grade > 10 {
                let opposite = if team == 1 { 2 } else { 1 };
                if teams[opposite].iter().all(|&grade| grade <= 9) {
                    score = 0.0;
                }
            }
            let mut record = progress(m.record, score, rules)?;
            if winner != OPEN {
                let counter = if won {
                    &mut record.wins
                } else {
                    &mut record.losses
                };
                *counter = counter.saturating_add(1);
            }
            deltas[i] = record.experience as i32 - m.record.experience as i32;
            result.players.push(Score {
                actor: id,
                grade: record.grade,
                experience: record.experience,
                lower: record.lower,
                upper: record.upper,
                kills: fight.kills[i],
                deaths: fight.deaths[i],
                ..Default::default()
            });
            let identity = if record.grade != m.record.grade {
                let mut profile = dnf_protocol::player::PublicProfile::default();
                let (mut user, stamina) =
                    CurrentCharacterInfo::read_users(&m.identity.body, |actor, p| {
                        if actor == id { profile = p; }
                    })?
                    .remove(&id)
                    .context("missing PVP identity")?;
                user.pvp_grade = record.grade;
                Some(notification(
                    USERINFO,
                    CurrentCharacterInfo::body_with_profile(
                        id,
                        &user,
                        &user.appearance,
                        stamina,
                        crate::SERVER_GROUP,
                        profile,
                    )?,
                ))
            } else {
                None
            };
            ensure!(tx.execute(
                "UPDATE characters SET pvp_exp=?1,pvp_grade=?2 WHERE character_id=?3 AND account_id=?4
                 AND pvp_exp=?5 AND pvp_grade=?6",
                params![record.experience,record.grade,m.row.id,m.account,m.record.experience,m.record.grade],
            )? == 1, "stale PVP progress");
            tx.execute(
                "INSERT INTO pvp_record(character_id,wins,losses) VALUES(?1,?2,?3)
                ON DUPLICATE KEY UPDATE wins=VALUES(wins),losses=VALUES(losses)",
                params![m.row.id, record.wins, record.losses],
            )?;
            updates.push((id, record, identity));
        }
        tx.commit()?;
        // Settle 在战绩提交后保留 30 秒结果期，通知 47 与回房共用本次胜席。
        let deadline = Instant::now() + Duration::from_millis(30_000);
        room.phase = Phase::Result { winner, ended: [false; 8], deadline };
        let mut changed = Vec::new();
        for (id, record, identity) in updates {
            let m = self.online.get_mut(&id).unwrap();
            m.record = record;
            if let Some(frame) = identity {
                m.row.character.pvp_grade = record.grade;
                m.identity = frame;
                m.growth_pending = true;
                town.update_identity(id, &m.identity);
                changed.push(id);
            }
        }
        // 未收集 61 时各席计分相同，稳定排序保留座位顺序。观察者只读本人进度。
        result.top_actor = result.players.first().map_or(0, |p| p.actor);
        for seat in &room.info.seats.changes {
            let i = usize::from(seat.seat);
            if seat.actor == EMPTY {
                continue;
            }
            let m = &self.online[&seat.actor];
            m.out.schedule_pvp(deadline);
            result.rank = m.record.grade;
            result.medal = m.data.progress.as_ref().map_or(0, |p| p.win_points);
            result.experience_delta = deltas[i];
            self.whisper(seat.actor, &self.pvp_record(seat.actor));
            self.whisper(seat.actor, &notification(RESULT, result.body()));
        }
        for id in changed {
            self.broadcast_channel(room.channel, &self.online[&id].identity);
        }
        Ok(())
    }
}
