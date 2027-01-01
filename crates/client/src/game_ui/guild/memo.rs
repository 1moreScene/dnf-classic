//! CNRDGuildMemoInputWindow 使用本人角色名定位行，提交的正文不携带任何目标标识。
use super::*;

const LIMIT: usize = 20;

impl GuildWindow {
    /// 43790D 通知按角色名更新第三页。名单未打开时下次首包会带上最新内容。
    pub(in crate::game_ui) fn update_memo(&mut self, name: &str, memo: &str) {
        if let Some(row) = self.members.iter_mut().find(|m| m.name == name) {
            memo.clone_into(&mut row.memo);
        }
    }

    /// 9E58B0..9E59B8 检查非空和长度，发送命令 238 后才关闭。取消只放弃这一份输入。
    pub(super) fn memo_event(
        &mut self,
        event: &UiEvent,
        modal: &mut Option<Modal>,
        assets: &Assets,
    ) -> Option<Command> {
        match (event.name.as_str(), &event.kind) {
            ("guild:memo", EventKind::TextChanged(s)) => self.memo = Some(s.clone()),
            ("guild:memo-cancel" | "guild:memo-close", EventKind::Clicked) => self.memo = None,
            ("guild:memo-save", EventKind::Clicked) | ("guild:memo", EventKind::Submitted(_)) => {
                let draft = self.memo.as_ref()?;
                if draft.is_empty() || dnf_protocol::guild::memo_bytes(draft).is_err() {
                    let id = if draft.is_empty() { 42148 } else { 42149 };
                    *modal = Some(Modal::Notice {
                        message: assets.strings.get(&id)?.clone(),
                    });
                    return None;
                }
                self.pending = true;
                return Some(Command::Memo(self.memo.take()?));
            }
            _ => {}
        }
        None
    }
}

/// 9E5B23..9E5BC7 的 18×8 弹窗和单行输入，9E57E7..9E5839 计当前代码页字节。
pub(super) fn draw(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    draft: &str,
) -> Result<()> {
    scene.begin_modal();
    let title = assets.strings.getStr(21466)?.to_owned();
    let rect = crate::dialog::popup_frame(
        scene,
        assets,
        font,
        &title,
        [18, 8],
        [(640 - 18 * 12) / 2, (480 - 8 * 13) / 2],
        "guild:memo-close",
        "guild:memo-panel",
        true,
    )?;
    let [x, y, width, _] = rect;
    let prompt = assets.strings.getStr(21467)?.to_owned();
    layout::text(
        scene,
        assets,
        font,
        "guild:memo-prompt",
        &prompt,
        [x, y + 10, width, 14],
        [255; 4],
    )?;
    editor(
        scene,
        assets,
        font,
        "guild:memo",
        "",
        [x + 6, y + 32, 207],
        LIMIT as u32,
    )?;
    let id = scene.find("guild:memo")?;
    scene.set_edit_scrollable(id)?;
    scene.states[id.index()]
        .editor
        .as_mut()
        .context("guild memo edit")?
        .gbk_limit = Some(LIMIT);
    scene.set_text(id, draft, font)?;
    scene.focus = Some(id);
    let bytes = encoding_rs::GBK.encode(draft).0.len();
    let count = assets
        .strings
        .getStr(42171)?
        .replacen("%d", &bytes.to_string(), 1)
        .replace("%d", &LIMIT.to_string());
    layout::text(
        scene,
        assets,
        font,
        "guild:memo-count",
        &count,
        [x, y + 54, width, 14],
        [255; 4],
    )?;
    super::super::window::popup_buttons(
        scene,
        assets,
        font,
        rect,
        &[("guild:memo-save", 60144), ("guild:memo-cancel", 60145)],
    )?;
    scene.register_window(scene.id(scene.modal_start)?, 0, rect, [0; 4], true)
}
