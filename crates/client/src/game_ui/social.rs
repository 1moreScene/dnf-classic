//! A6E4A8 的角色菜单动作。街道、队伍栏、社区按同一角色名操作，不能按显示行号发包。
use super::GameUi;

/// CNRDPopupMenu 按钮名、图集与四态帧，和队伍菜单共用绘制入口。
type Row = (&'static str, &'static str, [i32; 4]);

/// A5AE70..A5B484 先取命令和角色名，角色对象留到分派时按当前场景查找。
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum PlayerCommand {
    Invite(String),
    Leave,
    Trade(String),
    Target(String),
    Info(String),
    Ignore(String),
}

impl GameUi {
    /// A737F9、A7393B、A740B8 逐一查黑名单和好友。A7240B 的离线好友没有悄悄话按钮。
    pub(crate) fn social_menu(&self, name: &str) -> Vec<Row> {
        const POPUP: &str = "interface/popup.img";
        const POPUP2: &str = "interface/popup02.img";
        if name.is_empty() || name == self.dialog_player {
            return Vec::new();
        }
        let blocked = self.blacklist.contains(name);
        let mentor = self.mentor.member(name);
        let mut rows = Vec::with_capacity(4);
        if !blocked
            && self.friends.online(name) != Some(false)
            && mentor.is_none_or(|m| m.channel != dnf_protocol::mentor::OFFLINE && !m.blocks_owner)
        {
            rows.push(("party-whisper", POPUP, [131, 132, 133, 131]));
        }
        rows.push(if self.friends.contains(name) {
            ("party-friend-remove", POPUP, [165, 166, 167, 165])
        } else {
            ("party-friend-add", POPUP, [162, 163, 164, 162])
        });
        // A73FC9..A74095 选命令 A 或 B，构造处 A6FF52 和 A6FFA0 使用 Popup.img。
        if mentor.is_some() {
            rows.push(("party-mentor-remove", POPUP, [187, 188, 189, 187]));
        } else if !blocked {
            rows.push(("party-mentor-add", POPUP, [184, 185, 186, 184]));
        }
        rows.push(if blocked {
            ("party-unblock", POPUP2, [9, 10, 11, 9])
        } else {
            ("party-block", POPUP2, [6, 7, 8, 6])
        });
        rows
    }

    /// A72C2F 的跨频道姓名菜单只登记已存在关系的解除，不给未知目标登记拜师。
    pub(super) fn social_name_menu(&self, name: &str) -> Vec<Row> {
        let mut rows = self.social_menu(name);
        rows.retain(|r| r.0 != "party-mentor-add");
        rows
    }

    /// 按下与释放之间可能收到名单通知，重新检查原动作，不能把“删除”转换为“添加”。
    pub(crate) fn social_action(&mut self, action: &str, name: &str) -> bool {
        if !self.social_menu(name).iter().any(|row| row.0 == action) {
            return false;
        }
        match action {
            "party-whisper" => self.chatting.start_whisper(name),
            "party-friend-add" => self.friends.add(name.to_owned()),
            "party-friend-remove" => self.friends.remove(name.to_owned()),
            "party-mentor-add" => self.mentor.add(name),
            "party-mentor-remove" => self.mentor.remove(name),
            "party-block" => self.blacklist.ignore(name.to_owned()),
            "party-unblock" => self.blacklist.unblock(name.to_owned()),
            _ => return false,
        }
        true
    }
}
