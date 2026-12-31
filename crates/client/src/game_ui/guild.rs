//! 博肯的公会登记与管理。会长、成员权限最终由频道校验。
use crate::global::window::SetEnableControl;
use super::{GameUi, mail::editor};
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
    pub(crate) server_group: u8,
    pub(crate) pending: bool,
    pub(crate) refresh: bool,
    message_edited: bool,
    name: String,
    address: String,
    checked: [bool; 2],
    checked_at: [Option<u64>; 2],
    address_focus: bool,
    registration: bool,
    offline: bool,
    page: u8,
    member_menu: Option<usize>,
    menu_at: [i32; 2],
    local_name: String,
    present: std::collections::BTreeSet<String>,
    message: String,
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
        players: impl Iterator<Item = &'a dnf_protocol::Character>,
    ) {
        self.local_name.clear();
        self.local_name.push_str(own);
        self.present.clear();
        self.present.extend(players.map(|c| c.name.clone()));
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
            } else if m.name == self.local_name || self.present.contains(&m.name) {
                0
            } else {
                1
            }
        });
        rows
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

/// 取原 popup.img、popup02.img 的三态图。第四态复用普通图。
fn command(
    scene: &mut Scene,
    assets: &mut Assets,
    name: &str,
    at: [i32; 2],
    frame: i32,
) -> Result<()> {
    let path = if frame < 193 {
        "interface/popup02.img"
    } else {
        "interface/popup.img"
    };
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
    /// 注册和成员管理共用 NPC 的公会入口。
    pub(crate) fn open_guild(&mut self) -> Result<()> {
        self.close_npc()?;
        self.guild_window = GuildWindow {
            open: true,
            page: 1,
            message: self
                .data
                .guild
                .as_ref()
                .map(|g| g.message.clone())
                .unwrap_or_default(),
            ..Default::default()
        };
        Ok(())
    }

    /// 9E7AA0 的公会升级入口与 193 帧的登记入口互斥，满级和非会长只打开成员页。
    pub(super) fn guild_upgrade_prompt(&mut self, assets: &Assets) -> Result<()> {
        if let Some(g) = &self.data.guild
            && g.master
            && dnf_pvf::guild::GuildRules::load(&assets.pvf)?
                .levels
                .get(g.level as usize)
                .is_some()
        {
            self.guild_window.confirm = Some(Command::LevelUp);
        }
        Ok(())
    }
    /// A742F0 取点击坐标，A743B9 仅在打开菜单时播放一次。
    pub(crate) fn guild_input(
        &mut self,
        scene: &mut Scene,
        events: &[UiEvent],
        modal: &mut Option<Modal>,
        assets: &Assets,
    ) -> Option<Command> {
        let before = self.guild_window.member_menu;
        let cmd = self.guild_events(events, scene.elapsed_ms, modal, assets);
        if self.guild_window.member_menu.is_some() && before.is_none() {
            if let Some(p) = scene.pointer {
                self.guild_window.menu_at = p;
                scene.audio.play("COMMAND_SHOW");
            } else {
                self.guild_window.member_menu = None;
            }
        }
        cmd
    }

    /// 接受在线成员的变更，保留正在编辑的公告。请求中的命令由应答驱动刷新。
    pub(crate) fn refresh_guild_window(&mut self) {
        let w = &mut self.guild_window;
        if !w.pending {
            w.refresh = true
        }
        if !w.message_edited
            && let Some(g) = &self.data.guild
        {
            w.message.clone_from(&g.message);
        }
    }
    /// 只合并同一公会的连续页，换会和退出后丢弃旧页。
    pub(crate) fn guild_page(&mut self, first: bool, body: &[u8]) -> Result<()> {
        let (id, _, rows) = Member::page(body, first)?;
        let w = &mut self.guild_window;
        if !w.open || self.data.guild.is_none() {
            return Ok(());
        }
        if first {
            w.member_menu = None;
            w.members.clear();
            w.start = 0;
            w.guild_id = Some(id);
        }
        if Some(id) == w.guild_id {
            w.members.extend(rows);
        }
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
        let w = &mut self.guild_window;
        for e in events {
            if matches!(e.kind, EventKind::Focus(true))
                && matches!(e.name.as_str(), "guild:address" | "guild:name")
            {
                w.address_focus = e.name == "guild:address";
            }
            if let EventKind::TextChanged(s) = &e.kind {
                match e.name.as_str() {
                    "guild:name" => {
                        w.checked[0] &= w.name == *s;
                        w.name.clone_from(s)
                    }
                    "guild:address" => {
                        w.checked[1] &= w.address == *s;
                        w.address.clone_from(s)
                    }
                    "guild:message" => {
                        w.message = s.clone();
                        w.message_edited = true;
                    }
                    _ => {}
                }
                continue;
            }
            if w.pending {
                continue;
            }
            if let EventKind::Checked(v) = e.kind
                && e.name == "guild:offline"
            {
                w.offline = v;
                w.member_menu = None;
                w.start = 0;
                continue;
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
                    return Some(Command::Reply(false));
                }
                if w.confirm.take().is_none() && w.member_menu.take().is_none() {
                    w.open = false
                }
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
                w.confirm.take()?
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
                    "guild:check-name" | "guild:check-address" => {
                        let address = key == "guild:check-address";
                        let i = usize::from(address);
                        let value = if address { &w.address } else { &w.name };
                        if value.is_empty() {
                            return notice(2210);
                        }
                        if address {
                            if !(3..=12).contains(&value.encode_utf16().count())
                                || value.starts_with('_')
                                || !value
                                    .encode_utf16()
                                    .all(|c| matches!(c as u8,b'a'..=b'z'|b'0'..=0x57|b'_'))
                            {
                                return notice(6719);
                            }
                        } else if value.encode_utf16().count() > 14 {
                            return notice(6718);
                        }
                        if w.checked_at[i].is_some_and(|t| now.saturating_sub(t) <= 3000) {
                            return None;
                        }
                        w.checked_at[i] = Some(now);
                        w.checked[i] = false;
                        if address {
                            Command::CheckAddress(value.clone())
                        } else {
                            Command::CheckName(value.clone())
                        }
                    }
                    "guild:create" if !w.checked[0] => return notice(6717),
                    "guild:create" if !w.checked[1] => return notice(6720),
                    "guild:create" => Command::SubmitRegistration,
                    _ => continue,
                }
            } else {
                let grade = if self.data.guild.as_ref()?.master {
                    1
                } else {
                    self.data.guild_grade.unwrap_or_default()
                };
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
                    "guild:list" => Command::List(true),
                    "guild:message-save" => Command::Message(w.message.clone()),
                    "guild:invite" if !w.name.is_empty() => Command::Invite(w.name.clone()),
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
                            if !w.actions(m, grade).is_empty() {
                                w.member_menu = Some(n);
                            }
                            return None;
                        }
                        let grade = key.strip_prefix("guild:grade:")?.parse().ok()?;
                        Command::ChangeGrade(target?.name.clone(), grade)
                    }
                }
            };
            w.pending = true;
            return Some(cmd);
        }
        None
    }

    /// 使用原字符串表的错误反馈，失败保留输入内容。
    pub(crate) fn guild_result(
        &mut self,
        assets: &Assets,
        cmd: &Command,
        error: Option<u8>,
        modal: &mut Option<Modal>,
    ) -> Result<()> {
        if self.service_result(assets, cmd, error, modal)? {
            return Ok(());
        }
        let w = &mut self.guild_window;
        w.pending = false;
        if matches!(cmd, Command::Message(_)) && error.is_none() {
            w.message_edited = false;
        }
        if matches!(cmd, Command::Reply(_)) {
            w.open = false;
        }
        if let Some(error) = error {
            let n = match error {
                106 => 6708,
                107 => 6709,
                108 => 6710,
                110 => 6711,
                111 => 6712,
                113 => 6720,
                35 if matches!(cmd, Command::Invite(_)) => 6580,
                31 | 35 => 751,
                38 => 6588,
                39 => 6579,
                77 => 6578,
                86 => 6595,
                87 => 6704,
                89 => 6410,
                3 => 6596,
                _ => 6585,
            };
            *modal = Some(Modal::Notice {
                message: assets.strings.getStr(n)?.into(),
            });
        } else if matches!(cmd, Command::OpenRegistration) {
            w.registration = true;
        } else if let Command::CheckName(value) | Command::CheckAddress(value) = cmd {
            let address = matches!(cmd, Command::CheckAddress(_));
            if value == if address { &w.address } else { &w.name } {
                w.checked[usize::from(address)] = true;
                *modal = Some(Modal::Notice {
                    message: assets
                        .strings
                        .getStr(if address { 6716 } else { 6715 })?
                        .into(),
                });
            }
        } else if matches!(cmd, Command::Create(..) | Command::SubmitRegistration) {
            w.name.clear();
            w.address.clear();
            *modal = Some(Modal::Notice {
                message: assets.strings.getStr(6714)?.into(),
            });
        } else if matches!(cmd,Command::Remove(n) if n.is_empty()) {
            w.open = false;
        }
        Ok(())
    }

    /// 取消只回退当前确认，邀请必须经过回复请求。
    pub(super) fn escape_guild(&mut self) {
        let w = &mut self.guild_window;
        if !w.pending
            && w.invite.is_none()
            && w.confirm.take().is_none()
            && w.member_menu.take().is_none()
        {
            w.open = false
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
                    let rules = dnf_pvf::guild::GuildRules::load(&assets.pvf)?;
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
            let title = assets.strings.getStr(21230)?.to_owned();
            let rect = crate::dialog::frame(scene, assets, font, &title, [20, 27], "guild:close")?;
            let [x, y, width, _] = rect;
            let grade = if g.master {
                1
            } else {
                self.data.guild_grade.unwrap_or_default()
            };
            let manager = matches!(grade, 1 | 2);
            let label = 0xffb4cbd9u32.to_le_bytes();
            let rules = dnf_pvf::guild::GuildRules::load(&assets.pvf)?;
            let next = rules.levels.get(g.level as usize);
            if manager {
                editor(
                    scene,
                    assets,
                    font,
                    "guild:message",
                    &w.message,
                    [x + 10, y + 18, 168],
                    100,
                )?;
                layout::numbered_button(
                    scene,
                    assets,
                    font,
                    "guild:message-save",
                    589,
                    [x + 180, y + 14],
                    12,
                )?;
            } else {
                layout::text(
                    scene,
                    assets,
                    font,
                    "guild:message",
                    &w.message,
                    [x + 10, y + 18, 220, 14],
                    label,
                )?;
            }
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
                // 9E0B44 以 16×16 绘制头像，不在线时走 108 帧。
                let face = format!("{key}:face");
                if m.channel == u8::MAX {
                    layout::image(scene, assets, &face, COMMUNITY, 108, [x + 1, top])?;
                } else {
                    layout::default_face(scene, assets, m.job, &face, [x + 1, top, 16, 16])?;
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
                let color = if m.channel == u8::MAX {
                    [119, 119, 119, 255]
                } else {
                    label
                };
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
                let muted = if m.channel == u8::MAX {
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
                            if m.channel == u8::MAX {
                                muted
                            } else {
                                0xff85d6cau32.to_le_bytes()
                            },
                        )?;
                        if m.channel != u8::MAX {
                            let online = assets.strings.getStr(25000)?.to_owned();
                            layout::text(
                                scene,
                                assets,
                                font,
                                &format!("{key}:status"),
                                &online,
                                [x + 206, top + 3, 25, 14],
                                color,
                            )?;
                        }
                    }
                    3 => {
                        layout::text(
                            scene,
                            assets,
                            font,
                            &format!("{key}:memo"),
                            &m.memo,
                            [x + 102, top + 3, 127, 14],
                            color,
                        )?;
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
                        if m.channel != u8::MAX {
                            let online = assets.strings.getStr(25000)?.to_owned();
                            layout::text(
                                scene,
                                assets,
                                font,
                                &format!("{key}:online"),
                                &online,
                                [x + 179, top + 3, 50, 14],
                                color,
                            )?;
                        }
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
                            path: ADD.into(),
                            frames: [33, 34, 34, 35],
                        },
                    },
                )?,
                assets,
            )?;
            layout::image(scene, assets, "guild:status", ADD, 30, [x - 1, y + 273])?;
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
            if let Some(row) = next {
                let low = g
                    .level
                    .checked_sub(1)
                    .map_or(0, |i| rules.levels[i as usize][1]);
                let fill = 140 * u64::from(g.experience.min(row[1]).saturating_sub(low))
                    / u64::from(row[1].saturating_sub(low).max(1));
                if fill > 0 {
                    let gauge = layout::image(
                        scene,
                        assets,
                        "guild:progress",
                        ADD,
                        if g.level + 1 >= 10 { 41 } else { 29 },
                        [x + 38, y + 279],
                    )?;
                    scene.set_image_clip(gauge, Some([0, 0, fill as i32, 6]))?;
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
            if matches!(grade, 1..=3) {
                editor(
                    scene,
                    assets,
                    font,
                    "guild:name",
                    &w.name,
                    [x + 5, y + 323, 119],
                    29,
                )?;
                command(scene, assets, "guild:invite", [x + 132, y + 319], 200)?;
            }
            scene.register_window(
                scene.id(scene.modal_start)?,
                w.guild_id.unwrap_or_default().into(),
                rect,
                [0; 4],
                w.member_menu.is_none(),
            )?;
            if let Some(index) = w.member_menu
                && let Some(m) = w.members.get(index)
            {
                let actions = w.actions(m, grade);
                if !actions.is_empty() {
                    let rect = layout::command_rect(w.menu_at, actions.len());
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
                    layout::default_face(
                        scene,
                        assets,
                        m.job,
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
                    for (i, (key, frame)) in actions.into_iter().enumerate() {
                        command(scene, assets, key, [left, top + 21 * (i as i32 + 1)], frame)?;
                    }
                    scene.register_window(
                        scene.id(scene.modal_start)?,
                        index as u64,
                        rect,
                        [0; 4],
                        true,
                    )?;
                }
            }
        } else {
            let title = assets.strings.getStr(945)?.to_owned();
            let prompt = assets.strings.getStr(6706)?.to_owned();
            let lines = layout::lines(font, &prompt, 182)?;
            let rect = crate::dialog::frame(
                scene,
                assets,
                font,
                &title,
                [17, 12 + i32::try_from(lines.len())?],
                "guild:close",
            )?;
            let [x, y, _, _] = rect;
            for (i, line) in lines.iter().enumerate() {
                layout::text(
                    scene,
                    assets,
                    font,
                    &format!("guild:prompt:{i}"),
                    line,
                    [x + 10, y + 18 + i as i32 * 12, 182, 13],
                    [255; 4],
                )?;
            }
            for (frame, dy) in [(231, 67), (233, 95)] {
                layout::image(
                    scene,
                    assets,
                    &format!("guild:field:{frame}"),
                    "interface/popup.img",
                    frame,
                    [x + 10, y + dy],
                )?;
            }
            // 9E6BC8..9E6C34 使用频道大区名组成固定前缀，输入的域名仅出现在下方编辑框。
            let group = dnf_protocol::channel::GROUPS
                .get(usize::from(w.server_group.saturating_sub(1)))
                .copied()
                .unwrap_or("unknown");
            let domain = assets.strings.getStr(6707)?.replace("%s", group);
            layout::text(
                scene,
                assets,
                font,
                "guild:domain",
                &domain,
                [x + 14, y + 111, 190, 14],
                [255; 4],
            )?;
            editor(
                scene,
                assets,
                font,
                "guild:name",
                &w.name,
                [x + 55, y + 70, 70],
                12,
            )?;
            editor(
                scene,
                assets,
                font,
                "guild:address",
                &w.address,
                [x + 20, y + 132, 110],
                12,
            )?;
            for (key, dy) in [("guild:check-name", 63), ("guild:check-address", 126)] {
                let button = layout::numbered_button(
                    scene,
                    assets,
                    font,
                    key,
                    21225,
                    [x + 140, y + dy],
                    12,
                )?;
                SetEnableControl(scene, button, !(w.pending))?;
            }
            super::window::popup_buttons(scene, assets, font, rect, &[("guild:create", 21400)])?;
            SetEnableControl(scene, scene.find("guild:create")?, !(w.pending))?;
            scene.register_window(scene.id(scene.modal_start)?, 0, rect, [0; 4], true)?;
            scene.focus = Some(scene.find(if w.address_focus {
                "guild:address"
            } else {
                "guild:name"
            })?);
        }
        Ok(())
    }
}
