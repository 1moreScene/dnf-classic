//! CNWarRoom 八席名册和原 87/88/89。按频道隔离，决斗房与地下城队伍均不能占用战场席位。
use super::{
    Delivery, InviteRoom, Member, PARTY_IPINFO, PartyRegistry, PeerAddress, Pending, notification,
};
use crate::Store;
use anyhow::{Context, Result, ensure};
use dnf_protocol::{
    Frame, USERINFO, party,
    warroom::{self as war, Command, Notification, Seat, Spawn, WarRoomInfo, WarRoomResult},
};
use dnf_pvf::town::dungeon::{DungeonScript, WarArea, WarRoomEqualize, WarRoomLevel, WarRoomRules};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

mod battle;
mod spawn;
use battle::Battle;
use spawn::Difficulty;
#[cfg(test)]
mod tests;

type Key = (u8, u16);
const EMPTY: Seat = Seat {
    state: war::OPEN,
    actor: u16::MAX,
};

/// B29DCC 的活动状态。关闭的房间不列入目录，只有进行中的阶段保存期限。
enum Phase {
    Wait,
    Ready(Instant),
    ReadyLock(Instant),
    BattleSpawn(Box<Battle>),
    BattlePause(Box<Battle>),
    Result(Instant),
}

pub(super) struct Room {
    info: WarRoomInfo,
    difficulty: Difficulty,
    phase: Phase,
    next_uid: u16,
    next_drop: u16,
}

impl Room {
    /// 同一档单独分配八席，超出 MAP 容量的尾部按 57AAF0 置 FE。
    fn new(number: u16, index: u8, difficulty: Difficulty) -> Self {
        let mut seats = [EMPTY; 8];
        for seat in &mut seats[difficulty.maximum..] {
            seat.state = war::CLOSED;
        }
        Self {
            info: WarRoomInfo {
                room: number,
                dungeon_kind: 0,
                level_separation: index,
                list_index: 1,
                state: war::WAIT,
                map: difficulty.rules.map,
                seats,
            },
            difficulty,
            phase: Phase::Wait,
            next_uid: spawn::FIRST_UID,
            next_drop: 0,
        }
    }

    /// 57AAB0 按 actor 计人，保留中间的空座，网络槽位不能压紧。
    pub(super) fn actors(&self) -> impl Iterator<Item = u16> + '_ {
        self.info.members().into_iter().flatten()
    }

    /// 当前连接只能操作本人占用的位置。
    fn seat(&self, actor: u16) -> Option<usize> {
        self.info.seat(actor).map(usize::from)
    }

    /// 9B56B7 仅等待和准备阶段接受新角色，角色等级、金币及疲劳在锁房时还会重查。
    fn admits(&self, m: &Member) -> bool {
        matches!(self.phase, Phase::Wait | Phase::Ready(_))
            && self.info.seats.contains(&EMPTY)
            && self.eligible(m)
    }

    /// 9B500E…502C 和 B292FC 查等级档和费用，使用当前角色的实际进度快照。
    fn eligible(&self, m: &Member) -> bool {
        self.difficulty.level.accepts(m.row.character.level)
            && self.difficulty.script.meets_level(m.row.character.level)
            && m.data
                .inventory
                .currency(0)
                .is_some_and(|n| n >= self.difficulty.fee)
            && m.data
                .fatigue
                .as_ref()
                .is_some_and(|f| f.maximum.saturating_sub(f.used) >= self.difficulty.rules.fatigue)
    }

    /// 开放玩家选队，默认补到人数较少的一队。组别零的自由席不加入任何一队。
    fn join(&mut self, actor: u16) -> Option<usize> {
        let count = |team| self.info.seats.iter().filter(|s| s.state == team).count();
        let state = if count(1) <= count(2) { 1 } else { 2 };
        let i = self.info.seats.iter().position(|s| *s == EMPTY)?;
        self.info.seats[i] = Seat { state, actor };
        Some(i)
    }

    /// 等待无超时，准备和锁房共用一个截止时间，战斗中另查全灭倒计时。
    fn deadline(&self) -> Option<Instant> {
        match &self.phase {
            Phase::Wait => None,
            Phase::Ready(t) | Phase::ReadyLock(t) | Phase::Result(t) => Some(*t),
            Phase::BattleSpawn(battle) | Phase::BattlePause(battle) => Some(battle.deadline()),
        }
    }

    /// 房态只从生命周期生成，通知 88 与后登录的 87 总是一致。
    fn change(&mut self, phase: Phase) {
        self.info.state = match phase {
            Phase::Wait => war::WAIT,
            Phase::Ready(_) => war::READY,
            Phase::ReadyLock(_) => war::READY_LOCK,
            Phase::BattleSpawn(_) => war::BATTLE_SPAWN,
            Phase::BattlePause(_) => war::BATTLE_PAUSE,
            Phase::Result(_) => war::RESULT,
        };
        self.phase = phase;
    }
}

impl PartyRegistry {
    /// 普通频道第一次收到选角确认时，用原表的档数建立本频道的房间。
    pub(crate) fn war_list(
        &mut self,
        channel: u8,
        pvf: &dnf_pvf::Archive,
        maps: &dnf_game::dungeon::MapCatalog,
    ) -> Result<Frame> {
        if !self.war_rooms.keys().any(|k| k.0 == channel) {
            let area = WarArea::load(pvf)?;
            // 9B63E8 以三位 NumberSet 显示房号；B2987D 另按档号查地下城。
            let mut numbers = Self::room_numbers();
            let mut entries = Vec::new();
            for (i, level) in WarRoomEqualize::load(pvf)?.levels.into_iter().enumerate() {
                let index = i.try_into()?;
                let d = Difficulty::load(pvf, maps, &area, index, level)?;
                let number = numbers.next().context("战场房号用尽")?;
                entries.push(((channel, number), Room::new(number, index, d)));
            }
            self.war_rooms.extend(entries);
        }
        Notification::Rooms(
            self.war_rooms
                .iter()
                .filter(|(k, _)| k.0 == channel)
                .map(|(_, room)| room.info.clone())
                .collect(),
        )
        .frame()
    }

    /// 会话所属频道与座位共同决定房间，命令 94 和 95 都不能自选房号。
    pub(crate) fn war_room(&self, actor: u16) -> Option<Key> {
        let channel = self.online.get(&actor)?.channel;
        self.war_rooms.iter().find_map(|(&key, room)| {
            (key.0 == channel && room.seat(actor).is_some()).then_some(key)
        })
    }

    /// 频道释放锁期间同房进入者与结算者都须等待相关角色的其他事务。
    pub(crate) fn war_busy(&self, actor: u16, busy: &std::collections::BTreeSet<u16>) -> bool {
        self.war_room(actor)
            .is_some_and(|key| self.war_rooms[&key].actors().any(|a| busy.contains(&a)))
    }

    /// 按当前席位广播，不把战斗对象、地址或结算明细发给大厅。
    pub(super) fn war_send(&self, key: Key, frame: &Frame) {
        Delivery::send(
            self.war_rooms[&key].actors().map(|a| &self.online[&a]),
            frame,
        );
    }

    /// 与决斗场使用同一份 SET_IP 租约，保持实际座位顺序。
    pub(super) fn war_addresses(&self, key: Key) -> Result<()> {
        let peers: Vec<_> = self.war_rooms[&key]
            .actors()
            .filter_map(|actor| {
                let m = &self.online[&actor];
                let mut address = m.address.clone()?;
                address.stamina = m.stamina;
                Some(address)
            })
            .collect();
        self.war_send(key, &notification(PARTY_IPINFO, PeerAddress::body(&peers)?));
        Ok(())
    }

    /// 同房换装和入座共享 USERINFO0、1，不发送私人背包和账号进度。
    pub(super) fn war_details(&self, key: Key, actor: u16) -> Result<()> {
        let recipients = self.war_rooms[&key].actors().filter(|&id| id != actor);
        self.war_identity(actor, recipients)
    }

    /// 后进入的席位只补收场上已有成员的资料，其他人只收新人的资料。
    fn war_identity(&self, actor: u16, recipients: impl IntoIterator<Item = u16>) -> Result<()> {
        let member = &self.online[&actor];
        let details = member.data.local_details().context("战场缺少角色详情")?;
        let frame = notification(USERINFO, details.body()?);
        for peer in recipients {
            self.whisper(peer, &member.identity);
            self.whisper(peer, &frame);
        }
        Ok(())
    }

    /// 每席独立登记同一期限，离场和重开后的旧定时器必须再核对房间。
    fn schedule_war(&self, key: Key) {
        let room = &self.war_rooms[&key];
        if let Some(at) = room.deadline() {
            for actor in room.actors() {
                self.online[&actor].out.schedule_war(at);
            }
        }
    }

    /// 频道只发布房号和状态。战斗名单和怪物表随后只发给房内成员。
    fn war_phase(&mut self, key: Key, phase: Phase) -> Result<()> {
        let room = self.war_rooms.get_mut(&key).context("战场未登记")?;
        room.change(phase);
        let state = room.info.state;
        self.broadcast_channel(key.0, &Notification::States(vec![(key.1, state)]).frame()?);
        self.schedule_war(key);
        Ok(())
    }

    /// 准备期允许补人但不因补人延长。锁定前掉到最低人数以下即回待机。
    fn war_count(&mut self, key: Key, now: Instant) -> Result<()> {
        let room = &self.war_rooms[&key];
        let count = room.actors().count();
        if count == 0
            || count < room.difficulty.minimum
                && matches!(room.phase, Phase::Ready(_) | Phase::ReadyLock(_))
        {
            if !matches!(room.phase, Phase::Wait) {
                self.war_phase(key, Phase::Wait)?;
            }
        } else if count >= room.difficulty.minimum && matches!(room.phase, Phase::Wait) {
            // A7EDD0 显示 0x7530 毫秒的准备期，后加入者不重置。
            let delay = Duration::from_secs(30);
            self.war_phase(key, Phase::Ready(now + delay))?;
        } else {
            self.schedule_war(key);
        }
        Ok(())
    }

    /// 普通加入、快速加入和邀请共用准入及入座。已有队伍和决斗者不能跨场进入。
    fn enter_war(&mut self, actor: u16, key: Key, now: Instant) -> Result<u8> {
        if !self.available(actor) {
            return Ok(19);
        }
        let m = &self.online[&actor];
        if m.party.is_some()
            || m.pvp_channel
            || m.channel != key.0
            || !self.war_rooms.get(&key).is_some_and(|r| r.admits(m))
        {
            return Ok(19);
        }
        self.forget(actor);
        let room = self.war_rooms.get_mut(&key).unwrap();
        let i = room.join(actor).context("战场满员")?;
        let seat = room.info.seats[i];
        for id in room.actors().filter(|&id| id != actor).collect::<Vec<_>>() {
            self.war_identity(id, [actor])?;
        }
        self.war_details(key, actor)?;
        self.war_addresses(key)?;
        self.broadcast_channel(
            key.0,
            &Notification::Seats(key.1, vec![(i as u8, seat)]).frame()?,
        );
        self.war_count(key, now)?;
        Ok(0)
    }

    /// A2DC0C 的请求类型 3 只在原请求者仍在同一等待房时生效，类型 0 和 2 无法跨用。
    pub(super) fn war_peer(&mut self, source: u16, target: u16, accept: bool) -> Result<u8> {
        let Some(key) = self.war_room(source) else {
            return Ok(3);
        };
        let room = &self.war_rooms[&key];
        if !self.available(target)
            || self.online[&target].channel != key.0
            || self.online[&target].party.is_some()
            || !room.admits(&self.online[&target])
        {
            return Ok(19);
        }
        let pair = (source, target);
        let now = Instant::now();
        if accept {
            if self.invitations.get(&pair).and_then(|p| p.room)
                != Some(InviteRoom::War(key.0, key.1))
            {
                return Ok(19);
            }
            let code = self.enter_war(target, key, now)?;
            if code == 0 {
                let mut body = target.to_le_bytes().to_vec();
                body.push(3);
                body.extend(u32::from(source).to_le_bytes());
                self.whisper(source, &notification(party::ACCEPTED, body));
            }
            return Ok(code);
        }
        if self.invitations.contains_key(&pair) {
            return Ok(18);
        }
        let request = party::Invitation {
            source,
            pvp: false,
            war: true,
            coins: 0,
            fatigue: 0,
            stamina: 0,
        };
        self.whisper(target, &self.online[&source].identity);
        self.whisper(target, &notification(party::REQUEST, request.body()));
        self.invitations.insert(
            pair,
            Pending {
                room: Some(InviteRoom::War(key.0, key.1)),
                expires: now + party::INVITATION_DURATION,
                source: None,
                recipient: None,
            },
        );
        Ok(0)
    }

    /// 离场、退选角与断线都用 FF 恢复空位。战斗中的空位不允许补入新角色。
    pub(super) fn exit_war(&mut self, actor: u16, now: Instant) -> Result<()> {
        let Some(key) = self.war_room(actor) else {
            return Ok(());
        };
        self.forget(actor);
        let room = self.war_rooms.get_mut(&key).unwrap();
        let i = room.seat(actor).unwrap();
        room.info.seats[i] = EMPTY;
        if let Phase::BattleSpawn(battle) | Phase::BattlePause(battle) = &mut room.phase {
            battle.check_survivors(&room.info, &room.difficulty.script, now);
        }
        self.broadcast_channel(
            key.0,
            &Notification::Seats(key.1, vec![(i as u8, EMPTY)]).frame()?,
        );
        self.war_addresses(key)?;
        self.war_count(key, now)
    }

    /// 结果期满或锁房后余额不足时一次清空本局名册，回到初始待机状态。
    fn clear_war(&mut self, key: Key) -> Result<()> {
        let room = self.war_rooms.get_mut(&key).unwrap();
        let mut changed = Vec::new();
        let mut actors = Vec::new();
        for (i, seat) in room.info.seats.iter_mut().enumerate() {
            if seat.actor == u16::MAX {
                continue;
            }
            actors.push(seat.actor);
            *seat = EMPTY;
            changed.push((i as u8, EMPTY));
        }
        for actor in actors {
            self.forget(actor);
        }
        self.broadcast_channel(key.0, &Notification::Seats(key.1, changed).frame()?);
        self.war_phase(key, Phase::Wait)
    }
}

impl Store {
    /// 邀请入场和命令入场共用营业、交易与频道限制，退席不受影响。
    pub(crate) fn can_enter_war(&self, actor: u16) -> bool {
        self.parties
            .online
            .get(&actor)
            .is_some_and(|m| !self.channels.pvp(m.channel)
                && !self.world.fighters.lock().unwrap().contains_key(&m.row.id))
            && !self.disjoint_shops.contains_key(&actor)
            && !self.private_stores.contains(actor)
            && !self.exchanges.active(actor)
    }

    /// 命令 93、94、95 和快速加入 101 的连接身份校验。开战及结算只允许频道时钟推进。
    pub(crate) fn war_command(&mut self, actor: u16, cmd: Command, now: Instant) -> Result<u8> {
        let Some(m) = self.parties.online.get(&actor) else {
            return Ok(19);
        };
        let channel = m.channel;
        if matches!(cmd, Command::Enter(_) | Command::Quick) && !self.can_enter_war(actor) {
            return Ok(19);
        }
        match cmd {
            Command::Enter(room) => self.parties.enter_war(actor, (channel, room), now),
            Command::Quick => {
                let key = self
                    .parties
                    .war_rooms
                    .iter()
                    .filter(|(k, r)| k.0 == channel && r.admits(m))
                    .max_by_key(|(_, r)| (r.actors().count(), std::cmp::Reverse(r.difficulty.fee)))
                    .map(|(k, _)| *k);
                let Some(key) = key else { return Ok(19) };
                self.parties.enter_war(actor, key, now)
            }
            Command::Seat(seat, state) => {
                let Some(key) = self.parties.war_room(actor) else {
                    return Ok(19);
                };
                let room = self.parties.war_rooms.get_mut(&key).unwrap();
                if room.seat(actor) != Some(seat.into()) {
                    return Ok(19);
                }
                if state == u8::MAX {
                    self.parties.exit_war(actor, now)?;
                } else {
                    if state > 2 || !matches!(room.phase, Phase::Wait | Phase::Ready(_)) {
                        return Ok(19);
                    }
                    let s = &mut room.info.seats[usize::from(seat)];
                    s.state = state;
                    let frame = Notification::Seats(key.1, vec![(seat, *s)]).frame()?;
                    self.parties.broadcast_channel(channel, &frame);
                }
                Ok(0)
            }
            Command::Die(attacker) => self.war_death(actor, attacker, now),
        }
    }
}
