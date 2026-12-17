//! CNRDItemBoxWindow 与 CNRDResetOrResealConfirmWindow。只保留预览，提交后等频道通知。
use super::{
    GameUi, IRDWindow, WindowKind, emblem::TEMP_SPACE, item_info::ItemAddress,
    item_inventory::item_icon,
};
use crate::{
    assets::Assets,
    characters::Modal,
    dialog,
    font::Font,
    layout,
    scene::{ControlId, EventKind, Scene, UiEvent},
};
use anyhow::Result;
use dnf_game::inventory::{KALEIDO, item_box_target};
use dnf_protocol::{inventory::Item, item_attr::*};
use dnf_pvf::ui::{Control, Parameters, parameters::Button};

const IMAGE: &str = "interface/disjointshopwindow.img";

#[derive(Clone, Debug)]
pub(super) struct LockConfirm {
    source: ItemAddress,
    opcode: u16,
}

#[derive(Clone, Debug, Default)]
pub(super) struct CNRDItemBoxWindow {
    target: Option<Item>,
    started: Option<u64>,
    waiting: bool,
}

impl GameUi {
    /// 已打开任一常驻物品栏时让 Alt 键留给装备锁操作。
    pub(crate) fn inventory_visible(&self) -> bool {
        self.manager.find(self.inventory_kind()).is_some()
    }

    /// 9BD8F0 切换至普通装备分页，已有窗口不重复创建。
    pub(super) fn open_item_box(&mut self) -> Result<()> {
        if self.inventory.item_box.is_some() {
            return Ok(());
        }
        if self.manager.find(WindowKind::Resident(0)).is_none() {
            self.manager.open(WindowKind::Resident(0), [334, 40])?;
        }
        self.inventory.page = 0;
        self.manager.open(WindowKind::Popup(23), [10, 10])?;
        self.inventory.item_box = Some(Default::default());
        Ok(())
    }

    /// 关闭时同时释放模态确认和预览，不更改背包。
    fn close_attr(&mut self, id: u16) -> Result<()> {
        if id == 23 {
            self.close_attr(82)?;
            self.inventory.item_box = None;
        }
        if id == 43 {
            self.inventory.lock = None;
        }
        if let Some(h) = self.manager.find(WindowKind::Popup(id)) {
            self.manager.close(h)?;
            self.manager.proc();
        }
        Ok(())
    }

    /// Esc 先退出确认。已经确认的计时期间不能再移动材料或更换目标。
    pub(super) fn item_attr_key(&mut self, key: &str) -> Result<bool> {
        for id in [43, 82] {
            if self.manager.find(WindowKind::Popup(id)).is_some() {
                if key == "Escape" {
                    self.close_attr(id)?;
                }
                return Ok(true);
            }
        }
        if let Some(w) = &self.inventory.item_box {
            if w.started.is_some() || w.waiting {
                return Ok(true);
            }
            if key == "Escape" {
                self.close_attr(23)?;
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// 操作根据已收列表决定。倒计时内再次点击是取消申请。
    fn lock_opcode(&self, source: ItemAddress) -> u16 {
        match self.data.item_lock(source.space, source.slot) {
            None => REQUEST_ITEM_LOCK,
            Some(r) if r.state == 2 => REQUEST_ITEM_UNLOCK_CANCEL,
            _ => REQUEST_ITEM_UNLOCK,
        }
    }

    /// 486370 按槽升序重新查找首个同编号材料，包括快捷栏。
    fn material_slot(&self) -> Option<u16> {
        self.data
            .inventory
            .spaces
            .get(&0)?
            .values()
            .find(|i| i.id == KALEIDO && i.additional > 0)
            .map(|i| i.slot)
    }

    /// 确认和计时结束时都复查同一装备，避免换格或库存更新后误用。
    fn box_request(&self) -> Result<Request, i32> {
        let item = self
            .inventory
            .item_box
            .as_ref()
            .and_then(|w| w.target.as_ref())
            .ok_or(0x69f)?;
        if self.data.inventory.item(0, item.slot) != Some(item) {
            return Err(0x69f);
        }
        if self.data.item_lock(0, item.slot).is_some() {
            return Err(0x523b);
        }
        Ok(Request::Modify {
            slot: item.slot,
            key: item.id,
            material: self.material_slot().ok_or(0x67d)?,
        })
    }

    /// 让操作光标和 Alt 拾取沿遵循相同的窗口互斥及调级计时条件。
    pub(crate) fn selecting_item_lock(&self) -> bool {
        self.inventory.alt.contains(&true)
            && self.inventory.lock.is_none()
            && self.inventory.enchant.is_none()
            && self.inventory.inlay.is_none()
            && self.manager.find(WindowKind::Popup(40)).is_none()
            && self.manager.find(WindowKind::Popup(82)).is_none()
            && self
                .inventory
                .item_box
                .as_ref()
                .is_none_or(|w| !w.waiting && w.started.is_none())
    }

    /// 9BE106 和 9BDB75 打开 43 号公告。沿用系统记录，关闭公告后保留原预览。
    fn item_box_notice(
        &mut self,
        assets: &Assets,
        id: i32,
        modal: &mut Option<Modal>,
    ) -> Result<()> {
        self.inventory_notice(assets, id)?;
        *modal = Some(Modal::Notice {
            message: assets.strings.getStr(id)?.to_owned(),
        });
        Ok(())
    }

    /// 9BE050 的拖放只接受主背包。Alt 加左键截获拾取沿，不让同一次释放变成换装。
    pub(crate) fn item_attr_events(
        &mut self,
        assets: &Assets,
        scene: &mut Scene,
        events: &[UiEvent],
        modal: &mut Option<Modal>,
    ) -> Result<(bool, Option<Request>)> {
        let skip = (false, None);
        let handled = (true, None);
        if self.inventory.lock.is_none()
            && self.inventory.item_box.is_none()
            && !self.inventory.alt.contains(&true)
        {
            return Ok(skip);
        }
        if self.inventory.enchant.is_some()
            || self.inventory.inlay.is_some()
            || self.manager.find(WindowKind::Popup(40)).is_some()
        {
            return Ok(skip);
        }
        for e in events {
            if let Some(lock) = self.inventory.lock.clone() {
                if self.attr_clicked(e, 43) {
                    self.close_attr(43)?;
                    let s = lock.source;
                    if e.name == "item-lock:accept"
                        && self.avatar_cell(s.space, s.slot).id == s.id
                        && self.lock_opcode(s) == lock.opcode
                    {
                        return Ok((
                            true,
                            Some(Request::Lock {
                                opcode: lock.opcode,
                                space: s.space,
                                slot: s.slot,
                            }),
                        ));
                    }
                    return Ok(handled);
                }
                continue;
            }
            if self.manager.find(WindowKind::Popup(82)).is_some() {
                if self.attr_clicked(e, 82) {
                    self.close_attr(82)?;
                    if e.name == "item-confirm:accept" {
                        match self.box_request() {
                            Ok(_) => {
                                self.inventory.item_box.as_mut().unwrap().started =
                                    Some(scene.elapsed_ms)
                            }
                            Err(id) => self.item_box_notice(assets, id, modal)?,
                        }
                    }
                    return Ok(handled);
                }
                continue;
            }
            if self
                .inventory
                .item_box
                .as_ref()
                .is_some_and(|w| w.waiting || w.started.is_some())
            {
                return Ok(handled);
            }
            if self.selecting_item_lock()
                && let EventKind::ItemPicked(source) = e.kind
                && assets.equipped_catalog()?.0.contains_key(&source.id)
                && self.avatar_cell(source.space, source.slot).id == source.id
            {
                scene.cancel_item_drag();
                let opcode = self.lock_opcode(source);
                self.inventory.lock = Some(LockConfirm { source, opcode });
                self.manager
                    .open(WindowKind::Popup(43), scene.pointer.unwrap_or([320, 240]))?;
                return Ok(handled);
            }
            if self.inventory.item_box.is_none() {
                continue;
            }
            if self.attr_clicked(e, 23) {
                match e.name.as_str() {
                    "item-box:window" => self.inventory.item_box.as_mut().unwrap().target = None,
                    "item-box:close" => self.close_attr(23)?,
                    "item-box:apply" => match self.box_request() {
                        Ok(_) => {
                            let [x, y] = scene.pointer.unwrap_or([320, 240]);
                            self.manager.open(
                                WindowKind::Popup(82),
                                [
                                    (x - 85).clamp(12, 640 - 228),
                                    (y - 145).clamp(25, 480 - 167),
                                ],
                            )?;
                        }
                        Err(id) => self.item_box_notice(assets, id, modal)?,
                    },
                    _ => {}
                }
                return Ok(handled);
            }
            if let EventKind::ItemDropped {
                source,
                destination,
            } = e.kind
                && destination.space == TEMP_SPACE
            {
                let Some(item) = self
                    .data
                    .inventory
                    .item(0, source.slot)
                    .filter(|i| source.space == 0 && i.id == source.id)
                else {
                    self.item_box_notice(assets, 0x69a, modal)?;
                    return Ok(handled);
                };
                if let Err(id) = item_box_target(assets.equipped_catalog()?, item) {
                    self.item_box_notice(assets, id, modal)?;
                } else if self.data.item_lock(0, item.slot).is_some() {
                    self.item_box_notice(assets, 0x523b, modal)?;
                } else {
                    self.inventory.item_box.as_mut().unwrap().target = Some(item.clone());
                }
                return Ok(handled);
            }
            if let EventKind::ItemRightClicked(s) = e.kind
                && s.space == TEMP_SPACE
            {
                self.inventory.item_box.as_mut().unwrap().target = None;
                return Ok(handled);
            }
        }
        Ok((
            self.inventory.lock.is_some() || self.inventory.item_box.is_some(),
            None,
        ))
    }

    /// 只响应当前代际，防止旧窗口的点击落到新目标。
    fn attr_clicked(&self, e: &UiEvent, id: u16) -> bool {
        matches!(e.kind, EventKind::Clicked)
            && self
                .manager
                .find(WindowKind::Popup(id))
                .is_some_and(|h| Some(h.generation) == e.window_generation)
    }

    /// 9BDC52 满一秒后复核并发送一次，等待应答期间不重复发包。
    pub(crate) fn tick_item_box(
        &mut self,
        now: u64,
        town: bool,
        ready: bool,
        dirty: &mut bool,
    ) -> Result<Option<Request>> {
        if !town && self.inventory.lock.is_some() {
            self.close_attr(43)?;
            *dirty = true;
        }
        let Some(w) = &self.inventory.item_box else {
            return Ok(None);
        };
        if !town || self.manager.find(WindowKind::Resident(0)).is_none() {
            self.close_attr(23)?;
            *dirty = true;
            return Ok(None);
        }
        if w.waiting {
            return Ok(None);
        }
        if w.target.as_ref().is_some_and(|t| {
            self.data.inventory.item(0, t.slot) != Some(t)
                || self.data.item_lock(0, t.slot).is_some()
        }) {
            self.close_attr(82)?;
            self.inventory.item_box = Some(Default::default());
            *dirty = true;
            return Ok(None);
        }
        if ready
            && w.started
                .is_some_and(|start| now.saturating_sub(start) >= 1000)
        {
            let request = self.box_request().ok();
            let w = self.inventory.item_box.as_mut().unwrap();
            w.started = None;
            w.waiting = request.is_some();
            *dirty = true;
            return Ok(request);
        }
        Ok(None)
    }

    /// 4280BB 的调级模式恢复操作。成功后保留本槽的新实例，可继续确认下一次。
    pub(crate) fn item_attr_reply(
        &mut self,
        assets: &Assets,
        request: Request,
        error: Option<u8>,
    ) -> Result<()> {
        if let Request::Modify { slot, key, .. } = request {
            if let Some(w) = &mut self.inventory.item_box {
                w.waiting = false;
                w.target = self
                    .data
                    .inventory
                    .item(0, slot)
                    .filter(|i| i.id == key)
                    .cloned();
            }
            if error.is_none() {
                return self.inventory_notice(assets, 0x6a4);
            }
        }
        if let Some(code) = error {
            if code == LOCKED {
                return self.inventory_notice(assets, 0x523b);
            }
            self.chatting.system_notice(
                16,
                assets
                    .strings
                    .getStr(0x6a2)?
                    .replace("%d", &code.to_string()),
            );
        }
        Ok(())
    }

    /// 23 号窗的按钮、物品槽与拖动命中均以原背景左上角为基准。
    pub(super) fn item_attr_window(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        window: &IRDWindow,
    ) -> Result<()> {
        if window.kind != WindowKind::Popup(23) {
            return self.item_confirmation(scene, assets, font, window);
        }
        let Some(w) = &self.inventory.item_box else {
            return Ok(());
        };
        let [x, y] = window.position;
        let first = layout::image(scene, assets, "item-box:window", IMAGE, 44, [x, y])?;
        for (name, frame, pos) in [
            ("item-box:close", 48, [x + 112, y + 14]),
            ("item-box:apply", 51, [x + 46, y + 95]),
        ] {
            scene.add_control(
                Control::new(
                    name,
                    pos,
                    Parameters::Button(Button {
                        path: IMAGE.into(),
                        frames: [frame, frame + 1, frame + 2, frame],
                    }),
                )?,
                assets,
            )?;
        }
        let pos = [x + 57, y + 55];
        if let Some(item) = &w.target {
            item_icon(scene, assets, "item-box:item", item.id, pos)?;
        }
        scene.item_slot(first, pos, 1, TEMP_SPACE, 0, w.target.as_ref());
        scene.items.box_started = w.started;
        scene.item_route(first, TEMP_SPACE, None, assets.equipped_catalog()?);
        scene.register_window(
            first,
            window.handle.generation,
            [x, y, 142, 201],
            [x, y, 142, 28],
            self.manager.focused(window.handle),
        )
    }

    /// 原版 82 窗逐行画出装备和实际费用。锁定提示复用本版编号词条和通用 43 窗。
    fn item_confirmation(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        window: &IRDWindow,
    ) -> Result<()> {
        let lock = window.kind == WindowKind::Popup(43);
        let (prefix, ids, prompt, position) = if lock {
            let Some(plan) = &self.inventory.lock else {
                return Ok(());
            };
            let action = if plan.opcode == REQUEST_ITEM_UNLOCK {
                0x523c
            } else {
                0x523b
            };
            let duration = if plan.opcode == REQUEST_ITEM_LOCK {
                String::new()
            } else {
                let seconds = self
                    .data
                    .item_lock(plan.source.space, plan.source.slot)
                    .filter(|l| l.state == 2)
                    .map_or(UNLOCK_SECONDS, |l| l.remaining);
                assets
                    .strings
                    .getStr(0x422)?
                    .replace("%d", &seconds.div_ceil(3600).to_string())
            };
            let [px, py] = window.position;
            (
                "item-lock",
                vec![plan.source.id],
                format!("{}\n{}", assets.strings.getStr(action)?, duration),
                [
                    (px - 85).clamp(12, 640 - 228),
                    (py - 145).clamp(25, 480 - 167),
                ],
            )
        } else {
            let Some(target) = self
                .inventory
                .item_box
                .as_ref()
                .and_then(|w| w.target.as_ref())
            else {
                return Ok(());
            };
            (
                "item-confirm",
                vec![target.id, KALEIDO],
                assets.strings.getStr(0x69d)?.to_owned(),
                window.position,
            )
        };
        let first = ControlId(scene.document().controls.len());
        scene.begin_modal();
        let title = assets.strings.getStr(21080)?.to_owned();
        let [x, y, width, height] = dialog::popup_frame(
            scene,
            assets,
            font,
            &title,
            [18, 12],
            position,
            &format!("{prefix}:close"),
            &format!("{prefix}:window"),
            self.manager.focused(window.handle),
        )?;
        for (index, id) in ids.into_iter().enumerate() {
            let fields = assets.equipped_catalog()?.item_info(&assets.pvf, id)?;
            let part = assets.equipped_catalog()?.0.get(&id).map(|e| e.slot);
            let color = super::item_info::name_color(&fields, part).to_le_bytes();
            let attribute = if let Some(plan) = &self.inventory.lock {
                let s = plan.source;
                if s.space == 3 {
                    super::item_info::worn(&self.data, s.slot as u8).map_or(0, |i| i.attribute)
                } else {
                    self.data
                        .inventory
                        .item(s.space, s.slot)
                        .map_or(0, |i| i.attribute)
                }
            } else {
                self.inventory
                    .item_box
                    .as_ref()
                    .and_then(|w| w.target.as_ref())
                    .map_or(0, |i| i.attribute)
            };
            let mut name = super::item_info::instance_name(assets, &fields, part, attribute)?;
            if index != 0 {
                name = assets
                    .strings
                    .getStr(0x677)?
                    .replace("%s", &name)
                    .replace("%d", "1");
            }
            let row = y + if index == 0 { 15 } else { 93 };
            let background = layout::image(
                scene,
                assets,
                &format!("{prefix}:slot:{index}"),
                "interface/popup.img",
                90,
                [x + 6, row],
            )?;
            // 9B15D6、9B16D5 的半透明行底，白色普通装备名称仍需清晰可见。
            scene.set_alpha(background, 0x33)?;
            item_icon(
                scene,
                assets,
                &format!("{prefix}:icon:{index}"),
                id,
                [x + 7, row + 1],
            )?;
            layout::text(
                scene,
                assets,
                font,
                &format!("{prefix}:name:{index}"),
                &name,
                [x + 37, row + 11, 175, 13],
                color,
            )?;
        }
        for (i, line) in layout::lines(font, &prompt, 192)?.iter().enumerate() {
            layout::text(
                scene,
                assets,
                font,
                &format!("{prefix}:prompt:{i}"),
                line,
                [x + 12, y + 57 + i as i32 * 13, 192, 13],
                [255; 4],
            )?;
        }
        for (name, id, dx) in [("accept", 0x5398, 0), ("cancel", 0x5399, 57)] {
            layout::numbered_button(
                scene,
                assets,
                font,
                &format!("{prefix}:{name}"),
                id,
                [x + (width - 114 + 1) / 2 + dx, y + height - 23],
                12,
            )?;
        }
        scene.register_window(
            first,
            window.handle.generation,
            [x, y, width, height],
            [0; 4],
            self.manager.focused(window.handle),
        )
    }
}
