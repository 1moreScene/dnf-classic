//! 移动端物品栏只改变窗口组合。所有格子都登记真实空间和槽号，操作仍由原业务窗口处理。
use crate::global::window::SetEnableControl;
use super::{GameUi, IRDWindow, PlayerStatus, WindowKind, item_info::{self, ItemAddress}, item_inventory};
use crate::{assets::Assets, cursor::CursorAction, font::Font, layout, scene::{ControlId, EventKind, Scene}};
use anyhow::Result;
use dnf_protocol::inventory::Item;
use dnf_pvf::{equipment::avatar_sockets, ui::TextStyle};

const GOLD: [u8; 4] = [245, 211, 149, 255];
const INK: [u8; 4] = [201, 182, 156, 255];

/// 标题、物品格和右侧窗口均以实际可见视口为准。底部给六个快捷格留出落点。
pub(super) fn geometry(scene: &Scene) -> ([i32; 4], [i32; 4], [i32; 4]) {
    let view = scene.screen_view();
    let width = (view.width - 28).clamp(612, 792);
    let x = view.left + (view.width - width) / 2;
    let left = (width - 40) * 57 / 100;
    ([x, 8, width, 402], [x + 14, 57, left, 340], [x + left + 26, 57, width - left - 40, 340])
}

/// 使用公共触屏底纹和原字体，整块按钮作为有效触区，文字本身不决定点击面积。
pub(super) fn button(scene: &mut Scene, assets: &mut Assets, font: &mut Font, name: &str,
    label: &str, rect: [i32; 4], selected: bool) -> Result<ControlId> {
    let [x, y, width, height] = rect;
    scene.touch_tile(assets, &format!("{name}:plate"), rect, selected)?;
    let id = layout::styled_text(scene, assets, font, name, label, [x, y + (height - font.height) / 2],
        TextStyle {string_id: 0, width: width as u16, alignment: 1, bold: selected, outline: true,
            line_limit: 1, rgba: if selected { GOLD } else { INK }})?;
    scene.activation_rects.insert(id.index(), rect);
    Ok(id)
}

/// 标题名称、品级和强化值与物品说明相同。
pub(super) fn heading(scene: &mut Scene, assets: &mut Assets, font: &mut Font, key: &str,
    item: &Item, [x, y, width, _]: [i32; 4]) -> Result<()> {
    let catalog = assets.equipped_catalog()?;
    let fields = catalog.item_info(&assets.pvf, item.id)?;
    let slot = catalog.0.get(&item.id).map(|e| e.slot);
    let name = match item_info::creature_text(assets, item.id, "name")? {
        Some(name) => name,
        None => item_info::instance_name(assets, &fields, slot, item.attribute)?,
    };
    let color = item_info::name_color(&fields, slot).to_le_bytes();
    scene.touch_tile(assets, &format!("{key}:plate"), [x + 11, y + 11, 46, 46], false)?;
    item_inventory::item_icon(scene, assets, &format!("{key}:icon"), item.id, [x + 20, y + 20])?;
    layout::styled_text(scene, assets, font, &format!("{key}:name"), &name, [x + 67, y + 23],
        TextStyle {string_id:0, width:(width - 78) as u16, alignment:0, bold:true, outline:true, line_limit:2, rgba:color})?;
    Ok(())
}

impl Scene {
    /// 详情区的使用和丢弃均绑定当前选中格，不模拟鼠标移动或把按钮当作物品格。
    pub(crate) fn touch_bag_action(&mut self, index: usize) -> bool {
        let Some(owner) = self.items.touch_bag else { return false };
        let name = self.document.controls[index].name.as_str();
        if name == "inventory:touch-cancel" {
            self.cancelled_action = Some(self.cursor_action);
            return true;
        }
        let Some(item) = self.items.touch_selected else { return false };
        let event = match name {
            "inventory:touch-use" => EventKind::ItemRightClicked(item),
            "inventory:touch-discard" => EventKind::ItemDiscarded(item),
            _ => return false,
        };
        self.emit(owner, event);
        true
    }
}

impl GameUi {
    /// 仓库、交易、商店等成对窗口继续使用原位置，避免横屏大面板盖住另一半业务窗口。
    pub(super) fn touch_bag_visible(&self, scene: &Scene) -> bool {
        scene.touch_controls && self.manager.visible().all(|w| matches!(w.kind,
            WindowKind::Resident(0..=2) | WindowKind::Popup(36 | 40 | 43 | 92 | 98 | 155..=160)))
    }

    /// 移动页签仍切换原来三个常驻窗口，保留各页独立的滚动位置。
    pub(super) fn touch_page(&mut self, page: usize) -> Result<()> {
        if self.inventory.inlay.is_some() || self.convert.active { return Ok(()) }
        let current = self.inventory_kind();
        let next = match page {
            0..=4 => { self.inventory.select(page)?; WindowKind::Resident(0) }
            5 | 6 => { self.inventory.avatar_page = page - 5; WindowKind::Resident(1) }
            7 => WindowKind::Resident(2),
            _ => return Ok(()),
        };
        if current != next && let Some(handle) = self.manager.find(current) {
            let at = self.manager.window(handle)?.position;
            self.manager.open(next, at)?;
        }
        self.inventory.touch_selection = None;
        self.inventory.detail_scroll = 0;
        Ok(())
    }

    /// 左侧保留原始物品八列和装扮、徽章、宠物七列布局。右侧由详情或窗口 157 占用。
    pub(super) fn touch_inventory(&self, scene: &mut Scene, assets: &mut Assets, font: &mut Font,
        window: &IRDWindow, status: Option<&PlayerStatus<'_>>, town: bool) -> Result<()> {
        let (outer, [x, y, w, _], right) = geometry(scene);
        let generation = window.handle.generation;
        let inv = &self.inventory;
        let inlay = inv.inlay.is_some();
        let owner = scene.touch_panel(assets, "game-window:inventory:body", outer)?;
        scene.items.touch_bag = Some(owner.index());
        let title = assets.strings.getStr(if inlay {0xa456} else {0x525d})?.to_owned();
        layout::styled_text(scene, assets, font, "game-window:inventory:title", &title, [x + 3, 26],
            TextStyle {string_id:0, width:180, alignment:0, bold:true, outline:true, line_limit:1, rgba:GOLD})?;
        if let Some(gold) = self.data.inventory.currency(0) {
            let text = format!("{} {}", item_inventory::currency_number(gold), assets.strings.getStr(0x5269)?);
            layout::text(scene, assets, font, "inventory:currency:0", &text,
                [outer[0]+outer[2]-201, 26, 143, 16], GOLD)?;
        }
        button(scene, assets, font, "game-window:inventory:close", "×", [outer[0]+outer[2]-51,15,39,34], false)?;
        let (page, context, space, first, row, rows, worn, group) = match window.kind {
            WindowKind::Resident(1) => {
                let n = inv.avatar_page;
                (5+n, 2, [1,0][n], [0,169][n], inv.avatar_scroll[n], [15,9][n], 0..9, "avatar")
            }
            WindowKind::Resident(2) => {
                let n = inv.creature_page;
                (7, 3, 7, [0,140,189][n], inv.creature_scroll[n], [20,7,7][n], 19..23, "creature")
            }
            _ => (inv.page, 1, 0, [9,41,73,137,105][inv.page], 0, 4, 9..19, "item"),
        };
        let selected = inv.touch_selection.filter(|(g, _)| *g == generation).map(|(_, a)| a)
            .or_else(|| (page == 7 && inv.creature_page == 0)
                .then(|| item_info::worn(&self.data, 19)).flatten()
                .map(|pet| ItemAddress {space:3, slot:19, id:pet.id}));
        let mut selected_item = None;
        let mut first_item = None;
        let columns = if page < 5 {8} else {7};
        let cell = (w - if columns == 7 {12} else {0}) / columns;
        let top = y + 93;
        let count = worn.len() as i32;
        let worn_step = if page == 7 { 37 } else { w / count };
        for (i, slot) in worn.enumerate() {
            let item = item_info::worn(&self.data, slot);
            let frame = [x + i as i32 * worn_step, y, worn_step, 43];
            let addr = ItemAddress {space:3, slot:slot.into(), id:item.as_ref().map_or(0, |i| i.id)};
            self.touch_inventory_slot(scene, assets, owner, context, addr, item.as_ref(),
                &format!("inventory:worn:{slot}"), frame, !inlay && selected == Some(addr))?;
            if let Some(item) = item && selected == Some(addr) { selected_item = Some((addr,item)); }
        }
        if page == 7 {
            let dx = (w - 150) / 3;
            for (i, key) in [0x525f,0x526c,0x5261].into_iter().enumerate() {
                let label = assets.strings.getStr(key)?.to_owned();
                button(scene, assets, font, &format!("inventory:creature-page:{i}"), &label,
                    [x + 150 + i as i32 * dx, y + 3, dx - 1, 37], i == inv.creature_page)?;
            }
        }
        for (i, key) in [0x5406,0x5407,0x5408,0x5409,0x540a,0xa445,0xa446,0x525f].into_iter().enumerate() {
            let label = assets.strings.getStr(key)?.to_owned();
            let b = button(scene, assets, font, &format!("inventory:touch-page:{i}"), &label,
                [x + w * i as i32 / 8, y + 49, w / 8 - 1, 37], page == i)?;
            SetEnableControl(scene, b, !(inlay || self.convert.active))?;
        }
        for index in 0..(4 * columns) {
            let slot = (first + row as i32 * columns + index) as u16;
            let mut item = scene.items.visible_item(&self.data, space, slot).map(|i| i.into_owned());
            if let Some(state) = &inv.inlay && space == 0 {
                item = item.and_then(|mut i| {
                    i.additional = i.additional.saturating_sub(state.reserved(slot));
                    (i.additional > 0).then_some(i)
                });
            }
            let addr = ItemAddress {space,slot,id:item.as_ref().map_or(0, |i| i.id)};
            if let Some(i) = &item {
                if first_item.is_none() {first_item = Some((addr,i.clone()));}
                if selected == Some(addr) {selected_item = Some((addr,i.clone()));}
            }
            let frame = [x + index % columns * cell, top + index / columns * 49, cell, 49];
            self.touch_inventory_slot(scene, assets, owner, context, addr, item.as_ref(),
                &format!("inventory:{group}-item:{slot}"), frame,
                !inlay && (selected == Some(addr) || selected.is_none() && first_item.as_ref().is_some_and(|(a,_)| *a == addr)))?;
        }
        if rows > 4 {
            layout::vertical_scroll(scene, assets, &format!("inventory:{group}-scroll"), [x,top,w,196], rows-4, row)?;
        }
        scene.item_route(owner,space,Some((3,[0;4])),assets.equipped_catalog()?);
        if let Some(status) = status && self.data.local_details().is_some() {
            let weight = dnf_game::inventory::InventoryWeight::calculate(assets.equipped_catalog()?, &self.data, status.attributes)?;
            // 与单件物品说明一致，从克换算为千克，避免区域设置把小数点换成千分位逗号。
            let [current, maximum] = [weight.current, weight.maximum].map(|g| super::info::decimal(g as f32 * 0.001, 3));
            let text = format!("{}　{current} / {maximum} kg", assets.strings.getStr(0x5265)?);
            layout::text(scene, assets, font, "inventory:weight-label", &text, [x + 4, y+310,w-92,16], INK)?;
        }
        if page < 5 {
            let label = assets.strings.getStr(0x5264)?.to_owned();
            button(scene, assets, font, "inventory:sort", &label, [x+w-82,y+298,80,35], false)?;
        }
        if !inlay {
            scene.touch_panel(assets, "inventory:details", right)?;
            if let Some((address,item)) = selected_item.or(first_item) {
                scene.items.touch_selected = Some(address);
                self.touch_detail(scene, assets, font, right, address, &item, town,
                    if Some(address) == selected {inv.detail_scroll} else {0})?;
            }
            if scene.cursor_action != CursorAction::Normal {
                let label = assets.strings.getStr(0x5399)?.to_owned();
                button(scene, assets, font, "inventory:touch-cancel", &label, [right[0]+10,right[1]+286,right[2]-20,42], true)?;
            }
        }
        scene.register_window(owner,generation,outer,[0;4],self.manager.focused(window.handle))
    }

    /// 原物品格保留图标、冷却和装饰图层，只放大按手指命中的区域。
    fn touch_inventory_slot(&self, scene: &mut Scene, assets: &mut Assets, owner: ControlId, context: u8,
        addr: ItemAddress, item: Option<&Item>, name: &str, [x,y,w,h]: [i32;4], selected: bool) -> Result<()> {
        let pos = [x+(w-28)/2,y+(h-28)/2];
        scene.touch_tile(assets, &format!("{name}:slot"), [x+1,y+1,w-3,h-3], selected)?;
        if let Some(item) = item { item_inventory::item_icon(scene, assets, name, item.id, pos)?; }
        scene.item_slot(owner,pos,context,addr.space,addr.slot,item);
        scene.touch_cell_size(w,h);
        Ok(())
    }

    /// 固定标题和操作按钮，只滚动说明正文。特殊物品保留独立选择和确认路径。
    fn touch_detail(&self, scene:&mut Scene, assets:&mut Assets, font:&mut Font,
        rect:[i32;4], address:ItemAddress, item:&Item, town:bool, offset:usize) -> Result<()> {
        let [x,y,w,h] = rect;
        let (start, visible) = if address.space == 3 && address.slot == 19 {
            super::creature_inventory::touch_preview(scene, assets, font, &self.data, rect)?;
            (148, 8)
        } else {
            heading(scene,assets,font,"inventory:detail",item,rect)?;
            (68, 13)
        };
        let pages = scene.touch_item_pages(assets,font,address)?;
        let lines = pages.iter().map(|p| p.rows).sum::<i32>();
        let max = (lines-visible).max(0);
        let offset = (offset as i32).min(max);
        let mut base = -offset;
        let mut n = 0;
        for page in pages {
            for (row,text,color,alignment) in page.entries() {
                let line = base + row;
                if !(0..visible).contains(&line) {continue}
                layout::styled_text(scene, assets, font, &format!("inventory:detail:line:{n}"),text,
                    [x+14, y+start+line*16],TextStyle {string_id:0,width:(w-40) as u16,
                        alignment,bold:false,outline:false,line_limit:1,rgba:color.to_le_bytes()})?;
                n+=1;
            }
            base += page.rows;
        }
        if max>0 {
            layout::vertical_scroll(scene,assets,"inventory:detail-scroll",[x+8,y+start-2,w-16,visible*16+3],max as u32,offset as usize)?;
        }
        if scene.cursor_action != CursorAction::Normal {return Ok(())}
        let catalog = assets.equipped_catalog()?;
        let equipment = catalog.0.get(&item.id);
        let mut actions = Vec::new();
        if address.space == 0 && self.data.item_lock(0,address.slot).is_none()
            && dnf_game::inventory::discard_kind(catalog, &assets.pvf, item, !town).is_some() {
            actions.push(("inventory:touch-discard","丢弃"));
        }
        if address.space == 1 && town && avatar_sockets(&item.avatar_sockets)?.any(|s| s.mask!=0) {
            actions.push(("inventory:touch-inlay","镶嵌"));
        }
        let allowed = (town || equipment.is_some_and(|e| (9..=22).contains(&e.slot)))
            && !(address.space == 7 && equipment.is_some_and(|e| e.slot == 19
                && e.parameters.as_ref().and_then(|p| p.sub_type) != Some(0)));
        if address.space == 7 && super::creature_inventory::usable(assets, &self.data, item.id, town)? {
            if self.data.item_lock(7, address.slot).is_none()
                && (equipment.is_some() || self.data.active_creature().is_some()) {
                actions.push(("inventory:touch-use","使用"));
            }
        } else if equipment.is_some() && allowed {
            actions.push(("inventory:touch-use",if address.space==3 {"脱下"} else {"穿戴"}));
        } else if address.space==0 && catalog.1.stackables.get(&item.id).is_some_and(|s| {
            dnf_game::global::status::IsItemRecover(s) || s.consumable.is_some() || s.projectile.is_some() || s.booster.is_some() || s.lottery_window().is_some()
                || dnf_protocol::chat::Megaphone::from_item(item.id, item.slot).is_some()
                || (town && self.disguise_source(item.id, address.slot, s).is_some())
                || s.cera_voucher.is_some() || s.kind=="[recipe]" || dnf_game::inventory::permanent_item(item.id,s)
                || item.id==dnf_protocol::avatar::AVATAR_DRILL || dnf_game::inventory::is_kaleido(catalog,item.id)
        }) {
            actions.push(("inventory:touch-use","使用"));
        }
        let step = (w - 16) / actions.len().max(1) as i32;
        for (i,(name,title)) in actions.into_iter().enumerate() {
            button(scene,assets,font,name,title,[x+10+i as i32*step,y+h-54,step-4,42],name=="inventory:touch-use")?;
        }
        Ok(())
    }
}
