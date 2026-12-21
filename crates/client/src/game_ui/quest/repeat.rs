//! CNRDQuestRepeatCountWindow 只暂存交付次数，材料始终由频道重算。
use super::*;
use dnf_pvf::ui::{
    Control, Parameters,
    parameters::{Button, EditBox},
};

#[derive(Clone, Debug)]
pub(super) struct Repeat {
    quest: u16,
    choice: u16,
    maximum: u16,
    text: String,
}

impl GameUi {
    /// 数量框在 107 之上拦截键盘，Escape 仅回退一层。
    pub(crate) fn repeating(&self) -> bool {
        self.quest.repeat.is_some()
    }

    /// 9B03D0 取消时不改变选中的奖励。
    pub(crate) fn cancel_repeat(&mut self) {
        self.quest.repeat = None;
    }

    /// 98761D、A12450 对可重复收集委托打开 105。9B0841 对每种材料整除后取最小可交次数。
    pub(super) fn repeat_order(&mut self, req: Request) -> bool {
        let Request::Finish(id, choice, _) = req else {
            return false;
        };
        let q = &self.quest.table[&id];
        let Objective::Seeking(rows) = &q.objective else {
            return false;
        };
        if q.definition.grade != Some(Grade::NormalyRepeat) || q.definition.job_change == Some(10) {
            return false;
        }
        let maximum = rows
            .iter()
            .map(|&(key, n)| {
                self.quest_held(key)
                    .checked_div(n.into())
                    .unwrap_or_default()
            })
            .min()
            .unwrap_or_default()
            .min(u16::MAX.into()) as u16;
        // 只有多份材料才需要选次数，单份沿用 finish_order 的奖励选择和次数。
        if maximum == 1 {
            return false;
        }
        self.quest.repeat = Some(Repeat {
            quest: id,
            choice,
            maximum,
            text: maximum.to_string(),
        });
        true
    }

    /// 9B0350..9B03EB 只有正次数才发命令 36。取消数量选择时保留原来的委托详情或奖励页。
    pub(super) fn repeat_events(&mut self, events: &[UiEvent]) -> Result<Option<Request>> {
        let Some(p) = self.quest.repeat.as_mut() else {
            return Ok(None);
        };
        for event in events {
            let Some(name) = event.name.strip_prefix("quest-repeat:") else {
                continue;
            };
            match &event.kind {
                EventKind::TextChanged(text) if name == "input" => {
                    p.text = if text.parse::<u64>().is_ok_and(|n| n > p.maximum.into()) {
                        p.maximum.to_string()
                    } else {
                        text.clone()
                    };
                    continue;
                }
                EventKind::Submitted(text) if name == "input" => p.text.clone_from(text),
                EventKind::Clicked if name == "cancel" => {
                    self.quest.repeat = None;
                    return Ok(None);
                }
                EventKind::Clicked if name == "ok" => (),
                EventKind::Clicked => {
                    let delta = match name {
                        "plus" => 1,
                        "minus" => -1,
                        "plus-ten" => 10,
                        "minus-ten" => -10,
                        _ => continue,
                    };
                    p.text = p
                        .text
                        .parse::<u16>()
                        .unwrap_or_default()
                        .saturating_add_signed(delta)
                        .min(p.maximum)
                        .to_string();
                    return Ok(None);
                }
                _ => continue,
            }
            let p = self.quest.repeat.take().unwrap();
            let n = p.text.parse::<u16>().unwrap_or_default();
            if n == 0
                || n > p.maximum
                || self.quest.pending
                || !self.quest.active.contains_key(&p.quest)
                || !self.quest.table.get(&p.quest).is_some_and(|q| {
                    self.can_finish(q) || (self.quest.owner.is_none() && self.manual_can_finish(q))
                })
            {
                return Ok(None);
            }
            self.advance_dialog(true)?;
            self.quest.pending = true;
            return Ok(Some(Request::Finish(p.quest, p.choice, n)));
        }
        Ok(None)
    }

    /// 9B08D0 构造 14×7，9B0430 绘制底板与编辑背景。EB4560 为该版原始宽字符串。
    pub(crate) fn draw_repeat(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
    ) -> Result<()> {
        let Some(p) = &self.quest.repeat else {
            return Ok(());
        };
        let (x, y) = (156, 287);
        let path = "interface/popup.img";
        scene.begin_modal();
        layout::panel(
            scene,
            assets,
            "quest-repeat:panel",
            [x - 11, y - 11, 168 + 22, 91 + 22],
            layout::COMMON,
            97,
        )?;
        layout::text(
            scene,
            assets,
            font,
            "quest-repeat:label",
            "몇회 완료하시겠습니까?",
            [x + 27, y + 13, 126, 13],
            [255; 4],
        )?;
        let bg = layout::image(
            scene,
            assets,
            "quest-repeat:background",
            path,
            234,
            [x + 16, y + 37],
        )?;
        scene.set_alpha(bg, 200)?;
        let edit = scene.add_control(
            Control::new(
                "quest-repeat:input",
                [x + 22, y + 40],
                Parameters::EditBox(EditBox {
                    background: None,
                    size: [70, font.height],
                    max_units: 10,
                    text_width_limit: 70,
                    string_id: 0,
                }),
            )?,
            assets,
        )?;
        scene.set_edit_color(edit, [255, 227, 171, 255])?;
        scene.set_text(edit, &p.text, font)?;
        scene.focus(Some(edit))?;
        let editor = scene.states[edit.index()]
            .editor
            .as_mut()
            .context("missing quest count editor")?;
        editor.digits_only = true;
        editor.anchor = 0;
        for (name, dx, dy, base) in [
            ("plus", 122, 39, 51),
            ("minus", 122, 47, 54),
            ("plus-ten", 137, 32, 57),
            ("minus-ten", 137, 46, 60),
        ] {
            scene.add_control(
                Control::new(
                    format!("quest-repeat:{name}"),
                    [x + dx, y + dy],
                    Parameters::Button(Button {
                        path: path.into(),
                        frames: [base, base + 1, base + 2, base],
                    }),
                )?,
                assets,
            )?;
        }
        super::super::window::popup_buttons(
            scene,
            assets,
            font,
            [x, y, 168, 91],
            &[("quest-repeat:ok", 0x5398), ("quest-repeat:cancel", 0x5399)],
        )?;
        scene.register_window(
            scene.id(scene.modal_start)?,
            0,
            [x, y, 168, 91],
            [0; 4],
            true,
        )
    }
}
