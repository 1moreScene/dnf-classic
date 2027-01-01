//! 社区第三页、窗口 11、81、83。邀请答复和名册都是异步通知，不占用其他频道命令的等待状态。
use super::{GameUi, friends::name_dialog, window};
use crate::{
    assets::Assets,
    characters::Modal,
    font::Font,
    scene::{EventKind, Scene, UiEvent},
};
use anyhow::Result;
use dnf_protocol::mentor::{Member, Notice, OFFLINE, Request};

mod roster;

#[derive(Clone, Debug)]
struct Invitation {
    name: String,
    level: u16,
    deadline: u64,
    visible: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Mentor {
    master: Option<Member>,
    students: Vec<Member>,
    requested: Option<u64>,
    received: Option<u64>,
    entered: bool,
    refresh: bool,
    invite: Option<Invitation>,
    generation: u64,
    answer: Option<u8>,
    edit: Option<Request>,
    confirm: Option<String>,
    send: Option<Request>,
    pending: Option<Request>,
    error: Option<i32>,
}

impl Mentor {
    /// 572740、5727B0 先取师父槽，再按原顺序查徒弟。没有师父的空槽不计入人数。
    pub(super) fn member(&self, name: &str) -> Option<&Member> {
        self.master
            .iter()
            .chain(&self.students)
            .find(|m| m.name == name)
    }

    /// 9DE27A、9DE64B 在切入或再次打开第三页时请求最新列表。
    pub(super) fn open(&mut self) {
        self.refresh = true;
    }

    /// 572400 的强制路径允许关系变化后立即查询，不受上次打开窗口的间隔限制。
    fn changed(&mut self) {
        self.requested = None;
        self.received = None;
        self.open();
    }

    /// 9E3E50 在按钮判定前检查计时，包含恰好在到期帧按下接受的情况。
    pub(crate) fn expire(&mut self, now: u64) -> bool {
        if self.invite.as_ref().is_some_and(|i| now >= i.deadline) {
            self.answer(false);
            return true;
        }
        false
    }

    /// 其他模态窗口已占用时邀请仍计时，不能覆盖它们的输入。
    pub(crate) fn tick(&mut self, now: u64, town: bool, available: bool) -> bool {
        if town && !self.entered {
            self.entered = true;
            if self.received.is_none() {
                self.open();
            }
        }
        if self.expire(now) {
            return true;
        }
        if let Some(invite) = &mut self.invite {
            if !town && invite.visible {
                self.answer(false);
                return true;
            }
            if town && available && !invite.visible {
                invite.visible = true;
                return true;
            }
        }
        false
    }

    /// 请求和断绝的应答可异步到达。答复拒绝时没有成功回执，不能在这里锁住后续操作。
    pub(super) fn pending(&self) -> bool {
        self.pending.is_some() || self.send.is_some()
    }

    /// 9DD16C、9DD1A5 以参数 0、1 打开同一姓名窗口。
    pub(super) fn begin(&mut self, remove: bool) {
        if !self.modal() && !self.pending() {
            self.edit = Some(if remove {
                Request::Secede(String::new())
            } else {
                Request::Enter(String::new())
            });
        }
    }

    /// A6DEF7 直接按右键菜单选中的角色名提交。
    pub(super) fn add(&mut self, name: &str) {
        if !self.pending() && !self.modal() {
            self.send = Some(Request::Enter(name.to_owned()));
        }
    }

    /// A6DF16 和 9E390D 先打开 81，确认时再检查关系是否仍然有效。
    pub(super) fn remove(&mut self, name: &str) {
        if !self.pending() && !self.modal() {
            self.confirm = Some(name.to_owned());
        }
    }

    /// 避免被其他窗口遮住的邀请截获输入。
    pub(crate) fn modal(&self) -> bool {
        self.edit.is_some()
            || self.confirm.is_some()
            || self.invite.as_ref().is_some_and(|i| i.visible)
    }

    /// 9E3D10 和 9E3D40 分别写出 1 和 2，关闭时清掉计时器，仅发一次。
    fn answer(&mut self, accept: bool) {
        if self.invite.take().is_some() {
            self.answer = Some(if accept { 1 } else { 2 });
        }
    }

    /// 空名提示保留原输入框。同一次回车不能同时提交编辑和确认。
    pub(crate) fn key(&mut self, key: &str) {
        if !matches!(key, "Escape" | "Enter") {
            return;
        }
        if self.invite.as_ref().is_some_and(|i| i.visible) {
            self.answer(key == "Enter");
        } else if key == "Escape" {
            self.edit = None;
            self.confirm = None;
        } else if let Some(name) = self.confirm.take() {
            self.send = Some(Request::Secede(name));
        } else if let Some(Request::Enter(name) | Request::Secede(name)) = &self.edit {
            if name.is_empty() {
                self.error = Some(1120);
            } else {
                match self.edit.take() {
                    Some(Request::Enter(name)) => self.add(&name),
                    Some(Request::Secede(name)) => self.remove(&name),
                    _ => {}
                }
            }
        }
    }

    /// 只处理当前模态层的控件，防止弹窗切换时旧按钮释放导致误答。
    pub(crate) fn events(&mut self, events: &[UiEvent]) {
        for e in events {
            match (&e.kind, e.name.as_str()) {
                (EventKind::TextChanged(value), "mentor:name") => {
                    if let Some(Request::Enter(name) | Request::Secede(name)) = &mut self.edit {
                        name.clone_from(value);
                    }
                }
                (EventKind::Clicked, "mentor:yes" | "mentor:no" | "mentor-invite:close") => {
                    if e.window_generation == Some(self.generation)
                        && self.invite.as_ref().is_some_and(|i| i.visible)
                    {
                        self.answer(e.name == "mentor:yes");
                    }
                    break;
                }
                (EventKind::Clicked, "mentor:accept")
                | (EventKind::Submitted(_), "mentor:name")
                    if self.edit.is_some() =>
                {
                    self.key("Enter");
                    break;
                }
                (EventKind::Clicked, "mentor:confirm") if self.confirm.is_some() => {
                    self.key("Enter");
                    break;
                }
                (EventKind::Clicked, "mentor:cancel" | "mentor:close") => {
                    self.key("Escape");
                    break;
                }
                _ => {}
            }
        }
    }

    /// 9E3B1F 姓名窗口只有确认按钮。邀请比断绝多留一行，拒绝与取消使用各自的词条。
    pub(super) fn draw(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
    ) -> Result<()> {
        if let Some(i) = self.invite.as_ref().filter(|i| i.visible) {
            let message = assets
                .strings
                .getStr(1512)?
                .replace("%d", &i.level.to_string())
                .replace("%s", &i.name);
            let rect = window::question_frame(scene, assets, font, &message, "mentor-invite", 5)?;
            window::popup_buttons(
                scene,
                assets,
                font,
                rect,
                &[("mentor:yes", 21403), ("mentor:no", 21404)],
            )?;
            return scene.register_window(
                scene.id(scene.modal_start)?,
                self.generation,
                rect,
                [0; 4],
                true,
            );
        }
        if let Some(name) = &self.confirm {
            let message = format!("{name}{}", assets.strings.getStr(1500)?);
            return window::question(
                scene,
                assets,
                font,
                &message,
                "mentor",
                &[("mentor:confirm", 21400), ("mentor:cancel", 21401)],
            );
        }
        match &self.edit {
            Some(Request::Enter(name)) => name_dialog(scene, assets, font, "mentor", 21220, name),
            Some(Request::Secede(name)) => name_dialog(scene, assets, font, "mentor", 21221, name),
            _ => Ok(()),
        }
    }

    /// 572820、5728A0 以完整名字判断。无效字符与不存在的解除目标不进入网络队列。
    fn check(&self, cmd: &Request) -> Option<i32> {
        match cmd {
            Request::Enter(name) if self.member(name).is_some() => Some(1522),
            Request::Secede(name) if self.member(name).is_none() => Some(1523),
            Request::Enter(name)
                if name.contains('\'') || dnf_protocol::name_bytes(name).is_err() =>
            {
                Some(143)
            }
            _ => None,
        }
    }

    /// 572400、5721E0 成功后十秒、未收到时三秒内不反复查询。答复优先于非实时命令。
    fn take_request(&mut self, now: u64) -> Option<Request> {
        if let Some(decision) = self.answer.take() {
            return Some(Request::Reply(decision));
        }
        if let Some(cmd) = self.send.take() {
            return Some(cmd);
        }
        if !std::mem::take(&mut self.refresh)
            || self
                .received
                .is_some_and(|t| now.saturating_sub(t) < 10_000)
            || self
                .requested
                .is_some_and(|t| now.saturating_sub(t) < 3_000)
        {
            return None;
        }
        self.requested = Some(now);
        Some(Request::List)
    }
}

/// 41A9ED 根据请求错误码跳转。41 和 47 仅写日志，其他未列出的错误使用带错误码的通用提示。
fn request_error(error: u8) -> Option<i32> {
    Some(match error {
        41 | 47 => return None,
        42 => 1529,
        43 => 1528,
        44 => 1504,
        45 => 1505,
        46 => 1506,
        49 => 1526,
        50 | 51 => 1530,
        52 => 1503,
        53 => 1502,
        54 => 4763,
        55 => 5448,
        90 => 6424,
        _ => 1507,
    })
}

impl GameUi {
    /// 社区、角色菜单和邀请共用一次提交。请求暂存目标，防止另一位角色的迟到失败清掉本次操作。
    pub(crate) fn mentor_request(
        &mut self,
        assets: &Assets,
        modal: &mut Option<Modal>,
        now: u64,
    ) -> Result<Option<Request>> {
        if let Some(id) = self.mentor.error.take() {
            self.social_error(assets, id, modal)?;
            return Ok(None);
        }
        let Some(cmd) = self.mentor.take_request(now) else {
            return Ok(None);
        };
        if let Some(id) = self.mentor.check(&cmd) {
            self.social_error(assets, id, modal)?;
            return Ok(None);
        }
        if matches!(cmd, Request::Enter(_) | Request::Secede(_)) {
            self.mentor.pending = Some(cmd.clone());
        }
        Ok(Some(cmd))
    }

    /// 41A8FC、431D01 与 431F41 将师徒消息写到 26 类，按已有聊天过滤表显示。
    fn mentor_message(&mut self, assets: &Assets, id: i32, name: &str, value: u32) -> Result<()> {
        let text = assets
            .strings
            .getStr(id)?
            .replace("%u", &value.to_string())
            .replace("%s", name);
        self.chatting
            .system_notice_color(26, text, Some(0xff9bc8e6u32.to_le_bytes()));
        Ok(())
    }

    /// 关系改变后撤下仍指向旧名单的菜单；82 未到前也不能再向已解除的对象发起师徒操作。
    fn mentor_removed(&mut self, name: &str) {
        if self.mentor.master.as_ref().is_some_and(|m| m.name == name) {
            self.mentor.master = None;
        }
        self.mentor.students.retain(|m| m.name != name);
        self.mentor.changed();
        self.friends.dismiss_stale_mentor_menu(&self.mentor);
    }

    /// 72..77 与 79..82 经异步通知分派。只按服务器名册替换关系，奖励余额交由库存和疲劳通知更新。
    pub(crate) fn mentor_notice(
        &mut self,
        assets: &Assets,
        notice: Notice,
        now: u64,
        modal: &mut Option<Modal>,
    ) -> Result<()> {
        match notice {
            Notice::List { master, students } => {
                self.mentor.master = master;
                self.mentor.students = students;
                self.mentor.received = Some(now);
                self.mentor.requested = None;
                self.mentor.refresh = false;
                self.friends.dismiss_stale_mentor_menu(&self.mentor);
            }
            Notice::Presence {
                online,
                channel,
                name,
                ..
            } => {
                // 431B8C 将零交给 572A80、572AC0。按姓名更新频道和 +13C，不以身份字节做下标。
                let row = self
                    .mentor
                    .master
                    .iter_mut()
                    .chain(&mut self.mentor.students)
                    .find(|m| m.name == name);
                if let Some(row) = row {
                    row.channel = if online { channel } else { OFFLINE };
                    row.blocks_owner = false;
                    // 431BA6 在线时经 573D70 提示，离线只更新状态，好友的 55 仍可独立提示。
                    if online && self.friends.announce(&name, true, now) {
                        self.social_presence(assets, &name, true, channel)?;
                    }
                }
            }
            Notice::Requested { name, error } => {
                if matches!(&self.mentor.pending, Some(Request::Enter(n)) if *n == name) {
                    self.mentor.pending = None;
                }
                if error == 0 {
                    self.mentor_message(assets, 1508, &name, 0)?;
                } else if let Some(id) = request_error(error) {
                    let message = assets
                        .strings
                        .getStr(id)?
                        .replace("%d", &error.to_string())
                        .replace("%s", &name);
                    self.social_message(message, modal);
                }
            }
            Notice::Invited { name, level } => {
                // 发起者离线后另一人可以立即发起。80 无目标字段，不能将旧窗口的按压传给新邀请。
                self.mentor.generation = self.mentor.generation.wrapping_add(1);
                self.mentor.answer = None;
                self.mentor.invite = Some(Invitation {
                    name,
                    level,
                    deadline: now.saturating_add(5000),
                    visible: false,
                });
            }
            // 41AB5B..41AB9C 只有显式回给受邀者的无身份结果才写入 31 类拒绝提示。
            Notice::Reply(Some(dnf_protocol::mentor::MemberInfo { role: 0, .. })) => {
                self.chatting.system_notice_color(
                    31,
                    assets.strings.getStr(1524)?.to_owned(),
                    Some(0xff9bc8e6u32.to_le_bytes()),
                );
            }
            Notice::Decision {
                decision: 1,
                role,
                name,
                ..
            }
            | Notice::Reply(Some(dnf_protocol::mentor::MemberInfo { role, name, .. })) => {
                self.mentor_message(assets, if role == 1 { 1509 } else { 1510 }, &name, 0)?;
                self.mentor.changed();
            }
            Notice::Decision { name, .. } => self.mentor_message(assets, 1511, &name, 0)?,
            Notice::Reply(None) => {}
            Notice::Seceded(removed) => {
                if matches!(self.mentor.pending, Some(Request::Secede(_))) {
                    self.mentor.pending = None;
                }
                if let Some(name) = removed {
                    self.mentor_removed(&name);
                    self.mentor_message(assets, 1514, &name, 0)?;
                } else {
                    self.social_error(assets, 1501, modal)?;
                }
            }
            Notice::Removed(name) => {
                self.mentor_removed(&name);
                self.mentor_message(assets, 1513, &name, 0)?;
            }
            Notice::Reward {
                gold,
                fatigue,
                name,
            } => {
                // 431E87..431F4F 只提交一次格式化结果，疲劳值分支在后。
                if fatigue != 0 {
                    self.mentor_message(assets, 1527, &name, fatigue.into())?;
                } else if gold != 0 {
                    self.mentor_message(assets, 1515, &name, gold)?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
