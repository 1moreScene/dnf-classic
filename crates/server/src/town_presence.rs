//! 频道内的城镇视野。成员变更与角色租约共用 Store 锁，网络写入只在接收方线程进行。
use crate::tls;
use anyhow::{Result, ensure};
use dnf_protocol::{
    self as wire, Frame,
    town::{self, AreaState, MoveNotification, PositionUpdate},
};
use std::{
    collections::{BTreeMap, VecDeque},
    io::{self, Read},
    sync::{Arc, Mutex},
    time::Instant,
};

/// 与参考 TownPresence.Queue 相同的上限，慢连接优先丢弃积压的移动。
const MAX_PENDING_COUNT: usize = 8192;
const MAX_PENDING_BYTES: usize = 4 * 1024 * 1024;

struct Queued {
    frame: Frame,
    area_scoped: bool,
}

#[derive(Default)]
struct Pending {
    #[cfg(all(debug_assertions, not(feature = "packaged")))]
    kicked: bool,
    pickup_expiry: Option<i64>,
    boss_clear: Option<Instant>,
    pvp_deadline: Option<Instant>,
    settlement: Option<Instant>,
    experience: Option<crate::experience::Request>,
    frames: VecDeque<Queued>,
    bytes: usize,
    overflow: bool,
}

#[derive(Clone, Default)]
pub struct Outbox(Arc<Mutex<Pending>>);

impl Outbox {
    /// 让目标连接在下一轮写队列时沿正常断线路径释放角色。
    #[cfg(all(debug_assertions, not(feature = "packaged")))]
    pub(super) fn kick(&self) {
        if let Ok(mut p) = self.0.lock() { p.kicked = true; }
    }

    /// 同一轮有多件限时物品时只需传递最早的绝对截止时间。
    pub(super) fn schedule_pickup_expiry(&self, end: i64) {
        if let Ok(mut pending) = self.0.lock() {
            pending.pickup_expiry = Some(pending.pickup_expiry.map_or(end, |old| old.min(end)));
        }
    }

    /// 期限交接后由角色库存统一处理，先释放队列锁再访问角色库。
    pub(super) fn take_pickup_expiry(&self) -> Option<i64> {
        self.0.lock().ok()?.pickup_expiry.take()
    }

    /// 结算到期和领主清场使用不同唤醒时间，队友的等待不能覆盖本席。
    pub(super) fn schedule_settlement(&self, at: Instant) {
        if let Ok(mut pending) = self.0.lock() {
            pending.settlement = Some(at);
        }
    }

    /// 唤醒后由当前挑战再次核对时间，旧房间的到期事件不能作用于下一局。
    pub(super) fn due_settlement(&self) -> Option<Instant> {
        self.0
            .lock()
            .ok()?
            .settlement
            .take_if(|at| Instant::now() >= *at)
    }

    /// 战斗阶段登记本人复活，结算阶段由房间的所有成员登记同一回房期限。
    pub(super) fn schedule_pvp(&self, deadline: Instant) {
        if let Ok(mut pending) = self.0.lock() {
            pending.pvp_deadline = Some(deadline);
        }
    }
    /// 取出到期时刻，供实际房间核对本局仍在等待的记录。
    pub(super) fn due_pvp(&self) -> Option<Instant> {
        self.0.lock().ok()?.pvp_deadline.take_if(|at| Instant::now() >= *at)
    }
    /// 每个在场连接都能唤醒同一房间的到期检查，报告者离线不会丢失清场。
    pub(super) fn schedule_boss_clear(&self, deadline: Instant) {
        if let Ok(mut pending) = self.0.lock() {
            pending.boss_clear = Some(deadline);
        }
    }

    /// 在取得角色库锁之前先释放队列锁。时间戳还需与房间记录核对。
    pub(super) fn due_boss_clear(&self) -> Option<Instant> {
        let mut pending = self.0.lock().ok()?;
        pending.boss_clear.take_if(|at| Instant::now() >= *at)
    }

    /// 本地请求与当前连接队列同寿命。退回选角后旧队列销毁，等待者收到断开。
    pub(super) fn request_experience(&self, request: crate::experience::Request) -> Result<()> {
        let mut pending = self
            .0
            .lock()
            .map_err(|_| anyhow::anyhow!("频道队列不可用"))?;
        ensure!(
            !pending.overflow && pending.experience.is_none(),
            "频道队列忙"
        );
        pending.experience = Some(request);
        Ok(())
    }
    /// 频道通知不绑定当前视野，换区时保留组队、身份及选图消息。
    pub(super) fn queue(&self, frame: &Frame) -> bool {
        self.enqueue(frame, false)
    }
    /// 同一个 USERINFO0 可能来自队伍或街道，由发送点决定其有效范围。
    pub(super) fn queue_area(&self, frame: &Frame) {
        self.enqueue(frame, true);
    }
    /// 对应 TownPresence.LeaveLocked，只撤销还未发出的旧街道增量。
    fn discard_area(&self) {
        if let Ok(mut pending) = self.0.lock() {
            pending.frames.retain(|item| !item.area_scoped);
            pending.bytes = pending
                .frames
                .iter()
                .map(|item| item.frame.body.len())
                .sum();
        }
    }
    /// 只在内存里排队。可靠通知无法保留时交由接收线程终止会话，不能静默丢掉离场。
    fn enqueue(&self, frame: &Frame, area_scoped: bool) -> bool {
        let Ok(mut pending) = self.0.lock() else {
            return false;
        };
        if pending.overflow {
            return false;
        }
        while pending.frames.len() >= MAX_PENDING_COUNT
            || pending.bytes + frame.body.len() > MAX_PENDING_BYTES
        {
            let Some(index) = pending
                .frames
                .iter()
                .position(|f| f.frame.opcode == town::USER_MOVE)
            else {
                pending.overflow = frame.opcode != town::USER_MOVE;
                return false;
            };
            if let Some(old) = pending.frames.remove(index) {
                pending.bytes -= old.frame.body.len();
            }
        }
        pending.bytes += frame.body.len();
        pending.frames.push_back(Queued {
            frame: frame.clone(),
            area_scoped,
        });
        true
    }

    /// 一次取走同一片区域已提交的全部通知，写 TLS 前释放队列锁。
    fn flush(
        &self,
        stream: &mut tls::Channel,
        award: &mut dyn FnMut(Option<crate::experience::Request>) -> io::Result<()>,
    ) -> io::Result<()> {
        loop {
            let (batch, request) = {
                let mut pending = self
                    .0
                    .lock()
                    .map_err(|_| io::Error::other("town queue poisoned"))?;
                #[cfg(all(debug_assertions, not(feature = "packaged")))]
                if pending.kicked { return Err(io::Error::other("GM kick")); }
                if pending.overflow {
                    return Err(io::Error::other("town notification queue overflow"));
                }
                pending.bytes = 0;
                (
                    std::mem::take(&mut pending.frames),
                    pending.experience.take(),
                )
            };
            for item in batch {
                wire::write_server(stream, &item.frame).map_err(io::Error::other)?;
            }
            let Some(request) = request else {
                return Ok(());
            };
            award(Some(request))?;
        }
    }

    /// 公共区域空闲时也要送达通知。重试发生在单次 read 内，read_exact 已收到的半帧不会丢失。
    pub fn read_command(
        &self,
        stream: &mut tls::Channel,
        mut award: impl FnMut(Option<crate::experience::Request>) -> io::Result<()>,
    ) -> Result<Option<(Frame, u16)>> {
        let mut reader = TownReader {
            stream,
            outbox: self,
            award: &mut award,
        };
        let Some(kind) = tls::next_kind(&mut reader)? else {
            return Ok(None);
        };
        wire::read_play_command(&mut kind.as_slice().chain(reader)).map(Some)
    }
}

struct TownReader<'a> {
    award: &'a mut dyn FnMut(Option<crate::experience::Request>) -> io::Result<()>,
    stream: &'a mut tls::Channel,
    outbox: &'a Outbox,
}

impl Read for TownReader<'_> {
    /// 轮询间隔沿用客户端网络线程，接收他人广播不会续期自己的空闲计时。
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let start = Instant::now();
        loop {
            (self.award)(None)?;
            self.outbox.flush(self.stream, self.award)?;
            match self.stream.read(buf) {
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                    ) && start.elapsed() < tls::CHANNEL_IDLE =>
                {
                    continue;
                }
                result => return result,
            }
        }
    }
}

struct Member {
    channel: u8,
    scope: Option<i64>,
    state: AreaState,
    identity: Frame,
    outbox: Outbox,
}

#[derive(Default)]
pub struct TownPresence {
    members: BTreeMap<u16, Member>,
}

/// 频道推送均使用通知帧，ActorId 永远由租约所属连接提供。
pub fn notification(opcode: u16, body: Vec<u8>) -> Frame {
    Frame {
        kind: 0,
        opcode,
        body,
    }
}

/// 从选择或成长同步中只取 USERINFO0，禁止把背包和详细属性发给街上其他角色。
pub fn identity(frames: &[Frame]) -> Option<&Frame> {
    frames.iter().find(|frame| is_identity(frame))
}

/// 角色列表的公开身份和私有详情共用 USERINFO，按首字节区分。
pub(super) fn is_identity(frame: &Frame) -> bool {
    frame.opcode == wire::USERINFO && frame.body.first() == Some(&0)
}

/// 参考 TownPresence.Enter 在身份之后公布普通城镇活动状态。
pub fn user_state(actor_id: u16) -> Frame {
    notification(town::USER_STATE, town::user_state_body(actor_id, 0))
}

impl TownPresence {
    /// 只有仍在公开区域的角色会参加同区离开广播。
    pub fn contains(&self, actor_id: u16) -> bool {
        self.members.contains_key(&actor_id)
    }

    /// 区域可见性必须同时满足同频道、同城镇和同区域。私人 gate 不加入共享表，等价于按独占角色区分 PrivateOwner。
    fn peers(&self, channel: u8, state: &AreaState, scope: Option<i64>) -> impl Iterator<Item = &Member> {
        self.members.values().filter(move |m| {
            m.channel == channel
                && m.scope == scope
                && m.state.actor_id != state.actor_id
                && m.state.town == state.town
                && m.state.area == state.area
        })
    }

    /// 同区广播包含发起者。
    pub(super) fn send_to_area(&self, actor: u16, frame: &Frame) {
        self.send_to_area_if(actor, frame, |_| true);
    }

    /// 发送者仍收到回显，按当前场景排除只保留回城位置的接收者。
    pub(super) fn send_to_area_if(&self, actor: u16, frame: &Frame, include: impl Fn(u16) -> bool) {
        if let Some(sender) = self.members.get(&actor) {
            sender.outbox.queue_area(frame);
            for peer in self.peers(sender.channel, &sender.state, sender.scope) {
                if include(peer.state.actor_id) {
                    peer.outbox.queue_area(frame);
                }
            }
        }
    }

    /// 离开旧区域时只向原视野发目的地 23，返回选角或断线时发送 6。频道消息继续保留。
    pub fn leave(&mut self, actor_id: u16, destination: Option<&AreaState>) {
        if let Some(old) = self.members.remove(&actor_id) {
            old.outbox.discard_area();
            let frame = match destination {
                Some(next) => notification(town::USER_AREA, next.body()),
                None => notification(town::CITRIS_NOTIFICATION_6, actor_id.to_le_bytes().to_vec()),
            };
            for peer in self.peers(old.channel, &old.state, old.scope) {
                if destination.is_some() {
                    peer.outbox.queue_area(&frame);
                } else {
                    peer.outbox.queue(&frame);
                }
            }
        }
    }

    /// TownPresence.EnterDungeon 在选图时撤销视野，原门点保留给取消选图，255 只写入给本人的通知。
    pub fn enter_dungeon(&mut self, actor: u16) {
        if let Some(member) = self.members.remove(&actor) {
            // 活动状态由频道按整队发送，区域队列只负责本人离场。
            member.outbox.discard_area();
            let mut state = member.state;
            state.area = u8::MAX;
            member
                .outbox
                .queue(&notification(town::USER_AREA, state.body()));
        }
    }

    /// 新人先得同区资料与状态，再得本人 23 和全表 24。原有成员先收身份，再收通知 23。
    pub fn enter(
        &mut self,
        channel: u8,
        state: &AreaState,
        identity: &Frame,
        private: bool,
        scope: Option<i64>,
        replies: &mut Vec<Frame>,
        outbox: &Outbox,
    ) -> Result<()> {
        self.leave(state.actor_id, Some(state));
        let area = notification(town::USER_AREA, state.body());
        let mut rows = Vec::new();
        if !private {
            let activity = user_state(state.actor_id);
            for peer in self.peers(channel, state, scope) {
                rows.push(&peer.state);
                replies.push(peer.identity.clone());
                replies.push(user_state(peer.state.actor_id));
                peer.outbox.queue_area(identity);
                peer.outbox.queue_area(&activity);
                peer.outbox.queue_area(&area);
            }
        }
        replies.push(area);
        replies.push(notification(
            town::AREA_USERS,
            town::area_users_body(state, &rows)?,
        ));
        if private {
            return Ok(());
        }
        self.members.insert(
            state.actor_id,
            Member {
                channel,
                scope,
                state: state.clone(),
                identity: identity.clone(),
                outbox: outbox.clone(),
            },
        );
        Ok(())
    }

    /// 原 TownPresence.Move 在锁内同步区域列表所用的当前位置，再转发原速度字。
    pub fn move_user(&mut self, state: &AreaState, speed: u16) -> Result<()> {
        let Some(member) = self.members.get_mut(&state.actor_id) else {
            return Ok(());
        };
        ensure!(
            (member.state.town, member.state.area) == (state.town, state.area),
            "town movement outside membership"
        );
        let channel = member.channel;
        let scope = member.scope;
        member.state.clone_from(state);
        let movement = MoveNotification {
            actor_id: state.actor_id,
            update: PositionUpdate {
                position: state.position,
                direction: state.direction,
                speed,
            },
        };
        let frame = notification(town::USER_MOVE, movement.body());
        for peer in self.peers(channel, state, scope) {
            peer.outbox.queue_area(&frame);
        }
        Ok(())
    }

    /// 随后进入街道的玩家也要看到新身份。实时投递由频道名册统一处理。
    pub fn update_identity(&mut self, actor_id: u16, identity: &Frame) {
        if let Some(member) = self.members.get_mut(&actor_id) {
            member.identity.clone_from(identity);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 两条同号身份分别来自街道与组队，换区后只保留频道消息及其原始顺序。
    #[test]
    fn area_change_keeps_channel_order() {
        let out = Outbox::default();
        out.queue_area(&notification(wire::USERINFO, vec![1]));
        out.queue(&notification(wire::USERINFO, vec![2]));
        out.queue_area(&notification(town::USER_MOVE, vec![3]));
        out.queue(&notification(wire::party::REQUEST, vec![4, 5]));
        out.discard_area();
        let pending = out.0.lock().unwrap();
        assert_eq!(pending.bytes, 3);
        assert_eq!(pending.frames.len(), 2);
        assert_eq!(pending.frames[0].frame.body, [2]);
        assert_eq!(pending.frames[1].frame.body, [4, 5]);
    }

    /// 不消耗队列模拟慢连接。达到上限后先淘汰移动，可靠通知仍然保序，无法保留则断开。
    #[test]
    fn slow_receiver_preserves_departure() {
        let outbox = Outbox::default();
        let status = user_state(1);
        let movement = notification(town::USER_MOVE, vec![0; 9]);
        let leave = notification(town::CITRIS_NOTIFICATION_6, 1u16.to_le_bytes().to_vec());
        for _ in 1..MAX_PENDING_COUNT {
            outbox.queue(&status);
        }
        outbox.queue(&movement);
        assert!(outbox.queue(&leave));
        assert!(!outbox.queue(&movement));
        {
            let pending = outbox.0.lock().unwrap();
            assert!(!pending.overflow);
            assert_eq!(pending.frames.len(), MAX_PENDING_COUNT);
            assert_eq!(pending.frames.back().unwrap().frame.opcode, leave.opcode);
            assert_eq!(
                pending.bytes,
                status.body.len() * (MAX_PENDING_COUNT - 1) + leave.body.len()
            );
        }
        assert!(!outbox.queue(&status));
        assert!(outbox.0.lock().unwrap().overflow);
    }
}
