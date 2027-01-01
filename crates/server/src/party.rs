//! 频道组队注册表。调用者持有 Store 锁，身份、座位、选图和加载进度在锁内一起提交。
use crate::{
    Session,
    town_presence::{Outbox, TownPresence, notification},
};
use anyhow::{Context, Result, ensure};
use dnf_game::dungeon::{DungeonEntry, EntryPhase, LoadingValues};
use dnf_protocol::{
    self as wire, Frame,
    party::*,
    peer_network::{PARTY_IPINFO, PeerAddress},
    town::{self, AreaState},
};
use std::{collections::BTreeMap, time::Instant};

mod pvp;
pub(crate) mod power_war;
mod ghost;
mod power_statue;
mod power_up;
mod warroom;

impl crate::Store {
    /// ServerSession.MainLoop 的 partyReturnTogether 保留四席和队长，所有在场角色一起回城。
    /// 每位成员按自己的等级和权益结算体力，完整提交后才对外恢复街道身份。
    pub(crate) fn return_defeated_party(&mut self, party: Party) -> Result<()> {
        let Some(Run::Dungeon { entry, .. }) = self.parties.run(party.host()) else {
            return Ok(());
        };
        let phase = crate::stamina::Phase::Finish {
            cleared: false,
            exempt: entry.is_tutorial() || entry.script().weakness_exempt(),
        };
        let time = crate::avatar::now()?;
        let tx = self.database.unchecked_transaction()?;
        let mut staged = Vec::new();
        for actor in party.actors() {
            let (row, data) = self.parties.participant(actor)?;
            ensure!(self.leases.contains(&row.id), "missing party character lease");
            let status = crate::stamina::update(&tx, row.id, phase, time)?;
            let frames = status.packets(true, data.fatigue.as_ref(), false, || {
                self.stamina_identity(&tx, actor, row)
            })?;
            let mut updated = data.clone();
            for f in &frames {
                updated.receive(f.opcode, &f.body)?;
            }
            LoadingValues::from_player(&updated)?;
            staged.push((actor, row.clone(), updated, status.next, frames));
        }
        tx.commit()?;
        let mut replies = Vec::new();
        for (actor, row, data, next, frames) in staged {
            let member = self.parties.online.get_mut(&actor).context("missing party member")?;
            member.status_pending = Some(next);
            if let Some(identity) = crate::town_presence::identity(&frames) {
                member.identity.clone_from(identity);
            }
            self.parties.publish_progress(actor, row, data, &[], &mut self.town);
            replies.push((actor, frames));
        }
        self.parties.restore_area(party, &mut self.town, true)?;
        for (actor, frames) in replies {
            for f in frames {
                self.parties.whisper(actor, &f);
            }
        }
        Ok(())
    }
}

#[derive(Clone)]
struct Member {
    record: wire::pvp::PvpRecord,
    channel: u8,
    account: i64,
    row: crate::Stored,
    growth_pending: bool,
    /// 团灭回城后由下一次同步接收本人的体力恢复时刻。
    status_pending: Option<i64>,
    name: String,
    chat_rate: wire::chat::ChatRate,
    stamina: u8,
    /// 仅当前参战租约的 CNUser +214。脱离租约时清除，重新入场从原场次取值。
    assault_hp: Option<u32>,
    area: AreaState,
    pvp_channel: bool,
    private: bool,
    scope: Option<i64>,
    identity: Frame,
    data: wire::player::PlayerData,
    expected: Option<LoadingValues>,
    address: Option<PeerAddress>,
    out: Outbox,
    party: Option<u16>,
    solo_observers: Option<std::collections::BTreeSet<u16>>,
}

/// 控制台和频道内业务使用相同的收件范围，目标不会写入 CHAT 正文。
pub(super) enum SystemTarget<'a> {
    Player(&'a str),
    Party(u16),
    PartyOf(&'a str),
    Channel(u8),
}

/// 统计选中和实际入队的连接数；客户端是否已显示不在队列的确认范围内。
#[derive(Default)]
pub(super) struct Delivery {
    pub recipients: usize,
    pub queued: usize,
}

impl Delivery {
    /// 同一可靠帧按在线名册入队，一个慢连接失败不阻止其它接收者。
    fn send<'a>(members: impl IntoIterator<Item = &'a Member>, frame: &Frame) -> Self {
        let start=Instant::now();
        let frame=std::sync::Arc::new(frame.clone());
        let mut delivery = Self::default();
        for member in members {
            delivery.recipients += 1;
            delivery.queued += usize::from(member.out.enqueue(frame.clone(),false));
        }
        crate::metrics::sample("broadcast",start);
        delivery
    }
}

/// 两类房间都从 1 编号，邀请的受理和开战清理须区分原请求类型 2 与 3。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InviteRoom {
    Pvp(u16),
    War(u8, u16),
}

struct Pending {
    expires: Instant,
    room: Option<InviteRoom>,
    source: Option<u16>,
    recipient: Option<u16>,
}

pub(super) enum Run {
    Busy,
    Selecting(i32),
    Dungeon {
        entry: Box<DungeonEntry>,
        combat: Box<crate::dungeon::Combat>,
        pending: BTreeMap<u16, LoadingValues>,
    },
}

impl Run {
    /// 等待其他成员时，已确认的席位仍不能改动加载快照。
    pub fn loading(&self) -> bool {
        matches!(self, Self::Dungeon {entry, ..} if entry.phase() == EntryPhase::Loading)
    }
}

#[derive(Default)]
pub(super) struct PartyRegistry {
    /// 仅本频道在线幽灵及本场最早复活时间。持久记录与角色绑定。
    ghosts: BTreeMap<u16, ghost::Ghost>,
    ghost_expiry: BTreeMap<u8, i64>,
    /// 只保留本次势力战中仍存在的队伍，解散后即使编号重用也不能继承强化。
    power_ups: BTreeMap<u8, power_up::Distribution>,
    pub(crate) power_rounds: BTreeMap<u8,power_war::Round>,
    /// 144 后仅接受一次 258。值为真时，原突袭中的存活席在返回街道前可补报最终 HP。
    assault_returns: BTreeMap<u16, bool>,
    rooms: BTreeMap<u16,pvp::Room>,
    war_rooms: BTreeMap<(u8, u16), warroom::Room>,
    online: BTreeMap<u16, Member>,
    by_channel: BTreeMap<u8, std::collections::BTreeSet<u16>>,
    parties: BTreeMap<u16, Party>,
    /// PartyEntrySnapshot.Identity.Hell 跟随队伍，结束本轮副本时保留。
    pub(crate) hell_progress: BTreeMap<u16, f64>,
    // 保留原命令字节。CitrisCompat 在通知 9 中移除了自定名，不把私有文本串到容量字段。
    names: BTreeMap<u16, Vec<u8>>,
    invitations: BTreeMap<(u16, u16), Pending>,
    runs: BTreeMap<u16, Run>,
    ids: std::sync::Arc<std::sync::Mutex<(u16,BTreeMap<u16,u8>)>>,
}

impl PartyRegistry {
    /// 战场和决斗场各用独立目录，房号都从 1 起，保留 FFFF 作为空值。
    fn room_numbers() -> std::ops::Range<u16> {
        1..wire::pvp::EMPTY
    }

    /// 全服的队伍编号只在创建和销毁时修改，频道名册互不依赖。
    pub(crate) fn share_ids(&mut self, source: &Self) {
        self.ids = source.ids.clone();
    }
    /// 控制台按队伍编号先解析频道。
    pub(crate) fn party_channel(&self, id: u16) -> Result<u8> {
        self.ids
            .lock()
            .unwrap()
            .1
            .get(&id)
            .copied()
            .context("队伍不存在")
    }
    /// 外部公会变更通过当前租约的队列进入，合入最新快照，不覆盖其他命令的增量。
    pub(crate) fn apply_patches(&mut self, actor: u16) -> Result<()> {
        let Some(m) = self.online.get_mut(&actor) else {
            return Ok(());
        };
        let patches = m.out.take_patches();
        if patches.is_empty() {
            return Ok(());
        }
        let previous = m.data.local_details().map(|d| d.guild_skill_levels());
        for frame in patches {
            m.data.receive(frame.opcode, &frame.body)?;
        }
        m.expected = LoadingValues::from_player(&m.data).ok();
        m.growth_pending = true;
        // 跨频道的 19、139、70 在这里合并。只把最终 USERINFO1 给在场队友，
        // 见习会员仅公会资料变化，个人被动没有改变时不会重复广播。
        if let Some(details) = m.data.local_details()
            && previous != Some(details.guild_skill_levels())
        {
            self.send_dungeon_details(actor, None)?;
        }
        Ok(())
    }

    /// 只借走本队的副本状态，公共名册继续保留成员身份与占用记录。
    pub(crate) fn checkout(
        &mut self,
        party: Option<Party>,
        seats: [Option<u16>; 4],
    ) -> Result<Self> {
        let mut room = Self::default();
        for actor in seats.into_iter().flatten() {
            let mut member = self.online.get(&actor).context("角色已离线")?.clone();
            member.out = Default::default();
            room.online.insert(actor, member);
        }
        if let Some(p) = party {
            let run = self.runs.get_mut(&p.id).context("副本不存在")?;
            ensure!(
                matches!(run, Run::Dungeon { .. } | Run::Selecting(_)),
                "副本状态异常"
            );
            room.runs.insert(p.id, std::mem::replace(run, Run::Busy));
            room.parties.insert(p.id, p);
            if let Some(value) = self.hell_progress.get(&p.id) {
                room.hell_progress.insert(p.id, *value);
            }
        }
        Ok(room)
    }

    /// 仅发布结算变更的字段，连接地址、邀请、聊天与在线租约仍归频道所有。
    pub(crate) fn checkin(
        &mut self,
        mut room: Self,
        party: Option<Party>,
        seats: [Option<u16>; 4],
        publish: bool,
    ) {
        if let Some(p) = party {
            self.runs
                .insert(p.id, room.runs.remove(&p.id).expect("checked out dungeon"));
            if publish && let Some(value) = room.hell_progress.remove(&p.id) {
                self.hell_progress.insert(p.id, value);
            }
        }
        if !publish {
            return;
        }
        for id in seats.into_iter().flatten() {
            let src = room.online.remove(&id).expect("checked out member");
            let member = self.online.get_mut(&id).expect("active dungeon member");
            let changed = party.is_none() && member.identity.body != src.identity.body;
            member.expected = src.expected;
            member.stamina = src.stamina;
            member.data = src.data;
            member.row = src.row;
            member.identity = src.identity;
            member.growth_pending = src.growth_pending;
            src.out.publish_to(&member.out);
            if changed {
                self.publish_identity(id);
            }
        }
    }

    /// Handle_GET_USERINFO 按频道或同队关系检查在线角色，城镇和地下城共用已提交的穿戴。
    pub fn inspection(&self, store: &crate::Store, actor: u16, target: u16) -> Result<Option<Frame>> {
        let (Some(source), Some(user)) = (self.online.get(&actor), self.online.get(&target)) else {
            return Ok(None);
        };
        if source.channel != user.channel && !(source.party.is_some() && source.party == user.party) {
            return Ok(None);
        }
        let Some(details) = user.data.local_details() else {
            return Ok(None);
        };
        let mut details = details.clone();
        // BuildCharacterInspection 共用详情顺序。换位和新学技能只更新带槽号的表，不能沿用上次穿戴时的行序。
        if let Some(info) = &user.data.skill_info {
            let mut skills = info.skills.clone();
            skills.sort_unstable_by_key(|&[slot, id, _]| (wire::skill::is_guild_skill(id), slot));
            details.skills.clear();
            details.skills.extend(skills.into_iter().map(|[_, id, level]| [id, level]));
        }
        let info = wire::player::CharacterInspection {
            details,
            grade: user.row.character.pvp_grade.into(),
            wins: user.record.wins,
            losses: user.record.losses,
            power: wire::guild::power::PowerWarInfo {
                personal_points: power_war::balance(store, user.row.id)?,
                ..wire::guild::power::PowerWarInfo::from_guild(user.data.guild.as_ref())
            },
        };
        Ok(Some(notification(wire::USERINFO, info.body()?)))
    }

    /// 登记选角后的会话。换区不更换队伍、邀请或推送队列。
    pub fn enter(&mut self, session: &Session, area: &AreaState, private: bool, scope: Option<i64>) -> Result<()> {
        let id = session.actor_id;
        if let Some(m) = self.online.get_mut(&id) {
            if (m.area.town, m.area.area) != (area.town, area.area) {
                self.assault_returns.remove(&id);
            }
            m.area = area.clone();
            m.private = private;
            m.scope = scope;
            return Ok(());
        }
        let row = session
            .selected
            .as_ref()
            .context("missing selected actor")?;
        let data = session
            .loading_data
            .as_ref()
            .context("missing player snapshot")?;
        let details = data.local_details().context("missing player details")?;
        let out = session.outbox.clone().context("missing channel queue")?;
        let stamina = details.stats.raw[82];
        self.by_channel.entry(session.channel).or_default().insert(id);
        self.online.insert(
            id,
            Member {
                record: Default::default(),
                channel: session.channel,
                account: session.account.context("missing account")?,
                row: row.clone(),
                growth_pending: false,
                status_pending: None,
                name: row.character.name.clone(),
                chat_rate: Default::default(),
                area: area.clone(),
                pvp_channel: false,
                private,
                scope,
                stamina,
                assault_hp: None,
                address: session.address.clone(),
                identity: session.town_identity.clone().context("missing identity")?,
                data: data.clone(),
                expected: LoadingValues::from_player(data).ok(),
                out,
                party: None,
                solo_observers: None,
            },
        );
        for party in self
            .parties
            .values()
            .filter(|party| self.online[&party.host()].channel == session.channel)
        {
            self.publish(*party, 0, Some(id))?;
            if self.runs.contains_key(&party.id) {
                self.online[&id].out.queue(&Self::activity(*party, 1));
            }
        }
        Ok(())
    }

    /// 移动和选图取消使用同一份最后确认的坐标。
    pub fn moved(&mut self, area: &AreaState) {
        if let Some(m) = self.online.get_mut(&area.actor_id) {
            m.area.clone_from(area);
        }
    }

    /// 普通经验只影响下次选图的详情，不改变身份、技能表或背包校验值。
    pub fn update_experience(&mut self, actor: u16, data: &wire::player::PlayerData) {
        if let Some(member) = self.online.get_mut(&actor) {
            member.data.clone_from(data);
        }
    }

    /// 已下发成长资料才可成为本次进图的校验依据。
    pub fn refresh(&mut self, session: &Session) -> Result<()> {
        let Some(member) = self.online.get_mut(&session.actor_id) else {
            return Ok(());
        };
        let data = session
            .loading_data
            .as_ref()
            .context("missing player data")?;
        let details = data.local_details().context("missing character details")?;
        let identity = session.town_identity.as_ref().context("missing identity")?;
        let changed = member.identity.body != identity.body;
        // 同一外观也可能换了实例、耐久或附魔，按完整穿戴行判断。
        let creature_changed = member.data.active_creature().map(|r|(r.uid, r.alive()))
            != data.active_creature().map(|r|(r.uid, r.alive()));
        let equipment_changed = member
            .data
            .local_details()
            .is_none_or(|old| !old.same_equipment(details));
        member.identity.clone_from(identity);
        member.data.clone_from(data);
        member
            .row
            .clone_from(session.selected.as_ref().context("missing selected row")?);
        member.stamina = details.stats.raw[82];
        member.expected = LoadingValues::from_player(data).ok();
        // 决斗场保留回城坐标，不能按 area 判断是否在战斗。只共享入场已有的资料，背包通知仍只发本人。
        if equipment_changed || creature_changed {
            let actor = session.actor_id;
            if let Some(id) = self.pvp_room(actor) {
                let room = &self.rooms[&id];
                self.send_room_details(room, actor, changed)?;
            } else if let Some(key) = self.war_room(actor) {
                self.war_details(key, actor)?;
            } else {
                self.send_dungeon_details(actor, creature_changed.then_some(identity))?;
            }
        }
        // TownPresence.Refresh 的 USERINFO0 和 USER_STATE 不绑定街道，也不携带私人进度。
        if changed {self.publish_identity(session.actor_id);}
        Ok(())
    }

    /// 入场后的穿戴与公会技能共用公开详情。宠物存活标志有变化时先发 USERINFO0。
    fn send_dungeon_details(&self, actor: u16, identity: Option<&Frame>) -> Result<()> {
        if matches!(self.run(actor), Some(Run::Dungeon { .. }))
            && let Some(party) = self.find(actor)
        {
            let details = self.online[&actor].data.local_details().context("missing party details")?;
            let frame = notification(wire::USERINFO, details.body()?);
            for peer in party.actors().filter(|&id| id != actor) {
                if let Some(identity) = identity {
                    self.whisper(peer, identity);
                }
                self.whisper(peer, &frame);
            }
        }
        Ok(())
    }

    /// 房间线程不持有其他频道成员。归还后与城镇换装共用同一身份广播。
    fn publish_identity(&self, actor:u16){
        let member=&self.online[&actor];
        let state=self.street_state(actor);
        let identity=std::sync::Arc::new(member.identity.clone());
        let state=std::sync::Arc::new(state);
        for &id in self.by_channel.get(&member.channel).into_iter().flatten() {
            if id!=actor && self.available(id) {
                self.online[&id].out.enqueue(identity.clone(),false);
                self.online[&id].out.enqueue(state.clone(),false);
            }
        }
    }

    /// 从本次挑战的固定席位取得最新角色。击杀和通关只对同一批在线租约结算。
    pub(super) fn participant(
        &self,
        actor: u16,
    ) -> Result<(&crate::Stored, &wire::player::PlayerData)> {
        let m = self.online.get(&actor).context("missing dungeon member")?;
        Ok((&m.row, &m.data))
    }

    /// 全队事务提交后立即替换成员的加载校验和成长快照，私人通知只交给本席位。
    pub(super) fn publish_progress(
        &mut self,
        actor: u16,
        row: crate::Stored,
        data: wire::player::PlayerData,
        frames: &[Frame],
        town: &mut TownPresence,
    ) {
        let m = self.online.get_mut(&actor).expect("active member");
        if let Some(identity) = crate::town_presence::identity(frames) {
            m.identity.clone_from(identity);
            town.update_identity(actor, identity);
        }
        m.expected = LoadingValues::from_player(&data).ok();
        if let Some(details) = data.local_details() {
            m.stamina = details.stats.raw[82];
        }
        m.row = row;
        m.data = data;
        m.growth_pending = true;
        for frame in frames
            .iter()
            .filter(|f| town.contains(actor) || !crate::town_presence::is_identity(f))
        {
            m.out.queue(frame);
        }
    }

    /// 队友的击杀也会改变本人等级与 SP。下一条命令或时装到期前先消费同锁内提交的快照。
    pub(super) fn sync_progress(&mut self, session: &mut Session) {
        if let Some(m) = self.online.get_mut(&session.actor_id)
            && m.growth_pending
        {
            session.selected = Some(m.row.clone());
            session.loading_data = Some(m.data.clone());
            session.town_identity = Some(m.identity.clone());
            if let Some(at) = m.status_pending.take() {
                session.next_status = at;
            }
            m.growth_pending = false;
        }
    }

    /// 掷骰胜者可能不是发起命令的连接，空闲时也要唤醒期限检查。
    pub(super) fn schedule_pickup_expiry(&self, actor: u16, end: i64) {
        self.online[&actor].out.schedule_pickup_expiry(end);
    }

    /// 团灭或塔结算按同一截止时间唤醒每一席。先到者在战斗锁内推进一次，换主无需重设定时器。
    pub(super) fn schedule_dungeon_settlement(&self, seats:[Option<u16>;4], at:std::time::Instant){
        for id in seats.into_iter().flatten(){
            if let Some(member)=self.online.get(&id){member.out.schedule_settlement(at);}
        }
    }

    /// 同一房间的清场期限写入所有仍在线的席位，实际结算只执行一次。
    pub(super) fn schedule_boss_clear(&self, actor: u16, deadline: std::time::Instant) {
        self.online[&actor].out.schedule_boss_clear(deadline);
    }

    /// 只有同频道同区域的公开角色才能互访分解商店，私人房间仅允许本人。
    pub(super) fn same_street(&self,a:u16,b:u16)->bool{
        self.online.get(&a).zip(self.online.get(&b)).is_some_and(|(x,y)|{
            x.channel==y.channel&&x.scope==y.scope&&x.area.town==y.area.town&&x.area.area==y.area.area
            &&(a==b||!x.private&&!y.private)&&self.available(a)&&self.available(b)
        })
    }
    /// DEBUG_COMMAND 12 按在线角色名定位，限制在本人所在频道。
    #[cfg(all(debug_assertions, not(feature = "packaged")))]
    pub(super) fn gm_kick(&self,actor:u16,channel:u8,name:&str)->Result<()> {
        let (_,target)=self.online.iter().find(|(id,m)|**id!=actor && m.channel==channel && m.row.character.name==name).context("missing kick target")?;
        target.out.kick();
        Ok(())
    }

    /// 公会和玩家商店使用频道在线租约，私人房间不依赖街道可见性。
    pub(super) fn connected_character(&self,id:i64)->Option<(u16,u8)>{
        self.online.iter().find(|(_,m)|m.row.id==id).map(|(&actor,m)|(actor,m.channel))
    }

    /// 本人的翻牌应答和背包更新与队伍通知使用相同的可靠队列。
    pub(super) fn whisper(&self, actor: u16, frame: &Frame) {
        self.online[&actor].out.queue(frame);
    }

    /// 只把发放请求交给当前同名角色的连接，控制台不能指定角色主键或等级。
    pub fn request_experience(
        &self,
        name: &str,
        request: crate::experience::Request,
    ) -> Result<()> {
        self.named(name)?.out.request_experience(request)
    }

    /// 扣料、扣耐久与技能换位均更新本人的完整快照。击杀结算从这里复制，不能恢复旧背包。
    pub fn slots_changed(&mut self, actor: u16, data: &wire::player::PlayerData) {
        if let Some(member) = self.online.get_mut(&actor) {
            member.data.clone_from(data);
            member.expected = LoadingValues::from_player(data).ok();
        }
    }

    /// 以连接最近一次已经验证的 SET_IP 刷新本队地址表。
    pub fn address(&mut self, actor: u16, address: PeerAddress) -> Result<()> {
        if let Some(m) = self.online.get_mut(&actor) {
            m.address = Some(address);
            if let Some(id) = m.party {
                self.network(self.parties[&id])?;
            } else if let Some(id) = self.pvp_room(actor) {
                self.pvp_addresses(&self.rooms[&id])?;
            } else if let Some(key) = self.war_room(actor) {
                self.war_addresses(key)?;
            }
        }
        Ok(())
    }

    /// 单人选图保留现有街道生命周期。记住仍在等邀请的观察者，返回时恢复其视野或跨区状态。
    pub fn solo(&mut self, actor: u16, busy: bool) {
        self.expire_invitations();
        let Some(member) = self.online.get_mut(&actor) else {
            return;
        };
        if busy {
            member.solo_observers = Some(
                self.invitations
                    .keys()
                    .filter_map(|&(from, to)| (from == actor).then_some(to))
                    .collect(),
            );
            let activity = notification(town::USER_STATE, town::user_state_body(actor, 1));
            for &id in self.online[&actor].solo_observers.iter().flatten() {
                self.online[&id].out.queue(&activity);
            }
            self.forget(actor);
        } else if let Some(observers) = member.solo_observers.take() {
            let from = &self.online[&actor];
            for id in observers {
                let to = &self.online[&id];
                to.out.queue(&self.street_state(actor));
                if !from.private
                    && !to.private
                    && from.scope == to.scope
                    && self.run(id).is_none()
                    && (from.area.town, from.area.area) == (to.area.town, to.area.area)
                {
                    to.out.queue_area(&from.identity);
                    to.out
                        .queue_area(&notification(town::USER_AREA, from.area.body()));
                }
            }
        }
    }

    /// 根据连接而非请求正文取得成员所在队伍。
    pub fn find(&self, actor: u16) -> Option<Party> {
        self.parties.get(&self.online.get(&actor)?.party?).copied()
    }
    /// 已选图、加载或进入房间时，所有队员共用同一状态。
    pub fn run(&self, actor: u16) -> Option<&Run> {
        self.runs.get(&self.online.get(&actor)?.party?)
    }
    /// 参考 Snapshot 的城镇可见条件。
    fn available(&self, actor: u16) -> bool {
        !self.is_assault_ghost(actor) && self.pvp_room(actor).is_none() && self.war_room(actor).is_none() && self.online
            .get(&actor)
            .is_some_and(|m| m.solo_observers.is_none() && self.run(actor).is_none())
    }
    /// 活动状态使用 USER_STATE 的批量格式，通知不在同一区域的申请者以及后登录的观察者。
    fn activity(p: Party, state: u8) -> Frame {
        let mut body = vec![p.actors().count() as u8];
        for actor in p.actors() {
            body.extend(actor.to_le_bytes());
            body.push(state);
        }
        notification(town::USER_STATE, body)
    }
    /// 身份只含公开的 USERINFO0。地址只发给四个席位内的成员。
    fn network(&self, party: Party) -> Result<()> {
        let addresses: Vec<_> = party
            .actors()
            .filter_map(|a| {
                // SET_IP 只记录地址。每次发包都使用与 USERINFO 和 REQUEST 相同的最新虚弱值。
                let member = &self.online[&a];
                let mut address = member.address.clone()?;
                address.stamina = member.stamina;
                Some(address)
            })
            .collect();
        if !addresses.is_empty() {
            self.broadcast(
                party,
                &notification(PARTY_IPINFO, PeerAddress::body(&addresses)?),
            );
        }
        Ok(())
    }
    /// 通过已有 Outbox 通知本队，TLS 写入在各自的连接线程中执行。
    pub(super) fn broadcast(&self, party: Party, frame: &Frame) -> Delivery {
        Delivery::send(party.actors().map(|id| &self.online[&id]), frame)
    }

    /// 频道覆盖所有已入场的在线角色，换区、选图和副本不改变连接归属。
    pub(super) fn broadcast_channel(&self, channel: u8, frame: &Frame) -> Delivery {
        Delivery::send(self.by_channel.get(&channel).into_iter().flatten().map(|id|&self.online[id]),frame)
    }

    /// BroadcastOnline 的全服范围只含已选角色。频道喇叭仍走 by_channel。
    pub(super) fn broadcast_online(&self, frame: &Frame) -> Delivery {
        Delivery::send(self.online.values(), frame)
    }

    /// 只从当前频道已选角色查找精确姓名，账号名和其它角色的 UID 不参与匹配。
    fn named(&self, name: &str) -> Result<&Member> {
        self.online
            .values()
            .find(|member| member.name == name)
            .context("角色不在线")
    }

    /// 在 Store 锁内按当前名册确定目标并完成入队，不保留跨会话的角色或队伍引用。
    pub fn send_system_message(&self, target: SystemTarget<'_>, text: &str) -> Result<Delivery> {
        let frame = notification(wire::chat::CHAT, wire::chat::Chat::system_body(text)?);
        let id = match target {
            SystemTarget::Player(name) => return Ok(Delivery::send([self.named(name)?], &frame)),
            SystemTarget::Channel(number) => return Ok(self.broadcast_channel(number, &frame)),
            SystemTarget::Party(id) => id,
            SystemTarget::PartyOf(name) => self.named(name)?.party.context("角色未组队")?,
        };
        let party = self.parties.get(&id).context("队伍不存在")?;
        Ok(self.broadcast(*party, &frame))
    }

    /// 悄悄话、公会发言与附近、队伍共用连接上的两只计时器，离开频道锁前核实发送者。
    pub(super) fn permit_social_chat(&mut self, actor: u16, text: &str) -> bool {
        self.online.get_mut(&actor).is_some_and(|m| m.chat_rate.permit(text, Instant::now()))
    }

    /// 按 Handle_CHAT 分派。地下城附近发言限本队，单人地下城或独占房间只回显本人。
    pub(super) fn chat(
        &mut self,
        actor: u16,
        town: &TownPresence,
        solo_dungeon: bool,
        command: wire::chat::ChatCommand<'_>,
        opcode: u16,
    ) {
        use wire::chat::Channel;
        // 战场保留城镇坐标，普通发言只投给当前房间。公会消息另走跨频道投递。
        if let Some(key) = self.war_room(actor) {
            if command.channel == Channel::Nearby && self.online.get_mut(&actor)
                .is_some_and(|m| m.chat_rate.permit(&command.text, Instant::now())) {
                self.war_send(key, &notification(opcode, command.notification(actor)));
            }
            return;
        }
        // 决斗场保留回城坐标，先按当前席位校验消息类型，再使用共用的发言计时器。
        let room = self.pvp_room(actor).map(|id| &self.rooms[&id]);
        let team = match (room, command.channel) {
            (Some(room), Channel::PvpTeam) => {
                let Some(team) = room.chat_team(actor) else {
                    return;
                };
                Some(team)
            }
            (Some(_), Channel::PvpRoom) | (None, Channel::Party | Channel::Nearby) => None,
            _ => return,
        };
        let dungeon = solo_dungeon || matches!(self.run(actor), Some(Run::Dungeon { .. }));
        let to_party = command.channel == Channel::Party || dungeon;
        let party = self.find(actor);
        let Some(sender) = self.online.get_mut(&actor) else {
            return;
        };
        // 没有队伍或已离开街道时，不可投递的消息不能替换上次实际发送的正文。
        if (to_party && party.is_none() && !dungeon)
            || (room.is_none() && !to_party && !sender.private && !town.contains(actor))
            || !sender.chat_rate.permit(&command.text, Instant::now())
        {
            return;
        }
        let frame = notification(opcode, command.notification(actor));
        if let Some(room) = room {
            if let Some(team) = team {
                for peer in room.actors().filter(|&peer| room.chat_team(peer) == Some(team)) {
                    self.whisper(peer, &frame);
                }
            } else {
                self.room_send(room, &frame);
            }
        } else if to_party && let Some(party) = party {
            self.broadcast(party, &frame);
        } else if dungeon || sender.private {
            sender.out.queue(&frame);
        } else {
            let seated: std::collections::BTreeSet<_> =
                self.rooms.values().flat_map(pvp::Room::actors)
                    .chain(self.war_rooms.values().flat_map(warroom::Room::actors)).collect();
            town.send_to_area_if(actor, &frame, |id| !seated.contains(&id));
        }
    }

    /// 新队与席位更新先登记身份和对等地址，再发布 Citris 版通知 9。
    fn publish(&self, party: Party, mode: u8, target: Option<u16>) -> Result<()> {
        let send = |frame: &Frame| {
            if let Some(target) = target {
                self.online[&target].out.queue(frame);
            } else {
                // 选择地图后仍可能回城。名册的增量必须接在原快照之后，不能中途漏掉建队或解散。
                self.broadcast_channel(self.online[&party.host()].channel, frame);
            }
        };
        if mode != 3 {
            // 后进入频道者需要完整身份；调整原队伍只补新成员，外观变化由 refresh 单独同步。
            let previous=self.parties.get(&party.id);
            for id in party.actors().filter(|id|target.is_some() || previous.is_none_or(|p|p.seat(*id).is_none())){
                send(&self.online[&id].identity);
            }
        }
        if matches!(mode, 0 | 2) && target.is_none() {
            self.network(party)?;
        }
        send(&notification(PARTY_INFO, party.body(mode)));
        if target.is_some() && self.power_up_enabled(party) {
            send(&notification(PARTY_INFO, party.power_up_body(true)));
        }
        Ok(())
    }
    /// 保留 0 和 FFFF，分配未使用的频道队伍编号。
    fn create(&mut self, leader: u16) -> Option<Party> {
        let channel = self.online.get(&leader)?.channel;
        let mut ids = self.ids.lock().unwrap();
        for _ in 1..u16::MAX {
            ids.0 = ids.0 % (u16::MAX - 1) + 1;
            let id = ids.0;
            if let std::collections::btree_map::Entry::Vacant(slot) = ids.1.entry(id) {
                slot.insert(channel);
                return Some(Party {
                    id,
                    title: 0,
                    capacity: 4,
                    leader: 0,
                    members: [Some(leader), None, None, None],
                });
            }
        }
        None
    }
    /// 建队或修改成员时，从一份完整的席位快照派生索引。
    fn commit(&mut self, p: Party, mode: u8) -> Result<u8> {
        for a in p.actors() {
            self.online.get_mut(&a).unwrap().party = Some(p.id);
        }
        if let Some(previous) = self.parties.get(&p.id)
            && (previous.leader != p.leader || previous.actors().any(|a| p.seat(a).is_none()))
        {
            // LeaveLocked 和 ControlMember 重建 PartyIdentity，旧对象上的双向邀请都失效。
            self.invitations
                .retain(|_, inv| inv.source != Some(p.id) && inv.recipient != Some(p.id));
        }
        // 同意其中一份邀请后，不再保留其他指向未组队角色的请求。无队发起者连续邀请多人仍可陆续入队。
        self.invitations.retain(|&(a, b), pending| {
            let source = self.online[&a].party;
            let target = self.online[&b].party;
            pending.recipient == target && !(source.is_some() && target.is_some())
        });
        self.publish(p, mode, None)?;
        self.parties.insert(p.id, p);
        Ok(0)
    }
    /// 申请加入任一成员时转给队长。已有队员均可邀请没有队伍的角色。
    fn invite(&mut self, actor: u16, target: u16, coins: u32) -> u8 {
        if actor == target
            || !self.available(target)
            || self.online[&actor].channel != self.online[&target].channel
        {
            return 3;
        }
        let source = self.find(actor);
        let dest = self.find(target);
        if source.is_some() && dest.is_some() {
            return 18;
        }
        if let Some(p) = source.or(dest)
            && p.actors().count() >= p.capacity.into()
        {
            return 4;
        }
        let recipient = dest.map_or(target, |p| p.host());
        let key = (actor, recipient);
        if self.invitations.contains_key(&key) {
            return 18;
        }
        let from = &self.online[&actor];
        let Some(fatigue) = from.data.fatigue.as_ref() else {
            return 19;
        };
        let out = &self.online[&recipient].out;
        out.queue(&from.identity);
        out.queue(&notification(
            REQUEST,
            Invitation {
                pvp: false,
                war: false,
                source: actor,
                coins,
                fatigue: fatigue.maximum - fatigue.used,
                stamina: from.stamina.into(),
            }
            .body(),
        ));
        self.invitations.insert(
            key,
            Pending {
                room: None,
                expires: Instant::now() + INVITATION_DURATION,
                source: from.party,
                recipient: self.online[&recipient].party,
            },
        );
        0
    }

    /// 一次性消费邀请。无队角色同时邀请多人时，后续同意者可以进入刚建立的队伍。
    fn accept(&mut self, actor: u16, source: u16) -> Result<u8> {
        let key = (source, actor);
        if self.invitations.get(&key).is_some_and(|p| p.room.is_some()) {
            return Ok(19);
        }
        let Some(pending) = self.invitations.remove(&key) else {
            return Ok(19);
        };
        if !self.available(source) {
            return Ok(3);
        }
        let from = self.find(source);
        let to = self.find(actor);
        if from.is_some() && to.is_some() || to.is_some() && pending.recipient.is_none() {
            return Ok(18);
        }
        if pending.source.is_some() && pending.source != self.online[&source].party
            || pending.recipient != self.online[&actor].party
            || to.is_some_and(|p| p.host() != actor)
        {
            return Ok(19);
        }
        let existing = from.or(to);
        let Some(mut p) = existing.or_else(|| self.create(source)) else {
            return Ok(4);
        };
        if p.actors().count() >= usize::from(p.capacity) {
            return Ok(4);
        }
        let Some(seat) = p.members.iter_mut().find(|a| a.is_none()) else {
            return Ok(4);
        };
        *seat = Some(if to.is_some() { source } else { actor });
        let mut body = actor.to_le_bytes().to_vec();
        body.push(0);
        body.extend(u32::from(source).to_le_bytes());
        self.online[&source]
            .out
            .queue(&notification(ACCEPTED, body));
        self.commit(p, if existing.is_some() { 2 } else { 0 })
    }

    /// 退队、断开、返回选角和替换队长时清除依赖旧角色或旧队长的请求。
    fn forget(&mut self, actor: u16) {
        self.invitations
            .retain(|&(a, b), _| a != actor && b != actor);
    }
    /// 不重排余下席位。队长离开时选择第一个有人座位，最后一人离开才销毁。
    fn leave(&mut self, actor: u16) -> Result<u8> {
        self.forget(actor);
        let Some(mut p) = self.find(actor) else {
            return Ok(19);
        };
        let seat = p.seat(actor).context("missing party seat")?;
        p.members[usize::from(seat)] = None;
        self.online.get_mut(&actor).unwrap().party = None;
        if let Some(first) = p.members.iter().position(Option::is_some) {
            if seat == p.leader {
                p.leader = first as u8;
            }
            self.commit(p, 2)
        } else {
            self.parties.remove(&p.id);
            if let Some(round) = self.power_ups.get_mut(&self.online[&actor].channel) {
                round.forget(p.id);
            }
            self.ids.lock().unwrap().1.remove(&p.id);
            self.hell_progress.remove(&p.id);
            self.names.remove(&p.id);
            self.runs.remove(&p.id);
            self.broadcast_channel(
                self.online[&actor].channel,
                &notification(PARTY_INFO, p.body(3)),
            );
            Ok(0)
        }
    }
    /// 同一次组队操作用同一个截止时刻，已经超时的请求不再产生选图状态通知。
    fn expire_invitations(&mut self) {
        let now = Instant::now();
        self.invitations.retain(|_, p| p.expires > now);
    }

    /// 只有认证角色可发起组队操作，选图和加载期间冻结四席名单。
    pub fn command(&mut self, actor: u16, cmd: Command) -> Result<u8> {
        self.expire_invitations();
        match cmd {
            Command::InviteWar(target) => self.war_peer(actor, target, false),
            Command::AcceptWar(source) => self.war_peer(source, actor, true),
            Command::InvitePvp(target) => self.pvp_peer(actor, target, false),
            Command::AcceptPvp(source) => self.pvp_peer(source, actor, true),
            _ if !self.available(actor) => Ok(19),
            Command::Invite(target, coins) => Ok(self.invite(actor, target, coins)),
            Command::Accept(source) => self.accept(actor, source),
            Command::Leave => self.leave(actor),
            Command::SetInfo(title, name, capacity) => {
                if title > 6 || !(1..=4).contains(&capacity) {
                    return Ok(19);
                }
                let old = self.find(actor);
                let Some(mut p) = old.or_else(|| self.create(actor)) else {
                    return Ok(4);
                };
                if p.host() != actor {
                    return Ok(19);
                }
                if p.actors().count() > usize::from(capacity) {
                    return Ok(4);
                }
                p.capacity = capacity;
                p.title = title;
                if name.is_empty() {
                    self.names.remove(&p.id);
                } else {
                    self.names.insert(p.id, name);
                }
                self.commit(p, u8::from(old.is_some()))
            }
            Command::Kick(seat) | Command::ChangeHost(seat) => {
                let Some(mut p) = self.find(actor) else {
                    return Ok(19);
                };
                if p.host() != actor {
                    return Ok(8);
                }
                let Some(&Some(target)) = p.members.get(usize::from(seat)) else {
                    return Ok(4);
                };
                if target == actor {
                    return Ok(18);
                }
                if matches!(cmd, Command::Kick(_)) {
                    self.broadcast(p, &notification(WALKOUT, vec![seat, 0]));
                    self.leave(target)
                } else {
                    self.broadcast(p, &notification(HOST_INFO, vec![seat]));
                    p.leader = seat;
                    self.commit(p, 2)
                }
            }
        }
    }
}

impl PartyRegistry {
    /// 对同一份四席快照核对账号、租约、公开区域和最低等级，再给所有成员提交选图。
    pub fn begin(
        &mut self,
        actor: u16,
        party: Party,
        world: i32,
        minimum: Option<i32>,
        leases: &crate::world::Leases,
        town: &mut TownPresence,
        selection: Vec<Frame>,
    ) -> Result<u8> {
        if party.host() != actor {
            return Ok(8);
        }
        let area = &self.online[&actor].area;
        let mut accounts = std::collections::BTreeSet::new();
        for a in party.actors() {
            let m = &self.online[&a];
            if !self.available(a)
                || m.channel != self.online[&actor].channel
                || m.private
                || !leases.contains(&m.row.id)
                || (m.area.town, m.area.area) != (area.town, area.area)
                || !accounts.insert(m.account)
                || m.expected.is_none()
            {
                return Ok(14);
            }
            if minimum.is_some_and(|min| i32::from(m.row.character.level) < min) {
                return Ok(0x15);
            }
        }
        // 先构造全队详情，全部成功后再离开城镇。
        let details = party
            .actors()
            .map(|a| {
                self.online[&a]
                    .data
                    .local_details()
                    .context("missing member details")?
                    .body()
            })
            .collect::<Result<Vec<_>>>()?;
        for a in party.actors() {
            self.forget(a);
            town.enter_dungeon(a);
        }
        self.runs.insert(party.id, Run::Selecting(world));
        let activity = Self::activity(party, 1);
        self.broadcast_channel(self.online[&actor].channel, &activity);
        for body in details {
            self.broadcast(party, &notification(wire::USERINFO, body));
        }
        self.broadcast(party, &notification(HOST_INFO, vec![party.leader]));
        // ResetSoloHell 只在成功打开单人选图时重置，离队本身不改变累计。
        if party.actors().count() == 1 {
            self.hell_progress.remove(&party.id);
        }
        for frame in selection {
            self.broadcast(party, &frame);
        }
        Ok(0)
    }
    /// 选图返回恢复原位置和活动状态。重发 23 时先恢复身份，避免移动使已移除对象复活。
    pub fn cancel(&mut self, party: Party, town: &mut TownPresence) -> Result<()> {
        if !matches!(self.runs.get(&party.id), Some(Run::Selecting(_))) {
            return Ok(());
        }
        self.restore_area(party,town,false)
    }

    /// 选图取消与 EPLP 全队返回都保留原席位，在同一把频道锁内恢复每个人的门点。
    pub(super) fn restore_area(
        &mut self,
        party: Party,
        town: &mut TownPresence,
        finished: bool,
    ) -> Result<()> {
        self.runs.remove(&party.id);
        let restored = Self::activity(party, 0);
        self.broadcast_channel(self.online[&party.host()].channel, &restored);
        for a in party.actors() {
            let m = &self.online[&a];
            let mut frames = Vec::new();
            town.enter(
                self,
                m.channel,
                &m.area,
                &m.identity,
                m.private,
                m.scope,
                &mut frames,
                &m.out,
            )?;
            for f in frames {
                m.out.queue(&f);
            }
            if finished {
                m.out.queue(&crate::town_presence::user_state(a));
            }
        }
        Ok(())
    }
    /// 按原席位找到首个等级不足的成员。队员离开产生的空席不改变应答中的编号。
    pub fn underlevel_seat(&self, party: Party, entry: &DungeonEntry) -> Option<u8> {
        party
            .actors()
            .find(|a| !entry.script().meets_level(self.online[a].row.character.level))
            .and_then(|actor| party.seat(actor))
    }
    /// 只抽取一次房间，地图和种子随通知 28、29 原样分发。
    pub fn load(
        &mut self,
        party: Party,
        entry: DungeonEntry,
        combat: crate::dungeon::Combat,
        frames: &[Frame],
    ) -> Result<()> {
        ensure!(entry.phase() == EntryPhase::Loading, "missing party room");
        let mut pending = BTreeMap::new();
        for a in party.actors() {
            pending.insert(
                a,
                self.online[&a]
                    .expected
                    .context("missing party loading values")?,
            );
        }
        // 全队首房已经通过入场校验。逐席清除待确认与生效中的城镇变身，回城不恢复。
        for actor in party.actors() {
            let member = self.online.get_mut(&actor).context("missing party member")?;
            if let Some(costume) = member.row.costume.take() {
                member.growth_pending = true;
                if costume.confirmed {
                    member.identity = member.row.costume_identity(actor, &member.identity)?;
                    member.out.queue(&member.identity);
                }
            }
        }
        self.runs.insert(
            party.id,
            Run::Dungeon {
                entry: Box::new(entry),
                combat: Box::new(combat),
                pending,
            },
        );
        for frame in frames {
            self.broadcast(party, frame);
        }
        Ok(())
    }
    /// 全队共享已生成的怪物、房间访问记录和领主检查。
    pub(super) fn battle(
        &mut self,
        party: Party,
    ) -> Option<(&mut DungeonEntry, &mut crate::dungeon::Combat)> {
        let Run::Dungeon { entry, combat, .. } = self.runs.get_mut(&party.id)? else {
            return None;
        };
        Some((entry, combat))
    }
    /// 切换地图后按存活连接重新冻结本次加载资料。
    pub(super) fn wait_room(&mut self, party: Party) -> Result<()> {
        let Some(Run::Dungeon { pending, .. }) = self.runs.get_mut(&party.id) else {
            anyhow::bail!("party left dungeon")
        };
        for actor in party.actors() {
            pending.insert(
                actor,
                self.online[&actor]
                    .expected
                    .context("missing party snapshot")?,
            );
        }
        Ok(())
    }

    /// 只接受本连接的一次有效加载值。最后一人确认或离线后解除加载等待。
    pub fn finish(&mut self, actor: u16, body: &[u8], mask: &mut Option<u32>) -> Result<()> {
        let party = self.find(actor).context("missing party")?;
        let Some(Run::Dungeon { pending, .. }) = self.runs.get_mut(&party.id) else {
            anyhow::bail!("unexpected FINISH_LOADING")
        };
        let command = wire::dungeon::FinishLoading::parse(body)?;
        ensure!(
            pending
                .get(&actor)
                .and_then(|expected| expected.mask(&command))
                .is_some_and(|m| *mask.get_or_insert(m) == m),
            "invalid party loading values"
        );
        pending.remove(&actor);
        self.release(party)
    }
    /// 72 和 73 通过同一条有序队列放行所有在线席位，73 后再按同一截止时间逐人安排自动领取。
    pub(super) fn release_selection(&mut self, party: Party) {
        let Some((_, combat)) = self.battle(party) else { return };
        let Some(frame) = combat.release_selection(party.members) else { return };
        let deadline = combat.selection_deadline();
        self.broadcast(party, &frame);
        if let Some(at) = deadline {
            for actor in party.actors() {
                self.online[&actor].out.schedule_settlement(at);
            }
        }
    }

    /// 只有从 Loading 到 Ready 的一次转换会产生 30。
    fn release(&mut self, party: Party) -> Result<()> {
        if let Some(Run::Dungeon {
            entry,
            pending,
            combat,
        }) = self.runs.get_mut(&party.id)
            && pending.is_empty()
            && entry.phase() == EntryPhase::Loading
        {
            let done = entry.release_loading()?;
            combat.started = Some(Instant::now());
            combat.room_members = Some(party.members);
            self.broadcast(party, &done);
        }
        Ok(())
    }
    /// 地下城沿用最后一次由城镇移动确认的位置，不能相信回城请求提供的落点。
    pub(super) fn return_area(&self, actor: u16) -> Result<AreaState> {
        Ok(self
            .online
            .get(&actor)
            .context("missing town member")?
            .area
            .clone())
    }

    /// 一人留下时保留原队伍。多人中途放弃只撤下本人，房主及加载等待沿用离线处理。
    pub(super) fn leave_challenge(&mut self, actor: u16, town: &mut TownPresence) -> Result<()> {
        if let Some(p) = self.find(actor) {
            if p.actors().count() == 1 {
                self.runs.remove(&p.id);
                self.broadcast_channel(self.online[&actor].channel, &Self::activity(p, 0));
            } else {
                self.leave_run(actor, town)?;
            }
        } else {
            self.solo(actor, false);
        }
        Ok(())
    }

    /// 离开共享挑战先移除待确认席位，再发布新队长及加载结果。
    fn leave_run(&mut self, actor: u16, town: &mut TownPresence) -> Result<()> {
        if let Some(party) = self.find(actor) {
            if let Some(Run::Dungeon {
                pending, combat, ..
            }) = self.runs.get_mut(&party.id)
            {
                combat.release_master(actor);
                pending.remove(&actor);
            }
            self.leave(actor)?;
            if let Some(&remaining) = self.parties.get(&party.id) {
                // 先摘除离线席位，取消选图时只恢复留在频道里的角色。
                self.cancel(remaining, town)?;
                // PartyRun 失去原房主后，向剩余角色通知新房主的原席位，先于加载放行。
                if party.host() == actor
                    && matches!(self.runs.get(&party.id), Some(Run::Dungeon { .. }))
                {
                    self.broadcast(remaining, &notification(HOST_INFO, vec![remaining.leader]));
                }
                self.release(remaining)?;
                self.release_selection(remaining);
                if let Some((entry, combat)) = self.battle(remaining)
                    && let Some(at) = combat.death_settlement(entry, remaining.members, Instant::now())
                {
                    self.schedule_dungeon_settlement(remaining.members, at);
                }
            }
        }
        Ok(())
    }

    /// 只有断线和退选角才注销频道成员。
    pub fn disconnect(&mut self, actor: u16, town: &mut TownPresence) -> Result<()> {
        self.exit_war(actor, Instant::now())?;
        self.exit_pvp(actor)?;
        let was_member = self.find(actor).is_some();
        self.leave_run(actor, town)?;
        self.leave_town(actor, town, was_member);
        self.assault_returns.remove(&actor);
        self.ghosts.remove(&actor);
        if let Some(m)=self.online.remove(&actor)
            && let Some(ids)=self.by_channel.get_mut(&m.channel){
            ids.remove(&actor);
        }
        Ok(())
    }

    /// 离开街道时清理观察者与邀请。单人进图仍是频道成员，只有断开或返回选角才注销。
    pub(super) fn leave_town(&mut self, actor: u16, town: &TownPresence, was_member: bool) {
        if let Some(m) = self.online.get(&actor) {
            // 同街道由 TownPresence.leave 发送。其他区域也可能持有本角色的频道名册或待答复请求。
            let gone = notification(town::CITRIS_NOTIFICATION_6, actor.to_le_bytes().to_vec());
            for (&id, peer) in &self.online {
                let same_area = !m.private
                    && !peer.private
                    && m.scope == peer.scope
                    && (m.area.town, m.area.area) == (peer.area.town, peer.area.area);
                if id != actor
                    && m.channel == peer.channel
                    && (!same_area || !town.contains(actor) || !town.contains(id))
                    && (m.pvp_channel || was_member
                        || self.invitations.contains_key(&(actor, id))
                        || m.solo_observers
                            .as_ref()
                            .is_some_and(|ids| ids.contains(&id)))
                {
                    peer.out.queue(&gone);
                }
            }
        }
        self.forget(actor);
        if let Some(observers) = self
            .online
            .get_mut(&actor)
            .and_then(|m| m.solo_observers.as_mut())
        {
            // 保持 Some 表示仍在单人选图或副本中，不能参与城镇邀请。
            observers.clear();
        }
        for peer in self.online.values_mut() {
            if let Some(ids) = &mut peer.solo_observers {
                ids.remove(&actor);
            }
        }
    }
}
