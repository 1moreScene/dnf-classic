//! CNRDEventMessageInputWindow。点击获奖角色的场景对象后，频道答复 233 才打开 181。
use super::{GameUi, mail::editor, window};
use crate::{
    assets::Assets,
    characters::Modal,
    dialog,
    font::Font,
    layout,
    scene::{EventKind, Scene, UiEvent},
};
use anyhow::{Context, Result};
use dnf_protocol::guild::{
    Command,
    power::{EVENT_MESSAGE_LIMIT, EventMessage, event_message_bytes},
};

impl GameUi {
    /// 4A4077..4A412D 按实际命中的 NPC 角色索引取名次，本机也检查展示姓名。
    pub(crate) fn statue_click(
        &self,
        scene: &Scene,
        assets: &Assets,
        events: &[UiEvent],
        own: &str,
        modal: &mut Option<Modal>,
    ) -> Result<Option<Option<Command>>> {
        for event in events
            .iter()
            .filter(|e| matches!(e.kind, EventKind::Clicked))
        {
            let Some(index) = scene
                .town_npcs
                .iter()
                .find(|n| n.control == event.control)
                .and_then(|n| n.index)
            else {
                continue;
            };
            let npc = dnf_pvf::npc::Npc::load(&assets.pvf, index)?;
            let Some(place) = npc
                .role("[powerwar statue]")
                .and_then(|v| u8::try_from(v).ok())
            else {
                continue;
            };
            if let Some(row) = place
                .checked_sub(1)
                .and_then(|i| self.data.power_war.ranking.get(usize::from(i)))
            {
                if own == row.name {
                    return Ok(Some(Some(Command::CheckEventMessage(place))));
                }
                *modal = Some(Modal::Notice {
                    message: assets.strings.getStr(13068)?.replace("%s", &row.name),
                });
            }
            return Ok(Some(None));
        }
        Ok(None)
    }

    /// 41F83C、41F7D4 分派错误码。发送后只由 206 改变场景上的横幅。
    pub(super) fn event_message_result(
        &mut self,
        assets: &Assets,
        cmd: &Command,
        error: Option<u8>,
        modal: &mut Option<Modal>,
    ) -> Result<()> {
        let id = match (cmd, error) {
            (Command::CheckEventMessage(place), None) => {
                if let Some(who) = place
                    .checked_sub(1)
                    .and_then(|i| self.data.power_war.ranking.get(usize::from(i)))
                {
                    self.event_message = Some(EventMessage {
                        place: *place,
                        author: who.name.clone(),
                        message: String::new(),
                    });
                }
                return Ok(());
            }
            (Command::CheckEventMessage(_), Some(1)) => 42147,
            (Command::CheckEventMessage(_), Some(3)) => 42146,
            (Command::CheckEventMessage(_), Some(182)) => 13069,
            (Command::WriteEventMessage(_), Some(1)) => 42145,
            (Command::WriteEventMessage(_), Some(3)) => 42144,
            (Command::WriteEventMessage(_), Some(23)) => 42172,
            _ => return Ok(()),
        };
        *modal = Some(Modal::Notice {
            message: assets.strings.getStr(id)?.into(),
        });
        Ok(())
    }
    /// 切图、取消及新一期名单到达时不保留过期的留言目标。
    pub(crate) fn clear_event_message(&mut self) {
        self.event_message = None;
    }
    /// 独立的模态输入不经过社区名册或公会公告。
    pub(crate) fn event_message_open(&self) -> bool {
        self.event_message.is_some()
    }

    /// 9F7290..9F739F 拒绝空串和超长文本，成功发送后关闭。
    pub(crate) fn event_message_input(
        &mut self,
        events: &[UiEvent],
        modal: &mut Option<Modal>,
        assets: &Assets,
    ) -> Result<Option<Command>> {
        for event in events {
            let Some(draft) = &mut self.event_message else {
                break;
            };
            match (event.name.as_str(), &event.kind) {
                ("event-message", EventKind::TextChanged(s)) => draft.message = s.clone(),
                ("event-message:close" | "event-message:cancel", EventKind::Clicked) => {
                    self.clear_event_message()
                }
                ("event-message:save", EventKind::Clicked)
                | ("event-message", EventKind::Submitted(_)) => {
                    if event_message_bytes(&draft.message).is_err() {
                        let id = if draft.message.is_empty() {
                            42148
                        } else {
                            42149
                        };
                        *modal = Some(Modal::Notice {
                            message: assets.strings.getStr(id)?.into(),
                        });
                        break;
                    }
                    return Ok(self.event_message.take().map(Command::WriteEventMessage));
                }
                _ => {}
            }
        }
        Ok(None)
    }

    /// 9F7503..9F763A 使用 18×8 窗格、Common 的 63..65 及单行 207 像素输入框。
    pub(super) fn draw_event_message(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
    ) -> Result<()> {
        let Some(draft) = &self.event_message else {
            return Ok(());
        };
        scene.begin_modal();
        let title = assets.strings.getStr(42151)?.to_owned();
        let rect = dialog::popup_frame(
            scene,
            assets,
            font,
            &title,
            [18, 8],
            [200, 150],
            "event-message:close",
            "event-message:panel",
            true,
        )?;
        let [x, y, w, _] = rect;
        let prompt = assets.strings.getStr(42152)?.to_owned();
        layout::text(
            scene,
            assets,
            font,
            "event-message:prompt",
            &prompt,
            [x, y + 10, w, 14],
            [255; 4],
        )?;
        editor(
            scene,
            assets,
            font,
            "event-message",
            "",
            [x + 6, y + 32, 207],
            EVENT_MESSAGE_LIMIT as u32,
        )?;
        let id = scene.find("event-message")?;
        scene.set_edit_scrollable(id)?;
        scene.states[id.index()]
            .editor
            .as_mut()
            .context("event message editor")?
            .gbk_limit = Some(EVENT_MESSAGE_LIMIT);
        scene.set_text(id, &draft.message, font)?;
        scene.focus = Some(id);
        let count = assets
            .strings
            .getStr(42171)?
            .replacen(
                "%d",
                &encoding_rs::GBK.encode(&draft.message).0.len().to_string(),
                1,
            )
            .replace("%d", &EVENT_MESSAGE_LIMIT.to_string());
        layout::text(
            scene,
            assets,
            font,
            "event-message:count",
            &count,
            [x, y + 54, w, 14],
            [255; 4],
        )?;
        window::popup_buttons(
            scene,
            assets,
            font,
            rect,
            &[
                ("event-message:save", 60144),
                ("event-message:cancel", 60145),
            ],
        )?;
        scene.register_window(scene.id(scene.modal_start)?, 0, rect, [0; 4], true)
    }
}
