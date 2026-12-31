//! 城镇交互、频道队伍名册和本机队伍状态。跨地图保存名册，虚拟角色仍归当前区域所有。
use crate::global::window::SetEnableControl;
use super::*;
use crate::game_ui::{GaugeValue, PlayerStatus};
use dnf_protocol::{
    party::*,
    peer_network::{PARTY_IPINFO, PeerAddress},
    player::CurrentCharacterInfo,
    town,
};
use std::collections::{BTreeSet, VecDeque};

mod bar_layout;
mod player_bar;
pub(super) use player_bar::{BASE, PlayerBar};

const COMMUNITY: &str = "interface/community.img";
const PAGE_SIZE: usize = 7;

#[derive(Clone, Copy, Serialize, PartialEq)]
enum Dropdown {
    Title,
    Capacity,
}

#[derive(Default, Serialize)]
pub(super) struct PartyUi {
    pub hell_percent: u32,
    pub list: BTreeMap<u16, Party>,
    pub connected: bool,
    pub(super) keep: bool,
    #[serde(skip)]
    kicked: Option<u16>,
    pub own: Option<Party>,
    #[serde(skip)]
    pub characters: BTreeMap<u16, Character>,
    #[serde(skip)]
    pub(super) inspecting: Option<(u16, String)>,
    #[serde(skip)]
    pub(super) profiles: BTreeMap<u16, dnf_protocol::player::PublicProfile>,
    /// 频道身份与对等通知异步到达，按角色及新旧等级配对，只显示一次。
    #[serde(skip)]
    level_changes: BTreeMap<(u16, u8, u8), bool>,
    #[serde(skip)]
    stamina: BTreeMap<u16, u16>,
    menu: Option<(u16, [i32; 2])>,
    visible: bool,
    dropdown: Option<Dropdown>,
    edit: Option<(u8, u8)>,
    pub draft: Option<String>,
    pub(super) busy: BTreeSet<u16>,
    page: usize,
    details: Option<u16>,
    #[serde(skip)]
    invitations: VecDeque<(Invitation, Instant)>,
    #[serde(skip)]
    pub info: Option<Frame>,
    #[serde(skip)]
    pub host: Option<u8>,
}

/// CF8E60 安装连续六个编号。426191 的零号标题固定使用 272。
fn title(assets: &Assets, kind: u8) -> Result<&str> {
    assets.strings.getStr(if kind == 0 {
        0x272
    } else {
        0x1aa + i32::from(kind) - 1
    })
}
impl PartyUi {
    /// 副本只显示队员命令菜单，不开放城镇的队伍编辑。
    pub(super) fn menu_open(&self) -> bool {
        self.menu.is_some()
    }

    /// 离开可见范围或 ActorId 被另一个角色复用时，旧查询和已显示的资料一同失效。
    fn forget_inspection(&mut self, ui: &mut crate::game_ui::GameUi, id: u16) -> Result<bool> {
        if self.inspecting.as_ref().is_some_and(|(target, _)| *target == id) {
            self.inspecting = None;
        }
        ui.close_inspection(Some(id))
    }

    /// 9B697C 在首次点入预设标题时清空提示，输入后再次定位光标不删除正文。
    pub fn focus_name(&mut self, scene: &mut Scene) -> Result<()> {
        if self.edit.is_some() && self.draft.is_none() {
            self.draft = Some(String::new());
            let id = scene.find("party-title")?;
            scene.states[id.index()]
                .editor
                .as_mut()
                .context("party name editor missing")?
                .replace("");
        }
        Ok(())
    }
    /// 收到队伍名册但成员已在地下城时保留列表行，不能再向队长申请。
    fn joinable(&self, party: Party) -> bool {
        party.actors().count() < usize::from(party.capacity)
            && !party.actors().any(|a| self.busy.contains(&a))
    }
    /// 第一条尚未超时的邀请保持到接受、关闭或来源角色退出。
    pub fn invitation(&self) -> Option<Invitation> {
        self.invitations.front().map(|v| v.0)
    }
    /// 429871 的房主席位用于地下城对象控制，不修改队伍窗口中的队长。
    pub(super) fn dungeon_party(&self) -> Option<Party> {
        let mut party = self.own?;
        if let Some(seat) = self.host
            && party
                .members
                .get(usize::from(seat))
                .is_some_and(Option::is_some)
        {
            party.leader = seat;
        }
        Some(party)
    }

    /// 403CD0 按频道传来的原席位查找角色，空席和越界席位均无对应角色。
    pub(super) fn actor_at(&self, seat: u8) -> Option<u16> {
        self.own?.members.get(usize::from(seat)).copied().flatten()
    }

    /// 选图、键盘和鼠标使用同一队长判断。
    pub fn can_select(&self, actor: u16) -> bool {
        self.own.is_none_or(|p| p.host() == actor)
    }
    /// 保留单人队伍和组队邀请共用问答窗口。
    pub fn asking(&self) -> bool {
        self.keep || self.invitation().is_some()
    }
    /// 模态窗口出现时阻止将操作继续传给地图。
    pub fn blocked(&self) -> bool {
        self.visible || self.asking() || self.menu.is_some()
    }
    /// 9542F2、队伍信息键和切换场景共用同一组名单子窗口。
    fn set_list_visible(&mut self, visible: bool) {
        self.dropdown = None;
        self.visible = visible;
        self.details = None;
        self.menu = None;
        self.edit = None;
        self.draft = None;
    }
    /// 导航和快捷键均可再次关闭队伍信息。
    pub(super) fn toggle_list(&mut self) {
        self.set_list_visible(!self.visible);
    }
    /// 离开城镇时撤销名单、编辑稿和未答复的请求，保留频道名册与角色资料。
    pub(super) fn close_town_windows(&mut self) {
        self.set_list_visible(false);
        self.keep = false;
        self.invitations.clear();
    }
    /// 组队创建、成员增删、改名、解散分别处理，非本队的广播不切换本地网络座位。
    fn apply(&mut self, actor: u16, update: Update) -> Result<()> {
        let previous = self.list.get(&update.id).copied();
        if update.mode == 3 {
            self.list.remove(&update.id);
        } else if update.mode != 5 {
            let old = self.list.get(&update.id).copied();
            // 单独抵达的座位通知可建立对等连接，但缺少标题和容量时不能创建列表行。
            if old.is_none() && update.mode != 0 {
                return Ok(());
            }
            let (title, capacity) = update
                .info
                .or(old.map(|p| (p.title, p.capacity)))
                .context("missing party header")?;
            let (members, leader) = update
                .seats
                .or(old.map(|p| (p.members, p.leader)))
                .context("missing party seats")?;
            self.list.insert(
                update.id,
                Party {
                    id: update.id,
                    title,
                    capacity,
                    members,
                    leader,
                },
            );
        }
        let current = self.list.get(&update.id).copied();
        if let Some(old) = previous
            && current.is_none_or(|new| {
                new.leader != old.leader || old.actors().any(|a| new.seat(a).is_none())
            })
        {
            self.invitations
                .retain(|(i, _)| old.seat(i.source).is_none() && old.seat(actor).is_none());
        }
        if let Some((target, _)) = self.menu
            && previous.and_then(|p| p.seat(target)) != current.and_then(|p| p.seat(target))
        {
            self.menu = None;
        }
        if self.details.is_some_and(|id| !self.list.contains_key(&id)) {
            self.details = None;
        }
        self.page = self.page.min(self.list.len().saturating_sub(1) / PAGE_SIZE);
        let before = self.own;
        self.own = self
            .list
            .values()
            .find(|p| p.seat(actor).is_some())
            .copied();
        if self.own != before {
            if self.own.map(|p| p.members) != before.map(|p| p.members) {
                self.connected = false;
            }
            self.menu = None;
            self.edit = None;
            self.details = None;
            // 同一队伍刷新席位时保留通知 26 指定的房主，原角色离开后才退回当前队长。
            self.host = self.own.map(|p| {
                self.host
                    .filter(|seat| {
                        before.is_some_and(|old| {
                            old.id == p.id
                                && old.members[*seat as usize].is_some()
                                && old.members[*seat as usize] == p.members[*seat as usize]
                        })
                    })
                    .unwrap_or(p.leader)
            });
            self.dropdown = None;
            if self.own.map(|p| p.id) != before.map(|p| p.id) {
                self.invitations.clear();
            }
        }
        if let Some(p) = self.own {
            self.invitations.retain(|(i, _)| {
                p.host() == actor
                    && !self
                        .list
                        .values()
                        .any(|other| other.seat(i.source).is_some())
            });
        }
        Ok(())
    }
    /// 9440EA..9441B1 对升级使用编号 1F6。只有频道身份可更新等级，队员不能伪造他人的成长。
    pub(super) fn level_change(
        &mut self,
        assets: &Assets,
        ui: &mut crate::game_ui::GameUi,
        actor: u16,
        previous: u8,
        level: u8,
        from_peer: bool,
    ) -> Result<bool> {
        if previous == 0
            || level <= previous
            || level > dnf_game::character::experience::CHARACTER_LEVEL_LIMIT
            || self.own.is_none_or(|party| party.seat(actor).is_none())
        {
            return Ok(false);
        }
        let Some(character) = self.characters.get(&actor) else {
            return Ok(false);
        };
        let key = (actor, previous, level);
        if self.level_changes.get(&key) == Some(&!from_peer) {
            self.level_changes.remove(&key);
            ui.chatting.level_notice(assets, &character.name, level)?;
            return Ok(true);
        }
        if !from_peer || character.level < level {
            self.level_changes.insert(key, from_peer);
        }
        Ok(false)
    }

    /// 每次消费前核对帧种类。其他角色资料仅供发起邀请、队伍信息和入场使用。
    pub fn receive(
        &mut self,
        assets: &Assets,
        lobby: &pvp::Lobby,
        actor: u16,
        f: &Frame,
        audio: &mut crate::audio::SceneAudio,
        ui: &mut crate::game_ui::GameUi,
        modal: &mut Option<Modal>,
    ) -> Result<bool> {
        if f.kind != 0 {
            return Ok(false);
        }
        match f.opcode {
            town::CITRIS_NOTIFICATION_4 | town::CITRIS_NOTIFICATION_33 => {
                // 4257B1 只更新本机体力。425816 在收到 100 时播放，与 SP 和等级提示分开。
                let [stamina] = f.body.as_slice() else {
                    anyhow::bail!("invalid stamina notification");
                };
                self.stamina.insert(actor, u16::from(*stamina));
                if f.opcode == town::CITRIS_NOTIFICATION_4 && *stamina == 100 {
                    audio.play("STAMINA_RECOVER");
                }
                return Ok(self.visible || self.own.is_some());
            }
            dnf_protocol::USERINFO if f.body.first() == Some(&0) => {
                let mut refresh = self.visible;
                let mut profiles = BTreeMap::new();
                let users = CurrentCharacterInfo::read_users(&f.body, |id, profile| {
                    profiles.insert(id, profile);
                })?;
                for (id, (user, stamina)) in users {
                    if id == actor {
                        ui.personal.profile = profiles[&id];
                    } else {
                        self.profiles.insert(id, profiles[&id]);
                    }
                    refresh |= self.own.is_some_and(|p| p.seat(id).is_some());
                    let level = user.level;
                    if self.characters.get(&id).is_some_and(|old| old.name != user.name) {
                        refresh |= self.forget_inspection(ui, id)?;
                    }
                    if let Some(old) = self.characters.insert(id, user)
                        && id != actor
                        && old.level != level
                    {
                        refresh |= self.level_change(assets, ui, id, old.level, level, false)?;
                    }
                    self.stamina.insert(id, stamina.into());
                }
                return Ok(refresh);
            }
            PARTY_IPINFO => {
                // 427092 先于 PARTY_INFO 到达时，仍按 ActorId 更新，不能按报文行序写入座位。
                for peer in PeerAddress::parse(&f.body)? {
                    self.stamina.insert(peer.actor_id, peer.stamina.into());
                }
                return Ok(self.own.is_some());
            }
            REQUEST => {
                let invite = Invitation::parse(&f.body)?;
                if assets.options.game.0[if invite.pvp { 7 } else { 6 }] != 0 {
                    return Ok(true);
                }
                if invite.pvp {
                    if lobby.inviting_room(invite.source).is_none() || !self.characters.contains_key(&invite.source) {
                        return Ok(false);
                    }
                    audio.play("POP_UP");
                } else {
                    self.stamina.insert(invite.source, invite.stamina);
                }
                self.menu = None;
                self.invitations.retain(|(i, _)| i.source != invite.source);
                self.invitations.push_back((invite, Instant::now()));
            }
            ACCEPTED => {
                let mut r = dnf_protocol::Reader::new(&f.body);
                let peer = r.u16()?;
                let kind = r.u8()?;
                ensure!(
                    matches!(kind, 0 | 2) && r.u32()? == u32::from(actor),
                    "unexpected party response"
                );
                r.finish()?;
                // 425F4F 类型 2 直接返回，入席由房间通知更新。
                if kind == 2 {
                    return Ok(false);
                }
                if let Some(who) = self.characters.get(&peer) {
                    ui.chatting
                        .party_notice(assets.strings.getStr(0x270)?.replace("%s", &who.name));
                }
            }
            PARTY_INFO => {
                let old = self.own;
                let prompt = (self.invitations.len(), self.menu);
                let mut kicked = None;
                for update in Update::parse(&f.body)? {
                    if old.is_some_and(|p| p.id == update.id) && matches!(update.mode, 2 | 3) {
                        kicked = self.kicked.take();
                    }
                    self.apply(actor, update)?;
                }
                if let Some(previous) = old {
                    for id in previous.actors() {
                        if self.own.is_none_or(|p| p.seat(id).is_none()) {
                            self.forget_inspection(ui, id)?;
                        }
                    }
                }
                self.level_changes
                    .retain(|&(id, _, _), _| self.own.is_some_and(|p| p.seat(id).is_some()));
                // 426535、426732、4268DC 按本队席位变化发声，每个方向只播一次，移交或改名不播。
                if old.is_some_and(|p| {
                    p.actors()
                        .any(|id| self.own.is_none_or(|q| q.seat(id).is_none()))
                }) {
                    audio.play("PARTY_LEAVE");
                }
                if let Some(p) = self.own {
                    let prior = old.filter(|v| v.id == p.id);
                    // 4266A0、426850 逐席保留全部成员变化，音效每个方向只播放一次。
                    if let Some(previous) = prior {
                        for id in previous
                            .actors()
                            .filter(|&a| p.seat(a).is_none() && kicked != Some(a))
                        {
                            if let Some(who) = self.characters.get(&id) {
                                ui.chatting.party_notice(
                                    assets.strings.getStr(0x275)?.replace("%s", &who.name),
                                );
                            }
                        }
                    }
                    let mut joined = false;
                    for id in p
                        .actors()
                        .filter(|&a| a != actor && prior.is_none_or(|v| v.seat(a).is_none()))
                    {
                        if let Some(who) = self.characters.get(&id) {
                            joined = true;
                            ui.chatting.party_notice(
                                assets.strings.getStr(0x276)?.replace("%s", &who.name),
                            );
                        }
                    }
                    if joined {
                        audio.play("PARTY_JOIN");
                    }
                    if p.actors().count() > 1 {
                        self.keep = false;
                    } else if prior.is_some_and(|v| v.actors().count() > 1) {
                        self.keep = true;
                    }
                } else {
                    self.keep = false;
                }
                if let Some(old) = old
                    && kicked != Some(actor)
                    && self.own.is_none()
                {
                    ui.chatting.party_notice(
                        assets
                            .strings
                            .getStr(if self.list.contains_key(&old.id) {
                                0x274
                            } else {
                                0x273
                            })?
                            .to_owned(),
                    );
                }
                if old == self.own && !self.visible && prompt == (self.invitations.len(), self.menu)
                {
                    return Ok(false);
                }
            }
            HOST_INFO => {
                let &[seat] = f.body.as_slice() else {
                    anyhow::bail!("invalid HOST_INFO")
                };
                ensure!(
                    self.own.is_some_and(|p| p
                        .members
                        .get(usize::from(seat))
                        .is_some_and(Option::is_some)),
                    "empty host seat"
                );
                self.host = Some(seat);
            }
            WALKOUT => {
                let &[seat, reason] = f.body.as_slice() else {
                    anyhow::bail!("invalid walkout")
                };
                // 426C4C、426D1E 按原因选择变更前的名册，本人用窗口 43，其他成员收到带姓名的系统消息。
                let index = usize::from(seat);
                let (member, key, category) = match reason {
                    0 | 1 => {
                        let Some(id) = self.own.and_then(|p| p.members.get(index).copied().flatten())
                        else {
                            return Ok(false);
                        };
                        self.kicked = Some(id);
                        (id, 631 + i32::from(reason), 22)
                    }
                    WALKOUT_PVP_KICK | WALKOUT_PVP_NETWORK => {
                        let Some(s) = lobby.current().and_then(|room| room.seats.changes.get(index))
                            .filter(|s| s.actor != dnf_protocol::pvp::EMPTY)
                        else {
                            return Ok(false);
                        };
                        (s.actor, if reason == WALKOUT_PVP_KICK { 635 } else { 636 }, 23)
                    }
                    _ => return Ok(false),
                };
                if member == actor {
                    *modal = Some(Modal::Notice {
                        message: assets.strings.getStr(key)?.to_owned(),
                    });
                } else if let Some(who) = self.characters.get(&member) {
                    let line = assets.strings.getStr(key + 2)?.replacen("%s", &who.name, 1);
                    ui.chatting.system_notice(category, line);
                }
            }
            town::USER_AREA => {
                let id = town::AreaState::parse(&f.body)?.actor_id;
                if id == actor || self.menu.is_some_and(|(a, _)| a == id) {
                    return Ok(self.menu.take().is_some());
                }
                return Ok(false);
            }
            town::USER_STATE => {
                let before = (self.invitations.len(), self.menu);
                for (id, state) in town::user_states(&f.body)? {
                    if matches!(state, 0 | 5 | 6 | 7) {
                        self.busy.remove(&id);
                    } else {
                        self.busy.insert(id);
                        self.invitations.retain(|(i, _)| i.source != id);
                        if self.menu.is_some_and(|(target, _)| target == id) {
                            self.menu = None;
                        }
                    }
                }
                return Ok(self.visible || before != (self.invitations.len(), self.menu));
            }
            town::CITRIS_NOTIFICATION_6 => {
                let gone = u16::from_le_bytes(f.body.as_slice().try_into()?);
                self.busy.remove(&gone);
                self.invitations.retain(|i| i.0.source != gone);
                if self.menu.is_some_and(|(a, _)| a == gone) {
                    self.menu = None;
                }
                if !self.list.values().any(|p| p.seat(gone).is_some()) {
                    self.characters.remove(&gone);
                    self.profiles.remove(&gone);
                    self.stamina.remove(&gone);
                }
                if self.own.is_none_or(|party| party.seat(gone).is_none()) {
                    self.forget_inspection(ui, gone)?;
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
    /// 先分派已绘制问题的点击，再让下一份邀请接替。避免超时帧里一键误接下一人。
    pub fn expire(&mut self) -> bool {
        let count = self.invitations.len();
        self.invitations
            .retain(|i| i.1.elapsed() < INVITATION_DURATION);
        count != self.invitations.len()
    }
    /// A72FAD..A73515 的城镇菜单按本机、对象和队伍关系排列。A58A00 只检查四个实席。
    fn menu_rows(&self, actor: u16, target: u16, dungeon: bool) -> Vec<(&'static str, &'static str, [i32; 4])> {
        let popup = "interface/popup.img";
        let mut rows = Vec::new();
        if dungeon {
            if self.own.is_none_or(|p| p.seat(target).is_none()) {
                return rows;
            }
        } else if self.own.is_some_and(|p| p.seat(target).is_some()) {
            // A7331D 先加入动作 2（本人退出），再由队长追加动作 3 和 13。
            rows.push(("party-menu-leave", popup, [38, 39, 40, 38]));
            if actor != target && self.can_select(actor) {
                rows.push(("party-kick", popup, [106, 107, 106, 106]));
                rows.push(("party-host", "interface/popup02.img", [3, 4, 5, 3]));
            }
        } else if target != actor && !self.busy.contains(&target) {
            if self.list.values().any(|p| p.seat(target).is_some()) {
                if self.own.is_none() {
                    rows.push(("party-request", popup, [30, 31, 32, 30]));
                }
            } else if self.own.is_none_or(|p| p.members.contains(&None)) {
                rows.push(("party-request", popup, [33, 34, 35, 33]));
            }
        }
        if target != actor {
            rows.push(("party-inspect", "interface/popup02.img", [0, 1, 2, 0]));
        }
        rows
    }

    /// 95392F、953A9E 使用与悬停相同的拾取。A743B9 在成功打开时播放一次，重绘时不重放。
    pub fn pointer(&mut self, scene: &mut Scene, actor: u16) -> bool {
        let closed = std::mem::take(&mut scene.dismiss_popup) && self.menu.take().is_some();
        if let Some((target, pos)) = scene.town_click.take()
            && !self.blocked()
            && !closed
            && self.characters.contains_key(&target)
            && !self.menu_rows(actor, target, false).is_empty()
        {
            self.menu = Some((target, pos));
            scene.audio.play("COMMAND_SHOW");
            return true;
        }
        closed
    }
    /// A6FC00 加载 Popup 与 Popup02，A6FB66 以 21 像素为行高，命令号走 A6E4A8 表。
    fn menu(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        actor: u16,
        target: u16,
        pos: [i32; 2],
        dungeon: bool,
        waiting: bool,
    ) -> Result<()> {
        let Some(user) = self.characters.get(&target) else {
            return Ok(());
        };
        let popup = "interface/popup.img";
        let mut rows = self.menu_rows(actor, target, dungeon);
        if waiting {
            rows.retain(|row| row.0 != "party-request");
        }
        let rect @ [x, y, width, _] = bar_layout::menu_rect(scene, pos, rows.len());
        let title_width = bar_layout::name_width(scene, width - 20);
        scene.begin_modal();
        layout::image(scene, assets, "party-menu", popup, 103, [x, y])?;
        // A6D973、A6D9F0 在同一个 18×18 矩形内取头像，标题使用 A70DE6 的普通白字。
        Self::face(
            scene,
            assets,
            user,
            "party-target-face",
            [x + 2, y + 2, 18, 18],
            scene.town_bodies.iter().any(|user| user.actor == target),
        )?;
        layout::text(
            scene,
            assets,
            font,
            "party-target",
            &user.name,
            [x + 20, y + 6, i32::from(title_width), 13],
            [255; 4],
        )?;
        for (i, (name, path, frames)) in rows.into_iter().enumerate() {
            let id = scene.add_control(
                Control::new(
                    name,
                    [x, y + 21 * (i as i32 + 1)],
                    P::Button(Button {
                        path: path.into(),
                        frames,
                    }),
                )?,
                assets,
            )?;
            scene.set_button_audio(id, "COMMAND_SELECT", None)?;
        }
        // 菜单按下和释放之间城镇仍会重绘，按目标身份保留同一个弹窗的捕获。
        scene.register_window(
            scene.id(scene.modal_start)?,
            u64::from(target),
            rect,
            [0; 4],
            true,
        )
    }
    /// 邀请人离房、开战或本人已入房时撤销尚未答复的邀请。
    pub(super) fn sync_pvp_invites(&mut self, lobby: &pvp::Lobby) {
        self.invitations.retain(|(i, _)| !i.pvp || lobby.inviting_room(i.source).is_some());
    }

    /// 根据请求来源的职业、成长名称、复活币、疲劳和虚弱值填入原版带参数词条。
    fn prompt(&self, assets: &Assets, inv: Invitation, lobby: &pvp::Lobby) -> Result<String> {
        let who = self
            .characters
            .get(&inv.source)
            .context("missing party applicant")?;
        if inv.pvp {
            let room = lobby.inviting_room(inv.source).context("missing invitation room")?;
            return Ok(assets.strings.getStr(1141)?.replacen("%s", &who.name, 1)
                .replacen("%s", &pvp::room_title(room, assets)?, 1));
        }
        let job = assets.job_title(who)?;
        let dest = self.list.values().find(|p| p.seat(inv.source).is_some());
        let name = dest
            .map(|p| title(assets, p.title))
            .transpose()?
            .unwrap_or_default();
        let text = assets
            .strings
            .getStr(if dest.is_some() { 0x1037 } else { 0x1036 })?
            .replacen("%d", &who.level.to_string(), 1)
            .replacen("%s", &job, 1)
            .replacen("%s", &who.name, 1)
            .replacen("%d", &inv.coins.to_string(), 1)
            .replacen("%d", &inv.fatigue.to_string(), 1)
            .replacen("%d", &inv.stamina.to_string(), 1)
            .replace("%%", "%")
            .replacen("%s", name, 1);
        Ok(format!(
            "{}\n{}",
            text,
            assets
                .strings
                .getStr(if dest.is_some() { 0x59e3 } else { 0x59e2 })?
        ))
    }
    /// 9B7000 的标题和人数分别有六项和三项。点击正文用原 Community 图像的悬停帧。
    fn create(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        preset: u8,
        capacity: u8,
    ) -> Result<()> {
        let heading = assets
            .strings
            .getStr(if self.own.is_some() { 0x5308 } else { 0x5304 })?
            .to_owned();
        let [x, y, w, h] =
            crate::dialog::frame(scene, assets, font, &heading, [19, 7], "party-close")?;
        layout::image(scene, assets, "party-form", COMMUNITY, 133, [x + 1, y + 12])?;
        for (key, caption, point, dropdown) in [
            (
                "party-title",
                title(assets, preset)?.to_owned(),
                [x + 41, y + 16],
                [x + 211, y + 13],
            ),
            (
                "party-count",
                capacity.to_string(),
                [x + 46, y + 39],
                [x + 61, y + 36],
            ),
        ] {
            if key == "party-title" {
                let id = scene.add_control(
                    Control::new(
                        key,
                        point,
                        P::EditBox(EditBox {
                            background: None,
                            size: [NAME_WIDTH as i32, 16],
                            max_units: NAME_LIMIT as u32,
                            text_width_limit: NAME_WIDTH,
                            string_id: 0,
                        }),
                    )?,
                    assets,
                )?;
                scene.set_text(id, self.draft.as_deref().unwrap_or(&caption), font)?;
            } else {
                layout::text(
                    scene,
                    assets,
                    font,
                    key,
                    &caption,
                    [point[0], point[1], 180, 13],
                    [255; 4],
                )?;
            }
            scene.add_control(
                Control::new(
                    format!("{key}-toggle"),
                    dropdown,
                    P::Button(Button {
                        path: layout::COMMON.into(),
                        frames: [59, 60, 61, 62],
                    }),
                )?,
                assets,
            )?;
        }
        layout::numbered_button(
            scene,
            assets,
            font,
            "party-save",
            0x5398,
            [x + (w - 56) / 2, y + h - 23],
            12,
        )?;
        if let Some(menu) = self.dropdown {
            let (range, key, top, base, hover) = match menu {
                Dropdown::Title => (1..=6, "party-preset", 29, 134, 137),
                Dropdown::Capacity => (2..=4, "party-capacity", 52, 135, 138),
            };
            for (row, i) in range.enumerate() {
                let text = match menu {
                    Dropdown::Title => title(assets, i)?.to_owned(),
                    Dropdown::Capacity => i.to_string(),
                };
                let id = scene.add_control(
                    Control::new(
                        format!("{key}-{i}"),
                        [x + 37, y + top + 18 * row as i32],
                        P::TextButton {
                            button: Button {
                                path: COMMUNITY.into(),
                                frames: [base, hover, hover, base],
                            },
                            string_id: 0,
                        },
                    )?,
                    assets,
                )?;
                scene.set_text(id, &text, font)?;
                if menu == Dropdown::Capacity
                    && self
                        .own
                        .is_some_and(|p| p.actors().count() > usize::from(i))
                {
                    SetEnableControl(scene, id, false)?;
                }
            }
        }
        // 以原创建窗口 8 为控件所有者，在地图重绘期间保留光标、输入法预编辑和按下状态。
        scene.register_window(scene.id(scene.modal_start)?, 8, [x, y, w, h], [0; 4], true)
    }
    /// CNUser 虚表 +4 在角色可用时裁剪 Waiting 第零帧，否则居中绘制职业默认头像。
    pub(super) fn face(
        scene: &mut Scene,
        assets: &mut Assets,
        who: &Character,
        key: &str,
        rect: [i32; 4],
        visible: bool,
    ) -> Result<()> {
        if visible {
            Self::character_face(scene, assets, who, key, rect, false)
        } else {
            assets.mount("party-resources.json")?;
            layout::default_face(scene, assets, who.job, key, rect)
        }
    }

    /// 头像使用同一套城镇外观。只翻转角色预览，外部头像框及标记仍按各自的原图排版。
    pub(super) fn character_face(
        scene: &mut Scene,
        assets: &mut Assets,
        who: &Character,
        key: &str,
        rect: [i32; 4],
        mirrored: bool,
    ) -> Result<()> {
        let mut character = who.clone();
        crate::town::presence::town_appearance(&mut character)?;
        crate::appearance::AppearanceMotion::add_facing_preview(
            scene, assets, &character, key, rect, mirrored,
        )
    }

    /// A54633 按模式分派到城镇 A43BF0 和副本 A46EE0。空位跳过绘制但保留其控件坐标。
    pub fn build_hud(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        local: &PlayerStatus<'_>,
        dungeon: Option<&DungeonScene>,
    ) -> Result<()> {
        let Some(party) = self.own else { return Ok(()) };
        if dungeon.is_some() && party.actors().count() == 1 {
            return Ok(());
        }
        for (seat, member) in party.members.iter().enumerate() {
            let Some(&id) = member.as_ref() else { continue };
            let Some(who) = self.characters.get(&id) else {
                continue;
            };
            let [hp, mp] = if let Some(room) = dungeon {
                if id == local.actor_id {
                    local.gauges()?
                } else if let Some(status) = room.member_status(id) {
                    status.gauges()?
                } else {
                    continue;
                }
            } else {
                // A43F23 普通城镇的两槽共用 CNUser+1F0，不能拿本机战斗数值代替队友。
                let Some(&current) = self.stamina.get(&id) else {
                    continue;
                };
                [GaugeValue {
                    current: current.into(),
                    maximum: 100,
                }; 2]
            };

            let position = bar_layout::position(scene, seat);
            Self::player_bar(scene, assets, font, who, id, position, [hp,mp], seat,
                dungeon.is_some(), party.host() == id, dungeon.is_none() || id != local.actor_id)?;
        }
        Ok(())
    }

    /// A43BF0 和 A46EE0 的队伍条保留原来的头像交互和队长皇冠。
    #[allow(clippy::too_many_arguments)]
    fn player_bar(
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        who: &Character,
        id: u16,
        [x, y]: [i32; 2],
        values: [GaugeValue; 2],
        seat: usize,
        dungeon: bool,
        leader: bool,
        interactive: bool,
    ) -> Result<()> {
        let bar = PlayerBar::new(seat, [x, y], 59);
        bar.background(scene, assets)?;
        bar.face(
            scene,
            assets,
            who,
            dungeon || scene.town_bodies.iter().any(|user| user.actor == id),
        )?;
        if leader {
            layout::image(
                scene,
                assets,
                &format!("{}-leader", bar.key),
                BASE,
                192,
                [x + 1, y + 1],
            )?;
        }
        bar.gauges(scene, assets, values)?;
        let [width, height] = bar_layout::SIZE;
        let name_width = bar_layout::name_width(scene, width - 31);
        let label = bar.name(scene, assets, font, &who.name, id, 31, name_width, 0)?;
        if interactive {
            // A52167 的命中覆盖头像、文字和两槽。控件名称保留身份以防按住期间换人。
            scene.activation_rects.insert(label.index(), [x, y, width, height]);
            scene.set_button_audio(label, "COMMAND_SHOW", None)?;
        }
        Ok(())
    }

    /// 9B77BF、9B838B 共用 CNUser 的虚表 +4。可见角色以 Waiting 原点裁剪，异区角色按职业取默认头像。
    fn portrait(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        party: Party,
        member: Option<u16>,
        row: usize,
        [x, y]: [i32; 2],
    ) -> Result<()> {
        layout::image(
            scene,
            assets,
            &format!("party-portrait-{row}"),
            COMMUNITY,
            45,
            [x, y],
        )?;
        if let Some(id) = member {
            if let Some(who) = self.characters.get(&id) {
                Self::face(
                    scene,
                    assets,
                    who,
                    &format!("party-face-{row}"),
                    [x, y, 16, 16],
                    scene.town_bodies.iter().any(|user| user.actor == id),
                )?;
            }
            let leader = party.host() == id;
            let offset = i32::from(leader);
            layout::image(
                scene,
                assets,
                &format!("party-badge-{row}"),
                COMMUNITY,
                if leader { 106 } else { 107 },
                [x - offset, y - offset],
            )?;
        }
        Ok(())
    }
    /// 9B7AB0 的 7 号成员窗口。9B7760 跳过空席展示四行，原座位仍用于辨认队长。
    fn member_list(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        p: Party,
    ) -> Result<()> {
        let heading = assets.strings.getStr(0x53d8)?.to_owned();
        let [x, y, w, h] =
            crate::dialog::frame(scene, assets, font, &heading, [18, 9], "party-close")?;
        let left = x + 9;
        let mut actors = p.actors();
        for i in 0..4 {
            let row = y + 13 + 20 * i;
            let member = actors.next();
            self.portrait(scene, assets, p, member, i as usize, [left, row])?;
            if let Some(id) = member {
                let leader = p.host() == id;
                if let Some(who) = self.characters.get(&id) {
                    let job = assets.job_title(who)?;
                    let normal = [183, 200, 213, 255];
                    layout::text(
                        scene,
                        assets,
                        font,
                        &format!("party-info-level-{i}"),
                        &format!("Lv.{}", who.level),
                        [left + 26, row + 3, 47, 13],
                        normal,
                    )?;
                    layout::text(
                        scene,
                        assets,
                        font,
                        &format!("party-info-job-{i}"),
                        &job,
                        [left + 73, row + 3, 51, 13],
                        [133, 214, 202, 255],
                    )?;
                    layout::text(
                        scene,
                        assets,
                        font,
                        &format!("party-info-name-{i}"),
                        &who.name,
                        [left + 124, row + 3, w - 124, 13],
                        if leader { YELLOW } else { normal },
                    )?;
                }
            } else if i >= i32::from(p.capacity) {
                layout::image(
                    scene,
                    assets,
                    &format!("party-closed-{i}"),
                    COMMUNITY,
                    108,
                    [left, row],
                )?;
                layout::image(
                    scene,
                    assets,
                    &format!("party-unavailable-{i}"),
                    COMMUNITY,
                    130,
                    [left + 24, row + 1],
                )?;
            }
        }
        let join = layout::numbered_button(
            scene,
            assets,
            font,
            &format!("party-join-{}", p.id),
            0x53d7,
            [x + (w - 56) / 2, y + h - 23],
            12,
        )?;
        SetEnableControl(scene, join, !(self.own.is_some() || !self.joinable(p)))?;
        scene.register_window(scene.id(scene.modal_start)?, 7, [x, y, w, h], [0; 4], true)
    }
    /// 9B8E30 区分名册和本队两种尺寸，9B7DC0 每页七行或四个固定座位。
    fn list(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        actor: u16,
    ) -> Result<()> {
        scene.begin_modal();
        assets.mount("town-area-resources.json")?;
        assets.mount("party-resources.json")?;
        if let Some((preset, capacity)) = self.edit {
            return self.create(scene, assets, font, preset, capacity);
        }
        if let Some(p) = self.details.and_then(|id| self.list.get(&id)) {
            return self.member_list(scene, assets, font, *p);
        }
        let heading = if self.own.is_some() {
            assets.strings.getStr(0x5303)?.to_owned()
        } else {
            assets
                .strings
                .getStr(0x5302)?
                .replace("%s", assets.key_name(51)?)
        };
        let [x, y, w, h] = crate::dialog::frame(
            scene,
            assets,
            font,
            &heading,
            [20, if self.own.is_some() { 13 } else { 18 }],
            "party-close",
        )?;
        let bottom = y + h - 23;
        if let Some(p) = self.own {
            layout::image(scene, assets, "party-info", COMMUNITY, 132, [x - 1, y + 18])?;
            let name = title(assets, p.title)?.to_owned();
            layout::text(
                scene,
                assets,
                font,
                "party-name",
                &name,
                [x + 42, y + 25, w - 42, 13],
                [180, 203, 217, 255],
            )?;
            for (i, id) in p.members.iter().enumerate() {
                self.portrait(scene, assets, p, *id, i, [x + 5, y + 46 + 21 * i as i32])?;
                if let Some(who) = id.and_then(|a| self.characters.get(&a)) {
                    let row = y + 49 + 21 * i as i32;
                    let color = if i == usize::from(p.leader) {
                        YELLOW
                    } else {
                        [183, 200, 213, 255]
                    };
                    layout::text(
                        scene,
                        assets,
                        font,
                        &format!("party-level-{i}"),
                        &format!("Lv.{}", who.level),
                        [x + 36, row, 70, 13],
                        color,
                    )?;
                    let job = assets.job_title(who)?;
                    layout::text(
                        scene,
                        assets,
                        font,
                        &format!("party-job-{i}"),
                        &job,
                        [x + 5 + 102, row, 58, 13],
                        [133, 214, 202, 255],
                    )?;
                    let label = layout::text(
                        scene,
                        assets,
                        font,
                        &format!("party-seat-{i}"),
                        &who.name,
                        [x + 165, row, w - 165, 13],
                        color,
                    )?;
                    scene
                        .activation_rects
                        .insert(label.index(), [x + 5, row - 3, 230, 16]);
                }
            }
            if self.can_select(actor) {
                layout::numbered_button(
                    scene,
                    assets,
                    font,
                    "party-edit",
                    0x5308,
                    [x, bottom],
                    66,
                )?;
            }
            layout::numbered_button(
                scene,
                assets,
                font,
                "party-leave",
                if p.actors().count() == 1 {
                    0x5306
                } else {
                    0x5307
                },
                [x + w - 56, bottom],
                12,
            )?;
        } else {
            for (i, p) in self
                .list
                .values()
                .skip(self.page * PAGE_SIZE)
                .take(PAGE_SIZE)
                .enumerate()
            {
                let row = y + 20 + i as i32 * 24;
                let label = format!(
                    "{} {}/{}",
                    title(assets, p.title)?,
                    p.actors().count(),
                    p.capacity
                );
                layout::image(
                    scene,
                    assets,
                    &format!("party-row-{}", p.id),
                    COMMUNITY,
                    131,
                    [x + 4, row],
                )?;
                let id = layout::text(
                    scene,
                    assets,
                    font,
                    &format!("party-details-{}", p.id),
                    &label,
                    [x + 8, row + 5, 164, 13],
                    if self.joinable(*p) {
                        YELLOW
                    } else {
                        [183, 200, 213, 255]
                    },
                )?;
                scene
                    .activation_rects
                    .insert(id.index(), [x - 1, row, 242, 20]);
                if let Some(who) = self.characters.get(&p.host()) {
                    layout::text(
                        scene,
                        assets,
                        font,
                        &format!("party-leader-{}", p.id),
                        &who.name,
                        [x + 180, row + 5, 60, 13],
                        [180, 203, 217, 255],
                    )?;
                }
            }
            let last = self.list.len().saturating_sub(1) / PAGE_SIZE;
            layout::text(
                scene,
                assets,
                font,
                "party-page",
                &format!("{}/{}", self.page + 1, last + 1),
                [x + 20, y + 192, 65, 13],
                [198, 198, 198, 255],
            )?;
            for (key, first, dx, disabled) in [
                ("party-prev", 34, 89, self.page == 0),
                ("party-next", 38, 135, self.page >= last),
            ] {
                let id = scene.add_control(
                    Control::new(
                        key,
                        [x + dx, y + 190],
                        P::Button(Button {
                            path: layout::COMMON.into(),
                            frames: [first, first + 1, first + 2, first + 3],
                        }),
                    )?,
                    assets,
                )?;
                SetEnableControl(scene, id, !(disabled))?;
            }
            layout::numbered_button(
                scene,
                assets,
                font,
                "party-edit",
                0x5304,
                [x + (w - 77) / 2, bottom],
                90,
            )?;
        }
        scene.register_window(scene.id(scene.modal_start)?, 6, [x, y, w, h], [0; 4], true)
    }
    /// 弹窗默认使用公共模态遮挡，避免选中底下的角色或 HUD。
    pub fn build(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        actor: u16,
        dungeon: bool,
        lobby: &pvp::Lobby,
    ) -> Result<()> {
        if self.visible && !self.asking() {
            self.list(scene, assets, font, actor)?;
        }
        if let Some((target, pos)) = self.menu {
            self.menu(scene, assets, font, actor, target, pos, dungeon, lobby.waiting())?;
        }
        if self.keep {
            let who = self
                .characters
                .get(&actor)
                .context("missing local character")?;
            let prompt = assets
                .strings
                .getStr(0x466)?
                .replace("%s", &who.name)
                .replace("\\n", "\n");
            scene.begin_modal();
            crate::dialog::question(scene, assets, font, &prompt, u64::from(actor))?;
        } else if let Some(inv) = self.invitation() {
            scene.begin_modal();
            crate::dialog::question(
                scene,
                assets,
                font,
                &self.prompt(assets, inv, lobby)?,
                u64::from(inv.source),
            )?;
        }
        Ok(())
    }
}

impl CharacterFlow {
    /// 跨场景时撤销旧查询，避免选图前的返回包在新房间弹出已离场角色。
    pub(super) fn clear_inspection(&mut self) -> Result<()> {
        self.party.inspecting = None;
        self.party.menu = None;
        self.game_ui.close_inspection(None)?;
        Ok(())
    }

    /// 队伍信息快捷键和角色菜单共享退出顺序。拒绝和超时按 A23542 关闭类型零的请求。
    pub(super) fn party_key(&mut self, key: &str, editing: bool) -> Result<bool> {
        let ui = &mut self.party;
        if self.state.page == Page::Dungeon {
            if key == "Escape" {
                self.dirty |= ui.menu.take().is_some();
            }
            return Ok(true);
        }
        if ui.asking() {
            if key == "Enter" {
                self.party_click("party-yes")?;
            } else if key == "Escape" {
                self.party_click("party-no")?;
            }
            return Ok(true);
        }
        if editing && key != "Escape" {
            return Ok(false);
        }
        if crate::game_ui::options::index(key)
            .and_then(|k| self.game_ui.options.current.keys.action(k))
            == Some(51)
            && crate::game_ui::navigation::Menu::Community.enabled("community:party", &self.game_ui, false)
        {
            ui.toggle_list();
        } else if key == "Escape" && ui.blocked() {
            if ui.dropdown.take().is_none()
                && ui.menu.take().is_none()
                && ui.edit.take().is_none()
                && ui.details.take().is_none()
            {
                ui.visible = false;
            }
        } else {
            return Ok(ui.blocked());
        }
        self.town.as_mut().unwrap().clear_input();
        self.dirty = true;
        Ok(true)
    }
    /// 9B6A0B..9B6B87 先回退当前标题、比较六个预设，再决定是否发送命令 12 的字符串。
    pub(super) fn save_party(&mut self, assets: &Assets) -> Result<()> {
        let ui = &mut self.party;
        // 点击和回车都可能在名单关闭后才到达。
        if !ui.visible {
            return Ok(());
        }
        let Some((preset, capacity)) = ui.edit else {
            return Ok(());
        };
        let mut name = ui.draft.as_deref().unwrap_or(title(assets, preset)?);
        if name.is_empty()
            && let Some(current) = ui.own
        {
            name = title(assets, current.title)?;
        }
        let kind = (1..=6)
            .find(|&i| title(assets, i).ok() == Some(name))
            .unwrap_or(0);
        let bytes = if kind == 0 {
            party_name_bytes(name)
        } else {
            Ok(Vec::new())
        };
        let error = if name.is_empty() {
            Some(0x461)
        } else if name.contains('%') || bytes.is_err() {
            Some(0x462)
        } else if ui.own.is_some_and(|p| p.actors().count() > capacity.into()) {
            Some(0x463)
        } else {
            None
        };
        if let Some(id) = error {
            self.state.modal = Some(Modal::Notice {
                message: assets.strings.getStr(id)?.to_owned(),
            });
            self.dirty = true;
            return Ok(());
        }
        let same = ui
            .own
            .is_some_and(|p| p.capacity == capacity && title(assets, p.title).ok() == Some(name));
        ui.edit = None;
        ui.dropdown = None;
        ui.draft = None;
        self.dirty = true;
        if !same {
            ui.visible = false;
            self.send(Request::Party(Command::SetInfo(kind, bytes?, capacity)))?;
        }
        Ok(())
    }

    /// 9B90E3 与 A52167 取原座位交给 A74470。顶部控件已经绑定打开音，名单行另有点击音。
    pub(super) fn member_menu(&mut self, scene: &mut Scene, index: usize, point: [i32; 2]) {
        if let Some(target) = self
            .party
            .own
            .and_then(|p| p.members.get(index).copied().flatten())
            && self.party.characters.contains_key(&target)
            && self.active.as_ref().is_some_and(|a| {
                !self.party.menu_rows(a.actor_id, target, self.state.page == Page::Dungeon).is_empty()
            })
        {
            if self.party.visible {
                scene.audio.play("COMMAND_SHOW");
            }
            self.party.menu = Some((target, point));
            self.dirty = true;
        }
    }

    /// 点击时重查目标身份及原座位，不以菜单打开时的序号错误操作新成员。
    pub(super) fn party_click(&mut self, name: &str) -> Result<()> {
        let ui = &mut self.party;
        let target = ui.menu.map(|(a, _)| a);
        let seat = target.and_then(|a| ui.own?.seat(a));
        let previous = ui.dropdown.take();
        let cmd = match name {
            "party-inspect" => {
                if let Some(id) = target
                    && self.active.as_ref().is_some_and(|a| a.actor_id != id)
                    && (self.state.page == Page::Town || seat.is_some())
                    && let Some(user) = ui.characters.get(&id)
                    && let Some(network) = &self.network
                {
                    network.requests.send(Request::Inspect(id)).context("inspection worker stopped")?;
                    ui.inspecting = Some((id, user.name.clone()));
                    ui.visible = false;
                    ui.details = None;
                }
                None
            }
            "party-title-toggle" | "party-count-toggle" => {
                let choice = if name == "party-title-toggle" {
                    Dropdown::Title
                } else {
                    Dropdown::Capacity
                };
                ui.dropdown = (previous != Some(choice)).then_some(choice);
                None
            }
            "party-yes" | "party-no" | "dialog-close" if ui.keep => {
                ui.keep = false;
                (name == "party-no").then_some(Command::Leave)
            }
            "party-yes" => ui
                .invitations
                .pop_front()
                .filter(|(_, at)| at.elapsed() < INVITATION_DURATION)
                .map(|(i, _)| if i.pvp { Command::AcceptPvp(i.source) } else { Command::Accept(i.source) }),
            "party-no" | "dialog-close" => {
                ui.invitations.pop_front();
                None
            }
            "party-leave" | "party-menu-leave" => Some(Command::Leave),
            "party-kick" => seat.map(Command::Kick),
            "party-host" => seat.map(Command::ChangeHost),
            "party-edit" => {
                ui.draft = None;
                ui.edit = Some(
                    ui.own
                        .map_or_else(|| (rand::random_range(1..=6), 4), |p| (p.title, p.capacity)),
                );
                None
            }
            _ if name.starts_with("party-details-") => {
                let id = name[14..].parse()?;
                ui.details = ui.list.contains_key(&id).then_some(id);
                None
            }
            "party-close" => {
                if ui.edit.take().is_none() && ui.details.take().is_none() {
                    ui.visible = false;
                }
                None
            }
            "party-prev" => {
                ui.page = ui.page.saturating_sub(1);
                None
            }
            "party-next" => {
                ui.page = (ui.page + 1).min(ui.list.len().saturating_sub(1) / PAGE_SIZE);
                None
            }
            _ if name.starts_with("party-preset-") => {
                if let Some(v) = &mut ui.edit {
                    v.0 = name[13..].parse()?;
                    ui.draft = None;
                }
                None
            }
            _ if name.starts_with("party-capacity-") => {
                if let Some(v) = &mut ui.edit {
                    v.1 = name[15..].parse()?;
                }
                None
            }
            _ => {
                let to = if let Some(p) = name.strip_prefix("party-join-") {
                    let id = p.parse::<u16>()?;
                    ui.list
                        .get(&id)
                        .filter(|p| ui.details == Some(id) && ui.own.is_none() && ui.joinable(**p))
                        .map(Party::host)
                } else if name == "party-request" {
                    target
                } else {
                    None
                };
                to.map(|id| {
                    Command::Invite(
                        id,
                        self.game_ui.data.inventory.currency(1).unwrap_or_default(),
                    )
                })
            }
        };
        ui.menu = None;
        if let Some(cmd) = cmd {
            ui.visible = false;
            self.send(Request::Party(cmd))?;
        }
        self.dirty = true;
        Ok(())
    }
}

impl CharacterFlow {
    /// 只有队长驱动 START_GAME、SELECT_DUNGEON、返回及倒计时。
    pub(super) fn party_follower(&self) -> bool {
        self.active
            .as_ref()
            .is_some_and(|a| !self.party.can_select(a.actor_id))
    }

    /// 429977、4298E3 共用 108C9B8，单人时清零，小地图和展开地图都取这次更新。
    fn set_hell_progress(&mut self, value: u32) {
        let grouped = self.party.own.is_some_and(|p| p.actors().count() > 1);
        self.party.hell_percent = if grouped { value } else { 0 };
        self.game_ui.minimap_value = self.party.hell_percent;
    }

    /// 主动应答和被动广播走同一个选图入口。28 和 29 可以分帧、分批抵达。
    pub(super) fn channel_frames(
        &mut self,
        assets: &mut Assets,
        scene: &mut Scene,
        frames: Vec<Frame>,
    ) -> Result<()> {
        for frame in frames {
            if self.pvp_frame(assets, scene, &frame)? { continue; }
            #[cfg(all(debug_assertions, not(feature = "packaged")))]
            if frame.kind == 1 && frame.opcode == dnf_protocol::SELECT {
                // 批量 GM 只同步本角色的任务，不重进城镇或逐条打开 55 号窗口。
                let old = dnf_protocol::town::Selection::parse(
                    self.state.character_session.as_deref().context("missing character session")?,
                )?;
                let updated = dnf_protocol::town::Selection::parse(&frame.body)?;
                ensure!(old.actor_id == updated.actor_id && old.character_id == updated.character_id,
                    "unexpected quest snapshot");
                for id in self.game_ui.quest.order.clone() {
                    if !updated.active_quests.contains_key(&id) {
                        self.game_ui.quest_result(dnf_protocol::quest::Request::Finish(id, 0, 1), true);
                        self.game_ui.close_resolved_detail(id)?;
                    }
                }
                self.game_ui.quest.active = updated.active_quests;
                self.game_ui.quest.order = updated.quest_order;
                self.game_ui.completed_quests = dnf_game::town::travel::read_completed(
                    &assets.pvf, &updated.quest_bits,
                )?;
                self.game_ui.quest.progress_dirty = true;
                self.state.character_session = Some(frame.body);
                self.dirty = true;
                continue;
            }
            #[cfg(all(debug_assertions, not(feature = "packaged")))]
            if frame.kind==1 && matches!(frame.opcode,dnf_protocol::quest::FINISH_QUEST|dnf_protocol::quest::SET_QUEST_TRIGGER) {
                use dnf_protocol::quest::{Reply,Request,FINISH_QUEST};
                let mut r=dnf_protocol::Reader::new(&frame.body);
                ensure!(r.u8()?==1,"invalid quest reply");
                let key=r.u16()?;
                if frame.opcode==FINISH_QUEST {
                    let reply=Reply::finish_response(key,&frame.body)?;
                    self.game_ui.quest_result(Request::Finish(key,0,1),true);
                    self.game_ui.close_resolved_detail(key)?;
                    if let Reply::Reward(reward)=reply {self.game_ui.open_quest_reward(key,reward)?;}
                    scene.audio.play("QUEST_COMPLETE2");
                } else if let Some(progress)=self.game_ui.quest.active.get_mut(&key) {
                    *progress=r.u32()?;
                    r.finish()?;
                }
                self.dirty=true;
                continue;
            }
            if frame.kind==0 && frame.opcode==dnf_protocol::disjoint::DISJOINT_STORE_RESULT
                && let [0,code @ (10|188)]=frame.body.as_slice(){
                let key=if *code==10{44099}else{44100};
                self.state.modal=Some(crate::characters::Modal::Notice{message:assets.strings.getStr(key)?.replace("%s",&self.game_ui.disjoint.income().to_string())});
                self.dirty=true;
                continue;
            }
            if frame.kind==0 && self.game_ui.store_notice(frame.opcode,&frame.body)?{
                self.dirty=true;
                continue;
            }
            use dnf_protocol::guild::{CALL_GUILD_MEMBERS,CALL_GUILD_MEMBERS_NEXT,CALL_GUILD_ALL_MEMBERS,CALL_GUILD_ALL_MEMBERS_NEXT};
            if frame.kind==1&&matches!(frame.opcode,CALL_GUILD_MEMBERS|CALL_GUILD_MEMBERS_NEXT|CALL_GUILD_ALL_MEMBERS|CALL_GUILD_ALL_MEMBERS_NEXT){
                self.game_ui.guild_page(matches!(frame.opcode,CALL_GUILD_MEMBERS|CALL_GUILD_ALL_MEMBERS),&frame.body)?;
                self.dirty=true;
                continue;
            }
            let opcode = frame.opcode;
            match opcode {
                dnf_protocol::inventory::INCREASE_STATUS if frame.kind == 1 => {
                    let data = &mut self.game_ui.data;
                    let result = dnf_protocol::inventory::IncreaseStatus::parse(&frame.body, &data.inventory)?;
                    result.consume(&mut data.inventory)?;
                    self.game_ui.quest.progress_dirty = true;
                    self.dirty = true;
                    if result.effect == dnf_protocol::inventory::IncreaseEffect::CeraVoucher {
                        // 购物券成功时增量为零，账号点券由随后的通知 53 更新。
                        continue;
                    }
                    if result.effect == dnf_protocol::inventory::IncreaseEffect::SkillReset {
                        // 由通知 19 安装整棵新技能树及未用 SP，不能在回复时追加 SP。
                        continue;
                    }
                    if matches!(result.effect, dnf_protocol::inventory::IncreaseEffect::EventCoin
                        | dnf_protocol::inventory::IncreaseEffect::RevivalCoin) {
                        // 余额由随后通知 14 的主背包槽 1 更新，不写入永久属性。
                        continue;
                    }
                    if result.effect == dnf_protocol::inventory::IncreaseEffect::Fatigue {
                        // 4162D9 的成功音。0xBDA 是公会分数，疲劳条只由通知 36 校准。
                        scene.audio.play("GET_ITEM");
                        continue;
                    }
                    if result.effect != dnf_protocol::inventory::IncreaseEffect::Experience {
                        // 415F2F 和 416343..416524 使用原始编号词条，属性按十分位显示。
                        use dnf_protocol::inventory::IncreaseEffect;
                        result.install_growth(data)?;
                        let (category, key, amount) = if result.effect == IncreaseEffect::SkillPoints {
                            scene.audio.play("SP_GET");
                            (19, 0x303, result.gained)
                        } else {
                            let character = self.state.selected.and_then(|i| self.state.characters.get(i))
                                .context("missing selected character")?;
                            let active = self.active.as_mut().context("missing active character")?;
                            active.install_base_stats(&assets.pvf, character, data)?;
                            (31, 0x307 + result.effect as i32 - 2, result.gained / 10)
                        };
                        crate::global::window::AddMessagePrintf(
                            &mut self.game_ui, assets, category, key, amount,
                        )?;
                        continue;
                    }
                    // 415F93..416032 先显示实际增量并推进经验，再由通知 37 校正总量、等级和 SP。
                    let progress = data.progress.as_mut().context("missing character progress")?;
                    progress.experience = progress.experience.checked_add(result.gained).context("experience overflow")?;
                    crate::global::window::AddMessagePrintf(
                        &mut self.game_ui, assets, 17, 0x304, result.gained,
                    )?;
                }
                dnf_protocol::inventory::COOLTIME_ITEM_INFO | dnf_protocol::inventory::EFFECT_ITEM_INFO if frame.kind == 0 => {
                    let now = self.session_elapsed.wrapping_add(scene.elapsed_ms) as i32;
                    self.game_ui.restore_item_cool_times(assets, &frame, now)?;
                    self.dirty = true;
                }
                town::START_GAME
                    if frame.kind == 1
                        && let [0, 0x16, seat @ 0..=3] = frame.body.as_slice() =>
                {
                    // 412103 至 41222A 按失败席位区分本人和队友，消息写入聊天栏。
                    let member = self.party.actor_at(*seat);
                    let local = self.active.as_ref().map(|a| a.actor_id);
                    let text = if member != local
                        && let Some(who) = member.and_then(|id| self.party.characters.get(&id))
                    {
                        assets.strings.getStr(724)?.replacen("%s", &who.name, 1)
                    } else {
                        assets.strings.getStr(723)?.to_owned()
                    };
                    self.game_ui.chatting.system_notice(23, text);
                    self.dirty = true;
                }
                dungeon::EPLP_COMMAND if frame.kind==1 => {
                    if let [1,phase,action @ 0..=2]=frame.body[..] && let Some(room)=&mut self.dungeon {
                        room.eplp_received(action);
                        if phase==1 {
                            self.eplp_action=Some(action);
                            self.retry=if action==0&&!self.party_follower(){self.dungeon.as_ref().and_then(DungeonScene::retry_request)}else{None};
                        }
                        self.dirty=true;
                    }
                }
                town::USER_AREA if self.eplp_action.is_some() && frame.kind==0 => {
                    let entry=town::AreaState::parse(&frame.body)?;
                    if Some(entry.actor_id)==self.game_ui.data.actor_id {
                        self.restore_town(assets,scene,entry)?;
                        let action=self.eplp_action.take().unwrap();
                        if action!=2 && !self.party_follower(){
                            self.send(Request::StartGame)?;
                        }
                    }
                }
                // 组队选图前的 23 将区域置为 FF，仅表示离场。保留 27 读取 WDM 所需的真实门点。
                #[cfg(all(debug_assertions, not(feature = "packaged")))]
                town::USER_AREA if frame.kind==0 && self.town.is_some()
                    && let entry=town::AreaState::parse(&frame.body)?
                    && entry.area != u8::MAX
                    && Some(entry.actor_id)==self.game_ui.data.actor_id
                    && self.town.as_ref().is_some_and(|t| t.entry!=entry) => {
                    self.clear_inspection()?;
                    self.game_ui.close_storage()?;
                    self.game_ui.close_npc()?;
                    self.town.as_mut().context("missing town")?.change_area(assets,entry)?;
                    self.session_elapsed=self.session_elapsed.wrapping_add(scene.elapsed_ms);
                    self.dirty=true;
                }
                town::WORLD_MAP_NOTIFICATION => {
                    let notice = town::WorldMapSelection::parse(&frame.body)?;
                    self.set_hell_progress(notice.hell_percent);
                    let town = self.town.as_mut().context("selection outside town")?;
                    let current = dnf_pvf::town::Town::load(&assets.pvf, town.entry.town)?;
                    let area = current.area(town.entry.area)?;
                    ensure!(
                        area.kind == "[dungeon gate]",
                        "selection outside dungeon gate"
                    );
                    let id = *area.parameters.first().context("missing WDM")?;
                    town.clear_input();
                    // 队长可在队员改键期间打开选图，隐藏的按键行不再捕获下一次输入。
                    self.game_ui.navigation.map = None;
                    self.game_ui.options.capture = None;
                    self.game_ui.options.menu = None;
                    self.party.close_town_windows();
                    self.clear_inspection()?;
                    self.game_ui.advance_dialog(true)?;
                    // 214、219 只在城镇受理，进图时撤销物品选择、预留和装扮栏修饰键。
                    if self.game_ui.drilling() {
                        self.game_ui.close_convert(true)?;
                    }
                    self.game_ui.close_emblem()?;
                    self.game_ui.close_claim()?;
                    self.game_ui.inventory.shift = [false; 2];
                    self.state.modal = None;
                    // 44432F 切入选图，保留第二个维持位生效的冷却。
                    self.game_ui.stackable_cool_times.reset(2);
                    self.worldmap = Some(crate::worldmap::Selection::load(
                        assets,
                        id,
                        self.selected_level()?,
                        scene.elapsed_ms,
                        |id| {
                            u16::try_from(id).is_ok_and(|id| {
                                self.game_ui.quest.active.contains_key(&id)
                                    || self.game_ui.completed_quests.contains(&id)
                            })
                        },
                    )?);
                    if let Some(map) = &mut self.worldmap {
                        map.permissions.clone_from(&self.game_ui.data.permissions);
                        let levels = self.party.own.iter().flat_map(|p| p.actors())
                            .filter_map(|id| self.party.characters.get(&id).map(|c| c.level));
                        map.apply_hell_selection(&notice, levels);
                        // 4299EB、429A6E 直接向系统聊天写入原编号词条和调用处的颜色。
                        let color = Some([155, 200, 230, 255]);
                        if map.map.hell_dungeon == Some(1) && !notice.hell_enabled {
                            self.game_ui.chatting.system_notice_color(
                                31, assets.strings.getStr(0x1537)?.to_owned(), color,
                            );
                        }
                        for seat in notice.missing_seats.into_iter().filter(|&s| s != u16::MAX) {
                            if let Some(who) = self.party.actor_at(seat.try_into()?)
                                .and_then(|id| self.party.characters.get(&id))
                            {
                                let text = assets.strings.getStr(0x1536)?.replacen("%s", &who.name, 1);
                                self.game_ui.chatting.system_notice_color(31, text, color);
                            }
                        }
                    }
                    scene.audio.play("MAP_APPEAR");
                    if let Some(request)=self.retry.take() && let Some(map)=&mut self.worldmap
                        && let Some(index)=map.dungeons.iter().position(|d|d.id==i32::from(request.dungeon_index))
                        && (map.selected==Some(index)||map.select(index)) && map.request().is_some(){
                        // 普通重试仍沿用通关难度，必须与通知 28 和本地复核的请求一致。
                        map.difficulty = request.dungeon_difficulty;
                        map.submitted=true;
                        self.send(Request::SelectDungeon(request))?;
                    }
                    self.dirty = true;
                }
                dungeon::DUNGEON_INFO | dungeon::DEATHTOWER_INFO => {
                    ensure!(
                        self.worldmap.is_some() && self.party.info.is_none(),
                        "unexpected dungeon info"
                    );
                    self.party.info = Some(frame);
                }
                dungeon::HELL_PARTY_VALUE => {
                    let percent=u32::from_le_bytes(frame.body.as_slice().try_into()?);
                    ensure!(percent<=100,"invalid hell progress");
                    self.set_hell_progress(percent);
                    self.dirty = true;
                }
                dungeon::START_MAP | dungeon::START_DEATHTOWER_MAP if self.dungeon.is_some() => {
                    // 通知 30 已放行全队时，队友可能在本机首房插图结束前过门。
                    // 此后的 29 仍交给已有入口校验阶段和相邻格，不再消费一次通知 28。
                    let room = self.dungeon.as_mut().context("missing dungeon")?;
                    room.begin_room_change(frame, scene.elapsed_ms, self.state.page == Page::Town)?;
                    self.dirty = true;
                }
                dungeon::CHANGE_CHARAC_LIVE
                | dungeon::REVIVAL_CHARAC_TIMEOUT
                | dungeon::MONSTER_DIED
                | dungeon::BOSS_CHECK
                | dungeon::DUNGEON_CLEAR
                | dungeon::DEATHTOWER_RANKING
                | dungeon::DEATHTOWER_REWARD
                | dungeon::DEATHTOWER_EPLP
                | dungeon::DROP_ITEM
                | dungeon::ITEM_PICKED
                | dungeon::PLAY_RESULT
                | dungeon::CLEAR_REWARD
                    if self.dungeon.is_some() && frame.kind == 0 =>
                {
                    let seat = self
                        .party
                        .own
                        .and_then(|p| p.seat(self.active.as_ref()?.actor_id))
                        .unwrap_or(0);
                    if let Some(event)=self.dungeon
                        .as_mut()
                        .context("missing dungeon")?
                        .battle_frame(
                            assets,
                            &frame,
                            seat,
                            self.active.as_mut().context("missing active player")?,
                        )?
                    {
                        for request in self.game_ui.quest.advance(assets, event)? {
                            self.send(Request::Quest(request))?;
                        }
                    }
                    if frame.opcode == dungeon::CLEAR_REWARD {
                        self.game_ui.close_dungeon_map()?;
                    }
                    self.dirty = true;
                }
                dungeon::USE_COIN
                | dungeon::MOVE_MAP
                | dungeon::DEATHTOWER_STAGE_COMMAND
                | dungeon::SCORE_SCROLL_STATE
                | dungeon::CARD_SELECT_RIGHT_STATE
                | dungeon::SELECT_CARD
                    if self.dungeon.is_some() && frame.kind == 1 =>
                {
                    let seat = self
                        .party
                        .own
                        .and_then(|p| p.seat(self.active.as_ref()?.actor_id))
                        .unwrap_or(0);
                    self.dungeon
                        .as_mut()
                        .context("missing dungeon")?
                        .battle_frame(
                            assets,
                            &frame,
                            seat,
                            self.active.as_mut().context("missing active player")?,
                        )?;
                    self.dirty = true;
                }
                dungeon::START_MAP | dungeon::START_DEATHTOWER_MAP => {
                    let first = self
                        .party
                        .info
                        .take()
                        .context("start map before dungeon info")?;
                    let (dungeon_index, difficulty) = match dungeon::Notification::parse(&first)? {
                        dungeon::Notification::DungeonInfo(info) => (info.dungeon_index, info.dungeon_difficulty),
                        dungeon::Notification::DeathTowerInfo { dungeon_index, .. } => (dungeon_index.try_into()?, 0),
                        _ => anyhow::bail!("missing dungeon info"),
                    };
                    let selection = self.worldmap.as_mut().context("missing party selection")?;
                    let index = selection
                        .dungeons
                        .iter()
                        .position(|d| d.id == i32::from(dungeon_index))
                        .context("unknown dungeon")?;
                    selection.select(index);
                    selection.difficulty = difficulty;
                    // 封印坐标可为零，队员按通知 29 的建房标记确认深渊状态。
                    selection.hell=matches!(dungeon::Notification::parse(&frame)?,
                        dungeon::Notification::StartMap(dungeon::StartMap{info:dungeon::MapInfo::Create(ref data),..}) if data.hell_enabled!=0);
                    let request = selection.request().context("unavailable dungeon")?;
                    selection.submitted = true;
                    self.load_room(assets, scene, request, None, vec![first, frame])?;
                    self.dirty = true;
                }
                dungeon::FINISH_LOADING_NOTIFICATION => {
                    self.dungeon.as_mut().context("missing room")?.confirm(
                        assets,
                        self.maps.as_ref().context("missing map catalog")?,
                        &frame,
                        scene.elapsed_ms,
                    )?;
                    self.state.pending = false;
                    self.dirty = true;
                    scene.audio.play("MAP_DISAPPEAR");
                }
                _ => {
                    if frame.opcode == town::USER_STATE
                        && self.worldmap.is_some()
                        && self.dungeon.is_none()
                        && let Some(a) = &self.active
                        && town::user_states(&frame.body)?.contains(&(a.actor_id, 0))
                    {
                        self.end_selection();
                        scene.audio.play("MAP_DISAPPEAR");
                    }
                    self.receive_frame(assets, scene, &frame)?;
                    if matches!(frame.opcode, PARTY_INFO | HOST_INFO) && !self.pvp.in_battle()
                        && let Some(room) = &mut self.dungeon
                    {
                        // 保留队伍问答只在城镇可操作，首房掉线不能留下拦截 HUD 的隐藏窗口。
                        self.party.keep = false;
                        room.retain_members(
                            self.party.dungeon_party(),
                            &mut scene.audio,
                            self.active.as_mut(),
                        );
                    }
                }
            }
            if matches!(opcode, dungeon::FINISH_LOADING_NOTIFICATION | dungeon::MONSTER_DIED)
                && let Some(map) = self.dungeon.as_ref().and_then(DungeonScene::cleared_map) {
                for request in self.game_ui.quest.map_requests(assets, map)? {
                    self.send(Request::Quest(request))?;
                }
            }
        }
        Ok(())
    }
}
