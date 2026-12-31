//! CNRDUseEmblemWindow / CNRDUseEmblemConfirmWindow。临时物品独立于已确认的背包和穿戴快照。
use crate::global::window::{OpenPopupWindow, SetEnableControl};
use super::{GameUi, IRDWindow, WindowKind, item_info, item_inventory};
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
use dnf_protocol::{
    avatar::{Cell, Command},
    inventory::{CNRDInventory, Item},
};
use dnf_pvf::equipment::{Catalog, avatar_sockets};

pub(super) const TEMP_SPACE: u8 = 10;
pub(super) const IMAGE: &str = "interface/avatar_inchant.img";

#[derive(Clone, Copy, Debug)]
pub(super) struct SocketDisplay {
    pub index: u8,
    pub mask: u16,
    pub frame: i32,
    pub pending: bool,
}

#[derive(Clone, Debug)]
pub(super) struct CNRDUseEmblemWindow {
    target: Item,
    pending: [Option<Cell>; 5],
    selected: Option<u8>,
}

impl CNRDUseEmblemWindow {
    /// 157 和 158 沿用同一套暂放与请求逻辑，触屏将选孔操作放在背包右侧。
    fn touch_window(&self, scene: &mut Scene, assets: &mut Assets, font: &mut Font,
        window: &IRDWindow, confirm: bool, focused: bool) -> Result<()> {
        use super::touch_inventory::{button, geometry, heading};
        let holes: Vec<_> = avatar_sockets(&self.target.avatar_sockets)?.filter(|s| s.mask != 0).collect();
        let rect = if confirm {
            scene.begin_modal();
            [88, 125, 464, 230]
        } else {
            geometry(scene).2
        };
        let [x,y,width,height] = rect;
        let name = if confirm {"jewel:confirm"} else {"jewel"};
        let first = scene.touch_panel(assets, &format!("{name}:window"), rect)?;
        if confirm {
            let message = assets.strings.getStr(0xa458)?.to_owned();
            for (i, line) in layout::lines(font, &message, width-42)?.iter().enumerate() {
                layout::text(scene,assets,font,&format!("jewel:confirm:line:{i}"),line,
                    [x+20,y+17+i as i32*16,width-42,16],[251,218,157,255])?;
            }
            for (n,(index,before,after)) in holes.iter().filter_map(|s| {
                self.pending[s.index as usize].filter(|_| s.jewel != 0).map(|p| (s.index,s.jewel,p.id))
            }).enumerate() {
                let top = y + 60 + n as i32 * 35;
                for (kind,id,dx,color) in [("old",before,12,[245,151,124,255]),("new",after,246,[137,224,162,255])] {
                    let text = item_info::gem_text(scene,assets,font,id)?;
                    let key = format!("jewel:confirm:{kind}:{index}");
                    item_inventory::item_icon(scene,assets,&format!("{key}:icon"),id,[x+dx,top])?;
                    layout::styled_text(scene,assets,font,&key,&text,[x+dx+34,top+2],
                        dnf_pvf::ui::TextStyle{string_id:0,width:172,alignment:0,bold:false,outline:false,line_limit:2,rgba:color})?;
                }
                layout::text(scene,assets,font,&format!("jewel:confirm:to:{index}"),"→",[x+222,top+7,20,16],[255;4])?;
            }
        } else {
            heading(scene,assets,font,"jewel:target",&self.target,rect)?;
            let chosen = self.selected.or_else(|| holes.first().map(|s| s.index));
            for (row, hole) in holes.iter().enumerate() {
                let pending = self.pending[hole.index as usize];
                let id = pending.map_or(hole.jewel, |v| v.id);
                let index = hole.index;
                let top = y + 69 + row as i32 * 68;
                let active = chosen == Some(index);
                if active {
                    scene.items.touch_hole = Some(item_info::ItemAddress {space:TEMP_SPACE, slot:index.into(), id});
                }
                let band = [x+11,top,width-22,62];
                scene.touch_tile(assets, &format!("jewel:plate:{index}"), band, active)?;
                let pos = [x+21,top+17];
                let item = (id!=0).then_some(Item{id,slot:index.into(),..Default::default()});
                let frame = [3,1,5,7,9][hole.mask.trailing_zeros() as usize];
                let key = format!("jewel:socket:{index}");
                if id != 0 {
                    item_inventory::item_icon(scene,assets,&format!("{key}:icon"),id,pos)?;
                } else {
                    layout::text(scene,assets,font,&key,"＋",[pos[0]+6,pos[1]+7,19,20],[250,208,136,255])?;
                }
                scene.emblem_slot(first,pos,SocketDisplay {index,mask:hole.mask,frame,pending:pending.is_some()},item.as_ref());
                scene.touch_socket_area([-10,-17,width-22,62]);
                let color = assets.strings.getStr(0xa449+hole.mask.trailing_zeros() as i32)?.to_owned();
                layout::text(scene,assets,font,&format!("jewel:color:{index}"),&color,
                    [x+57,top+10,width-105,16],[219,191,141,255])?;
                let text = item_info::gem_text(scene,assets,font,id)?;
                layout::styled_text(scene,assets,font,&format!("jewel:effect:{index}"),&text,
                    [x+57,top+27],dnf_pvf::ui::TextStyle{string_id:0,width:(width-114) as u16,
                    alignment:0,bold:false,outline:false,line_limit:2,
                    rgba:if pending.is_some(){[141,223,165,255]}else{[255;4]}})?;
                let hit = layout::text(scene,assets,font,&format!("jewel:select:{index}"),"",band,[255;4])?;
                scene.activation_rects.insert(hit.index(),band);
                if pending.is_some() {
                    button(scene,assets,font,&format!("jewel:undo:{index}"),"×",[x+width-55,top+12,38,38],false)?;
                }
            }
            scene.item_route(first,TEMP_SPACE,None,assets.equipped_catalog()?);
        }
        let span=(width-25)/2;
        let cancel=assets.strings.getStr(0x5399)?.to_owned();
        button(scene,assets,font,&format!("{name}:cancel"),&cancel,[x+10,y+height-54,span,42],false)?;
        let text=assets.strings.getStr(if confirm {0x5398}else{0xa456})?.to_owned();
        let accept=button(scene,assets,font,&format!("{name}:accept"),&text,
            [x+15+span,y+height-54,span,42],true)?;
        SetEnableControl(scene, accept, !(!self.pending.iter().any(Option::is_some)))?;
        scene.register_window(first,window.handle.generation,rect,[0;4],focused)
    }

    /// A2AA95 仅登记一至三个图案，三孔以第零孔居中，保留底层孔号。
    fn offsets(count: usize) -> &'static [i32] {
        match count {
            1 => &[71],
            2 => &[37, 104],
            3 => &[71, 4, 138],
            _ => &[],
        }
    }

    /// A29DD3 只收集暂放项，按原孔序发送，不能把复制出来的旧徽章也当成材料。
    fn jewels(&self) -> Vec<(Cell, u8)> {
        self.pending
            .iter()
            .enumerate()
            .filter_map(|(i, cell)| cell.map(|c| (c, i as u8)))
            .collect()
    }

    /// 同一来源可用多次，显示时只从对应背包槽扣除暂放数。
    pub(super) fn reserved(&self, slot: u16) -> u32 {
        self.pending
            .iter()
            .flatten()
            .filter(|c| c.slot == slot)
            .count() as u32
    }

    /// A2ADA0 检查释放瞬间的来源、落点与孔色。替换失败要保留先前暂放的那一枚。
    fn deposit(
        &mut self,
        assets: &Assets,
        bag: &CNRDInventory,
        scene: &mut Scene,
        source: item_info::ItemAddress,
        destination: item_info::ItemAddress,
    ) -> Result<Option<Modal>> {
        let catalog = assets.equipped_catalog()?;
        let Some(hole) = avatar_sockets(&self.target.avatar_sockets)?.nth(destination.slot.into())
        else {
            return Ok(None);
        };
        let Some(jewel) = catalog.1.jewels.get(&source.id) else {
            return Ok(None);
        };
        let index = usize::from(hole.index);
        let previous = self.pending[index];
        if hole.mask == 0
            || previous.map_or(hole.jewel, |c| c.id) != destination.id
            || !bag
                .item(0, source.slot)
                .is_some_and(|i| i.id == source.id && i.additional > self.reserved(source.slot))
        {
            return Ok(None);
        }
        if hole.mask & jewel.mask == 0 {
            let name = assets
                .strings
                .getStr(0xa47c + hole.mask.trailing_zeros() as i32)?;
            return Ok(Some(Modal::Notice {
                message: assets.strings.getStr(0xa47b)?.replacen("%s", name, 1),
            }));
        }
        self.pending[index] = Some(Cell {
            slot: source.slot,
            id: source.id,
        });
        if self.plan(catalog, bag).is_none() {
            self.pending[index] = previous;
        } else {
            scene.audio.play("NAVATA_EMBLEM_MOVE");
        }
        Ok(None)
    }

    /// 重查目标实例与旧孔正文，数量和孔色以最新背包为准。
    fn plan(&self, catalog: &Catalog, bag: &CNRDInventory) -> Option<EmblemPlan> {
        let current = bag.item(1, self.target.slot)?;
        if current != &self.target {
            return None;
        }
        EmblemPlan::prepare(catalog, current, &self.jewels(), |s| bag.item(0, s))
    }
}

impl GameUi {
    /// 9688CF → A2A9E0。只接受背包装扮的实际孔位，无孔时保留 968948 的普通右键路径。
    pub(super) fn open_emblem(&mut self, assets: &Assets, cell: Cell) -> Result<bool> {
        let Some(item) = self
            .data
            .inventory
            .item(1, cell.slot)
            .filter(|i| i.id == cell.id)
        else {
            return Ok(false);
        };
        let catalog = assets.equipped_catalog()?;
        let Some(avatar) = catalog.get(cell.id)?.avatar.as_ref() else {
            return Ok(false);
        };
        catalog
            .1
            .validate(avatar, item.durability, &item.avatar_sockets)?;
        let count = avatar_sockets(&item.avatar_sockets)?
            .filter(|s| s.mask != 0)
            .count();
        if CNRDUseEmblemWindow::offsets(count).is_empty() {
            return Ok(false);
        }
        OpenPopupWindow(&mut self.manager, 157, [55, 200])?;
        self.inventory.inlay = Some(CNRDUseEmblemWindow {
            target: item.clone(),
            pending: [None; 5],
            selected: None,
        });
        self.inventory.avatar_page = 1;
        Ok(true)
    }

    /// A2AFF0 / 9B4350。关闭、取消和过期均丢弃预留，正式背包从未预扣。
    pub(crate) fn close_emblem(&mut self) -> Result<()> {
        if self.inventory.inlay.take().is_some() {
            self.manager.close_popup_type(157)?;
            self.manager.close_popup_type(158)?;
            self.manager.proc();
        }
        Ok(())
    }

    /// A2A0EE 重查目标。到期、换位或堆数不足后不再允许通过旧确认窗发送。
    pub(crate) fn refresh_emblem(&mut self, assets: &Assets) -> Result<()> {
        if let Some(w) = &self.inventory.inlay
            && (self.data.inventory.item(1, w.target.slot) != Some(&w.target)
                || (w.pending.iter().any(Option::is_some)
                    && w.plan(assets.equipped_catalog()?, &self.data.inventory)
                        .is_none()))
        {
            self.close_emblem()?;
        }
        Ok(())
    }

    /// 157 可与背包交互；158 接管输入，取消时不会向服务器发包。
    pub(super) fn emblem_events(
        &mut self,
        assets: &Assets,
        scene: &mut Scene,
        events: &[UiEvent],
        modal: &mut Option<Modal>,
    ) -> Result<Option<Command>> {
        let confirm = self.manager.find(WindowKind::Popup(158));
        let Some(handle) = confirm.or_else(|| self.manager.find(WindowKind::Popup(157))) else {
            self.close_emblem()?;
            return Ok(None);
        };
        let inventory = self.manager.find(WindowKind::Resident(1));
        let catalog = assets.equipped_catalog()?;
        let bag = &self.data.inventory;
        let w = self
            .inventory
            .inlay
            .as_mut()
            .context("missing emblem state")?;
        for event in events {
            if confirm.is_none()
                && inventory.is_some_and(|h| event.window_generation == Some(h.generation))
                && let EventKind::ItemDropped {
                    source,
                    destination,
                } = event.kind
                && source.space == 0
                && destination.space == TEMP_SPACE
                && self.inventory.avatar_page == 1
            {
                if let Some(notice) = w.deposit(assets, bag, scene, source, destination)? {
                    *modal = Some(notice);
                    return Ok(None);
                }
                continue;
            }
            if event.window_generation != Some(handle.generation) {
                continue;
            }
            if confirm.is_none()
                && let EventKind::EmblemRemoved(index) = event.kind
            {
                if let Some(pending) = w.pending.get_mut(usize::from(index)) {
                    *pending = None;
                }
                continue;
            }
            if !matches!(event.kind, EventKind::Clicked) {
                continue;
            }
            if scene.touch_controls && confirm.is_none() {
                let remove = event.name.strip_prefix("jewel:undo:");
                if let Some(raw) = remove.or_else(|| event.name.strip_prefix("jewel:select:"))
                    && let Ok(index) = raw.parse::<u8>()
                    && avatar_sockets(&w.target.avatar_sockets)?.any(|s| s.index == index && s.mask != 0)
                {
                    w.selected = Some(index);
                    if remove.is_some() {
                        w.pending[index as usize] = None;
                    }
                    continue;
                }
            }
            match (confirm.is_some(), event.name.as_str()) {
                (true, "jewel:confirm:cancel" | "jewel:confirm:close") if scene.touch_controls => {
                    // 触屏返回上一步仍保留暂放。只在 157 退出时解除预留。
                    self.manager.close(handle)?;
                    self.manager.proc();
                    OpenPopupWindow(&mut self.manager, 157, [55, 200])?;
                    return Ok(None);
                }
                (false, "jewel:cancel" | "game-window:jewel:close")
                | (true, "jewel:confirm:cancel" | "jewel:confirm:close") => {
                    self.close_emblem()?;
                    return Ok(None);
                }
                (false, "jewel:accept") | (true, "jewel:confirm:accept") => {
                    let Some(plan) = w.plan(catalog, bag) else {
                        continue;
                    };
                    if plan.overwrite && confirm.is_none() {
                        // 9B42D9 的鼠标偏移，按 18×8 个单元钳在画面内。
                        let [x, y] = scene
                            .pointer
                            .context("emblem confirmation without cursor")?;
                        self.manager.close(handle)?;
                        self.manager.proc();
                        OpenPopupWindow(
                            &mut self.manager,
                            158,
                            [
                                (x - 74).clamp(0, 640 - 18 * 12),
                                (y - 89).clamp(0, 480 - 8 * 13),
                            ])?;
                        return Ok(None);
                    }
                    let command = Command::Inlay {
                        avatar: Cell {
                            slot: w.target.slot,
                            id: w.target.id,
                        },
                        jewels: w.jewels(),
                    };
                    self.close_emblem()?;
                    return Ok(Some(command));
                }
                _ => {}
            }
        }
        Ok(None)
    }

    /// 991360 / 990FC0 共用零号弹窗的十二乘十三单元和短按钮排列。
    pub(super) fn emblem_window(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        window: &IRDWindow,
    ) -> Result<()> {
        let w = self
            .inventory
            .inlay
            .as_ref()
            .context("missing emblem window")?;
        let confirm = window.kind == WindowKind::Popup(158);
        if scene.items.touch_bag.is_some() {
            return w.touch_window(scene, assets, font, window, confirm, self.manager.focused(window.handle));
        }
        let (rows, name, close, title, accept) = if confirm {
            scene.begin_modal();
            (8, "jewel:confirm", "jewel:confirm:close", 0x5258, 0x5398)
        } else {
            (13, "jewel", "game-window:jewel:close", 0xa457, 0xa456)
        };
        let first = ControlId(scene.document().controls.len());
        let title = assets.strings.getStr(title)?.to_owned();
        let [x, y, width, height] = dialog::popup_frame(
            scene,
            assets,
            font,
            &title,
            [18, rows],
            window.position,
            close,
            &format!("{name}:window"),
            self.manager.focused(window.handle),
        )?;
        if confirm {
            let message = assets.strings.getStr(0xa458)?.to_owned();
            for (i, line) in layout::lines(font, &message, 192)?.iter().enumerate() {
                layout::text(
                    scene,
                    assets,
                    font,
                    &format!("jewel:confirm:line:{i}"),
                    line,
                    [x + 18, y + 25 + i as i32 * 13, 192, 13],
                    [255; 4],
                )?;
            }
        } else {
            w.draw(scene, assets, font, first, [x, y])?;
        }
        let left = x + (width - 2 * 57 + 1) / 2;
        let button = layout::numbered_button(
            scene,
            assets,
            font,
            &format!("{name}:accept"),
            accept,
            [left, y + height - 23],
            12,
        )?;
        SetEnableControl(scene, button, !(!w.pending.iter().any(Option::is_some)))?;
        layout::numbered_button(
            scene,
            assets,
            font,
            &format!("{name}:cancel"),
            0x5399,
            [left + 57, y + height - 23],
            12,
        )?;
        scene.register_window(
            first,
            window.handle.generation,
            [x, y, width, height],
            [x - 12, y - 25, width + 24, 36],
            self.manager.focused(window.handle),
        )
    }
}

impl CNRDUseEmblemWindow {
    /// A2A080 先绘制底图和各孔，再由物品说明层处理图标高亮、暂放光效和鼠标位置。
    fn draw(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        first: ControlId,
        [x, y]: [i32; 2],
    ) -> Result<()> {
        layout::image(scene, assets, "jewel:background", IMAGE, 0, [x, y + 6])?;
        let holes: Vec<_> = avatar_sockets(&self.target.avatar_sockets)?
            .filter(|s| s.mask != 0)
            .collect();
        for (hole, &dx) in holes.iter().zip(Self::offsets(holes.len())) {
            let pending = self.pending[usize::from(hole.index)];
            let id = pending.map_or(hole.jewel, |cell| cell.id);
            let frame = [3, 1, 5, 7, 9][hole.mask.trailing_zeros() as usize];
            let name = format!("jewel:socket:{}", hole.index);
            layout::image(scene, assets, &name, IMAGE, frame, [x + dx, y + 46])?;
            let pos = [x + dx + 23, y + 78];
            let item = (id != 0).then(|| Item {
                id,
                slot: hole.index.into(),
                ..Default::default()
            });
            if id != 0 {
                item_inventory::item_icon(scene, assets, &format!("{name}:icon"), id, pos)?;
            }
            scene.emblem_slot(
                first,
                pos,
                SocketDisplay {
                    index: hole.index,
                    mask: hole.mask,
                    frame,
                    pending: pending.is_some(),
                },
                item.as_ref(),
            );
        }
        let pos = [x + 2, y + 9];
        item_inventory::item_icon(scene, assets, "jewel:target", self.target.id, pos)?;
        scene.item_slot(first, pos, 23, 1, self.target.slot, Some(&self.target));
        let catalog = assets.equipped_catalog()?;
        scene.item_route(first, TEMP_SPACE, None, catalog);
        let info = catalog.item_info(&assets.pvf, self.target.id)?;
        let label = assets.script_text(
            info.field("[name]")
                .and_then(|f| f.text.as_ref())
                .context("missing avatar name")?,
        )?;
        let color = item_info::rarity(info.number("[rarity]").unwrap_or_default(), true);
        layout::text(
            scene,
            assets,
            font,
            "jewel:name",
            &label,
            [x + 34, y + 17, 176, 13],
            color.to_le_bytes(),
        )?;
        Ok(())
    }
}
