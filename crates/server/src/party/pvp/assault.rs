//! 街头突袭的发起、加载和死亡走原命令。复用频道现有八席同步，不进入决斗段位结算。
use super::*;
use crate::{Store, avatar::now, db::params, party::power_war::rule};
use anyhow::ensure;
use dnf_protocol::{Reader, guild::power as war};

mod hp;

impl PartyRegistry {
    /// 只撤销这一间突袭。断线、战斗超时、势力战结束均恢复原来的街道，不影响普通决斗。
    pub(super) fn close_assault(&mut self, id: u16) -> Result<()> {
        if let Some(room) = self.rooms.remove(&id) {
            // 加载中断没有实际战斗。已开打的幸存席即使对手掉线、被判罚或对局超时也可补报。
            for actor in room.actors() {
                let survived = matches!(&room.phase, Phase::Fighting(fight)
                    if room.fighters().any(|s| s.actor == actor && !fight.dead[usize::from(s.seat)]));
                self.assault_returns.insert(actor, survived);
            }
            self.room_send(&room, &notification(war::END_ASSAULT, vec![]));
            let empty = PvpRoomInfo::list_body(std::iter::empty())?;
            self.room_send(&room, &notification(PVP_ROOMS, empty));
        }
        Ok(())
    }

    /// 时间到、被中断和场次关闭都不会被计作击杀。
    pub(crate) fn expire_assaults(&mut self, channel: u8, at: i64, stop: bool) -> Result<()> {
        let expired: Vec<_> = self
            .rooms
            .iter()
            .filter_map(|(&id, r)| {
                (r.channel == channel && r.assault_deadline.is_some_and(|t| stop || at >= t))
                    .then_some(id)
            })
            .collect();
        for id in expired {
            self.close_assault(id)?;
        }
        Ok(())
    }
}

impl Store {
    /// B019B0 的同街目标请求。由现存队伍决定实际席位，不能跨区指定旁观角色。
    pub(crate) fn request_assault(&mut self, actor: u16, target: u16) -> Result<u8> {
        let Some(a) = self.parties.online.get(&actor) else {
            return Ok(19);
        };
        let Some(b) = self.parties.online.get(&target) else {
            return Ok(19);
        };
        let (channel, area) = (a.channel, a.area.area);
        let at = now()?;
        if actor == target
            || a.area.town != 7
            || b.area.town != 7
            || b.area.area != area
            || b.channel != channel
            || !self
                .parties
                .power_rounds
                .get(&channel)
                .is_some_and(|r| r.in_progress(at))
            || dnf_pvf::town::Town::load(&self.archive, 7)?
                .area(area)?
                .kind
                != "[normal]"
        {
            return Ok(19);
        }
        let distance = a
            .area
            .position
            .into_iter()
            .zip(b.area.position)
            .map(|(x, y)| i64::from(x.abs_diff(y)).pow(2))
            .sum::<i64>();
        if distance > i64::from(rule(self, "[easy assault range]")?).pow(2) {
            return Ok(19);
        }
        if !self.parties.available(actor) || !self.parties.available(target) {
            return Ok(19);
        }
        let Some(id) =
            PartyRegistry::room_numbers().find(|id| !self.parties.rooms.contains_key(id))
        else {
            return Ok(4);
        };
        let fighters = self.world.fighters.lock().unwrap();
        let mut room = Room::new(channel, id, 0, a.name.clone(), 0, String::new(), false);
        let mut seats = Vec::new();
        let mut sides = [0; 2];
        for (team, leader) in [actor, target].into_iter().enumerate() {
            let roster = self
                .parties
                .find(leader)
                .map_or_else(|| vec![leader], |p| p.actors().collect());
            for user in roster {
                let Some(m) = self.parties.online.get(&user) else {
                    return Ok(19);
                };
                let Some(f) = fighters.get(&m.row.id) else {
                    return Ok(19);
                };
                if f.channel != channel
                    || m.channel != channel
                    || m.area.town != 7
                    || m.area.area != area
                    || !self.parties.available(user)
                    || f.protected_until > at
                    || self.parties.run(user).is_some()
                    || self.parties.pvp_room(user).is_some()
                    || self.parties.war_room(user).is_some()
                    || (sides[team] != 0 && sides[team] != f.side)
                    || !room.join(user)
                {
                    return Ok(19);
                }
                sides[team] = f.side;
                let index = room.info.seat(user).context("突袭席位缺失")?;
                room.info.seats.changes[index].team = f.side;
                seats.push((index as u8, f.side, user));
            }
        }
        drop(fighters);
        if sides[0] == sides[1] {
            return Ok(19);
        }
        let notice = war::Assault {
            room: id.into(),
            town: 7,
            area,
            source: actor,
            target,
            seats,
            observers: vec![],
        };
        let body = notice.body()?;
        // 项目复用场次战斗限时回收未完成的加载，不依赖玩家主动上报超时。
        room.assault_deadline =
            Some(at + i64::from(self.pvp.duration(room.info.state.mode).div_ceil(1000)));
        for user in room.actors() {
            self.end_player_commerce(user)?;
            self.parties.forget(user);
            self.parties.assault_returns.remove(&user);
        }
        self.parties
            .room_send(&room, &notification(war::MOVE_ASSAULT_PLACE, body));
        self.parties.rooms.insert(id, room);
        Ok(0)
    }

    /// 等双方均确认 155 后开放同步。141、142 只发本场参与者，私有八席供既有战斗引擎使用。
    fn load_assault(&mut self, actor: u16, id: u16, mut room: Room) -> Result<bool> {
        if !matches!(room.phase, Phase::Waiting) {
            return Ok(false);
        }
        let index = room.info.seat(actor).context("突袭参与者不存在")?;
        if room.ready[index] {
            return Ok(false);
        }
        room.ready[index] = true;
        self.parties.room_send(
            &room,
            &notification(war::COMPLETE_LOAD_NOTICE, actor.to_le_bytes().to_vec()),
        );
        if room.fighters().all(|p| room.ready[usize::from(p.seat)]) {
            let map =
                u8::try_from(1 + rand::random::<u32>() as usize % (self.pvp.order.len() - 1))?;
            room.info.state.state = 2;
            room.phase = Phase::Fighting(Fight::new(&room).context("突袭出战失败")?);
            room.assault_deadline =
                Some(now()? + i64::from(self.pvp.duration(room.info.state.mode).div_ceil(1000)));
            let body = PvpRoomInfo::list_body(std::iter::once(&room.info))?;
            self.parties
                .room_send(&room, &notification(PVP_ROOMS, body));
            for user in room.actors() {
                self.parties
                    .room_send(&room, &self.parties.online[&user].identity);
                // 43597A 的势力战路径跳过首次 159。4DE6D9 读取 +214 前为每个席位同步。
                if let Some(hp) = self.parties.assault_hp_notice(user)? {
                    self.parties.room_send(&room, &hp);
                }
            }
            self.parties.pvp_addresses(&room)?;
            self.parties
                .room_send(&room, &notification(war::START_ASSAULT, vec![]));
            self.parties.start_pvp(&room, map)?;
        }
        self.parties.rooms.insert(id, room);
        Ok(true)
    }

    /// 4DEAAF 的 157 只有击杀者席号。阵亡者取认证会话，由本场存活席和队伍确定是否能计分。
    pub(crate) fn assault_command(&mut self, actor: u16, frame: &Frame) -> Result<bool> {
        let mut input = Reader::new(&frame.body);
        if frame.opcode == war::LOAD_COMPLETE_AFTER_ASSAULT {
            if input.padding().is_err() || self.parties.assault_returns.remove(&actor).is_none() {
                return Ok(false);
            }
            if self.parties.pvp_room(actor).is_none() {
                self.town.refresh_assault_area(&self.parties, actor)?;
            }
            return Ok(true);
        }
        let Some(id) = self.parties.pvp_room(actor) else {
            return Ok(false);
        };
        let mut room = self.parties.rooms[&id].clone();
        let at = now()?;
        if !room.assault_deadline.is_some_and(|t| t > at)
            || !self
                .parties
                .power_rounds
                .get(&room.channel)
                .is_some_and(|r| r.in_progress(at))
        {
            return Ok(false);
        }
        if frame.opcode == war::COMPLETE_LOAD_ASSAULT {
            return if input.padding().is_ok() {
                self.load_assault(actor, id, room)
            } else {
                Ok(false)
            };
        }
        let Ok(killer) = input.u8() else {
            return Ok(false);
        };
        if input.padding().is_err() {
            return Ok(false);
        }
        let Phase::Fighting(ref mut fight) = room.phase else {
            return Ok(false);
        };
        let dead = room.info.seat(actor).context("缺少阵亡者席位")?;
        if fight.dead[dead] {
            return Ok(false);
        }
        let attacker = if killer == OPEN {
            None
        } else {
            let Some(seat) = room.info.seats.changes.get(usize::from(killer)) else {
                return Ok(false);
            };
            if seat.actor == EMPTY
                || fight.dead[usize::from(killer)]
                || !room.info.enemies(actor, seat.actor)
            {
                return Ok(false);
            }
            Some(seat.actor)
        };
        let victim = self.parties.online[&actor].row.id;
        let c = room.channel;
        let revive_at = at + i64::from(rule(self, "[ghost revival base time]")?);
        let tx = self.database.unchecked_transaction()?;
        // 与击杀同一事务。过期旧行可能还在等待秒钟线程，不能影响下一次阵亡。
        tx.execute(
            "DELETE FROM power_war_ghosts WHERE character_id=?1 AND revive_at<=?2",
            params![victim, at],
        )?;
        tx.execute(
            "INSERT INTO power_war_ghosts(character_id,channel,revive_at) VALUES(?1,?2,?3)",
            params![victim, c, revive_at],
        )?;
        tx.execute(
            "DELETE FROM power_war_hp WHERE channel=?1 AND character_id=?2",
            params![c, victim],
        )?;
        tx.execute(
            "UPDATE power_war_members SET streak=0 WHERE channel=?1 AND character_id=?2",
            params![c, victim],
        )?;
        let mut run = None;
        if let Some(k) = attacker {
            let m = &self.parties.online[&k];
            ensure!(tx.execute("UPDATE power_war_members SET kills=kills+1,streak=streak+1 WHERE channel=?1 AND character_id=?2",params![c,m.row.id])?==1,"未登记势力战参与者");
            let (streak, side): (u32, u8) = tx.query_row(
                "SELECT streak,side FROM power_war_members WHERE channel=?1 AND character_id=?2",
                params![c, m.row.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            let limit = rule(self, "[straight victories]")?;
            if limit > 0 && streak.is_multiple_of(limit) {
                let mut body = vec![1];
                dnf_protocol::put_string(&mut body, &dnf_protocol::name_bytes(&m.name)?);
                body.extend(streak.to_le_bytes());
                body.push(side);
                run = Some(notification(war::POWER_WAR_STRAIGHT_VICTORIES, body));
            }
        }
        tx.commit()?;
        // 死亡只认 157。幽灵期间不发送 148，145 会将本人的 +214 还原到 100。
        self.parties.online.get_mut(&actor).unwrap().assault_hp = Some(100);
        fight.dead[dead] = true;
        let fallen = fight.dead;
        self.parties.die_assault_player(actor, c, victim, revive_at);
        self.parties
            .room_send(&room, &notification(DEAD, vec![dead as u8, killer]));
        if let Some(k) = attacker {
            self.parties.whisper(
                k,
                &notification(war::POWER_WAR_POINT_AFTER_ASSAULT, vec![1]),
            );
        }
        if let Some(f) = run {
            self.parties.broadcast_channel(c, &f);
        }
        if let Some(winner) = room.survivor(&fallen) {
            self.parties
                .record_assault(c, winner, room.fighters().map(|s| (s.actor, s.team)));
            let until = at
                + i64::from(rule(
                    self,
                    "[time assault super power state after powerwar]",
                )?);
            let mut fighters = self.world.fighters.lock().unwrap();
            for user in room.actors() {
                if let Some(f) = fighters.get_mut(&self.parties.online[&user].row.id) {
                    f.protected_until = until;
                }
            }
            drop(fighters);
            // 先写回本次 157 更新后的死亡表，再按实际存活席结束突袭。
            self.parties.rooms.insert(id, room);
            self.parties.close_assault(id)?;
        } else {
            self.parties.rooms.insert(id, room);
        }
        self.publish_power_scores(c)?;
        Ok(true)
    }
}
