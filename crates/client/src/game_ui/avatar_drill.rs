//! 58BC64 的装扮选择模式 21h 和 CNRDAddAvatarSocketConfirmWindow / ResultWindow。
use crate::global::window::OpenPopupWindow;
use super::{GameUi, IRDWindow, WindowKind, item_info, item_inventory::item_icon};
use crate::{
    assets::Assets,
    characters::Modal,
    dialog,
    font::Font,
    layout,
    scene::{ControlId, EventKind, Scene, UiEvent},
};
use anyhow::{Context, Result};
use dnf_game::inventory::EmblemPlan;
use dnf_protocol::avatar::{AVATAR_DRILL, Cell, Command};
use dnf_pvf::ui::{Control, Parameters, parameters::Button};

#[derive(Clone, Copy, Debug)]
pub(super) enum Drill {
    Select,
    Confirm(Cell),
    Result(Cell),
}

impl Drill {
    /// 9A0E50 和 9A1730 将窗口内框居中，两个窗口的行数不同。
    pub(super) fn popup(self) -> Option<(u16, Cell, [i32; 2])> {
        match self {
            Self::Select => None,
            Self::Confirm(cell) => Some((159, cell, [18, 12])),
            Self::Result(cell) => Some((160, cell, [18, 8])),
        }
    }
}

impl GameUi {
    /// 58BC64 共享装扮转换的背包选择和互斥窗口，进入时不移动实例。
    pub(super) fn open_drill(&mut self) -> Result<()> {
        self.open_convert()?;
        self.convert.drill = Some(Drill::Select);
        Ok(())
    }

    /// 选择和弹窗期间都由当前模式处理物品输入。
    pub(crate) fn drilling(&self) -> bool {
        self.convert.drill.is_some()
    }

    /// 仅在点选目标或收到成功应答后创建弹窗。
    fn show_drill(&mut self, phase: Drill) -> Result<()> {
        let (kind, _, [cols, rows]) = phase.popup().context("missing drill popup")?;
        OpenPopupWindow(
            &mut self.manager,
            kind,
            [(640 - cols * 12) / 2, (480 - rows * 13) / 2],
        )?;
        self.convert.active = true;
        self.convert.drill = Some(phase);
        Ok(())
    }

    /// 4153CB 取通知 14 写入的装扮，不对旧实例预测孔位。
    pub(crate) fn drill_result(&mut self, target: Cell) -> Result<()> {
        self.show_drill(Drill::Result(target))
    }

    /// 41541B 的四种拒绝码由编号字符串表显示。
    pub(crate) fn drill_error(
        &self,
        assets: &Assets,
        error: u8,
        modal: &mut Option<Modal>,
    ) -> Result<()> {
        let id = match error {
            17 => 0xa462,
            4 => 0xa463,
            22 => 0xa464,
            19 => 0xa465,
            _ => return Ok(()),
        };
        *modal = Some(Modal::Notice {
            message: assets.strings.getStr(id)?.into(),
        });
        Ok(())
    }

    /// 969C86 选择装扮，9A1470 确认时重新按编号查找媒介；窗口代次隔离重复点击。
    pub(crate) fn drill_events(
        &mut self,
        assets: &Assets,
        scene: &Scene,
        events: &[UiEvent],
        modal: &mut Option<Modal>,
    ) -> Result<Option<Command>> {
        if let Some((kind, avatar, _)) = self.convert.drill.and_then(Drill::popup) {
            let h = self
                .manager
                .find(WindowKind::Popup(kind))
                .context("missing drill window")?;
            let valid = self
                .data
                .inventory
                .item(1, avatar.slot)
                .is_some_and(|i| i.id == avatar.id);
            if !valid {
                self.close_convert(true)?;
                return Ok(None);
            }
            for e in events.iter().filter(|e| {
                e.window_generation == Some(h.generation) && matches!(e.kind, EventKind::Clicked)
            }) {
                match e.name.as_str() {
                    "drill:accept" if kind == 159 => {
                        self.close_convert(true)?;
                        if let Some(tool) = self.data.inventory.spaces.get(&0).and_then(|bag| {
                            bag.values().find(|i| {
                                i.id == AVATAR_DRILL
                                    && i.additional > 0
                                    && self.data.item_lock(0, i.slot).is_none()
                            })
                        }) {
                            return Ok(Some(Command::AddAvatarSocket {
                                avatar,
                                tool_slot: tool.slot,
                            }));
                        }
                        *modal = Some(Modal::Notice {
                            message: assets.strings.getStr(0x67a)?.into(),
                        });
                        break;
                    }
                    "drill:close" | "drill:cancel" | "drill:ok" => {
                        self.close_convert(true)?;
                        break;
                    }
                    _ => {}
                }
            }
            return Ok(None);
        }
        for e in events {
            let EventKind::ItemPicked(a) = e.kind else {
                continue;
            };
            if a.space == 1
                && self.data.item_lock(1, a.slot).is_none()
                && let Some(item) = self.data.inventory.item(1, a.slot).filter(|i| i.id == a.id)
                && EmblemPlan::drill_sockets(assets.equipped_catalog()?, item).is_some()
            {
                self.show_drill(Drill::Confirm(Cell {
                    slot: a.slot,
                    id: a.id,
                }))?;
            } else {
                *modal = Some(Modal::Notice {
                    message: assets
                        .strings
                        .getStr(if a.space == 3 { 0xa460 } else { 0xa461 })?
                        .into(),
                });
            }
            return Ok(None);
        }
        self.events(events, scene, assets)?;
        if self.manager.find(WindowKind::Resident(1)).is_none() {
            self.close_convert(true)?;
        }
        Ok(None)
    }

    /// 9A0F40、9A1630 共用 Popup.img 的半透明行底；结果图标继续走实例孔位绘制。
    pub(super) fn drill_window(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        w: &IRDWindow,
    ) -> Result<()> {
        let (kind, target, cells) = self
            .convert
            .drill
            .and_then(Drill::popup)
            .context("missing drill state")?;
        let Some(item) = self
            .data
            .inventory
            .item(1, target.slot)
            .filter(|i| i.id == target.id)
        else {
            return Ok(());
        };
        let confirm = kind == 159;
        let first = ControlId(scene.document().controls.len());
        scene.begin_modal();
        let focused = self.manager.focused(w.handle);
        let title = assets.strings.getStr(0x5258)?.to_owned();
        let bounds = dialog::popup_frame(
            scene,
            assets,
            font,
            &title,
            cells,
            w.position,
            "drill:close",
            "drill:window",
            focused,
        )?;
        let [x, y, _, _] = bounds;
        let prompt = assets
            .strings
            .getStr(if confirm { 0xa466 } else { 0xa467 })?
            .replace("\\n", "\n");
        for (n, line) in layout::lines(font, &prompt, 192)?.iter().enumerate() {
            layout::text(
                scene,
                assets,
                font,
                &format!("drill:prompt:{n}"),
                line,
                [
                    x + 9,
                    y + if confirm { 60 } else { 14 } + 13 * n as i32,
                    192,
                    13,
                ],
                [255; 4],
            )?;
        }
        let popup = "interface/popup.img";
        for (n, id) in [target.id, AVATAR_DRILL]
            .into_iter()
            .take(if confirm { 2 } else { 1 })
            .enumerate()
        {
            let (left, top, baseline) = match (confirm, n) {
                (false, _) => (12, 37, 48),
                (true, 0) => (6, 15, 26),
                _ => (6, 94, 104),
            };
            let row = layout::image(
                scene,
                assets,
                &format!("drill:row:{n}"),
                popup,
                90,
                [x + left, y + top],
            )?;
            scene.set_alpha(row, 0x33)?;
            let at = [x + left + 1, y + top + 1];
            item_icon(scene, assets, &format!("drill:icon:{n}"), id, at)?;
            if n == 0 {
                scene.item_slot(first, at, 2, 1, item.slot, Some(item));
            }
            let catalog = assets.equipped_catalog()?;
            let fields = catalog.item_info(&assets.pvf, id)?;
            let part = catalog.0.get(&id).map(|e| e.slot);
            let color = item_info::name_color(&fields, part).to_le_bytes();
            let mut name = item_info::instance_name(
                assets,
                &fields,
                part,
                if n == 0 { item.attribute } else { 0 },
            )?;
            if n == 1 {
                name = assets
                    .strings
                    .getStr(0x677)?
                    .replace("%s", &name)
                    .replace("%d", "1");
            }
            layout::text(
                scene,
                assets,
                font,
                &format!("drill:name:{n}"),
                &name,
                [x + left + 31, y + baseline, 175, 13],
                color,
            )?;
        }
        if confirm {
            for (name, id, dx) in [("drill:accept", 0x5398, 49), ("drill:cancel", 0x5399, 112)] {
                layout::numbered_button(scene, assets, font, name, id, [x + dx, y + 137], 12)?;
            }
        } else {
            scene.add_control(
                Control::new(
                    "drill:ok",
                    [x + 88, y + 78],
                    Parameters::Button(Button {
                        path: popup.into(),
                        frames: [9, 10, 11, 9],
                    }),
                )?,
                assets,
            )?;
        }
        scene.register_window(first, w.handle.generation, bounds, [0; 4], focused)
    }
}
