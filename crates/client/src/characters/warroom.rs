//! 窗口 86、87、88 与 CNWarRoomModule 共用 87/88/89 维护的频道名册。
use super::*;
use dnf_protocol::warroom::{
    self as wire, Command, Directory, Notification, WarRoomInfo, WarRoomResult,
};
use dnf_pvf::town::dungeon::WarRoomEqualize;
pub(super) mod ui;

#[derive(Default)]
pub(super) struct Lobby {
    directory: Directory,
    ready_since: BTreeMap<u16, u64>,
    windows: std::cell::RefCell<ui::Windows>,
    entry: Option<dnf_protocol::town::AreaState>,
    since: u64,
    phase_since: u64,
    phase_elapsed: u32,
    elapsed: u32,
    result: Option<WarRoomResult>,
    fp: Vec<(u8, u32)>,
    levels: Option<WarRoomEqualize>,
}

/// 绘制与命中引用同一快照，不按当前分页重编房号或席号。
struct View<'a> {
    rooms: &'a [WarRoomInfo],
    characters: &'a BTreeMap<u16, Character>,
    busy: &'a std::collections::BTreeSet<u16>,
    local: u16,
    level: u8,
    gold: u32,
    current: Option<&'a WarRoomInfo>,
    minimum: Option<i32>,
    result: Option<WarRoomResult>,
    kc: [u32; 8],
    kp: [u32; 8],
    elapsed_ms: u32,
    phase_ms: u32,
    progress: Option<(u32, u32)>,
    kills: Option<(u32, u32, Option<u32>)>,
    fp: &'a [(u8, u32)],
}

impl Lobby {
    /// 入座后保管进房前的区域与落点，直到 89 明确移除本人。
    pub(super) fn joined(&self) -> bool {
        self.entry.is_some()
    }

    /// 分队名单只在等待阶段占用右侧。战斗时不改摇杆宽度，页签展开也不挪动手指。
    pub(super) fn reserve_touch_space(&self, scene: &mut Scene) {
        let Some(room) = self
            .entry
            .as_ref()
            .and_then(|e| self.directory.find(e.actor_id))
        else {
            return;
        };
        if room.state <= wire::READY_LOCK {
            scene.reserve_war_waiting(ui::WAIT_WIDTH);
        } else if matches!(room.state, wire::BATTLE_SPAWN | wire::BATTLE_PAUSE) {
            scene.touch_war = Some(Default::default());
        }
    }

    /// 只有仍在同房的角色需要保留详细资料。
    pub(super) fn member(&self, actor: u16) -> bool {
        self.entry
            .as_ref()
            .and_then(|e| self.directory.find(e.actor_id))
            .is_some_and(|r| r.seat(actor).is_some())
    }

    /// 选择、邀请及成绩窗截断下层输入，房内普通按钮保留独立命中。
    pub(super) fn blocked(&self) -> bool {
        self.windows.borrow().visible()
            || self.result.is_some()
            || self
                .entry
                .as_ref()
                .and_then(|e| self.directory.find(e.actor_id))
                .is_some_and(|r| r.state == wire::RESULT)
    }

    /// 57AD60 清除上一场的 KC、KP、FP 与奖励，不丢弃频道目录。
    fn reset(&mut self, now: u64) {
        self.since = now;
        self.phase_since = now;
        self.phase_elapsed = 0;
        self.elapsed = 0;
        self.result = None;
        self.fp.clear();
        self.windows.get_mut().close();
    }

    /// 88 向全频道广播准备开始，后来加入的 89 不会重置 30 秒。87 快照本身没有起始时刻。
    fn update_directory(&mut self, update: Notification, now: u64) -> Result<()> {
        let ready: Vec<_> = match &update {
            Notification::States(rows) => rows
                .iter()
                .filter_map(|&(id, state)| (state == wire::READY).then_some(id))
                .collect(),
            _ => Vec::new(),
        };
        self.directory.apply(update)?;
        self.ready_since.retain(|id, _| {
            self.directory
                .rooms
                .iter()
                .any(|r| r.room == *id && r.state == wire::READY)
        });
        for id in ready {
            self.ready_since.entry(id).or_insert(now);
        }
        Ok(())
    }
}

impl CharacterFlow {
    /// 返回键先交给已打开的菜单、输入框及普通窗口，不能越过这些窗口退席或切换成绩。
    pub(super) fn war_covered(&self) -> bool {
        let ui = &self.game_ui;
        self.state.modal.is_some()
            || self.state.pending
            || self.pad.editing()
            || self.party.blocked()
            || ui.chatting.editing()
            || ui.options.captures_keys()
            || ui.options.modal()
            || !ui.manager.accepts_gameplay_input()
            || ui
                .manager
                .visible()
                .any(|w| w.kind != crate::game_ui::WindowKind::Popup(0))
    }

    /// A6B502…A6B557 检查本机角色在当前城镇的开店标志，访客不触发店主提示。
    pub(super) fn war_store_open(&self) -> bool {
        self.town.as_ref().is_some_and(|town| {
            self.game_ui
                .private_store
                .open_in(town.entry.actor_id, &town.entry)
        })
    }

    /// A482C8 通过账号改键表取得动作 57，与内容菜单的绑定一致。
    pub(super) fn war_shortcut(&self, key: &str) -> bool {
        self.state.page == Page::Town
            && self.state.modal.is_none()
            && !self.state.pending
            && !self.game_ui.chatting.editing()
            && crate::game_ui::options::index(key)
                .and_then(|k| self.game_ui.options.current.keys.action(k))
                == Some(57)
    }

    /// A482FD 在选档窗口再次收到原快捷键时关闭，不能让按下沿穿透到城镇。
    fn close_war_by_key(&mut self, key: &str) -> bool {
        if self.war.windows.get_mut().selecting_difficulty() && self.war_shortcut(key) {
            self.war.windows.get_mut().close();
            self.dirty = true;
            return true;
        }
        false
    }

    /// 仅接管移动端城镇的战场选择页，入座后沿用房内的模态和退场顺序。
    pub(super) fn touch_war_selection(&self, touch: bool) -> bool {
        touch
            && self.state.page == Page::Town
            && !self.war.joined()
            && self.war.windows.borrow().visible()
            && self.worldmap.is_none()
            && !self.pvp.blocked()
            && !GetStateCashShop(&self.game_ui)
    }

    /// 954462…95446A 由内容菜单打开窗口 86，房间来自频道推送，未入座前保持城镇。
    pub(super) fn open_war(&mut self) {
        if self.state.page == Page::Town
            && self.pvp.current().is_none()
            && !self.pvp.showing_panel()
            && self.worldmap.is_none()
            && self.party.own.is_none()
            && !self.war.blocked()
        {
            self.war.windows.get_mut().open();
            self.repeat_keys.clear();
            self.dirty = true;
        }
    }

    /// 组装按键与绘制共用的只读资料，操作本身只能变更窗口局部选择。
    fn war_view(&self) -> Option<View<'_>> {
        let local = self.active.as_ref()?.actor_id;
        let level = self.state.characters.get(self.state.selected?)?.level;
        let (kc, kp) = self
            .dungeon
            .as_ref()
            .and_then(DungeonScene::war_points)
            .unwrap_or_default();
        let war = &self.war;
        Some(View {
            rooms: &war.directory.rooms,
            characters: &self.party.characters,
            busy: &self.party.away,
            local,
            level,
            gold: self.game_ui.data.inventory.currency(0).unwrap_or_default(),
            current: war.directory.find(local),
            minimum: self.dungeon.as_ref().and_then(DungeonScene::war_minimum),
            result: war.result,
            kc,
            kp,
            fp: &war.fp,
            elapsed_ms: war.elapsed,
            phase_ms: war.phase_elapsed,
            progress: self.dungeon.as_ref().and_then(DungeonScene::war_progress),
            kills: self.dungeon.as_ref().and_then(DungeonScene::war_kills),
        })
    }

    /// 入座切图时城镇时间已经合入 session_elapsed，同批的 88、90 不得重复累加。
    fn war_time(&self, scene: &Scene) -> u64 {
        if self.war.joined()
            && self
                .dungeon
                .as_ref()
                .is_some_and(|d| d.world.map_path != scene.path)
        {
            self.session_elapsed
        } else {
            self.session_elapsed.wrapping_add(scene.elapsed_ms)
        }
    }

    /// 88 变更阶段时重置计时，场景重建不会重启当前阶段。
    pub(super) fn war_clock(&mut self, scene: &mut Scene) {
        if self.war.joined() {
            let now = self.war_time(scene);
            let previous = self.war.elapsed;
            self.war.phase_elapsed = now.saturating_sub(self.war.phase_since) as u32;
            self.war.elapsed = now.saturating_sub(self.war.since) as u32;
            // A81030 进入状态 2，A7FECD 进入状态 13。重绘和跳帧均按跨过的时点播放一次。
            if self.war.result.is_some() {
                for (at, sound) in [(4000, "M_RESULT"), (18200, "RESULT_FLASH")] {
                    if previous < at && self.war.elapsed >= at {
                        scene.audio.play(sound);
                    }
                }
            }
            self.dirty = true;
        }
    }

    /// 计分和倒计时随常驻层绘制，选择、邀请和成绩窗在普通窗口之后建立模态层。
    pub(super) fn draw_war(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
    ) -> Result<()> {
        if (self.war.joined() || self.war.blocked())
            && let Some(view) = self.war_view()
        {
            // 常驻栏与它的触区一起让位。战场自己的选择、邀请和结算仍由上层模态路径绘制。
            if scene.touch_controls && !self.war.blocked() && self.war_covered() {
                self.war.windows.borrow_mut().fold_scores();
                return Ok(());
            }
            self.war
                .windows
                .borrow_mut()
                .build(scene, assets, font, &view)?;
            // 选房状态保留在下层。邀请沿用公共问答窗、来源代际与超时，关闭后回到原分页和详情。
            if self.touch_war_selection(scene.touch_controls) && self.party.war_inviter().is_some()
            {
                self.party.build(
                    scene,
                    assets,
                    font,
                    view.local,
                    false,
                    self.town.as_ref().is_some_and(|town| town.entry.town == 7),
                    &self.pvp,
                    &self.game_ui,
                )?;
            }
        }
        Ok(())
    }

    /// 房间命令沿用选择角色的连接，发送成功不预扣费用或提前切图。
    fn send_war(&self, cmd: Command) -> Result<()> {
        let f = cmd.frame()?;
        self.network
            .as_ref()
            .context("missing war session")?
            .requests
            .send(Request::Battle(f.opcode, f.body))
            .context("war session closed")
    }

    /// A7F1AD、954715 都用本人原席号和 FF 请求退房。
    pub(super) fn leave_war(&self) -> Result<()> {
        if let Some(entry) = &self.war.entry
            && let Some(i) = self
                .war
                .directory
                .find(entry.actor_id)
                .and_then(|r| r.seat(entry.actor_id))
        {
            self.send_war(Command::Seat(i, wire::OPEN))?;
        }
        Ok(())
    }

    /// 入口按钮和快捷操作共用相同的频道命令。
    fn war_action(&mut self, assets: &Assets, action: Option<ui::Action>) -> Result<()> {
        self.dirty = true;
        match action {
            Some(ui::Action::Enter(id)) => self.send_war(Command::Enter(id))?,
            Some(ui::Action::Quick) => self.send_war(Command::Quick)?,
            Some(ui::Action::Team(team)) => {
                if let Some(v) = self.war_view()
                    && let Some(i) = v.current.and_then(|r| r.seat(v.local))
                {
                    self.send_war(Command::Seat(i, team))?;
                }
            }
            Some(ui::Action::Invite(id)) => {
                self.send(Request::Party(dnf_protocol::party::Command::InviteWar(id)))?
            }
            Some(ui::Action::NoInvite) => {
                self.game_ui
                    .chatting
                    .system_notice(23, assets.strings.getStr(448)?.into());
            }
            Some(ui::Action::Leave) => self.leave_war()?,
            Some(ui::Action::Close) | None => {}
        }
        Ok(())
    }

    /// 下拉、滚动及确认均使用原控件事件，拦截弹窗空白区点击。
    pub(super) fn war_events(
        &mut self,
        assets: &Assets,
        events: &[crate::scene::UiEvent],
    ) -> Result<bool> {
        if self.war.joined() || self.war.blocked() {
            for event in events {
                let Some(name) = event.name.strip_prefix("war:") else {
                    continue;
                };
                if self.state.pending {
                    return Ok(true);
                }
                match &event.kind {
                    EventKind::Clicked => {
                        if let Some(view) = self.war_view() {
                            let action = self.war.windows.borrow_mut().click(name, &view);
                            self.war_action(assets, action)?;
                        }
                        return Ok(true);
                    }
                    EventKind::ValueChanged(n) => {
                        self.war
                            .windows
                            .get_mut()
                            .scroll(name, (*n).max(0) as usize);
                        self.dirty = true;
                        return Ok(true);
                    }
                    _ => {}
                }
            }
        }
        Ok(self.war.blocked())
    }

    /// END 只改变成绩覆盖层，松键仍交给原始键盘设备清理。
    pub(super) fn war_key_state(&mut self, key: &str) -> bool {
        // 问答期间屏蔽底层战场快捷键，回车和返回交由带 Scene 的单次按键分派核对来源。
        if self.touch_war_selection(self.pad.enabled)
            && self.state.modal.is_none()
            && self.party.war_inviter().is_some()
        {
            return !matches!(key, "Enter" | "Escape");
        }
        if self.close_war_by_key(key) {
            return true;
        }
        if key == "End"
            && !self.war_covered()
            && self
                .war
                .entry
                .as_ref()
                .and_then(|e| self.war.directory.find(e.actor_id))
                .is_some_and(|r| matches!(r.state, wire::BATTLE_SPAWN | wire::BATTLE_PAUSE))
        {
            self.war.windows.get_mut().toggle_ranking();
            self.dirty = true;
            return true;
        }
        self.war.blocked() && key != "Escape"
    }

    /// 先关闭最上层弹窗，等待区退出由服务器确认。
    pub(super) fn war_key(&mut self, key: &str) -> Result<bool> {
        if self.close_war_by_key(key) {
            return Ok(true);
        }
        let visible = self.war.windows.get_mut().visible();
        if key == "Escape" && self.war.joined() && !self.war.blocked() && self.war_covered() {
            return Ok(false);
        }
        if key == "Escape"
            && (self.war.joined() || self.war.blocked())
            && let Some(view) = self.war_view()
            && (visible || view.current.is_some_and(|r| r.state <= wire::READY))
        {
            if let Some(ui::Action::Leave) = self.war.windows.borrow_mut().escape(&view) {
                self.leave_war()?;
            }
            self.dirty = true;
            return Ok(true);
        }
        Ok(self.war.blocked())
    }

    /// 57B140 本机入座后进入模块 6。按实际成员变更增删远端角色，其他房间不重建本图。
    fn war_directory(
        &mut self,
        assets: &mut Assets,
        scene: &mut Scene,
        update: Notification,
    ) -> Result<()> {
        let local = self.active.as_ref().map(|a| a.actor_id);
        let old = local.and_then(|id| self.war.directory.find(id)).cloned();
        let now = self.war_time(scene);
        self.war.update_directory(update, now)?;
        if self.war.levels.is_none() {
            self.war.levels = Some(WarRoomEqualize::load(&assets.pvf)?);
        }
        let levels = &self.war.levels.as_ref().unwrap().levels;
        let mut titles = BTreeMap::new();
        for r in &self.war.directory.rooms {
            if r.state > wire::READY || !r.members().iter().any(Option::is_some) {
                continue;
            }
            let band = levels
                .get(usize::from(r.level_separation))
                .context("invalid war band")?;
            let name = ui::invitation_title(assets, band, r)?;
            for actor in r.members().into_iter().flatten() {
                titles.insert(actor, name.clone());
            }
        }
        if local.is_some_and(|id| self.war.directory.find(id).is_some()) {
            titles.clear();
        }
        let prompt = self.party.invitation().map(|i| (i.source, i.war));
        self.party.sync_war_invites(titles);
        self.dirty |= prompt != self.party.invitation().map(|i| (i.source, i.war));
        self.dirty |= self.war.blocked() || self.war.joined();
        let Some(local) = local else { return Ok(()) };
        let next = self.war.directory.find(local).cloned();
        if old == next {
            return Ok(());
        }
        match next {
            None => {
                if let Some(entry) = self.war.entry.take() {
                    self.war.reset(now);
                    self.restore_town(assets, scene, entry)?;
                }
            }
            Some(room) if self.war.entry.is_none() => {
                let entry = self
                    .town
                    .as_ref()
                    .context("war entrance outside town")?
                    .entry
                    .clone();
                if self.maps.is_none() {
                    self.maps = Some(MapCatalog::load(&assets.pvf)?);
                }
                let band = levels
                    .get(usize::from(room.level_separation))
                    .context("missing war band")?;
                let phase_since = self.war.ready_since.get(&room.room).copied().unwrap_or(now);
                let dungeon = DungeonScene::load_war(
                    assets,
                    self.maps.as_ref().unwrap(),
                    self.active.as_mut().context("missing war player")?,
                    &self.party.characters,
                    &self.game_ui.data,
                    room,
                    band,
                    now as i32,
                )?;
                self.game_ui.close_npc()?;
                self.game_ui.close_dungeon_map()?;
                self.game_ui.reopen_dungeon_map = false;
                self.war.entry = Some(entry);
                self.war.reset(now);
                self.war.windows.get_mut().begin_room(assets.touch_controls);
                self.war.phase_since = phase_since;
                self.war.phase_elapsed = now.saturating_sub(phase_since) as u32;
                self.dungeon = Some(dungeon);
                self.enter_dungeon(now)?;
            }
            Some(room) => {
                if old.as_ref().is_none_or(|r| r.state != room.state) {
                    self.war.phase_since = now;
                    self.war.phase_elapsed = 0;
                    if self.war.result.is_none() {
                        self.war.since = now;
                        self.war.elapsed = 0;
                    }
                }
                self.dungeon
                    .as_mut()
                    .context("missing war scene")?
                    .sync_war(
                        assets,
                        self.active.as_mut().context("missing war player")?,
                        &self.party.characters,
                        &self.game_ui.data,
                        room,
                        now as i32,
                        &mut scene.audio,
                    )?;
            }
        }
        self.dirty = true;
        Ok(())
    }

    /// 按包种类隔开相同编号的命令和广播。92 只用于展示，经验、背包和技能点走频道快照。
    pub(super) fn war_frame(
        &mut self,
        assets: &mut Assets,
        scene: &mut Scene,
        f: &Frame,
    ) -> Result<bool> {
        if f.kind == 1 && (matches!(f.opcode, 93..=95) || (f.opcode == 101 && self.war.blocked())) {
            if f.opcode == 95
                && f.body.first() == Some(&0)
                && let Some(room) = &mut self.dungeon
            {
                room.reject_war_death();
            }
            if f.body.first() == Some(&0) && matches!(f.opcode, 93 | 101) {
                self.state.modal = Some(Modal::Notice {
                    message: assets.strings.getStr(1801)?.to_owned(),
                });
                self.dirty = true;
            }
            return Ok(true);
        }
        if f.kind != 0 || !(87..=96).contains(&f.opcode) {
            return Ok(false);
        }
        let update = Notification::parse(f)?;
        if f.opcode <= 89 {
            self.war_directory(assets, scene, update)?;
            return Ok(true);
        }
        if !self.war.joined() {
            return Ok(true);
        }
        let now = self.war_time(scene);
        let d = self.dungeon.as_mut().context("missing war scene")?;
        let active = self.active.as_mut().context("missing war actor")?;
        match update {
            Notification::Monsters(..) | Notification::Start => {
                d.war_notification(f, now as i32, active)?
            }
            Notification::Result(v) => {
                if self.war.result.is_none() {
                    d.war_notification(f, now as i32, active)?;
                    self.war.result = Some(v);
                    self.war.since = now;
                    self.war.elapsed = 0;
                }
            }
            Notification::Fp(rows) => self.war.fp = rows,
            Notification::Kc(seat, points) => {
                // 433505 经 57AA50 检查该席仍有角色，退席后晚到的计分不再入榜。
                if self
                    .war
                    .directory
                    .find(active.actor_id)
                    .is_some_and(|r| r.members()[usize::from(seat)].is_some())
                {
                    d.add_war_points(seat, points);
                }
            }
            Notification::Death {
                seat,
                live,
                coin,
                kp,
                attacker,
            } => {
                if let Some(r) = self.war.directory.find(active.actor_id)
                    && let Some(actor) = r.members()[usize::from(seat)]
                {
                    // 42F054…42F062 仅在受害席与攻击者均有效时给攻击者计分。
                    if let Some(i) = r.seat(attacker) {
                        d.add_war_points(i, kp);
                    }
                    d.war_life(assets, active, actor, live, coin, now as i32)?;
                }
            }
            Notification::GetItem { uid, actor, gain } => {
                d.war_pickup(assets, active.actor_id, uid, actor, gain)?
            }
            _ => unreachable!(),
        }
        self.dirty = true;
        Ok(true)
    }
}

#[cfg(test)]
mod tests;
