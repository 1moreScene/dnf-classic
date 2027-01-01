//! 社区 16 的好友名册、CNRDFriendAddRemoveWindow 与 CNRDFriendRemoveConfirmWindow。
use super::{GameUi, mail::editor, window};
use crate::{
    assets::Assets,
    characters::Modal,
    control_windows::CNRDPopupMenu,
    font::Font,
    layout,
    scene::{EventKind, Scene, UiEvent},
};
use anyhow::Result;
use dnf_protocol::friends::{Change, Entry, LIMIT, Notice, OFFLINE, Reply, Request};
use dnf_pvf::ui::{Control, Parameters, parameters::Button};
use std::collections::BTreeMap;

const COLOR: [u8; 4] = 0xff9bc8e6u32.to_le_bytes();
pub(super) const COMMUNITY: &str = "interface/community.img";

#[derive(Clone, Debug)]
enum Source {
    Friend(u32),
    Blocked,
    Mentor,
}

#[derive(Clone, Debug)]
struct Menu {
    name: String,
    source: Source,
    at: Option<[i32; 2]>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Friends {
    rows: Vec<Entry>,
    recent: BTreeMap<String, (bool, u64)>,
    menu: Option<Menu>,
    menu_generation: u64,
    edit: Option<Request>,
    confirm: Option<String>,
    send: Option<Request>,
    error: Option<i32>,
    pub(super) pending: bool,
}

impl Friends {
    /// 5724D0 按名检索与客户端保持一致，离线和对方屏蔽都不解除单向关系。
    pub(crate) fn contains(&self, name: &str) -> bool {
        self.rows.iter().any(|row| row.name == name)
    }

    /// 名字菜单和在线状态绘制均不能借助同屏角色绕过对方的屏蔽。
    pub(crate) fn online(&self, name: &str) -> Option<bool> {
        self.rows
            .iter()
            .find(|row| row.name == name)
            .map(|row| row.online && !row.blocks_owner)
    }

    /// 9DF0A0 按本地对象、跨区在线、离线和本地被屏蔽分组，各组保留列表顺序。
    pub(super) fn sorted<'a>(&'a self, guild: &super::guild::GuildWindow) -> Vec<&'a Entry> {
        let mut rows = self.rows.iter().collect::<Vec<_>>();
        rows.sort_by_key(|entry| {
            match (
                guild.present.contains_key(&entry.name),
                entry.online,
                entry.blocks_owner,
            ) {
                (true, _, false) => 0,
                (false, true, _) => 1,
                (false, false, _) => 2,
                (true, _, true) => 3,
            }
        });
        rows
    }

    /// 社区与公会共用弹出菜单，每次重新指定目标后，旧的鼠标按下事件便不再有效。
    pub(super) fn new_menu(&mut self) {
        self.menu_generation = self.menu_generation.wrapping_add(1);
    }

    /// 公会成员和好友的名字、按钮可能相同，通过菜单代次区分所属目标。
    pub(super) fn menu_target(&self) -> CNRDPopupMenu {
        CNRDPopupMenu::Community(self.menu_generation)
    }

    /// 9DC9FD、9DC889 的点击结果绑定角色，不把可因上线而变动的行号留到命令执行时。
    pub(super) fn select(&mut self, id: u32) {
        if let Some(entry) = self.rows.iter().find(|row| row.character_id == id) {
            self.menu = Some(Menu {
                name: entry.name.clone(),
                source: Source::Friend(id),
                at: None,
            });
        }
    }

    /// 9DC8A7 黑名单不含角色号，使用原名单名字建立菜单。
    pub(super) fn select_blocked(&mut self, name: String) {
        self.menu = Some(Menu {
            name,
            source: Source::Blocked,
            at: None,
        });
    }

    /// 9DD0CE 与 9DD135 的师徒行只有名字，在线目标仍沿用同频道角色菜单。
    pub(super) fn select_mentor(&mut self, name: &str) {
        self.menu = Some(Menu { name: name.to_owned(), source: Source::Mentor, at: None });
    }

    /// 替换名册后只有所指角色已离开时才撤销菜单，避免重复刷新关闭有效菜单。
    pub(super) fn dismiss_stale_mentor_menu(&mut self, mentor: &super::mentor::Mentor) {
        if self.menu.as_ref().is_some_and(|m| matches!(m.source, Source::Mentor) && mentor.member(&m.name).is_none()) {
            self.dismiss_menu();
        }
    }

    /// 9DCA43 只在本次点击时记录坐标，后续场景重建不跟随鼠标移动。
    pub(super) fn place_menu(&mut self, scene: &Scene) {
        if let Some(menu) = self.menu.as_mut()
            && menu.at.is_none()
        {
            if let Some(point) = scene.pointer {
                menu.at = Some(point);
                self.new_menu();
            } else {
                self.menu = None;
            }
        }
    }

    /// 9DCA02..9DCA1E 只允许未屏蔽本人的好友尝试打开本机角色菜单，黑名单页始终按姓名操作。
    pub(crate) fn local_menu(&self, mentor: &super::mentor::Mentor) -> Option<(&str, [i32; 2])> {
        let menu = self.menu.as_ref()?;
        let visible = match menu.source {
            Source::Friend(id) => self.rows.iter().any(|r| r.character_id == id && r.name == menu.name && r.online && !r.blocks_owner),
            Source::Mentor => mentor.member(&menu.name).is_some_and(|r| r.channel != OFFLINE && !r.blocks_owner),
            Source::Blocked => false,
        };
        visible.then_some((menu.name.as_str(), menu.at?))
    }

    /// 关闭或重建名册时取消已失效的命令菜单，不影响服务端正在处理的请求。
    pub(crate) fn dismiss_menu(&mut self) {
        self.menu = None;
    }

    /// 130 重新同步账号名单时，不允许此前捕获的解除操作命中另一位角色。
    pub(super) fn dismiss_blocked_menu(&mut self) {
        if self.menu.as_ref().is_some_and(|m| matches!(m.source, Source::Blocked)) {
            self.dismiss_menu();
        }
    }

    /// 9DCAAD/9DCAE6 以窗口参数 0、1 选择添加或删除输入框。
    pub(super) fn begin(&mut self, remove: bool) {
        if !self.modal() && !self.pending {
            self.edit = Some(if remove {
                Request::Remove(String::new())
            } else {
                Request::Add(String::new())
            });
        }
    }

    /// 角色菜单和名称编辑框共用发送队列。
    pub(crate) fn add(&mut self, name: String) {
        if !self.pending && self.send.is_none() {
            self.send = Some(Request::Add(name));
        }
    }

    /// 9A5DCE 名字失效立即提示，确认提交时仍要二次核验。
    pub(crate) fn remove(&mut self, name: String) {
        if !self.pending && !self.modal() {
            if self.contains(&name) {
                self.confirm = Some(name);
            } else {
                self.error = Some(937);
            }
        }
    }

    /// 命令菜单、编辑框和删除确认均独占鼠标与键盘。
    pub(crate) fn modal(&self) -> bool {
        self.menu.is_some() || self.edit.is_some() || self.confirm.is_some()
    }

    /// 一次 Enter 仅推进一个窗口。空名保留编辑框，9E1F65 在它之上弹出提示。
    pub(crate) fn key(&mut self, key: &str) {
        match key {
            "Escape" => {
                self.menu = None;
                self.edit = None;
                self.confirm = None;
            }
            "Enter" => {
                if let Some(name) = self.confirm.take() {
                    self.send = Some(Request::Remove(name));
                } else if let Some(Request::Add(name) | Request::Remove(name)) = &self.edit {
                    if name.is_empty() {
                        self.error = Some(936);
                        return;
                    }
                    match self.edit.take() {
                        Some(Request::Add(name)) => self.add(name),
                        Some(Request::Remove(name)) => self.remove(name),
                        None => {}
                    }
                }
            }
            _ => {}
        }
    }

    /// 572550 先检查容量，重复只拦截下标大于零的记录，首项由命令 63 应答处理。
    fn local_failure(&self, cmd: &Request) -> Option<i32> {
        match cmd {
            Request::Add(_) if self.rows.len() >= LIMIT => Some(396),
            Request::Add(name) if self.rows.iter().skip(1).any(|row| row.name == *name) => {
                Some(397)
            }
            Request::Add(name) if name.contains('\'') => Some(143),
            Request::Remove(name) if !self.contains(name) => Some(398),
            _ => None,
        }
    }

    /// 5730D0 对同名应答重复到达保持幂等，清理该角色的菜单和消息计时。
    pub(super) fn forget(&mut self, name: &str) {
        self.rows.retain(|row| row.name != name);
        self.recent.remove(name);
        if self.menu.as_ref().is_some_and(|m| m.name == name) {
            self.menu = None;
        }
        if self.confirm.as_deref() == Some(name) {
            self.confirm = None;
        }
    }

    /// 572A80/572AC0 总是更新资料，573B00 只抑制两秒内重复的同向提示。
    fn status(&mut self, name: &str, channel: u8, online: bool, blocked: bool, now: u64) -> bool {
        let Some(row) = self.rows.iter_mut().find(|row| row.name == name) else {
            return false;
        };
        row.channel = if online { channel } else { OFFLINE };
        row.online = online;
        row.blocks_owner = blocked;
        self.announce(name, online, now)
    }

    /// 573D70 在好友、师徒之间按同一方向和名字消重；各自名册仍独立更新。
    pub(super) fn announce(&mut self, name: &str, online: bool, now: u64) -> bool {
        if self
            .recent
            .get(name)
            .is_some_and(|&(on, t)| on == online && now.saturating_sub(t) < 2000)
        {
            return false;
        }
        self.recent.insert(name.to_owned(), (online, now));
        // 573D91..573DE1 先查同名好友的 +13C，避免 72 绕过好友名册中已有的屏蔽标志。
        !self.rows.iter().any(|row| row.name == name && row.blocks_owner)
    }
}

/// 9E2160、9E3A80 与 9DB9D0 都用十二字、112 像素的姓名框，底图为 Community.img 157。
pub(super) fn name_dialog(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    prefix: &str,
    title: i32,
    name: &str,
) -> Result<()> {
    scene.begin_modal();
    assets.mount("town-area-resources.json")?;
    let title = assets.strings.getStr(title)?.to_owned();
    let rect = crate::dialog::frame(
        scene,
        assets,
        font,
        &title,
        [if prefix == "mentor" { 15 } else { 14 }, 6],
        &format!("{prefix}:close"),
    )?;
    let friend = prefix == "friends";
    let [x, y, _, _] = rect;
    let (left, top) = if friend {
        (x + 46, y + 25)
    } else if prefix == "mentor" {
        (x + 49, y + 25)
    } else {
        (x + 49, y + 20)
    };
    let [x, y] = [left - 41, top - 4];
    let bg = layout::image(
        scene,
        assets,
        &format!("{prefix}:background"),
        COMMUNITY,
        157,
        [x, y],
    )?;
    // Citris.dll 的 hook_DrawCommunityNameInputSprite 仅替换 9E212C 和 9E3A4C 的英文标签。
    if matches!(prefix, "friends" | "mentor") && assets.chinese_numbered_strings_loaded() {
        scene.set_image_clip(bg, Some([33, 0, 122, 18]))?;
        let label = "名称:"; // Citris-60/Citris.dll 文件偏移 4EB40。
        let width = font.width(label)?;
        let height = if (10..=18).contains(&font.height) { font.height } else { 12 };
        layout::text(
            scene, assets, font, &format!("{prefix}:label"), label,
            [x + (31 - width).max(-2), y + (18 - height) / 2, width, height], 0xffe8d598u32.to_le_bytes(),
        )?;
    }
    let field = format!("{prefix}:name");
    editor(scene, assets, font, &field, name, [left, top, 112], 12)?;
    let id = scene.find(&field)?;
    scene.set_edit_skin(id, None, assets)?;
    scene.focus(Some(id))?;
    let accept = format!("{prefix}:accept");
    let cancel = format!("{prefix}:cancel");
    let buttons = [(accept.as_str(), 21400), (cancel.as_str(), 40003)];
    window::popup_buttons(
        scene,
        assets,
        font,
        rect,
        &buttons[..if friend { 2 } else { 1 }],
    )?;
    scene.register_window(scene.id(scene.modal_start)?, 0, rect, [0; 4], true)
}

/// A6FC00 的命令按钮以本窗口为前缀，避免和同帧的城镇、队伍命令重名。
pub(super) fn menu_button(
    scene: &mut Scene,
    assets: &mut Assets,
    prefix: &str,
    at: [i32; 2],
    (name, path, frames): (&str, &str, [i32; 4]),
) -> Result<()> {
    let id = scene.add_control(
        Control::new(
            format!("{prefix}:{name}"),
            at,
            Parameters::Button(Button {
                path: path.into(),
                frames,
            }),
        )?,
        assets,
    )?;
    scene.set_button_audio(id, "COMMAND_SELECT", None)
}

impl GameUi {
    /// 已有确认或提示时排在其后，不能覆盖其他窗口正在等待的回答。
    pub(super) fn social_error(
        &mut self,
        assets: &Assets,
        id: i32,
        modal: &mut Option<Modal>,
    ) -> Result<()> {
        self.social_message(assets.strings.getStr(id)?.to_owned(), modal);
        Ok(())
    }

    /// 失败信息可能包含角色名或服务端错误码，格式化后共用原提示队列。
    pub(super) fn social_message(&mut self, message: String, modal: &mut Option<Modal>) {
        if modal.is_none() {
            *modal = Some(Modal::Notice { message });
        } else {
            self.guild_notices.push_back(message);
        }
    }

    /// 573D70、573F40 以 24 类消息提示角色进入频道或退出游戏。
    pub(super) fn social_presence(&mut self, assets: &Assets, name: &str, online: bool, channel: u8) -> Result<()> {
        let msg = assets.strings.getStr(if online { 671 } else { 670 })?
            .replace("%d", &channel.to_string()).replace("%s", name);
        self.chatting.system_notice_color(24, msg, Some(COLOR));
        Ok(())
    }

    /// 各入口在提交前共用同一次本地检查，等待期间不重复提交。
    pub(crate) fn friends_request(
        &mut self,
        assets: &Assets,
        modal: &mut Option<Modal>,
    ) -> Result<Option<Request>> {
        if let Some(id) = self.friends.error.take() {
            self.social_error(assets, id, modal)?;
            return Ok(None);
        }
        let Some(cmd) = self.friends.send.take() else {
            return Ok(None);
        };
        if let Some(id) = self.friends.local_failure(&cmd) {
            self.social_error(assets, id, modal)?;
            return Ok(None);
        }
        self.friends.pending = true;
        Ok(Some(cmd))
    }

    /// 41891F 和 418B80 分开解释相同的错误号，只有成功的新增显示 27 类消息。
    pub(crate) fn friends_result(
        &mut self,
        assets: &Assets,
        request: &Request,
        reply: Reply,
        modal: &mut Option<Modal>,
    ) -> Result<()> {
        self.friends.pending = false;
        match reply {
            Ok(Change::Added(entry)) => {
                self.blacklist.forget(&entry.name);
                self.chatting.system_notice_color(
                    27,
                    assets.strings.getStr(806)?.replace("%s", &entry.name),
                    Some(COLOR),
                );
                if let Some(row) = self
                    .friends
                    .rows
                    .iter_mut()
                    .find(|row| row.character_id == entry.character_id)
                {
                    *row = entry;
                } else {
                    self.friends.rows.push(entry);
                }
            }
            Ok(Change::Removed(name)) => self.friends.forget(&name),
            Err(code) => {
                let id = match (request, code) {
                    (Request::Add(_), 1) => 13067,
                    (Request::Add(_), 4) => 807,
                    (Request::Add(_), 18) => 808,
                    (Request::Add(_), 21) => 809,
                    (Request::Add(_), 90) => 6424,
                    (Request::Remove(_), 21) => 811,
                    _ => return Ok(()),
                };
                self.social_error(assets, id, modal)?;
            }
        }
        Ok(())
    }

    /// 4306BA 的初始快照不发上下线消息。54/55 与黑名单触发的跨角色应答在关窗时照常更新。
    pub(crate) fn friends_notice(
        &mut self,
        assets: &Assets,
        notice: Notice,
        now: u64,
    ) -> Result<()> {
        match notice {
            Notice::List(mut rows) => {
                // 4307C4 离线时跳过 572A80，保持构造时的零值。后续 54、55 则都写入该位。
                for row in &mut rows {
                    row.blocks_owner &= row.online;
                }
                self.friends.rows = rows;
                self.friends.recent.clear();
                self.friends.dismiss_menu();
            }
            Notice::Removed(name) => self.friends.forget(&name),
            Notice::Unblocked(name) => {
                self.blacklist.forget(&name);
                if self
                    .friends
                    .menu
                    .as_ref()
                    .is_some_and(|m| matches!(m.source, Source::Blocked) && m.name == name)
                {
                    self.friends.dismiss_menu();
                }
            }
            Notice::Status {
                name,
                channel,
                online,
                blocks_owner,
            } => {
                if self
                    .friends
                    .status(&name, channel, online, blocks_owner, now)
                {
                    self.social_presence(assets, &name, online, channel)?;
                }
            }
        }
        Ok(())
    }

    /// 只有当前菜单所属的控件可触发操作，点外部仅关闭当前菜单。
    pub(crate) fn friends_input(&mut self, scene: &mut Scene, events: &[UiEvent]) -> bool {
        if let Some(menu) = &self.friends.menu {
            if std::mem::take(&mut scene.dismiss_popup) {
                self.friends.dismiss_menu();
                return true;
            }
            let Some(action) = scene
                .popup_menu_command(self.friends.menu_target(), events)
                .and_then(|key| key.strip_prefix("friends:"))
            else {
                return false;
            };
            let name = menu.name.clone();
            self.friends.dismiss_menu();
            self.social_action(action, &name);
            return true;
        }
        for e in events {
            match (&e.kind, e.name.as_str()) {
                (EventKind::TextChanged(value), "friends:name") => {
                    if let Some(Request::Add(name) | Request::Remove(name)) = &mut self.friends.edit
                    {
                        name.clone_from(value);
                    }
                }
                (EventKind::Clicked, "friends:accept")
                | (EventKind::Submitted(_), "friends:name") => {
                    self.friends.key("Enter");
                    break;
                }
                (EventKind::Clicked, "friends:cancel" | "friends:close") => {
                    self.friends.key("Escape");
                    break;
                }
                _ => {}
            }
        }
        !events.is_empty()
    }

    /// 9DCA1E 与 9DCA3E 共用玩家菜单。第四页只有角色名，不用当前角色的职业代填。
    pub(super) fn draw_friends(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
    ) -> Result<()> {
        let list = &self.friends;
        if let Some(menu) = &list.menu
            && let Some(at) = menu.at
        {
            let commands = self.social_name_menu(&menu.name);
            let rect @ [x, y, _, _] = layout::command_rect(at, commands.len());
            scene.begin_modal();
            layout::image(
                scene,
                assets,
                "friends:menu",
                "interface/popup.img",
                103,
                [x, y],
            )?;
            if let Some(entry) = list
                .rows
                .iter()
                .find(|entry| matches!(menu.source, Source::Friend(id) if id == entry.character_id))
            {
                self.guild_window.community_face(
                    scene,
                    assets,
                    &entry.name,
                    entry.job,
                    entry.online && !entry.blocks_owner,
                    "friends:target-face",
                    [x + 2, y + 2, 18, 18],
                )?;
            }
            layout::text(
                scene,
                assets,
                font,
                "friends:target",
                &menu.name,
                [x + 20, y + 6, 80, 13],
                [255; 4],
            )?;
            for (i, command) in commands.into_iter().enumerate() {
                menu_button(
                    scene,
                    assets,
                    "friends",
                    [x, y + 21 * (i as i32 + 1)],
                    command,
                )?;
            }
            return scene.register_popup_menu(self.friends.menu_target(), rect);
        }
        if let Some(name) = &list.confirm {
            return window::question(
                scene,
                assets,
                font,
                &format!("{name}{}", assets.strings.getStr(938)?),
                "friends",
                &[("friends:accept", 21400), ("friends:cancel", 21401)],
            );
        }
        if let Some(cmd) = &list.edit {
            let (title, name) = match cmd {
                Request::Add(n) => (21160, n),
                Request::Remove(n) => (21161, n),
            };
            name_dialog(scene, assets, font, "friends", title, name)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
