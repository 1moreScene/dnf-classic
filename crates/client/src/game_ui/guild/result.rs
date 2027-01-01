//! 419D3D、41A250、41D34C 分派公会命令应答。同一错误码应按命令分别解释。
use super::*;

/// 4205CC..4209D8、420D9C/420DC0 两级跳转表。没有打开消息框的分支保留静默。
fn failure(cmd: &Command, code: u8) -> Option<i32> {
    use Command::*;
    Some(match (cmd, code) {
        (CheckName(_) | Create(..), 106) => 6708,
        (CheckName(_) | Create(..), 107) => 6709,
        (CheckName(_) | Create(..), 108) => 6710,
        (SubmitRegistration | Create(..), 31) => 822,
        (SubmitRegistration | Create(..), 32 | 109) => 823,
        (SubmitRegistration | Create(..), 33) => 824,
        (SubmitRegistration | Create(..), _) => 825,
        (LevelUp, 34..=38) => 827 + i32::from(code - 34),
        (LevelUp, 84) => 6401,
        (LevelUp, _) => 832,
        (Invite(_) | Reply(_), 3) => 6577,
        (Invite(_) | Reply(_) | Remove(_) | Message(_), 34) => 6576,
        (Invite(_), 35) => 6574,
        (Invite(_) | Message(_), 36) => 6575,
        (Invite(_) | Reply(_), 38) => 6588,
        (Invite(_) | Reply(_), 39) => 6579,
        (Invite(_), 77) => 6578,
        (Reply(_), 103) => 6580,
        (Reply(_), 104) => 6587,
        (Message(_) | Invite(_) | Reply(_), _) => 838,
        (Memo(_), 34) => 827,
        (Memo(_), 108) => 21465,
        (Delegate(_), 34) => 6594,
        (Delegate(_), 36) => 6593,
        (Delegate(_), 86) => 6595,
        (Remove(_), 3) => 6596,
        (Remove(_), 36) => 6597,
        (Remove(_), 87) => 6704,
        (ChangeGrade(..), 3) => 6408,
        (ChangeGrade(..), 83 | 86) => 6403,
        (ChangeGrade(..), 84) => 6407,
        (ChangeGrade(..), 85) => 6404,
        (ChangeGrade(..), 87) => 6405,
        (ChangeGrade(..), 88) => 6406,
        (ChangeGrade(..), 89) => 6410,
        (ChangeGrade(..), 102) => 6587,
        _ => return None,
    })
}

impl GameUi {
    /// 与通知分开消费应答。邀请可以从城镇菜单发出，不能清除后来打开窗口的请求状态。
    pub(crate) fn guild_result(
        &mut self,
        assets: &Assets,
        cmd: &Command,
        error: Option<u8>,
        modal: &mut Option<Modal>,
    ) -> Result<()> {
        use Command::*;
        if matches!(cmd,CheckEventMessage(_)|WriteEventMessage(_)) {
            return self.event_message_result(assets,cmd,error,modal);
        }
        if let Storage(action) = cmd {
            return self.guild_storage_result(assets, *action, error, modal);
        }
        if self.service_result(assets, cmd, error, modal)? {
            return Ok(());
        }
        let w = &mut self.guild_window;
        if !matches!(cmd, Invite(_)) {
            w.pending = false;
        }
        if matches!(cmd, Reply(_) | LevelUp) {
            w.open = false;
        }
        let text = |id| assets.strings.getStr(id).map(str::to_owned);
        let message = if let Some(error) = error {
            if let Message(draft) = cmd
                && w.open
            {
                w.draft = Some(draft.clone());
            }
            let Some(id) = failure(cmd, error) else {
                return Ok(());
            };
            text(id)?
        } else {
            match cmd {
                OpenRegistration => {
                    w.registration = true;
                    return Ok(());
                }
                CheckName(value) => {
                    if value != &w.name {
                        return Ok(());
                    }
                    w.name_checked = true;
                    text(6715)?
                }
                Create(..) | SubmitRegistration => {
                    w.name.clear();
                    w.name_checked = false;
                    w.open = false;
                    text(6714)?
                }
                LevelUp => text(826)?,
                Delegate(_) => text(6702)?,
                Reply(true) => text(6573)?,
                Message(_) => text(6589)?,
                Remove(target) => {
                    // 41A2AC..41A330。通知 139 可能已经清空本人公会资料，使用确认时的名称。
                    let (id, name) = if target.is_empty() {
                        w.open = false;
                        (6700, &w.local_name)
                    } else {
                        (6701, target)
                    };
                    text(id)?
                        .replacen("%s", name, 1)
                        .replacen("%s", &w.guild_name, 1)
                }
                ChangeGrade(target, grade) => {
                    // 41D438..41D46D 写 31 类系统消息并同步已打开的列表。
                    let id = match grade {
                        0 => 6581,
                        4 => 6582,
                        3 => 6583,
                        2 => 6584,
                        _ => return Ok(()),
                    };
                    self.chatting.system_notice_color(
                        31,
                        text(id)?.replace("%s", target),
                        Some(0xff9bc8e6u32.to_le_bytes()),
                    );
                    if let Some(row) = w.members.iter_mut().find(|m| &m.name == target) {
                        row.grade = *grade;
                    }
                    return Ok(());
                }
                _ => return Ok(()),
            }
        };
        *modal = Some(Modal::Notice { message });
        Ok(())
    }
}
