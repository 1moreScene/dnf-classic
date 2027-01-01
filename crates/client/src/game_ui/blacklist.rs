//! 社区第四页、CNRDBlackListAddRemoveWindow 和 CNRDBlackListRemoveConfirmWindow。
use super::{GameUi, friends::name_dialog, window};
use crate::{
    assets::Assets,
    characters::Modal,
    font::Font,
    scene::{EventKind, Scene, UiEvent},
};
use anyhow::Result;
use dnf_protocol::blacklist::{Entry, Reply, Request};

#[derive(Default, Clone, Debug)]
pub(crate) struct Blacklist {
    pub(super) rows: Vec<Entry>,
    pub(super) selected: Option<String>,
    pub(super) pending: bool,
    refresh: bool,
    entered: bool,
    now: u64,
    requested: Option<u64>,
    received: Option<u64>,
    edit: Option<Request>,
    empty: bool,
    confirm: Option<String>,
    send: Option<Request>,
}

impl Blacklist {
    /// B20948..B20967 进入城镇的首帧做一次查询。换区沿用会话计时，不清空账号名单。
    pub(crate) fn tick(&mut self, now: u64, town: bool) {
        self.now = now;
        if town && !self.entered {
            self.entered = true;
            self.refresh = true;
        }
    }

    /// 572970 根据登记的角色名判断黑名单成员，右键菜单与解除窗口共用同一份回执。
    pub(crate) fn contains(&self, name: &str) -> bool {
        self.rows.iter().any(|entry| entry.name == name)
    }

    /// 解除菜单直接打开 110，仍按提交时的实际名单校验。
    pub(crate) fn unblock(&mut self, name: String) {
        if !self.modal() && self.contains(&name) {
            self.confirm = Some(name);
        }
    }

    /// Handle_FRIEND_CHANGE 的 129 成功应答同步给同账号，不要求此页面已打开。
    pub(super) fn forget(&mut self, name: &str) {
        self.rows.retain(|row| row.name != name);
        if self.selected.as_deref() == Some(name) {
            self.selected = None;
        }
        if self.confirm.as_deref() == Some(name) {
            self.confirm = None;
        }
    }

    /// 572B30 先判容量，572970 返回从零开始的下标。原版首行重复交给 128 的应答处理。
    fn local_failure(&self, cmd: &Request) -> Option<i32> {
        use dnf_protocol::blacklist::LIMIT;
        match cmd {
            Request::Add(_) if self.rows.len() >= LIMIT => Some(4759),
            Request::Add(name) if self.rows.iter().skip(1).any(|row| row.name == *name) => {
                Some(4760)
            }
            Request::Add(name) if name.contains('\'') => Some(143),
            // 572BF8 在本地没有该角色时不发解除命令。
            Request::Remove(name) if !self.contains(name) => Some(4761),
            _ => None,
        }
    }

    /// 9DE6E5 切到黑名单时主动查询，不把别的角色页的行号当作名字。
    pub(super) fn open(&mut self) {
        self.refresh = true;
        self.selected = None;
    }

    /// 9DBAB7/9DBAC5 添加和解除分别用参数 0、1，共用姓名编辑框。
    pub(super) fn begin(&mut self, remove: bool) {
        if self.pending || self.modal() {
            return;
        }
        self.edit = Some(if remove {
            Request::Remove(self.selected.clone().unwrap_or_default())
        } else {
            Request::Add(String::new())
        });
    }

    /// 名称输入与解除确认均阻断街道及下层窗口。
    pub(crate) fn modal(&self) -> bool {
        self.edit.is_some() || self.confirm.is_some()
    }

    /// 9DB84B 和 9DB85F 分别直接登记、进入 110 确认窗。点击确认不复用同一批剩余事件。
    pub(crate) fn events(&mut self, events: &[UiEvent]) {
        for e in events {
            match (&e.kind, e.name.as_str()) {
                (EventKind::TextChanged(value), "blacklist:name") => {
                    if let Some(Request::Add(name) | Request::Remove(name)) = &mut self.edit {
                        name.clone_from(value);
                    }
                }
                (EventKind::Clicked, "blacklist:accept")
                | (EventKind::Submitted(_), "blacklist:name") => {
                    self.key("Enter");
                    break;
                }
                (EventKind::Clicked, "blacklist:cancel" | "blacklist:close") => {
                    self.key("Escape");
                    break;
                }
                _ => {}
            }
        }
    }

    /// 按钮与回车经过相同的确认步骤，取消不提交编辑中的名字。
    pub(crate) fn key(&mut self, key: &str) {
        if key == "Escape" {
            self.confirm = None;
            self.edit = None;
        } else if key == "Enter" {
            if let Some(name) = self.confirm.take() {
                self.send = Some(Request::Remove(name));
            } else if let Some(Request::Add(name) | Request::Remove(name)) = &self.edit {
                if name.is_empty() {
                    self.empty = true;
                    return;
                }
                match self.edit.take() {
                    Some(Request::Remove(n)) => self.confirm = Some(n),
                    cmd => self.send = cmd,
                }
            }
        }
    }

    /// 聊天栏的快捷命令和姓名框共用提交队列。
    pub(crate) fn ignore(&mut self, name: String) {
        self.send = Some(Request::Add(name));
    }

    /// 查询等待期间不丢失 /ignore 提交。查询结果不改变已经确认的目标。
    pub(crate) fn take_request(&mut self) -> Option<Request> {
        if self.pending {
            return None;
        }
        let cmd = if let Some(cmd) = self.send.take() {
            cmd
        } else {
            // 572251..572277 查询间隔为收到回执后十秒、请求后尚未收到时三秒。
            if !std::mem::take(&mut self.refresh)
                || self
                    .received
                    .is_some_and(|t| self.now.saturating_sub(t) < 10_000)
                || self
                    .requested
                    .is_some_and(|t| self.now.saturating_sub(t) < 3_000)
            {
                return None;
            }
            self.requested = Some(self.now);
            Request::List
        };
        self.refresh = false;
        self.pending = true;
        Some(cmd)
    }

    /// 9DBA1B..9DBA84 原编辑框 12 字、112 像素宽，窗口 14×6 格。
    pub(super) fn draw(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
    ) -> Result<()> {
        if let Some(name) = &self.confirm {
            let message = format!("{name}{}", assets.strings.getStr(938)?);
            return window::question(
                scene,
                assets,
                font,
                &message,
                "blacklist",
                &[("blacklist:accept", 21403), ("blacklist:cancel", 21404)],
            );
        }
        let Some(cmd) = &self.edit else { return Ok(()) };
        let (title, name) = match cmd {
            Request::Add(n) => (21237, n),
            Request::Remove(n) => (21238, n),
            Request::List => return Ok(()),
        };
        name_dialog(scene, assets, font, "blacklist", title, name)
    }
}

impl GameUi {
    /// 账号名单和聊天命令进入同一提交入口；本地拒绝时沿用 951100 的提示窗口。
    pub(crate) fn blacklist_request(
        &mut self,
        assets: &Assets,
        modal: &mut Option<Modal>,
    ) -> Result<Option<Request>> {
        // 9DB815 空名只弹提示，输入框继续保留。
        if std::mem::take(&mut self.blacklist.empty) {
            self.social_error(assets, 936, modal)?;
            return Ok(None);
        }
        let Some(cmd) = self.blacklist.take_request() else {
            return Ok(None);
        };
        if let Some(id) = self.blacklist.local_failure(&cmd) {
            self.blacklist.pending = false;
            self.social_error(assets, id, modal)?;
            return Ok(None);
        }
        Ok(Some(cmd))
    }

    /// 418CAC..418DB6 的成功消息与失败码。只有服务端确认后才替换列表。
    pub(crate) fn blacklist_result(
        &mut self,
        assets: &Assets,
        request: &Request,
        reply: Reply,
        modal: &mut Option<Modal>,
    ) -> Result<()> {
        self.blacklist.pending = false;
        match reply {
            Ok(rows) => {
                self.blacklist.received = Some(self.blacklist.now);
                self.friends.dismiss_blocked_menu();
                self.blacklist.rows = rows;
                self.blacklist.selected = None;
                if let Request::Add(name) = request {
                    self.friends.forget(name);
                    self.chatting.system_notice_color(
                        27,
                        assets.strings.getStr(4758)?.replace("%s", name),
                        Some(0xff9bc8e6u32.to_le_bytes()),
                    );
                }
            }
            Err(code) => {
                let id = match (request, code) {
                    (Request::Add(_), 74) => 4760,
                    (Request::Add(_), 76) => 809,
                    (Request::Add(_), 78) => 4759,
                    (Request::Add(_), 90) => 6424,
                    (Request::Remove(_), 75) => 4761,
                    // 418EF0 的名单查询失败只写日志，未识别的错误也不弹通用提示。
                    _ => return Ok(()),
                };
                self.social_error(assets, id, modal)?;
            }
        }
        Ok(())
    }
}
