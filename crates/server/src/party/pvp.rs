//! 决斗场沿用频道角色租约、连接对应的身份及可靠发送队列。
use super::{InviteRoom, Pending, PARTY_IPINFO, PartyRegistry, PeerAddress, notification};
use anyhow::{Context, Result};
use dnf_protocol::{Frame, USERINFO, party, pvp::*};
use dnf_pvf::pvp::Rules;
use crate::db::Connection;
mod settlement;
mod assault;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};
#[cfg(test)]
mod practice_test;

#[derive(Clone)]
enum Phase {
    Waiting,
    Fighting(Fight),
    Result {
        winner: u8,
        ended: [bool; 8],
        deadline: Instant,
    },
}
#[derive(Clone)]
struct Fight {
    since: Instant,
    dead: [bool; 8],
    kills: [u32; 8],
    deaths: [u32; 8],
    lives: [u8; 8],
    revival: [Option<Instant>; 8],
    turn: [u8; 2],
    volunteers: Vec<u8>,
    cancelled: [Option<Instant>; 8],
}
impl Fight {
    /// 生存战按登记席位数分配次数。擂台每队只开放一名在场角色。
    fn new(room: &Room) -> Option<Self> {
        let mode = room.info.state.mode;
        let lives = if matches!(mode, 3 | 4) {
            survival_lives(mode, room.actors().count())?
        } else {
            0
        };
        let mut value = Self {
            since: Instant::now(),
            dead: [false; 8],
            kills: [0; 8],
            deaths: [0; 8],
            lives: [lives; 8],
            revival: [None; 8],
            turn: [OPEN; 2],
            volunteers: vec![],
            cancelled: [None; 8],
        };
        if mode == 2 {
            value.rotate(room);
        }
        Some(value)
    }
    /// B1ACC0 按队设置出战者，胜方保留。败方优先选择已申请出战的存活角色。
    fn rotate(&mut self, room: &Room) {
        for side in 0..2 {
            let eligible = |seat: u8| {
                room.info.seats.changes.get(seat as usize).is_some_and(|s| {
                    s.team == side as u8 + 1 && s.actor != EMPTY && !self.dead[seat as usize]
                })
            };
            if !eligible(self.turn[side]) {
                self.turn[side] = self
                    .volunteers
                    .iter()
                    .copied()
                    .chain(0..8)
                    .find(|&s| eligible(s))
                    .unwrap_or(OPEN);
            }
        }
        // 客户端在 124 → B1CF00 清空全部出战申请，下一轮的 125 从未报名状态开始翻转。
        self.volunteers.clear();
        self.since = Instant::now();
    }
    /// 124 每队有独立的可变段。没有候选比较数据时发送零项。
    fn turn_frame(&self) -> Result<Frame> {
        Ok(notification(
            TURN_PLAYER,
            PvpTurn {
                active: self.turn,
                candidates: Default::default(),
            }
            .body()?,
        ))
    }
    /// 已排定复活的角色还占用参战资格，等待期间拒绝重复死亡。
    fn eliminated(&self) -> [bool; 8] {
        std::array::from_fn(|i| self.dead[i] && self.revival[i].is_none())
    }
}
#[derive(Clone)]
pub(super) struct Room {
    channel: u8,
    info: PvpRoomInfo,
    password: String,
    ready: [bool; 8],
    phase: Phase,
    assault_deadline: Option<i64>,
}
impl Room {
    /// 固定八席，离开者的空位恢复为 FF。FE 的空位由房主关闭。
    fn new(channel: u8, id: u16, title: u8, name: String, map: u16, password: String, practice: bool) -> Self {
        let mode = if practice { PRACTICE } else { 1 };
        let seats = PvpSeats {
            room: id,
            mode,
            changes: (0..8)
                .map(|seat| PvpSeatInfo {
                    seat,
                    actor: EMPTY,
                    // 练习对手由本机 B1D5EE 创建，不占频道角色编号或可加入的座位。
                    team: if practice && seat != 0 { CLOSED } else { OPEN },
                })
                .collect(),
        };
        Self {
            channel,
            password: password.clone(),
            ready: [false; 8],
            phase: Phase::Waiting,
            assault_deadline: None,
            info: PvpRoomInfo {
                title,
                name: (title == 0).then_some(name),
                password: !password.is_empty(),
                seats,
                state: PvpRoomState {
                    room: id,
                    state: 1,
                    host: 0,
                    map,
                    mode,
                    extra: 0,
                },
            },
        }
    }
    /// 按座位号遍历，旁观者也接受房间通知。
    pub(super) fn actors(&self) -> impl Iterator<Item = u16> + '_ {
        self.info
            .seats
            .changes
            .iter()
            .map(|s| s.actor)
            .filter(|&id| id != EMPTY)
    }
    /// 类型 11 取发言人当前的红蓝席，观察席不属于任一队。
    pub(super) fn chat_team(&self, actor: u16) -> Option<u8> {
        self.info.chat_team(actor)
    }
    /// 未入座和观察席不参加准备、死亡和胜负判定。
    fn fighters(&self) -> impl Iterator<Item = &PvpSeatInfo> {
        self.info
            .seats
            .changes
            .iter()
            .filter(|s| s.actor != EMPTY && s.team <= 2)
    }
    /// 等待状态改变队伍或地图时撤销已有准备。
    fn reset(&mut self) {
        self.ready.fill(false);
        self.phase = Phase::Waiting;
        self.info.state.state = 1;
    }
    /// 个人战使用 0，组队使用 1、2，旁观席分别为 4 和 3。
    fn teams(&self) -> bool {
        matches!(self.info.state.mode, 1 | 2 | 4 | PRACTICE)
    }
    /// 公开房间的加入、快速加入和邀请只对同频道的普通等待房开放。
    fn joinable(&self, channel: u8) -> bool {
        self.channel == channel && !self.info.practice() && matches!(self.phase, Phase::Waiting)
    }
    /// CheckWinner 与 Settle 共用分组。个人生存战按席号，团队生存战按队号。
    fn side(&self, seat: &PvpSeatInfo) -> u8 {
        if self.teams() { seat.team } else { seat.seat }
    }
    /// 新成员补到人数较少的一方；只分配开放位置。
    fn join(&mut self, actor: u16) -> bool {
        let team = if self.teams() {
            let a = self.fighters().filter(|s| s.team == 1).count();
            if a * 2 <= self.fighters().count() {
                1
            } else {
                2
            }
        } else {
            0
        };
        let Some(s) = self
            .info
            .seats
            .changes
            .iter_mut()
            .find(|s| s.actor == EMPTY && s.team == OPEN)
        else {
            return false;
        };
        s.actor = actor;
        s.team = team;
        true
    }
    /// PvpRegistry.LeaveLocked 按席号交给第一位在房成员。已发出的结算仍等 60 或到期。
    fn leave(&mut self, index: usize) {
        let s = &mut self.info.seats.changes[index];
        let observer = s.team > 2;
        s.actor = EMPTY;
        s.team = OPEN;
        self.ready[index] = false;
        if index == usize::from(self.info.state.host) {
            let next = self.info.seats.changes.iter().find(|s| s.actor != EMPTY).map(|s| s.seat);
            if let Some(host) = next {
                self.info.state.host = host;
                self.ready[usize::from(host)] = false;
            }
        }
        if !observer && matches!(self.phase, Phase::Fighting(_)) {
            self.reset();
        }
    }
    /// 返回仍存活的唯一阵营，个人战按座位独立计算。
    fn survivor(&self, dead: &[bool; 8]) -> Option<u8> {
        let mut alive = self.fighters().filter(|s| !dead[usize::from(s.seat)]);
        let Some(first) = alive.next() else {
            return Some(OPEN);
        };
        let side = self.side(first);
        alive.all(|s| self.side(s) == side).then_some(side)
    }
}

impl PartyRegistry {
    /// 单角色在在线期间只能属于一个决斗房间。
    pub(crate) fn pvp_room(&self, actor: u16) -> Option<u16> {
        self.rooms
            .iter()
            .find_map(|(&id, r)| r.info.seat(actor).map(|_| id))
    }
    /// 同一决斗房内不能并发借走同一席位，尤其是公会命令期间收到死亡上报时。
    pub(crate) fn duel_busy(&self, actor: u16, busy: &std::collections::BTreeSet<u16>) -> bool {
        self.pvp_room(actor)
            .is_some_and(|id| self.rooms[&id].actors().any(|a| busy.contains(&a)))
    }
    /// 只返回本频道的公开目录。练习房另发本人独占的 41 快照。
    pub(crate) fn pvp_list(&self, channel: u8) -> Result<Frame> {
        let rows = self
            .rooms
            .values()
            .filter(|r| r.channel == channel && !r.info.practice() && r.assault_deadline.is_none())
            .map(|r| &r.info)
            .collect::<Vec<_>>();
        Ok(notification(
            PVP_ROOMS,
            PvpRoomInfo::list_body(rows.into_iter())?,
        ))
    }
    /// 41 会整体替换客户端房间表。其他房的变动不能清掉练习者自己的席位。
    fn publish_pvp_list(&self, channel: u8) -> Result<()> {
        let private: std::collections::BTreeSet<_> = self.rooms.values()
            .filter(|r| r.channel == channel && r.info.practice())
            .flat_map(Room::actors)
            .collect();
        let frame = self.pvp_list(channel)?;
        super::Delivery::send(
            self.by_channel.get(&channel).into_iter().flatten()
                .filter(|id| !private.contains(*id))
                .map(|id| &self.online[id]),
            &frame,
        );
        Ok(())
    }
    /// 窗口 59 需要同频道未入座角色。仅交换 USERINFO 0，街道位置、装备详情和地址仍按原范围下发。
    pub(crate) fn pvp_identities(&mut self, actor: u16, frames: &mut Vec<Frame>) -> Result<()> {
        self.online.get_mut(&actor).context("missing PVP actor")?.pvp_channel = true;
        let local = &self.online[&actor];
        for (&id, peer) in &self.online {
            if id != actor && peer.channel == local.channel {
                frames.push(peer.identity.clone());
                peer.out.queue(&local.identity);
            }
        }
        Ok(())
    }

    /// 请求和答复均按当前连接和席位复查，旧邀请不能随房主换房或跨越开战。
    pub(super) fn pvp_peer(&mut self, source: u16, target: u16, accept: bool) -> Result<u8> {
        let key = (source, target);
        let Some(id) = self.pvp_room(source) else { return Ok(3) };
        let room = &self.rooms[&id];
        if !self.available(target) || self.online[&target].channel != room.channel
            || self.online[&target].party.is_some()
        {
            return Ok(3);
        }
        let seat = room.info.seat(source).unwrap();
        if !room.joinable(self.online[&target].channel) {
            return Ok(19);
        }
        if accept {
            if self.invitations.get(&key).and_then(|p| p.room) != Some(InviteRoom::Pvp(id)) {
                return Ok(19);
            }
            let room = room.clone();
            self.invitations.remove(&key);
            if !self.enter_pvp_room(target, room)? {
                return Ok(4);
            }
            let mut body = target.to_le_bytes().to_vec();
            body.push(2);
            body.extend(u32::from(source).to_le_bytes());
            self.whisper(source, &notification(party::ACCEPTED, body));
            return Ok(0);
        }
        if room.info.state.host as usize != seat && room.ready[seat] {
            return Ok(19);
        }
        if !room.info.seats.changes.iter().any(|s| s.team == OPEN) {
            return Ok(4);
        }
        if self.invitations.contains_key(&key) {
            return Ok(18);
        }
        let request = party::Invitation { source, pvp: true, war: false, coins: 0, fatigue: 0, stamina: 0 };
        self.whisper(target, &self.online[&source].identity);
        self.whisper(target, &notification(party::REQUEST, request.body()));
        self.invitations.insert(key, Pending {
            room: Some(InviteRoom::Pvp(id)), expires: Instant::now() + party::INVITATION_DURATION,
            source: None, recipient: None,
        });
        Ok(0)
    }

    /// 创建、普通加入、快速加入与同意邀请共用分队和席位广播。
    fn enter_pvp_room(&mut self, actor: u16, mut room: Room) -> Result<bool> {
        if !room.join(actor) {
            return Ok(false);
        }
        let id = room.info.state.room;
        self.forget(actor);
        self.rooms.insert(id, room);
        self.publish_room(&self.rooms[&id])?;
        Ok(true)
    }
    /// 只对实际在房的玩家发送准备、战斗、结算和网络地址。
    pub(super) fn room_send(&self, room: &Room, frame: &Frame) {
        super::Delivery::send(room.actors().map(|id|&self.online[&id]),frame);
    }
    /// 入座和换装均按当前八席发送详情，包含观察席。公开外观有变化时先更新回酒馆使用的名册。
    pub(super) fn send_room_details(&self, room: &Room, actor: u16, send_identity: bool) -> Result<()> {
        let member = &self.online[&actor];
        let details = member.data.local_details().context("missing PVP details")?;
        let frame = notification(USERINFO, details.body()?);
        for peer in room.actors().filter(|&id| id != actor) {
            if send_identity {
                self.whisper(peer, &member.identity);
            }
            self.whisper(peer, &frame);
        }
        Ok(())
    }
    /// 发送完整公开名册和房间内对等地址，避免向大厅泄露地址。
    fn publish_room(&self, room: &Room) -> Result<()> {
        // 入频道时已双向发布名册，外观变更由 refresh 负责，不在每次房间变化时重复广播。
        if room.info.practice() {
            let body = PvpRoomInfo::list_body(std::iter::once(&room.info))?;
            self.room_send(room, &notification(PVP_ROOMS, body));
            return Ok(());
        }
        self.publish_pvp_list(room.channel)?;
        self.room_send(room, &notification(PVP_ROOM_STATE, room.info.state.body()));
        self.room_send(room, &notification(PVP_SEATS, room.info.seats.body()));
        // 酒馆和战场都需要其他参战角色的穿戴和移动属性。本机继续使用自己的最新详情。
        if matches!(room.phase, Phase::Waiting) {
            for id in room.actors() {
                self.send_room_details(room, id, false)?;
            }
        }
        self.pvp_addresses(room)?;
        for s in room.info.seats.changes.iter().filter(|s| s.actor != EMPTY) {
            self.room_send(
                room,
                &notification(READY, vec![s.seat, room.ready[s.seat as usize].into()]),
            );
        }
        Ok(())
    }
    /// 延迟到达的 SET_IP 与入房共用实际成员的地址表，不重发房间和准备快照。
    pub(super) fn pvp_addresses(&self, room: &Room) -> Result<()> {
        if room.info.practice() {
            return Ok(());
        }
        let mut peers = vec![];
        for id in room.actors() {
            let m = &self.online[&id];
            if let Some(mut addr) = m.address.clone() {
                addr.stamina = m.stamina;
                peers.push(addr);
            }
        }
        self.room_send(
            room,
            &notification(PARTY_IPINFO, PeerAddress::body(&peers)?),
        );
        Ok(())
    }
    /// 正常离房、退选角、被踢及异常断线走同一清理路径。
    pub(crate) fn exit_pvp(&mut self, actor: u16) -> Result<()> {
        if let Some(id)=self.pvp_room(actor) && self.rooms[&id].assault_deadline.is_some() {
            return self.close_assault(id);
        }
        let Some(id) = self.pvp_room(actor) else {
            return Ok(());
        };
        self.forget(actor);
        let room = self.rooms.get_mut(&id).unwrap();
        let seat = room.info.seat(actor).unwrap();
        room.leave(seat);
        let channel = room.channel;
        if room.actors().next().is_none() {
            let practice = room.info.practice();
            self.rooms.remove(&id);
            if practice {
                // 断线也走此清理入口，已离线时无须恢复客户端目录。
                if let Some(member) = self.online.get(&actor) {
                    member.out.queue(&self.pvp_list(channel)?);
                }
            } else {
                self.publish_pvp_list(channel)?;
            }
        } else {
            self.publish_room(&self.rooms[&id])?;
        }
        Ok(())
    }
    /// 首次入场读取本人的完整战绩。普通频道也要同步尚未升到下一级的经验。
    #[cfg(all(debug_assertions, not(feature = "packaged")))]
    pub(crate) fn load_record(
        &mut self,
        actor: u16,
        db: &Connection,
        rules: &Rules,
    ) -> Result<bool> {
        let m = self.online.get(&actor).context("unknown actor")?;
        let record = Self::read_record(&m.row, db, rules)?;
        self.install_record(actor, record)
    }

    /// 读取个人战绩时无须借用频道在线名册。
    pub(crate) fn read_record(
        row: &crate::Stored,
        db: &Connection,
        rules: &Rules,
    ) -> Result<PvpRecord> {
        let grade = row.character.pvp_grade;
        let (lower, upper) = rules.bounds(grade).context("invalid PVP grade")?;
        Ok(db.query_row(
            "SELECT coalesce(r.wins,0),coalesce(r.losses,0),c.pvp_exp FROM characters c
             LEFT JOIN pvp_record r USING(character_id) WHERE c.character_id=?1",
            [row.id],
            |r| {
                Ok(PvpRecord {
                    wins: r.get(0)?,
                    losses: r.get(1)?,
                    experience: r.get(2)?,
                    grade,
                    lower,
                    upper,
                    rank: 0,
                })
            },
        )?)
    }

    /// 同步到本频道刚登记的席位，保留普通频道的首次通知条件。
    pub(crate) fn install_record(&mut self, actor: u16, record: PvpRecord) -> Result<bool> {
        let m = self.online.get_mut(&actor).context("unknown actor")?;
        m.record = record;
        Ok(m.record.wins != 0
            || m.record.losses != 0
            || m.record.experience != 0
            || record.grade != 0)
    }
    /// 选角与每场比赛结束复用同一份 48 号通知。
    pub(crate) fn pvp_record(&self, actor: u16) -> Frame {
        notification(RECORD, self.online[&actor].record.body())
    }
    /// 房主发起后先同步所有角色的穿戴及属性，再通知客户端建立场景。
    fn start_pvp(&self, room: &Room, map: u8) -> Result<()> {
        for actor in room.actors() {
            let details = self.online[&actor]
                .data
                .local_details()
                .context("missing PVP details")?;
            self.room_send(room, &notification(USERINFO, details.body()?));
        }
        self.room_send(room, &notification(START, vec![map, room.info.state.mode]));
        if room.info.state.mode == 2
            && let Phase::Fighting(fight) = &room.phase
        {
            self.room_send(room, &fight.turn_frame()?);
        }
        Ok(())
    }
    /// 复活和结算回房处于互斥阶段。按本次到期时刻核对，旧连接回调不能结束下一场。
    pub(crate) fn tick_pvp(&mut self, actor: u16, at: Instant) {
        let Some(id) = self.pvp_room(actor) else {
            return;
        };
        let room = self.rooms.get_mut(&id).unwrap();
        if let Phase::Result { deadline, .. } = room.phase {
            if deadline == at {
                self.reset_battle(id);
            }
            return;
        }
        let index = room.info.seat(actor).unwrap();
        let Phase::Fighting(fight) = &mut room.phase else {
            return;
        };
        if fight.revival[index] != Some(at) {
            return;
        }
        fight.revival[index] = None;
        fight.dead[index] = false;
        self.room_send(
            &self.rooms[&id],
            &notification(REVIVE, vec![index as u8, rand::random()]),
        );
    }
    /// 命令 53 至 62 使用连接租约定位发件人，房间、战斗阶段、权限及参数全部通过才提交。
    pub(crate) fn pvp_command(
        &mut self,
        actor: u16,
        cmd: Command,
        rules: &Rules,
        db: &mut Connection,
        category: u8,
        town: &mut super::TownPresence,
    ) -> Result<Vec<u8>> {
        let fail = || Ok(vec![0, 19]);
        let Some(member) = self.online.get(&actor) else {
            return fail();
        };
        if member.party.is_some() || member.solo_observers.is_some() {
            return fail();
        }
        let channel = member.channel;
        let mut reply = vec![1];
        let Some(id) = self.pvp_room(actor) else {
            let room = match cmd {
                Command::Create {
                    title,
                    name,
                    map,
                    password,
                    practice,
                } => {
                    if usize::from(map) >= rules.order.len()
                        || (practice && (title != 0 || map != 0 || !password.is_empty() || rules.practice.is_empty()))
                    {
                        return fail();
                    }
                    let id = Self::room_numbers()
                        .find(|i| !self.rooms.contains_key(i))
                        .context("PVP rooms full")?;
                    Room::new(channel, id, title, name, map, password, practice)
                }
                Command::Join { room, password } => {
                    let Some(target) = self
                        .rooms
                        .get(&room)
                        .filter(|r| r.joinable(channel))
                    else {
                        return fail();
                    };
                    if target.password != password {
                        return Ok(vec![0, 6]);
                    }
                    reply.extend(target.ready.map(u8::from));
                    target.clone()
                }
                Command::Quick(0) => {
                    let Some(target) = self.rooms.values().find(|r| {
                        r.joinable(channel)
                            && !r.info.password
                            && r.info.seats.changes.iter().any(|s| s.team == OPEN)
                    }) else {
                        return Ok(vec![0, 17]);
                    };
                    target.clone()
                }
                _ => return fail(),
            };
            if !self.enter_pvp_room(actor, room)? {
                return Ok(vec![0, 4]);
            }
            return Ok(reply);
        };
        let mut room = self.rooms[&id].clone();
        let index = room.info.seat(actor).unwrap();
        // 练习在客户端切换阶段、选人和换图，不走普通比赛的准备、死亡或战绩结算。
        if room.info.practice() {
            return match cmd {
                Command::Seat(n, CLOSED) if usize::from(n) == index => {
                    self.exit_pvp(actor)?;
                    Ok(reply)
                }
                Command::HeartBeat => Ok(reply),
                _ => fail(),
            };
        }
        let host = index == room.info.state.host as usize;
        let waiting = matches!(room.phase, Phase::Waiting);
        let playing = room.info.seats.changes[index].team <= 2;
        let mut launch = None;
        let mut publish = true;
        match cmd {
            Command::Seat(n, state) if usize::from(n) == index || host => {
                let i = usize::from(n);
                let seat = room.info.seats.changes[i];
                if i == index && state == CLOSED {
                    self.exit_pvp(actor)?;
                    return Ok(reply);
                }
                if !waiting {
                    return fail();
                }
                if state == seat.team {
                    return Ok(reply);
                }
                if state >= CLOSED && host && i != index {
                    if seat.actor != EMPTY {
                        if state != CLOSED {
                            return fail();
                        }
                        // 426D34 按旧席号取玩家。先通知包括本人在内的全房，随后按 LeaveLocked 恢复 FF。
                        self.room_send(&room, &notification(party::WALKOUT, vec![n, party::WALKOUT_PVP_KICK]));
                        self.exit_pvp(seat.actor)?;
                        return Ok(reply);
                    }
                    if state == CLOSED && room.info.seats.changes.iter()
                        .filter(|s| s.team != CLOSED).count() <= 2
                    {
                        return fail();
                    }
                    room.info.seats.changes[i].team = state;
                } else if i == index && seat.actor == actor
                    && (if room.teams() {
                        matches!(state, 1..=3)
                    } else {
                        matches!(state, 0 | 4)
                    })
                {
                    room.info.seats.changes[i].team = state;
                    room.ready[i] = false;
                } else {
                    return fail();
                }
            }
            Command::Ready(value) if waiting && !host && playing => {
                if room.ready[index] == value {
                    return Ok(vec![0, READY_UNCHANGED]);
                }
                room.ready[index] = value;
                self.room_send(&room, &notification(READY, vec![index as u8, value.into()]));
                publish = false;
            }
            Command::Mode(mode) if host && waiting && mode <= 4 => {
                // 42E7C5、42E925 只有实际切换模式才重新分队并撤销准备。
                if room.info.state.mode == mode {
                    return Ok(reply);
                }
                room.info.state.mode = mode;
                room.info.seats.mode = mode;
                let mut next = 1;
                for s in &mut room.info.seats.changes {
                    if s.actor == EMPTY {
                        continue;
                    }
                    s.team = match (mode, s.team > 2) {
                        (0 | 3, false) => 0,
                        (0 | 3, true) => 4,
                        (_, true) => 3,
                        _ => {
                            let team = next;
                            next = 3 - next;
                            team
                        }
                    };
                }
                room.reset();
            }
            Command::Map(map) if host && waiting && usize::from(map) < rules.order.len() => {
                // 42E7B6 再次确认当前地图不改变任何人的准备状态。
                if room.info.state.map == map {
                    return Ok(reply);
                }
                room.info.state.map = map;
                room.reset();
            }
            // A9BFCE…A9C019 普通频道的房主也提交 56。已有的 209 入口共用开局检查。
            Command::Ready(true) | Command::Start if host && waiting && playing => {
                if let Err(code) = room.info.check_start(&room.ready) {
                    return Ok(vec![0, code]);
                }
                // 42ED80 → A97F0D 以索引乘 32，从地图表选出路径。不传 MAP 编号的低字节。
                let map = match room.info.state.map {
                    0 => 1 + rand::random::<u32>() as usize % (rules.order.len() - 1),
                    n => usize::from(n),
                };
                launch = Some(u8::try_from(map)?);
                room.info.state.state = 2;
                let Some(fight) = Fight::new(&room) else {
                    return fail();
                };
                room.phase = Phase::Fighting(fight);
            }
            Command::HeartBeat if matches!(room.phase, Phase::Fighting(_)) => return Ok(reply),
            Command::RequestFight if playing && room.info.state.mode == 2 => {
                let Phase::Fighting(fight) = &mut room.phase else {
                    return fail();
                };
                let n = index as u8;
                if fight.dead[index] || fight.turn.contains(&n) {
                    return fail();
                }
                if let Some(i) = fight.volunteers.iter().position(|&s| s == n) {
                    fight.volunteers.remove(i);
                    fight.cancelled[index] = Some(Instant::now());
                } else if fight.cancelled[index]
                    .is_some_and(|t| t.elapsed() < Duration::from_secs(5))
                {
                    // 词条 4115，取消出战后五秒内不能重新报名。
                    return fail();
                } else {
                    fight.volunteers.push(n);
                }
                self.room_send(&room, &notification(REQUEST_FIGHT, vec![n]));
                publish = false;
            }
            Command::Die(killer) if playing => {
                let Phase::Fighting(mut fight) = room.phase.clone() else {
                    return fail();
                };
                let mode = room.info.state.mode;
                // PvpBattleAndSettlement.Die 按连接查死者，已死亡席位重复上报返回 18。
                if fight.dead[index] {
                    return Ok(vec![0, 18]);
                }
                if mode == 2 && !fight.turn.contains(&(index as u8)) {
                    return fail();
                }
                let killer_seat = if killer == EMPTY {
                    OPEN
                } else {
                    if !room.info.enemies(actor, killer) {
                        return fail();
                    }
                    let i = room.info.seat(killer).unwrap();
                    if fight.dead[i] || (mode == 2 && !fight.turn.contains(&(i as u8))) {
                        return fail();
                    }
                    fight.kills[i] += 1;
                    i as u8
                };
                fight.dead[index] = true;
                fight.deaths[index] += 1;
                if matches!(mode, 3 | 4) {
                    let pool = if mode == 4 {
                        room.info.seats.changes[index].team as usize - 1
                    } else {
                        index
                    };
                    fight.lives[pool] = fight.lives[pool].saturating_sub(1);
                    if fight.lives[pool] > 0 {
                        // A48E59 的倒计时在 3999 - elapsed 不足一秒时结束。
                        let at = Instant::now() + Duration::from_secs(3);
                        fight.revival[index] = Some(at);
                        self.online[&actor].out.schedule_pvp(at);
                    }
                }
                self.room_send(&room, &notification(DEAD, vec![index as u8, killer_seat]));
                let winner = room.survivor(&fight.eliminated());
                if mode == 2 && winner.is_none() {
                    fight.rotate(&room);
                    self.room_send(&room, &fight.turn_frame()?);
                }
                room.phase = Phase::Fighting(fight);
                if let Some(winner) = winner {
                    self.finish_pvp(&mut room, winner, rules, db, category, town)?;
                }
                publish = false;
            }
            Command::TimeOut(values) if host => {
                let Phase::Fighting(fight) = &room.phase else {
                    return fail();
                };
                let since = fight.since;
                let dead = fight.eliminated();
                if since.elapsed()
                    < Duration::from_millis(rules.duration(room.info.state.mode).into())
                {
                    return fail();
                }
                let mut totals = BTreeMap::<u8, u64>::new();
                for s in room.fighters().filter(|s| !dead[s.seat as usize]) {
                    *totals.entry(room.side(s)).or_default() += u64::from(values[s.seat as usize]);
                }
                let mut scores = totals.into_iter().map(|(side, value)| (value, side)).collect::<Vec<_>>();
                // 59 上报各席累计减少量。参考服缺少处理器，当前按存活方减少量从小到大比较。
                scores.sort_unstable();
                let winner = match scores.as_slice() {
                    [(v, n), (u, _), ..] if v < u => *n,
                    _ => OPEN,
                };
                self.finish_pvp(&mut room, winner, rules, db, category, town)?;
                publish = false;
            }
            // EndResult 对全体仍在房的席位等待 60，包含观察者。重复确认只更新同一位。
            Command::End => {
                let Phase::Result { ended, .. } = &mut room.phase else {
                    return fail();
                };
                ended[index] = true;
                let all_ended = room.info.seats.changes.iter()
                    .all(|s| s.actor == EMPTY || ended[s.seat as usize]);
                self.rooms.insert(id, room);
                if all_ended {
                    self.reset_battle(id);
                }
                return Ok(reply);
            }
            _ => return fail(),
        }
        self.rooms.insert(id, room);
        if publish {
            self.publish_room(&self.rooms[&id])?;
        }
        if let Some(map) = launch {
            self.invitations.retain(|_, p| p.room != Some(InviteRoom::Pvp(id)));
            self.start_pvp(&self.rooms[&id], map)?;
        }
        Ok(reply)
    }
}

impl crate::Session {
    /// 只有战斗中的死亡和超时可能写战绩。保留大厅原房间供目录查询，各席结算及计时等待归还。
    pub(crate) fn duel_command<'a>(
        &mut self,
        shared: &'a crate::Shared,
        mut store: std::sync::MutexGuard<'a, crate::Store>,
        cmd: Command,
    ) -> Result<(std::sync::MutexGuard<'a, crate::Store>, Vec<u8>)> {
        let actor = self.actor_id;
        let category = store
            .channels
            .script
            .channel(crate::SERVER_GROUP, self.channel)?
            .kind;
        let room = store.parties.pvp_room(actor).filter(|id| {
            matches!(cmd, Command::Die(_) | Command::TimeOut(_))
                && matches!(store.parties.rooms[id].phase, Phase::Fighting(_))
        });
        let Some(id) = room else {
            let crate::Store {
                parties,
                pvp,
                database,
                town,
                ..
            } = &mut *store;
            let reply = parties.pvp_command(actor, cmd, pvp, database, category, town)?;
            return Ok((store, reply));
        };
        let mut worker = store.detached();
        let current = store.parties.rooms[&id].clone();
        let seats = current.actors().collect::<Vec<_>>();
        worker.parties.rooms.insert(id, current);
        for &seat in &seats {
            store.parties.apply_patches(seat)?;
            let mut member = store.parties.online[&seat].clone();
            member.out = Default::default();
            worker.parties.online.insert(seat, member);
        }
        let (mut store, mut snapshot, reply) =
            self.outside(shared, store, &seats, worker, "duel", |_, s| {
                s.parties
                    .pvp_command(actor, cmd, &s.pvp, &mut s.database, category, &mut s.town)
            })?;
        store
            .parties
            .rooms
            .insert(id, snapshot.rooms.remove(&id).context("缺少结算房间")?);
        let mut changes = Vec::new();
        for seat in seats {
            let settled = snapshot.online.remove(&seat).context("缺少结算席位")?;
            let member = store
                .parties
                .online
                .get_mut(&seat)
                .context("结算席位已离开")?;
            member.record = settled.record;
            if member.identity.body != settled.identity.body {
                member.row.character.pvp_grade = settled.row.character.pvp_grade;
                member.identity = settled.identity;
                member.growth_pending = true;
                changes.push((seat, member.identity.clone()));
            }
            settled.out.publish_to(&member.out);
        }
        for (seat, identity) in changes {
            store.town.update_identity(seat, &identity);
            store.parties.broadcast_channel(self.channel, &identity);
        }
        Ok((store, reply))
    }
}
