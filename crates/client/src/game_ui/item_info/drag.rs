//! 94F3A0 的物品捕获和释放。沿用说明窗登记的可见格，包含没有按钮的空格。
use super::{ItemHover, SHOP_ITEM, SIZE, Slot};
use crate::cursor::CursorAction;
use crate::game_ui::emblem::TEMP_SPACE;
use crate::{
    input::contains,
    scene::{ControlId, EventKind, Scene},
};
use serde::Serialize;

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize)]
pub struct ItemAddress {
    pub space: u8,
    pub slot: u16,
    pub id: u32,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Route {
    owner: usize,
    grid: u8,
    equipment: Option<(u8, [i32; 4])>,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Capture {
    owner: usize,
    source: ItemAddress,
    icon_control: Option<usize>,
    equip_slot: Option<u16>,
    jewel_mask: u16,
}

impl ItemHover {
    /// 空落点仍有坐标，编号按 488560 写零。
    pub(crate) fn address(&self) -> ItemAddress {
        ItemAddress {
            space: self.space,
            slot: self.slot,
            id: self.item.as_ref().map_or(0, |i| i.id),
        }
    }
}

impl Slot {
    /// 跟随父窗口移动，不缓存屏幕绝对坐标。
    pub(super) fn position(&self, scene: &Scene) -> [i32; 2] {
        let [x, y] = scene.states[self.owner].position;
        [x + self.offset[0], y + self.offset[1]]
    }

    /// 仅为实际命中的格子复制物品详情。
    pub(super) fn current(&self, scene: &Scene) -> ItemHover {
        ItemHover {
            position: self.position(scene),
            ..self.hit.clone()
        }
    }
}

impl Scene {
    /// 各容器只登记空间与相对穿戴区。没有装备区的页只能同栏换位。
    pub(in crate::game_ui) fn item_route(
        &mut self,
        owner: ControlId,
        grid: u8,
        equipment: Option<(u8, [i32; 4])>,
        catalog: &dnf_pvf::equipment::Catalog,
    ) {
        // HUD 本身没有穿戴区，但从这里拾起的装备仍要能命中物品栏的对应部位。
        if self.touch_controls {
            for slot in self.items.slots.iter_mut().filter(|s| s.owner == owner.0) {
                let id = slot.hit.address().id;
                slot.safe_tap = catalog.0.contains_key(&id)
                    || slot.hit.space == 7 && slot.hit.slot < 140
                    || catalog.1.stackables.get(&id).is_some_and(|s| {
                        dnf_game::global::status::IsItemRecover(s) || s.consumable.is_some() || s.projectile.is_some()
                    });
            }
        }
        if equipment.is_some() || matches!(grid, 0 | 2) {
            for slot in self.items.slots.iter_mut().filter(|s| s.owner == owner.0) {
                slot.jewel_mask = slot
                    .hit
                    .item
                    .as_ref()
                    .and_then(|i| catalog.1.jewels.get(&i.id))
                    .map_or(0, |j| j.mask);
                slot.stackable = slot
                    .hit
                    .item
                    .as_ref()
                    .and_then(|i| catalog.1.stackables.get(&i.id))
                    .map(|s| s.cool_time);
                slot.equip_slot = slot
                    .hit
                    .item
                    .as_ref()
                    .and_then(|i| catalog.0.get(&i.id))
                    .map(|e| e.slot.into());
            }
        }
        self.items.routes.push(Route {
            owner: owner.0,
            grid,
            equipment,
        });
    }

    /// 拾取和操作光标共用命中的实际控件，区分个人信息、临时预览和可操作的物品栏。
    fn item_hit_slot(&self, hit: &ItemHover) -> Option<&Slot> {
        self.items
            .slots
            .iter()
            .find(|s| s.hit.after == hit.after && s.hit.address() == hit.address())
    }

    /// A6C0B6 读取当前操作模式。转换指针不依赖悬停格，Alt 只作用于可拾取的装备。
    pub(crate) fn item_action_cursor(
        &self,
        hit: Option<&ItemHover>,
    ) -> Option<crate::cursor::CursorAction> {
        if !self.items.lock_selection || self.items.capture.is_some() {
            return None;
        }
        let hit = hit?;
        let slot = self.item_hit_slot(hit)?;
        slot.equip_slot?;
        if !self
            .items
            .routes
            .iter()
            .any(|r| r.owner == slot.owner && r.grid != TEMP_SPACE)
        {
            return None;
        }
        let locked = self
            .items
            .locks
            .iter()
            .any(|l| l.space == hit.space && l.slot == hit.slot && l.state == 1);
        Some(if locked {
            CursorAction::Unlock
        } else {
            CursorAction::Lock
        })
    }

    /// 94F3A0 只接受可见非空格。用窗口本体捕获，滚动后仍保留真实源槽。
    pub(crate) fn pick_item(&mut self, control: usize) -> bool {
        let Some(hit) = self.hovered_item() else {
            return false;
        };
        let Some(slot) = self.item_hit_slot(&hit) else {
            return false;
        };
        let owner = slot.owner;
        if control != hit.after
            && self
                .control_window(control)
                .map(|i| self.control_windows[i].first)
                != Some(owner)
        {
            return false;
        }
        if hit.context == SHOP_ITEM {
            self.pressed = Some((owner, 0));
            return true;
        }
        // BC9480 → +64 → A2AD50 取左键按下沿。只返还尚在临时容器的物品。
        if let Some(display) = slot.socket {
            if self.items.touch_hole.is_some() {
                return false;
            }
            if display.pending {
                self.emit(owner, EventKind::EmblemRemoved(display.index));
            }
            return true;
        }
        let Some(route) = self.items.routes.iter().find(|r| r.owner == owner) else {
            return false;
        };
        let source = hit.address();
        if source.space == TEMP_SPACE {
            self.emit(owner, EventKind::Clicked);
            return true;
        }
        if source.id == 0
            || (source.space != route.grid
                && route.equipment.is_none_or(|(s, _)| s != source.space))
        {
            return false;
        }
        // 9693CB、96942A 的 21h 模式拦截抓取，9694A0 等左键释放再选择目标。
        if self.cursor_action.selects_item()
            || (source.space == super::super::private_store::SPACE && self.cursor_action == CursorAction::Buy)
        {
            self.pressed = Some((owner, 0));
            return true;
        }
        if self.cursor_action != CursorAction::Normal {
            return true;
        }
        self.items.capture = Some(Capture {
            owner,
            source,
            icon_control: Some(hit.after),
            equip_slot: slot.equip_slot,
            jewel_mask: slot.jewel_mask,
        });
        self.pressed = Some((owner, 0));
        self.emit(owner, EventKind::ItemPicked(source));
        self.audio.play("ITEM_PICK");
        true
    }

    /// 968480 的整个矩形按物品部位选中穿戴格。9686A0 的释放范围向外扩两像素，重叠时取前格。
    pub(super) fn item_target(&self, release: bool) -> Option<ItemHover> {
        let Capture {
            owner,
            equip_slot,
            jewel_mask,
            ..
        } = self.items.capture?;
        let p = self.pointer?;
        if self.pressed != Some((owner, 0))
            || owner < self.modal_start
            || !self.window_focused
            || self.open_combo.is_some()
            || !self.states[owner].alive
            || !self.states[owner].visible
        {
            return None;
        }
        // 953540 将释放交给当前鼠标下的窗口，允许快捷栏与物品栏共享空间零。
        for route in self.items.routes.iter().rev() {
            let target_owner = route.owner;
            if target_owner < self.modal_start
                || !self.states[target_owner].visible
                || !self.states[target_owner].alive
                || !self.window_allows_hover(target_owner, p)
            {
                continue;
            }
            let mut slots = self.items.slots.iter().filter(|s| s.owner == target_owner);
            // A29AA0 的拖放框比图标大；不匹配仍交给释放分支显示原错误词条。
            if route.grid == TEMP_SPACE {
                return slots.find_map(|s| {
                    let [x, y] = s.position(self);
                    // 9FB260 的寄信槽只在图标四边各扩两像素。
                    if s.hit.context == super::MAIL_ITEM {
                        return contains([x - 2, y - 2, SIZE + 4, SIZE + 4], p).then(|| s.current(self));
                    }
                    // 9BD7B0 的物品箱接受 55×55 区域，实际图标偏移为 (15,15)。
                    let Some(socket) = s.socket else {
                        return contains([x - 15, y - 15, 55, 55], p).then(|| s.current(self));
                    };
                    if self.touch_controls && let Some([dx, dy, w, h]) = s.hover_rect {
                        return (jewel_mask != 0 && (release || socket.mask & jewel_mask != 0)
                            && contains([x + dx, y + dy, w, h], p)).then(|| s.current(self));
                    }
                    (jewel_mask != 0
                        && (release || socket.mask & jewel_mask != 0)
                        && contains([x - 18, y - 32, 67, 87], p))
                    .then(|| s.current(self))
                });
            }
            if let Some((space, [dx, dy, w, h])) = route.equipment {
                let [x, y] = self
                    .control_window(target_owner)
                    .map(|i| {
                        let [x, y, ..] = self.control_windows[i].rect;
                        [x, y]
                    })
                    .unwrap_or(self.states[target_owner].position);
                if contains([x + dx, y + dy, w, h], p) {
                    let target = equip_slot?;
                    return slots
                        .find(|s| s.hit.space == space && s.hit.slot == target)
                        .map(|s| s.current(self));
                }
            }
            let pad = if release { 2 } else { 0 };
            if let Some(hit) = slots
                .filter(|s| {
                    s.hit.space == route.grid
                        || route.equipment.is_some_and(|(space, _)| {
                            s.hit.space == space && equip_slot == Some(s.hit.slot)
                        })
                })
                .find_map(|s| {
                    let [x, y] = s.position(self);
                    let pad = if s.hit.space == route.grid { pad } else { 0 };
                    let rect = if self.touch_controls && let Some([dx, dy, w, h]) = s.hover_rect {
                        [x + dx, y + dy, w, h]
                    } else {
                        [x - pad, y - pad, SIZE + pad * 2, SIZE + pad * 2]
                    };
                    contains(self.hud_rect(target_owner, rect), p).then(|| s.current(self))
                })
            {
                return Some(hit);
            }
        }
        None
    }

    /// 只发送一次释放事件；原地释放仍保留普通按钮的单击。
    pub(crate) fn release_item(&mut self) -> bool {
        // 97B37D、9694A0 取释放时的格子，按下后移出窗口不会提交。
        if self.items.capture.is_none()
            && let Some((owner, 0)) = self.pressed
            && let Some(hit) = self.hovered_item()
            && hit.item.is_some()
            && self.item_hit_slot(&hit).is_some_and(|s| s.owner == owner)
        {
            let source = hit.address();
            if hit.context == SHOP_ITEM {
                if matches!(self.cursor_action, CursorAction::Normal | CursorAction::Buy | CursorAction::Produce) {
                    self.emit(owner, EventKind::ShopItem(source.slot, source.id));
                }
            } else if (self.cursor_action.selects_item()
                || source.space == super::super::private_store::SPACE && self.cursor_action == CursorAction::Buy)
                && self.items.routes.iter().any(|r| r.owner == owner)
            {
                self.emit(owner, EventKind::ItemPicked(source));
            } else {
                return false;
            }
            self.pressed = None;
            return true;
        }
        let Some(capture) = self.items.capture else {
            return false;
        };
        // 97DCA7..97DDE0 只接收机器本体的释放。标题、按钮和遮挡窗口沿用顶层命中。
        if self.pressed == Some((capture.owner, 0))
            && matches!(capture.source.space, 0 | 7)
            && let Some(body) = self.items.upgrade_drop
            && self.hit() == Some((body.index(), usize::MAX))
        {
            self.cancel_item_drag();
            self.emit(body.index(), EventKind::UpgradeDrop(capture.source));
            return true;
        }
        // 97B3A8..97B4AA 把拖至商店本体的装备交回同一报价入口。
        if self.pressed == Some((capture.owner, 0))
            && matches!(capture.source.space, 0 | 7)
            && let Some((control, _)) = self.hit()
            && let Some(index) = self.control_window(control)
            && self.control_windows[index].first == control
            && self.items.slots.iter().any(|s| s.owner == control && s.hit.context == SHOP_ITEM)
        {
            self.cancel_item_drag();
            self.emit(control, EventKind::ShopDrop(capture.source));
            return true;
        }
        // 97FB10 还接受窗口本体上的释放，不要求落在空格。交易槽由服务端回执分配。
        if self.pressed == Some((capture.owner, 0))
            && matches!(capture.source.space, 0 | 1 | 7)
            && let Some((control, _)) = self.hit()
            && self.items.routes.iter().any(|r| r.owner == control && r.grid == dnf_protocol::exchange::SPACE)
        {
            self.cancel_item_drag();
            self.emit(capture.owner, EventKind::ItemDropped {
                source: capture.source,
                destination: ItemAddress { space: dnf_protocol::exchange::SPACE, slot: 0, id: 0 },
            });
            return true;
        }
        let target = self
            .item_target(true)
            .filter(|h| h.address() != capture.source);
        let click = self
            .item_target(false)
            .filter(|h| h.address() == capture.source);
        // 953540 只有有效捕获释放到场景空白处才进入丢弃流程。
        // 即使从背包拖出，场景下沿也随底栏移动，避免在放大后的底栏上触发丢弃。
        let bottom = self.hud_point(self.hud_layout.first, [0, 409])[1];
        let discard = !self.touch_controls && capture.source.space == 0 && capture.source.slot >= 3
            && self.pressed == Some((capture.owner, 0)) && self.window_focused
            && self.states[capture.owner].alive && self.states[capture.owner].visible
            && self.modal_start == 0 && self.open_combo.is_none()
            && !self.pointer_over_window() && self.hit().is_none()
            && self.pointer.is_some_and(|p| contains([0, 0, 640, bottom], p));
        self.cancel_item_drag();
        if let Some(target) = target {
            self.emit(
                capture.owner,
                EventKind::ItemDropped {
                    source: capture.source,
                    destination: target.address(),
                },
            );
        } else if discard {
            self.emit(capture.owner, EventKind::ItemDiscarded(capture.source));
        } else if let Some(hit) = click
            && ControlId(hit.after).IsOver(self)
        {
            self.emit(hit.after, EventKind::Clicked);
        }
        true
    }

    /// 483C46 至 483C6E 只隐藏被拾取实例的图标，保留格子命中与同编号的其他物品。
    pub(crate) fn dragging_icon(&self, index: usize) -> bool {
        self.items
            .capture
            .is_some_and(|c| c.icon_control == Some(index))
    }

    /// A6C1A3 在捕获期间读取图标，和技能共用画布中心。
    pub(crate) fn dragged_item(&self) -> Option<u32> {
        self.items.capture.map(|c| c.source.id)
    }

    /// 切换地图、失焦或弹窗接管时丢弃捕获，不合成一次点击。
    pub(crate) fn cancel_item_drag(&mut self) {
        if self.items.capture.take().is_some() {
            self.pressed = None;
        }
    }

    /// 上层先按窗口代际重映射按下控件。被遮挡、换页或可见源物品变化后终止。
    pub(crate) fn inherit_item_drag(&mut self, previous: &Self) {
        let Some(mut c) = previous.items.capture else {
            return;
        };
        let Some((owner, _)) = self.pressed else {
            return;
        };
        let source = self.items.slots.iter().find(|s| {
            s.owner == owner && s.hit.space == c.source.space && s.hit.slot == c.source.slot
        });
        if self.path != previous.path
            || !self.items.routes.iter().any(|r| {
                r.owner == owner
                    && (r.grid == c.source.space
                        || r.equipment
                            .is_some_and(|(space, _)| space == c.source.space))
            })
            || source.is_some_and(|s| s.hit.address() != c.source)
        {
            self.pressed = None;
            return;
        }
        c.owner = owner;
        c.icon_control = source.map(|s| s.hit.after);
        self.items.capture = Some(c);
    }

    /// 快捷物品格没有 CNWindow，重建后按同名父控件和同一来源续接捕获。
    pub(crate) fn item_drag_owner(&self, previous: &Self, owner: usize) -> Option<usize> {
        if previous.control_window(owner).is_some()
            || self.path != previous.path
            || !self.window_focused
            || self.modal_start != 0
            || previous.items.capture.is_none()
        {
            return None;
        }
        self.items
            .routes
            .iter()
            .find(|route| {
                self.document.controls[route.owner].name == previous.document.controls[owner].name
            })
            .map(|route| route.owner)
    }

    /// 空格也登记公共命中，穿戴装扮按钮保留已有镶嵌及右键入口。
    pub(crate) fn item_slot_hits(&mut self, index: usize) {
        let hits = self
            .items
            .slots
            .iter()
            .filter(|s| {
                s.hit.after == index
                    && s.hit.context != 2
                    && self.items.routes.iter().any(|r| r.owner == s.owner)
            })
            .map(|s| {
                let [x, y] = s.position(self);
                if self.touch_controls && let Some([dx, dy, w, h]) = s.hover_rect {
                    return [x + dx, y + dy, w, h];
                }
                let pad = if s.socket.is_some() || s.hit.context == super::MAIL_ITEM { 2 } else { 0 };
                [x - pad, y - pad, SIZE + pad * 2, SIZE + pad * 2]
            })
            .collect::<Vec<_>>();
        for rect in hits {
            self.add_hit(index, 0, rect, crate::scene::Action::ItemSlot);
        }
    }
}
