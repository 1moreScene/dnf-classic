//! 博肯的公会登记与管理。会长、成员权限最终由频道校验。
mod memo;
mod result;
#[cfg(test)]
mod tests;
use super::{GameUi, mail::editor};
use crate::global::window::SetEnableControl;
use crate::{
    assets::Assets,
    characters::Modal,
    font::Font,
    layout,
    scene::{EventKind, Scene, UiEvent},
};
use anyhow::{Context, Result};
use dnf_protocol::guild::{Command, Member};
use dnf_pvf::ui::{Control, Parameters, parameters::Button};

#[derive(Clone, Debug, Default)]
pub(crate) struct GuildWindow {
    pub(crate) open: bool,
    pub(crate) pending: bool,
    pub(crate) refresh: bool,
    draft: Option<String>,
    memo: Option<String>,
    guild_name: String,
    upgrade_level: Option<u8>,
    name: String,
    name_checked: bool,
    checked_at: Option<u64>,
    registration: bool,
    pub(crate) offline: bool,
    continuation: bool,
    page: u8,
    member_menu: Option<usize>,
    menu_at: [i32; 2],
    local_name: String,
    pub(super) present: std::collections::BTreeMap<String, (bool, bool)>,
    pub(super) portraits: std::collections::BTreeMap<String, dnf_protocol::Character>,
    members: Vec<Member>,
    guild_id: Option<u32>,
    start: usize,
    confirm: Option<Command>,
    pub(crate) invite: Option<(String, String)>,
}

impl GuildWindow {
    /// 9DF332..9DF4B6 按角色对象、其余在线角色、离线角色分三轮追加，各轮保留原次序。
    pub(crate) fn update_presence<'a>(
        &mut self,
        own: &str,
        players: impl Iterator<Item = (&'a str, bool, bool)>,
    ) {
        self.local_name.clear();
        self.local_name.push_str(own);
        self.present.clear();
        self.portraits.clear();
        self.present
            .extend(players.map(|(name, away, grouped)| (name.to_owned(), (away, grouped))));
    }
    /// 9E0B5A → 56DFD0 只对已载入的角色取 Waiting 首帧。只保留当前八行及菜单目标的穿戴。
    pub(crate) fn visible_characters<'a>(
        &mut self,
        players: impl Iterator<Item = &'a dnf_protocol::Character>,
    ) {
        let rows = self.rows();
        let start = self.start.min(rows.len().saturating_sub(8));
        let visible = rows.iter().skip(start).take(8).map(|(_, m)| m.name.as_str())
            .chain(self.member_menu.and_then(|n| self.members.get(n)).map(|m| m.name.as_str()))
            .collect::<std::collections::BTreeSet<_>>();
        self.portraits = players
            .filter(|who| visible.contains(who.name.as_str()))
            .map(|who| (who.name.clone(), who.clone()))
            .collect();
    }

    /// 56E06B 在本机有用户资料而没有角色对象时，回退到职业默认头像。未登记的行另绘 108。
    fn face(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        member: &Member,
        key: &str,
        rect: [i32; 4],
    ) -> Result<()> {
        self.community_face(scene, assets, &member.name, member.job, self.nearby(member), key, rect)
    }

    /// 9DFD4A、9E0B5A 和目标菜单取同一位用户的 Waiting 首帧或职业头像。
    pub(super) fn community_face(
        &self, scene: &mut Scene, assets: &mut Assets, name: &str, job: u8,
        nearby: bool, key: &str, rect: [i32; 4],
    ) -> Result<()> {
        if nearby && let Some(who) = self.portraits.get(name) {
            crate::characters::user_face(scene, assets, who, key, rect)
        } else {
            layout::default_face(scene, assets, job, key, rect)
        }
    }

    /// 9DBE50 为公会和好友共用状态图和频道数字。屏蔽或离线时调用方传入无频道。
    pub(super) fn community_status(
        &self, scene: &mut Scene, assets: &mut Assets, key: &str, [x,y]: [i32; 2],
        name: &str, nearby: bool, channel: u8,
    ) -> Result<()> {
        use super::friends::COMMUNITY;
        let icon = if nearby {
            match self.present.get(name) {
                Some((true, _)) => 154,
                Some((false, true)) => 158,
                _ => 155,
            }
        } else {
            269
        };
        layout::image(scene, assets, &format!("{key}:status"), COMMUNITY, icon, [x,y])?;
        if !nearby && channel != u8::MAX {
            scene.add_control(
                Control::new(
                    format!("{key}:channel"),
                    [x + 3, y + 7],
                    Parameters::NumberSet(dnf_pvf::ui::parameters::NumberSet {
                        path: COMMUNITY.into(), first_frame: 258, digits: 2, spacing: 0,
                        alignment: 0, zero_pad: false, value: channel.into(),
                    }),
                )?,
                assets,
            )?;
        }
        Ok(())
    }
    /// 9E0B33、9E1005 本机持有角色对象时绘制头像和明亮姓名。异频道在线状态由名册单独提供。
    fn nearby(&self, m: &Member) -> bool {
        m.channel != u8::MAX && (m.name == self.local_name || self.present.contains_key(&m.name))
    }

    /// 9E127E..9E13E8 用频道符号区分在线状态，离线取 +150 所存的秒数，按商加一显示。
    fn presence(assets: &Assets, m: &Member) -> Result<String> {
        let seconds = m.offline_seconds;
        if m.channel != u8::MAX {
            Ok(assets.strings.getStr(25000)?.to_owned())
        } else if seconds < 86_400 {
            // 项目要求无历史记录显示零。名册没有额外标志，刚下线不足一秒时也以零显示。
            let hours = if seconds == 0 { 0 } else { seconds / 3600 + 1 };
            Ok(assets
                .strings
                .getStr(25001)?
                .replace("%d", &hours.to_string()))
        } else if seconds > 86_400 && seconds < 31_536_000 {
            Ok(assets
                .strings
                .getStr(25002)?
                .replace("%d", &(seconds / 86_400 + 1).to_string()))
        } else {
            Ok(assets.strings.getStr(25003)?.to_owned())
        }
    }

    /// 离线过滤发生在滚动偏移之前，事件携带频道成员原始下标。
    fn rows(&self) -> Vec<(usize, &Member)> {
        let mut rows: Vec<_> = self
            .members
            .iter()
            .enumerate()
            .filter(|(_, m)| self.offline || m.channel != u8::MAX)
            .collect();
        rows.sort_by_key(|(_, m)| {
            if m.channel == u8::MAX {
                2
            } else if self.nearby(m) {
                0
            } else {
                1
            }
        });
        rows
    }
    /// 9E7AA0 只允许确认本次打开窗口时的等级与价格。
    pub(super) fn confirm_upgrade(&mut self) {
        self.confirm = Some(Command::LevelUp);
    }
    /// A6F00E 点击菜单外部仅收起当前菜单。
    pub(super) fn dismiss_menu(&mut self) -> bool {
        self.open && self.member_menu.take().is_some()
    }
    /// A72744..A72C1C、A73AF3..A73FA7 按目标等级追加管理命令。A73040 仅非会长本人显示退出。
    fn actions(&self, m: &Member, grade: u8) -> Vec<(&'static str, i32)> {
        if self.local_name == m.name {
            return if grade != 1 {
                vec![("guild:leave", 64)]
            } else {
                Vec::new()
            };
        }
        if !matches!(grade, 1 | 2) || m.grade == 1 || (m.grade == 2 && grade != 1) {
            return Vec::new();
        }
        let mut list = vec![("guild:kick", 61)];
        if m.grade == 2 {
            list.push(("guild:delegate", 67));
        }
        if m.grade != 0 {
            list.push(("guild:grade:0", 49));
        }
        if m.grade != 4 {
            list.push(("guild:grade:4", 46));
        }
        if m.grade != 3 {
            list.push(("guild:grade:3", 43));
        }
        if grade == 1 && m.grade != 2 {
            list.push(("guild:grade:2", 52));
        }
        list
    }
}

/// A72744..A72C1C 的公会成员管理命令使用 Popup02.img，第四态复用普通图。
fn command(
    scene: &mut Scene,
    assets: &mut Assets,
    name: &str,
    at: [i32; 2],
    frame: i32,
) -> Result<()> {
    let path = "interface/popup02.img";
    let id = scene.add_control(
        Control::new(
            name,
            at,
            Parameters::Button(Button {
                path: path.into(),
                frames: [frame, frame + 1, frame + 2, frame],
            }),
        )?,
        assets,
    )?;
    scene.set_button_audio(id, "COMMAND_SELECT", None)
}

impl GameUi {
    /// 同一社区窗只缓存当前页可见的角色，不按全频道角色复制装备。
    pub(crate) fn community_characters<'a>(
        &mut self, players: impl Iterator<Item = &'a dnf_protocol::Character>,
    ) {
        if self.guild_window.open {
            self.guild_window.visible_characters(players);
        } else if self.mentor_open() {
            self.guild_window.portraits = players
                .filter(|who| who.name == self.dialog_player || self.mentor.member(&who.name).is_some())
                .map(|who| (who.name.clone(), who.clone())).collect();
        } else if let Some(start) = self.friend_start() {
            let rows = self.friends.sorted(&self.guild_window);
            let visible = rows.iter().skip(start.min(rows.len().saturating_sub(8))).take(8)
                .filter(|m| m.online && !m.blocks_owner).map(|m| m.name.as_str())
                .collect::<std::collections::BTreeSet<_>>();
            self.guild_window.portraits = players.filter(|who| visible.contains(who.name.as_str()))
                .map(|who| (who.name.clone(), who.clone())).collect();
        }
    }

    /// USERINFO 与公会通知可能先后到达，会长标志和成员品级都以频道快照为准。
    pub(super) fn guild_grade(&self) -> Option<u8> {
        let g = self.data.guild.as_ref()?;
        if g.master {
            Some(1)
        } else {
            self.data.guild_grade
        }
    }

    /// A710ED、A71404、9DE543 的学习、升级、公告入口共用相同的管理权限判定。
    pub(super) fn guild_manager(&self) -> bool {
        matches!(self.guild_grade(), Some(1 | 2))
    }

    /// A73A59 除会长与副会长外，优秀级公会成员也能发出邀请。
    pub(crate) fn guild_inviter(&self) -> bool {
        matches!(self.guild_grade(), Some(1..=3))
    }

    /// A71374..A7146C 在未入会时登记创建。已入会时读累计经验和当前级别对应的门槛。
    pub(super) fn guild_npc_action(&self, assets: &Assets) -> Result<Option<bool>> {
        let Some(g) = &self.data.guild else {
            return Ok(Some(false));
        };
        if !self.guild_manager() {
            return Ok(None);
        }
        let rules = assets.guild_rules()?;
        Ok(rules.upgrade_ready(g.level, g.experience).then_some(true))
    }

    /// NPC、社区与邀请各自打开独立的一次会话，旧成员页与未提交的编辑不能复用。
    pub(crate) fn open_guild(&mut self) -> Result<()> {
        self.close_npc()?;
        self.guild_window = GuildWindow {
            open: true,
            page: 1,
            guild_name: self
                .data
                .guild
                .as_ref()
                .map(|g| g.name.clone())
                .unwrap_or_default(),
            upgrade_level: self.data.guild.as_ref().map(|g| g.level),
            ..Default::default()
        };
        Ok(())
    }

    /// A742F0 取点击坐标，A743B9 仅在打开菜单时播放一次。
    pub(crate) fn guild_input(
        &mut self,
        scene: &mut Scene,
        events: &[UiEvent],
        modal: &mut Option<Modal>,
        assets: &Assets,
    ) -> Result<Option<Command>> {
        let w = &self.guild_window;
        if self.data.guild.is_some()
            && !w.pending
            && w.confirm.is_none()
            && w.invite.is_none()
            && w.member_menu.is_none()
            && w.draft.is_none()
            && w.memo.is_none()
        {
            for event in events
                .iter()
                .filter(|e| matches!(e.kind, EventKind::Clicked))
            {
                let target = match event.name.as_str() {
                    "guild:tab:0" => "community:friends",
                    "guild:tab:2" => "community:mentor",
                    "guild:tab:3" => "community:block",
                    _ => continue,
                };
                self.guild_window.open = false;
                self.open_navigation_window(target, assets)?;
                return Ok(None);
            }
        }
        // 名册的管理命令和社交命令共用菜单。悄悄话需释放名册占用的键盘焦点。
        if let Some(index) = self.guild_window.member_menu
            && let Some(member) = self.guild_window.members.get(index)
            && let Some(action) = scene.popup_menu_command(self.friends.menu_target(), events)
                .and_then(|key| key.strip_prefix("guild:"))
                .filter(|key| key.starts_with("party-"))
        {
            let name = member.name.clone();
            self.guild_window.member_menu = None;
            if self.social_action(action, &name) && action == "party-whisper" {
                self.guild_window.open = false;
            }
            return Ok(None);
        }
        let before = self.guild_window.member_menu;
        let cmd = self.guild_events(events, scene.elapsed_ms, modal, assets);
        if self.guild_window.member_menu.is_some() && before.is_none() {
            if let Some(p) = scene.pointer {
                self.friends.new_menu();
                self.guild_window.menu_at = p;
                scene.audio.play("COMMAND_SHOW");
            } else {
                self.guild_window.member_menu = None;
            }
        }
        Ok(cmd)
    }

    /// 接受在线成员的变更，保留正在编辑的公告。请求中的命令由应答驱动刷新。
    pub(crate) fn refresh_guild_window(&mut self) {
        let manager = self.guild_manager();
        let w = &mut self.guild_window;
        let Some(g) = &self.data.guild else {
            return;
        };
        if matches!(w.confirm, Some(Command::LevelUp)) {
            if !manager || w.upgrade_level != Some(g.level) {
                w.confirm = None;
                w.open = false;
            }
            return;
        }
        if !manager {
            w.draft = None;
            w.member_menu = None;
            if !matches!(w.confirm, Some(Command::Remove(ref name)) if name.is_empty()) {
                w.confirm = None;
            }
        }
        if !w.pending {
            w.refresh = true;
        }
    }
    /// syncGuildMembers 的 70/150 首包也可主动推送，关窗仍接收总人数及积分，续页只进入当前列表。
    pub(crate) fn guild_page(&mut self, opcode: u16, body: &[u8]) -> Result<()> {
        use dnf_protocol::guild::*;
        let (first, all) = match opcode {
            CALL_GUILD_MEMBERS => (true, false),
            CALL_GUILD_MEMBERS_NEXT => (false, false),
            CALL_GUILD_ALL_MEMBERS => (true, true),
            CALL_GUILD_ALL_MEMBERS_NEXT => (false, true),
            _ => anyhow::bail!("invalid guild roster opcode"),
        };
        // syncGuildMembers 找不到成员关系时只发失败字节，资料的清理由 139 负责。
        if first && body == [0] {
            return Ok(());
        }
        let (id, header, rows) = Member::page_info(body, first)?;
        if self.data.guild_id != 0 && self.data.guild_id != id {
            return Ok(());
        }
        let Some(guild) = self.data.guild.as_mut() else {
            return Ok(());
        };
        if let Some(header) = header {
            if header.name != guild.name {
                return Ok(());
            }
            guild.members = header.total;
            guild.points = header.points;
        }
        let w = &mut self.guild_window;
        if !w.open || w.offline != all || w.guild_name != guild.name {
            return Ok(());
        }
        if first {
            w.member_menu = None;
            w.members.clear();
            w.guild_id = Some(id);
        } else if !w.continuation || w.guild_id != Some(id) {
            return Ok(());
        }
        anyhow::ensure!(
            w.members.len() + rows.len() <= usize::from(guild.members),
            "invalid guild roster continuation"
        );
        w.continuation =
            rows.len() == 96 && w.members.len() + rows.len() < usize::from(guild.members);
        w.members.extend(rows);
        Ok(())
    }

    /// 9A611C 的回复由收到邀请的角色提交，不能填写另一个公会编号。
    pub(crate) fn guild_events(
        &mut self,
        events: &[UiEvent],
        now: u64,
        modal: &mut Option<Modal>,
        assets: &Assets,
    ) -> Option<Command> {
        let grade = self.guild_grade().unwrap_or_default();
        let w = &mut self.guild_window;
        if !w.open {
            return None;
        }
        for e in events {
            if w.memo.is_some() {
                if let Some(cmd) = w.memo_event(e, modal, assets) {
                    return Some(cmd);
                }
                if w.memo.is_none() {
                    return None;
                }
                continue;
            }
            if w.draft.is_some() {
                if w.pending {
                    continue;
                }
                match (&*e.name, &e.kind) {
                    ("guild:message", EventKind::TextChanged(s)) => {
                        // Handle_GUILD_REGISTRATION 拒绝控制字节，三行正文按宽度自动换行。
                        w.draft = Some(s.chars().filter(|c| !c.is_control()).collect());
                    }
                    ("guild:message-cancel" | "guild:message-close", EventKind::Clicked) => {
                        w.draft = None;
                        return None;
                    }
                    ("guild:message-save", EventKind::Clicked) if matches!(grade, 1 | 2) => {
                        let message = w.draft.take()?;
                        w.pending = true;
                        return Some(Command::Message(message));
                    }
                    _ => {}
                }
                continue;
            }
            if let EventKind::TextChanged(s) = &e.kind {
                if e.name == "guild:name" {
                    w.name_checked &= w.name == *s;
                    w.name.clone_from(s);
                }
                continue;
            }
            if w.pending {
                continue;
            }
            if let EventKind::Checked(v) = e.kind
                && e.name == "guild:offline"
                && w.offline != v
                && w.confirm.is_none()
                && w.member_menu.is_none()
                && self.data.guild.is_some()
            {
                // 9DCE38..9DCE6F 调 5721B0 更新 +44，572112..57212C 按模式发送 150 或 70。
                w.offline = v;
                w.continuation = false;
                w.start = 0;
                w.pending = true;
                w.refresh = false;
                return Some(Command::List(v));
            }
            if let EventKind::ValueChanged(n) = e.kind
                && e.name == "guild:scroll"
            {
                w.start = n as usize;
                w.member_menu = None;
                continue;
            }
            let key = match e.kind {
                EventKind::Clicked => e.name.as_str(),
                EventKind::Submitted(_) if self.data.guild.is_none() => "guild:create",
                _ => continue,
            };
            if matches!(key, "guild:close" | "guild:no") {
                if w.invite.take().is_some() {
                    w.pending = true;
                    w.open = false;
                    return Some(Command::Reply(false));
                }
                self.escape_guild();
                return None;
            }
            let cmd = if w.invite.is_some() {
                if key != "guild:yes" {
                    continue;
                }
                w.invite = None;
                Command::Reply(true)
            } else if w.confirm.is_some() {
                if key != "guild:yes" {
                    continue;
                }
                let command = w.confirm.take()?;
                // 名册或本人的品级可以在确认期间更新，提交前再以新值检查原目标。
                let allowed = match &command {
                    Command::LevelUp => {
                        matches!(grade, 1 | 2)
                            && w.upgrade_level == self.data.guild.as_ref().map(|g| g.level)
                    }
                    Command::Remove(name) if name.is_empty() => grade != 1,
                    Command::Delegate(name) | Command::Remove(name) => {
                        let action = if matches!(command, Command::Delegate(_)) {
                            "guild:delegate"
                        } else {
                            "guild:kick"
                        };
                        w.members
                            .iter()
                            .find(|m| &m.name == name)
                            .is_some_and(|m| w.actions(m, grade).iter().any(|(k, _)| *k == action))
                    }
                    _ => false,
                };
                if !allowed {
                    w.open = !matches!(command, Command::LevelUp);
                    return None;
                }
                command
            } else if self.data.guild.is_none() {
                if !w.registration {
                    if key != "guild:yes" {
                        continue;
                    }
                    w.pending = true;
                    return Some(Command::OpenRegistration);
                }
                let mut notice = |id| {
                    *modal = Some(Modal::Notice {
                        message: assets.strings.get(&id)?.clone(),
                    });
                    None
                };
                match key {
                    "guild:check-name" => {
                        if w.name.is_empty() {
                            return notice(2210);
                        }
                        if w.name.encode_utf16().count() > 14 {
                            return notice(6718);
                        }
                        // 9E74A6 对名称检查单独计时，9E74E3 发送 166。
                        if w.checked_at.is_some_and(|t| now.saturating_sub(t) <= 3000) {
                            return None;
                        }
                        w.checked_at = Some(now);
                        w.name_checked = false;
                        Command::CheckName(w.name.clone())
                    }
                    "guild:create" if !w.name_checked => return notice(6717),
                    "guild:create" => Command::SubmitRegistration,
                    _ => continue,
                }
            } else {
                let target = w.member_menu.take().and_then(|index| w.members.get(index));
                if let Some(m) = target {
                    if !w.actions(m, grade).iter().any(|(k, _)| *k == key) {
                        return None;
                    }
                } else if key == "guild:leave" {
                    return None;
                }
                match key {
                    "guild:prev" | "guild:next" => {
                        w.page = if key == "guild:prev" {
                            w.page.saturating_sub(1).max(1)
                        } else {
                            (w.page + 1).min(3)
                        };
                        return None;
                    }
                    "guild:list" => Command::List(w.offline),
                    "guild:memo-edit" if w.page == 3 => {
                        if w.rows().iter().any(|(_, m)| m.name == w.local_name) {
                            w.memo = Some(String::new());
                        }
                        return None;
                    }
                    "guild:message-edit" if matches!(grade, 1 | 2) => {
                        w.draft = Some(self.data.guild.as_ref()?.message.clone());
                        return None;
                    }
                    "guild:leave" => {
                        w.confirm = Some(Command::Remove(String::new()));
                        return None;
                    }
                    "guild:kick" => {
                        w.confirm = Some(Command::Remove(target?.name.clone()));
                        return None;
                    }
                    "guild:delegate" if target?.grade == 2 => {
                        w.confirm = Some(Command::Delegate(target?.name.clone()));
                        return None;
                    }
                    _ => {
                        if let Some(n) = key
                            .strip_prefix("guild:select:")
                            .and_then(|n| n.parse::<usize>().ok())
                        {
                            let m = w.members.get(n)?;
                            if m.name != w.local_name || !w.actions(m, grade).is_empty() {
                                w.member_menu = Some(n);
                            }
                            return None;
                        }
                        let grade = key.strip_prefix("guild:grade:")?.parse().ok()?;
                        Command::ChangeGrade(target?.name.clone(), grade)
                    }
                }
            };
            if matches!(
                cmd,
                Command::Reply(_) | Command::LevelUp | Command::SubmitRegistration
            ) {
                w.open = false;
            }
            w.pending = true;
            return Some(cmd);
        }
        None
    }

    /// 取消只回退当前确认，邀请必须经过回复请求。
    pub(super) fn escape_guild(&mut self) {
        let w = &mut self.guild_window;
        if w.pending
            || w.invite.is_some()
            || w.draft.take().is_some()
            || w.memo.take().is_some()
            || w.member_menu.take().is_some()
        {
            return;
        }
        if matches!(w.confirm.take(), None | Some(Command::LevelUp)) {
            w.open = false;
        }
    }

    /// 9E6486、9E655B、9E7390。窗口只读已确认的等级、余额和成员表。
    pub(super) fn draw_guild(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
    ) -> Result<()> {
        let w = &self.guild_window;
        if !w.open {
            return Ok(());
        }
        let question = if let Some((guild, who)) = &w.invite {
            Some(
                assets
                    .strings
                    .getStr(6570)?
                    .replacen("%s", who, 1)
                    .replace("%s", guild),
            )
        } else {
            match &w.confirm {
                None if self.data.guild.is_none() && !w.registration => {
                    Some(assets.strings.getStr(946)?.to_owned())
                }
                Some(Command::Remove(s)) if s.is_empty() => {
                    Some(assets.strings.getStr(6591)?.to_owned())
                }
                Some(Command::Remove(s)) => Some(assets.strings.getStr(6592)?.replace("%s", s)),
                Some(Command::Delegate(s)) => Some(assets.strings.getStr(6590)?.replace("%s", s)),
                Some(Command::LevelUp) => {
                    let g = self.data.guild.as_ref().context("missing guild")?;
                    let rules = assets.guild_rules()?;
                    let cost = rules
                        .levels
                        .get(g.level as usize)
                        .context("missing guild level")?[2];
                    Some(
                        assets
                            .strings
                            .getStr(6402)?
                            .replacen("%d", &(u16::from(g.level) + 2).to_string(), 1)
                            .replace("%d", &cost.to_string()),
                    )
                }
                _ => None,
            }
        };
        if let Some(s) = question {
            if matches!(w.confirm, Some(Command::LevelUp))
                || (w.invite.is_none() && self.data.guild.is_none())
            {
                scene.begin_modal();
                let title = assets
                    .strings
                    .getStr(if self.data.guild.is_none() { 945 } else { 944 })?
                    .to_owned();
                let lines = layout::lines(font, &s, 182)?;
                let rect = crate::dialog::frame(
                    scene,
                    assets,
                    font,
                    &title,
                    [17, 4 + lines.len() as i32],
                    "guild:close",
                )?;
                for (i, line) in lines.iter().enumerate() {
                    layout::text(
                        scene,
                        assets,
                        font,
                        &format!("guild:question:{i}"),
                        line,
                        [rect[0] + 12, rect[1] + 18 + i as i32 * 13, 182, 13],
                        [255; 4],
                    )?;
                }
                super::window::popup_buttons(
                    scene,
                    assets,
                    font,
                    rect,
                    &[("guild:yes", 0x5398), ("guild:no", 0x5399)],
                )?;
                return scene.register_window(scene.id(scene.modal_start)?, 0, rect, [0; 4], true);
            }
            return super::window::question(
                scene,
                assets,
                font,
                &s,
                "guild",
                &[("guild:yes", 0x539b), ("guild:no", 0x539c)],
            );
        }
        scene.begin_modal();
        if let Some(g) = &self.data.guild {
            // 9DE5C6 的公会页和 9E0346..9E1544 的成员、经验、人数绘制。
            assets.mount("town-area-resources.json")?;
            assets.mount("party-resources.json")?;
            const ADD: &str = "interface/guildwindow_addition.img";
            const COMMUNITY: &str = "interface/community.img";
            let title = super::window::title(assets, 21247, assets.key_name(53)?)?;
            // 本项目移除 9DDE47 的网页入口，底部省去对应两行。
            let rect = crate::dialog::frame(scene, assets, font, &title, [20, 25], "guild:close")?;
            let [x, y, width, _] = rect;
            let grade = self.guild_grade().unwrap_or_default();
            let manager = self.guild_manager();
            super::navigation::community_tabs(scene, assets, font, "guild", [x, y], 1)?;
            let label = 0xffb4cbd9u32.to_le_bytes();
            layout::text(
                scene,
                assets,
                font,
                "guild:title",
                &g.name,
                [x + 25, y + 44, 216, 14],
                0xffabe3ffu32.to_le_bytes(),
            )?;
            layout::image(
                scene,
                assets,
                "guild:notice",
                COMMUNITY,
                370,
                [x - 1, y + 58],
            )?;
            // 9E17F5..9E1846 只绘制首行。9DDF1F..9DDF54 的公告按钮属于会长和副会长。
            if !g.message.is_empty() {
                let prefix = assets.strings.getStr(6723)?.to_owned();
                layout::text(
                    scene,
                    assets,
                    font,
                    "guild:message-prefix",
                    &prefix,
                    [x + 2, y + 61, 70, 14],
                    [255; 4],
                )?;
                layout::text(
                    scene,
                    assets,
                    font,
                    "guild:message-preview",
                    &g.message,
                    [x + 72, y + 61, 150, 14],
                    [255; 4],
                )?;
            }
            if manager {
                scene.add_control(
                    Control::new(
                        "guild:message-edit",
                        [x + 225, y + 60],
                        Parameters::Button(Button {
                            path: COMMUNITY.into(),
                            frames: [381, 382, 383, 381],
                        }),
                    )?,
                    assets,
                )?;
            }
            layout::image(scene, assets, "guild:members", ADD, 0, [x, y + 93])?;
            // 9DCD71..9DCE02 页号限制在 1 到 3，同一批成员切换显示列。
            let page = w.page.clamp(1, 3);
            let columns: &[(i32, i32)] = match page {
                2 => &[(9, -1), (13, 56), (17, 127), (21, 211)],
                3 => &[(1, 0), (42, 89)],
                _ => &[(1, 0), (24, 89), (5, 172)],
            };
            for &(n, dx) in columns {
                layout::image(
                    scene,
                    assets,
                    &format!("guild:column:{n}"),
                    ADD,
                    n,
                    [x + dx, y + 78],
                )?;
            }
            let online = w.members.iter().filter(|m| m.channel != u8::MAX).count();
            let rows = w.rows();
            let max = rows.len().saturating_sub(8);
            let start = w.start.min(max);
            for (i, &(index, m)) in rows.iter().skip(start).take(8).enumerate() {
                let top = y + 96 + 19 * i as i32;
                let key = format!("guild:select:{index}");
                layout::image(
                    scene,
                    assets,
                    &format!("{key}:icon"),
                    COMMUNITY,
                    94,
                    [x + 1, top],
                )?;
                // 9E0B44 以 16×16 绘制头像，无本地角色对象时走 108 帧。
                let face = format!("{key}:face");
                let nearby = w.nearby(m);
                if !nearby {
                    layout::image(scene, assets, &face, COMMUNITY, 108, [x + 1, top])?;
                } else {
                    w.face(scene, assets, m, &face, [x + 1, top, 16, 16])?;
                    // 9E0B60..9E0B80 只在实际头像上绘制会长、副会长标记。
                    if matches!(m.grade, 1 | 2) {
                        layout::image(
                            scene,
                            assets,
                            &format!("{key}:badge"),
                            COMMUNITY,
                            if m.grade == 1 { 350 } else { 351 },
                            [x + 1, top],
                        )?;
                    }
                }
                super::window::hover_hit(
                    scene,
                    assets,
                    font,
                    &key,
                    [x - 2, top - 1, 229, 18],
                    COMMUNITY,
                    22,
                )?;
                let color = if !nearby { [119, 119, 119, 255] } else { label };
                let (name_x, name_w) = match page {
                    2 => (57, 71),
                    3 => (26, 63),
                    _ => (18, 71),
                };
                layout::text(
                    scene,
                    assets,
                    font,
                    &format!("guild:row:{i}"),
                    &m.name,
                    [x + name_x, top + 3, name_w, 14],
                    color,
                )?;
                let muted = if !nearby {
                    [104, 104, 104, 255]
                } else {
                    0xffc485d6u32.to_le_bytes()
                };
                match page {
                    2 => {
                        layout::text(
                            scene,
                            assets,
                            font,
                            &format!("{key}:level"),
                            &format!("Lv.{}", m.level),
                            [x + 24, top + 3, 33, 14],
                            color,
                        )?;
                        let job = assets.growth_title(m.job, m.growth & 15, (m.growth >> 4) & 7)?;
                        layout::text(
                            scene,
                            assets,
                            font,
                            &format!("{key}:job"),
                            &job,
                            [x + 128, top + 3, 83, 14],
                            if !nearby {
                                muted
                            } else {
                                0xff85d6cau32.to_le_bytes()
                            },
                        )?;
                        w.community_status(scene, assets, &key, [x + 213, top + 1], &m.name, nearby, m.channel)?;
                    }
                    3 => {
                        layout::text(
                            scene,
                            assets,
                            font,
                            &format!("{key}:memo"),
                            &m.memo,
                            [
                                x + 102,
                                top + 3,
                                if m.name == w.local_name { 108 } else { 127 },
                                14,
                            ],
                            color,
                        )?;
                        // 9E0B12、9E13F0..9E1412 只在本人可见时把第三页留言按钮贴到对应行。
                        if m.name == w.local_name {
                            scene.add_control(
                                Control::new(
                                    "guild:memo-edit",
                                    [x + 210, top],
                                    Parameters::Button(Button {
                                        path: ADD.into(),
                                        frames: [36, 37, 38, 39],
                                    }),
                                )?,
                                assets,
                            )?;
                        }
                    }
                    _ => {
                        let rank = assets
                            .strings
                            .getStr(match m.grade {
                                1 => 6411,
                                2 => 6412,
                                3 => 6413,
                                4 => 6414,
                                _ => 6415,
                            })?
                            .to_owned();
                        layout::text(
                            scene,
                            assets,
                            font,
                            &format!("{key}:grade"),
                            &rank,
                            [x + 89, top + 3, 84, 14],
                            muted,
                        )?;
                        let presence = GuildWindow::presence(assets, m)?;
                        layout::text(
                            scene,
                            assets,
                            font,
                            &format!("{key}:online"),
                            &presence,
                            [x + 175, top + 3, 57, 14],
                            if m.channel == u8::MAX { color } else { label },
                        )?;
                    }
                }
            }
            if max > 0 {
                layout::vertical_scroll(
                    scene,
                    assets,
                    "guild:scroll",
                    [x, y + 97, width, 152],
                    max.try_into()?,
                    start,
                )?;
            }
            for (key, dx, n) in [("guild:prev", 84, 34), ("guild:next", 130, 38)] {
                scene.add_control(
                    Control::new(
                        key,
                        [x + dx, y + 254],
                        Parameters::Button(Button {
                            path: layout::COMMON.into(),
                            frames: [n, n + 1, n + 2, n + 3],
                        }),
                    )?,
                    assets,
                )?;
            }
            let count = format!("{page}/3");
            layout::text(
                scene,
                assets,
                font,
                "guild:page",
                &count,
                [x + 107, y + 255, 44, 14],
                label,
            )?;
            let show = assets.strings.getStr(6200)?.to_owned();
            layout::text(
                scene,
                assets,
                font,
                "guild:show",
                &show,
                [x + 152, y + 255, 82, 14],
                label,
            )?;
            scene.add_control(
                Control::new(
                    "guild:offline",
                    [x + 224, y + 253],
                    Parameters::CheckBox {
                        checked: w.offline,
                        button: Button {
                            path: layout::COMMON.into(),
                            frames: [49, 50, 51, 52],
                        },
                    },
                )?,
                assets,
            )?;
            let status = layout::image(scene, assets, "guild:status", ADD, 30, [x - 1, y + 273])?;
            let level = assets
                .strings
                .getStr(2206)?
                .replace("%d", &(u16::from(g.level) + 1).to_string());
            layout::text(
                scene,
                assets,
                font,
                "guild:rank",
                &level,
                [x + 5, y + 277, 33, 14],
                label,
            )?;
            // 9E0761..9E079F 末级直接铺满进度条，不再按最后一行的门槛计算。
            let rules = assets.guild_rules()?;
            let next = rules.levels.get(g.level as usize);
            let last = usize::from(g.level) + 1 == rules.levels.len();
            if let Some(row) = next {
                let low = g
                    .level
                    .checked_sub(1)
                    .map_or(0, |i| rules.levels[i as usize][1]);
                // 9E082E..9E0847 的分子和悬停提示相同，均取距上一级门槛的绝对差值。
                let current = g.experience.abs_diff(low);
                let target = row[1].saturating_sub(low);
                // 9E1576..9E1653 的悬停区相对窗口是 (7,268,227,19)，锚点在中间偏下。
                if !last {
                    scene.register_help_text(
                        status,
                        [8, -5, 227, 19],
                        [121, 18],
                        format!("{current}/{target}"),
                    )?;
                }
                let fill = if last {
                    140
                } else {
                    140 * u64::from(current.min(target)) / u64::from(target.max(1))
                };
                if fill > 0 {
                    let gauge = layout::image(
                        scene,
                        assets,
                        "guild:progress",
                        ADD,
                        if !last && g.level >= 9 { 41 } else { 29 },
                        [x + 38, y + 279],
                    )?;
                    scene.set_image_clip(gauge, Some([0, 0, fill as i32, 6]))?;
                }
                // 9E090F..9E0935 首级和中间等级达到要求后显示升级标记。
                if !last && current >= target {
                    layout::image(
                        scene,
                        assets,
                        "guild:ready",
                        COMMUNITY,
                        380,
                        [x + 73, y + 276],
                    )?;
                }
            }
            layout::text(
                scene,
                assets,
                font,
                "guild:points",
                &g.skill_points.to_string(),
                [x + 214, y + 277, 26, 14],
                label,
            )?;
            let total = assets
                .strings
                .getStr(6203)?
                .replacen("%d", &online.to_string(), 1)
                .replacen("%d", &g.members.to_string(), 1)
                .replace("%d", "300");
            let members = format!("{}{}", assets.strings.getStr(6202)?, total);
            layout::text(
                scene,
                assets,
                font,
                "guild:total",
                &members,
                [x, y + 296, width, 14],
                label,
            )?;
            scene.register_window(
                scene.id(scene.modal_start)?,
                w.guild_id.unwrap_or_default().into(),
                rect,
                [0; 4],
                w.member_menu.is_none() && w.draft.is_none() && w.memo.is_none(),
            )?;
            if let Some(memo) = &w.memo {
                memo::draw(scene, assets, font, memo)?;
            } else if let Some(draft) = &w.draft {
                draw_message_window(scene, assets, font, draft)?;
            } else if let Some(index) = w.member_menu
                && let Some(m) = w.members.get(index)
            {
                let actions = w.actions(m, grade);
                let social = if m.name == w.local_name { Vec::new() } else if w.nearby(m) {
                    self.social_menu(&m.name)
                } else {
                    self.social_name_menu(&m.name)
                };
                if !actions.is_empty() || !social.is_empty() {
                    let rect = layout::command_rect(w.menu_at, actions.len() + social.len());
                    let [left, top, _, _] = rect;
                    scene.begin_modal();
                    layout::image(
                        scene,
                        assets,
                        "guild:menu",
                        "interface/popup.img",
                        103,
                        [left, top],
                    )?;
                    w.face(
                        scene,
                        assets,
                        m,
                        "guild:target-face",
                        [left + 2, top + 2, 18, 18],
                    )?;
                    layout::text(
                        scene,
                        assets,
                        font,
                        "guild:target",
                        &m.name,
                        [left + 20, top + 6, i32::from(u16::MAX), 13],
                        [255; 4],
                    )?;
                    let offset = social.len();
                    for (i, item) in social.into_iter().enumerate() {
                        super::friends::menu_button(scene, assets, "guild", [left, top + 21 * (i as i32 + 1)], item)?;
                    }
                    for (i, (key, frame)) in actions.into_iter().enumerate() {
                        command(scene, assets, key, [left, top + 21 * ((i+offset) as i32 + 1)], frame)?;
                    }
                    scene.register_popup_menu(self.friends.menu_target(), rect)?;
                }
            }
        } else {
            let title = assets.strings.getStr(945)?.to_owned();
            // 按项目要求只保留名称。6706 取原开场白和末句，沿用 9E6751 的 17 列和名称行位置。
            let prompt = assets.strings.getStr(6706)?;
            let (first, rest) = prompt.split_once('\n').unwrap_or((prompt, ""));
            let last = rest.rsplit_once('，').map_or("", |(_, tail)| tail.trim());
            let lines = [first.trim().to_owned(), last.to_owned()];
            let rect = crate::dialog::frame(scene, assets, font, &title, [17, 9], "guild:close")?;
            let [x, y, width, _] = rect;
            for (i, line) in lines.iter().enumerate() {
                let text_x = x + (width - font.width(line)?) / 2;
                layout::text(
                    scene,
                    assets,
                    font,
                    &format!("guild:prompt:{i}"),
                    line,
                    [text_x, y + 18 + i as i32 * font.height, width, font.height],
                    [255; 4],
                )?;
            }
            layout::image(
                scene,
                assets,
                "guild:field:231",
                "interface/popup.img",
                231,
                [x + 10, y + 67],
            )?;
            editor(
                scene,
                assets,
                font,
                "guild:name",
                "",
                [x + 55, y + 70, 70],
                14,
            )?;
            // 9E6F1F 检查 14 个 UTF-16 码元，不能因字段像素宽度提前拒绝输入。
            let name = scene.find("guild:name")?;
            scene.set_edit_scrollable(name)?;
            scene.set_text(name, &w.name, font)?;
            let check = layout::numbered_button(
                scene,
                assets,
                font,
                "guild:check-name",
                21225,
                [x + 140, y + 63],
                12,
            )?;
            SetEnableControl(scene, check, !w.pending)?;
            super::window::popup_buttons(scene, assets, font, rect, &[("guild:create", 21400)])?;
            SetEnableControl(scene, scene.find("guild:create")?, !w.pending)?;
            scene.register_window(scene.id(scene.modal_start)?, 0, rect, [0; 4], true)?;
            scene.focus = Some(name);
        }
        Ok(())
    }
}

/// 9DCD3E 打开 CNRDGuildMessageWindow。9E34DD..9E3616 用三行编辑框和公共确认按钮。
fn draw_message_window(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    draft: &str,
) -> Result<()> {
    const LIMIT: usize = 100;
    scene.begin_modal();
    let title = assets.strings.getStr(21245)?.to_owned();
    let rect = crate::dialog::popup_frame(
        scene,
        assets,
        font,
        &title,
        [17, 8],
        [(640 - 17 * 12) / 2, (480 - 8 * 13) / 2],
        "guild:message-close",
        "guild:message-panel",
        true,
    )?;
    let [x, y, _, _] = rect;
    layout::image(
        scene,
        assets,
        "guild:message-background",
        "interface/community.img",
        386,
        [x + 9, y + 10],
    )?;
    let edit = scene.add_control(
        Control::new(
            "guild:message",
            [x + 10, y + 10],
            Parameters::EditBox(dnf_pvf::ui::parameters::EditBox {
                background: None,
                size: [190, 3 * font.height + 2 * 5],
                max_units: LIMIT as u32,
                text_width_limit: 190,
                string_id: 0,
            }),
        )?,
        assets,
    )?;
    scene.set_edit_color(edit, [255; 4])?;
    scene.set_edit_scrollable(edit)?;
    let state = scene.states[edit.index()]
        .editor
        .as_mut()
        .context("guild message edit")?;
    state.multiline = Some((font.height + 5, 3));
    state.gbk_limit = Some(LIMIT);
    scene.set_text(edit, draft, font)?;
    scene.focus = Some(edit);
    // 9E3448..9E348D 以代码页长度绘制 EB478C 的 (%d/%d)。
    let size = encoding_rs::GBK.encode(draft).0.len();
    layout::text(
        scene,
        assets,
        font,
        "guild:message-size",
        &format!("({size}/{LIMIT})"),
        [x + 105, y + 58, 90, 14],
        0xff00ffffu32.to_le_bytes(),
    )?;
    super::window::popup_buttons(
        scene,
        assets,
        font,
        rect,
        &[
            ("guild:message-save", 0x5398),
            ("guild:message-cancel", 0x5399),
        ],
    )?;
    scene.register_window(scene.id(scene.modal_start)?, 0, rect, [0; 4], true)
}
