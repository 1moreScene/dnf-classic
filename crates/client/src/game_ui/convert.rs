//! 达芙妮装扮转换的选择、155 确认与 156 结果。
use crate::global::window::OpenPopupWindow;
use super::{GameUi, IRDWindow, WindowKind, item_inventory::item_icon, window};
use crate::{
    assets::Assets,
    characters::Modal,
    font::Font,
    layout,
    scene::{EventKind, Scene, UiEvent},
};
use anyhow::{Context, Result};
use dnf_protocol::avatar::{Cell, Converted};

#[derive(Clone, Default, Debug)]
pub(crate) struct AvatarConvert {
    pub active: bool,
    pub(super) drill: Option<super::avatar_drill::Drill>,
    pub target: Option<Cell>,
    result: Converted,
}
impl GameUi {
    /// 97151D 的模式 1Ch 使用装扮栏，选择时不移动真实物品。
    pub(super) fn open_convert(&mut self) -> Result<()> {
        self.close_storage()?;
        self.close_emblem()?;
        self.close_npc()?;
        self.manager.open(WindowKind::Resident(1), [334, 40])?;
        self.inventory.avatar_page = 0;
        self.convert.active = true;
        Ok(())
    }
    /// 关闭当前确认或结果，退出时解除物品选择模式。
    pub(crate) fn close_convert(&mut self, exit: bool) -> Result<()> {
        if self.convert.active {
            self.manager.close_popup_type(159)?;
            self.manager.close_popup_type(160)?;
            self.manager.close_popup_type(155)?;
            self.manager.close_popup_type(156)?;
            self.manager.proc();
            self.convert = AvatarConvert {
                active: !exit && self.convert.drill.is_none(),
                ..Default::default()
            };
        }
        Ok(())
    }
    /// 确认和结果只允许操作最上层。
    pub(super) fn convert_modal(&self) -> bool {
        self.convert.target.is_some() || !self.convert.result.is_empty()
            || self.convert.drill.is_some_and(|phase| phase.popup().is_some())
    }
    /// 选择时验证真实格子与转换表，确认时才提交命令。
    pub(crate) fn convert_events(
        &mut self,
        assets: &Assets,
        scene: &Scene,
        events: &[UiEvent],
        modal: &mut Option<Modal>,
    ) -> Result<Option<Cell>> {
        if self.convert_modal() {
            let kind = if self.convert.target.is_some() {
                155
            } else {
                156
            };
            let h = self
                .manager
                .find(WindowKind::Popup(kind))
                .context("missing convert popup")?;
            for e in events.iter().filter(|e| {
                e.window_generation == Some(h.generation) && matches!(e.kind, EventKind::Clicked)
            }) {
                if matches!(
                    e.name.as_str(),
                    "convert:accept" | "convert:cancel" | "convert:close"
                ) {
                    let target = self.convert.target.filter(|_| e.name == "convert:accept");
                    self.close_convert(false)?;
                    return Ok(target);
                }
            }
            return Ok(None);
        }
        for e in events {
            let (EventKind::ItemPicked(a) | EventKind::ItemRightClicked(a)) = e.kind else {
                continue;
            };
            let error = if a.space == 3 {
                42048
            } else if a.space != 1 {
                42049
            } else if let Some(i) = self.data.inventory.item(1, a.slot).filter(|i| i.id == a.id)
                && self.data.item_lock(1, a.slot).is_none()
                && dnf_game::inventory::convert::avatar_disjoint_booster(
                    assets.equipped_catalog()?,
                    &assets.pvf,
                    i,
                    0,
                )
                .is_ok()
            {
                OpenPopupWindow(&mut self.manager, 155, scene.pointer.unwrap_or_default())?;
                self.convert.target = Some(Cell {
                    slot: a.slot,
                    id: i.id,
                });
                return Ok(None);
            } else {
                42050
            };
            *modal = Some(Modal::Notice {
                message: assets.strings.getStr(error)?.to_owned(),
            });
            return Ok(None);
        }
        self.events(events, scene, assets)?;
        if self.manager.find(WindowKind::Resident(1)).is_none() {
            self.close_convert(true)?;
        }
        Ok(None)
    }
    /// 对每一格按请求前数量计算新增数，避免把合堆后的总数显示成所得。
    pub(crate) fn convert_reply(
        &mut self,
        assets: &Assets,
        result: Result<Converted, u8>,
        modal: &mut Option<Modal>,
    ) -> Result<()> {
        match result {
            Ok(mut rows) if self.convert.active => {
                for (slot, item, count) in &mut rows {
                    if let Some(i) = self
                        .data
                        .inventory
                        .item(0, u16::from(*slot))
                        .filter(|i| i.id == *item)
                    {
                        *count = count.saturating_sub(i.additional);
                    }
                }
                OpenPopupWindow(&mut self.manager, 156, [180, 144])?;
                self.convert.result = rows;
            }
            Err(e) => {
                *modal = Some(Modal::Notice {
                    message: assets
                        .strings
                        .getStr(if e == 4 { 2057 } else { 42050 })?
                        .into(),
                })
            }
            _ => {}
        }
        Ok(())
    }
    /// 156 显示实际取得的徽章图标与数量，使用公共窗口焦点。
    pub(super) fn converted(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        w: &IRDWindow,
    ) -> Result<()> {
        scene.begin_modal();
        let [x, y] = w.position;
        let rows = i32::try_from(self.convert.result.len().div_ceil(6))?;
        let title = assets.strings.getStr(42054)?.to_owned();
        let frame = window::frame(
            scene,
            assets,
            font,
            w,
            window::FrameStyle {
                name: "convert",
                cells: [19, 5 + 3 * rows],
                accessory: 0,
                title: &title,
            },
            true,
        )?;
        for (n, (_, key, count)) in self.convert.result.iter().enumerate() {
            let px = x + 8 + (n as i32 % 6) * 36;
            let py = y + 21 + (n as i32 / 6) * 39;
            item_icon(scene, assets, &format!("convert:icon:{n}"), *key, [px, py])?;
            layout::text(
                scene,
                assets,
                font,
                &format!("convert:count:{n}"),
                &count.to_string(),
                [px, py + 21, 30, 14],
                [255; 4],
            )?;
        }
        layout::numbered_button(
            scene,
            assets,
            font,
            "convert:accept",
            0x5398,
            [x + 86, y + 37 + 39 * rows],
            12,
        )?;
        frame.finish(scene, w.handle.generation, true)
    }
}
