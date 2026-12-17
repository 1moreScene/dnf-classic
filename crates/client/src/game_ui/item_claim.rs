//! 项目城镇自助领取窗。目录来自当前客户端的 EQU/STK，正式库存只接收频道通知。
use super::{GameUi, IRDWindow, WindowKind, item_inventory, window};
use crate::{
    assets::Assets,
    controls::package_item_list as list,
    edit::EditSkin,
    font::Font,
    layout,
    scene::{EventKind, Item, Scene, UiEvent},
    tabs::Tab,
    town::VIEW_WIDTH,
    window::metrics,
};
use anyhow::{Context, Result};
use dnf_game::inventory::{ClaimCategory, destination};
use dnf_pvf::ui::{
    Control, Parameters,
    parameters::{EditBox, ListBox},
};
use std::{
    sync::{Arc, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};

const TITLE: &str = "物品自助领取";
const TABS: [(ClaimCategory, &str); 5] = [
    (ClaimCategory::Equipment, "装备"),
    (ClaimCategory::Consumable, "消耗品"),
    (ClaimCategory::Material, "材料"),
    (ClaimCategory::ExpertMaterial, "副职材料"),
    (ClaimCategory::Avatar, "装扮"),
];
const CELLS: [i32; 2] = [30, 28];
const WIDTH: i32 = CELLS[0] * 12;
// 窗体内从搜索框下方起，按礼盒列表的实际步长安排整行。
const LIST_TOP: i32 = 66;
const ROWS: usize = list::rows_in(CELLS[1] * 13 - LIST_TOP);

#[derive(Debug)]
struct Entry {
    id: u32,
    name: String,
    search: String,
    deadline: Option<i32>,
    color: OnceLock<[u8; 4]>,
}

impl Entry {
    /// 只为首次进入可见区的物品读取说明字段，换页和输入搜索词时沿用已解析的品级色。
    fn color(&self, assets: &Assets) -> Result<[u8; 4]> {
        if let Some(&color) = self.color.get() {
            return Ok(color);
        }
        let catalog = assets.equipped_catalog()?;
        let fields = catalog.item_info(&assets.pvf, self.id)?;
        let slot = catalog.0.get(&self.id).map(|equ| equ.slot);
        let rgba = super::item_info::name_color(&fields, slot).to_le_bytes();
        Ok(*self.color.get_or_init(|| rgba))
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct ItemClaim {
    page: usize,
    scroll: [usize; TABS.len()],
    directory: Option<Arc<[Vec<Entry>; TABS.len()]>>,
    query: String,
    matches: Vec<usize>,
    request: Option<u32>,
}

impl ItemClaim {
    /// 首次打开时用已经注册的 EQU/STK 建立名称和编号索引，不为搜索重复解包。
    fn load(&mut self, assets: &Assets) -> Result<()> {
        if self.directory.is_some() {
            return Ok(());
        }
        let catalog = assets.equipped_catalog()?;
        let mut pages = [const { Vec::new() }; TABS.len()];
        for &id in catalog.0.keys().chain(catalog.1.stackables.keys()) {
            let Some(category) = destination(catalog, &assets.pvf, id)
                .ok()
                .and_then(|dest| dest.claim_category(id))
            else {
                continue;
            };
            let Some(index) = TABS.iter().position(|t| t.0 == category) else {
                continue;
            };
            let (name, deadline) = if let Some(equ) = catalog.0.get(&id) {
                (
                    equ.name.as_ref(),
                    equ.avatar
                        .as_ref()
                        .and_then(|a| a.integers.get("[expiration date]").copied()),
                )
            } else {
                let stk = &catalog.1.stackables[&id];
                (
                    stk.name.as_ref(),
                    stk.material.as_ref().and(stk.expiration_date),
                )
            };
            let name = name
                .map(|n| assets.optional_script_text(n))
                .transpose()?
                .flatten()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| id.to_string());
            let search = format!("{id} {}", name.to_lowercase());
            pages[index].push(Entry {
                id,
                name,
                search,
                deadline,
                color: OnceLock::new(),
            });
        }
        self.directory = Some(Arc::new(pages));
        self.filter();
        Ok(())
    }

    /// 按已提交的输入匹配整个分栏，完整编号优先，其余保持 PVF 注册次序。
    fn filter(&mut self) {
        let Some(directory) = &self.directory else {
            return;
        };
        let query = self.query.trim().to_lowercase();
        let exact = query.parse::<u32>().ok();
        self.matches.clear();
        for (i, entry) in directory[self.page].iter().enumerate() {
            if exact == Some(entry.id) {
                self.matches.insert(0, i);
            } else if query.is_empty() || entry.search.contains(&query) {
                self.matches.push(i);
            }
        }
    }

    /// 搜索输入使用公共编辑框的选区、滚动和输入法预编辑，重建场景后仍由同一窗口续接。
    fn search_box(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        [left, y]: [i32; 2],
    ) -> Result<()> {
        let label = assets.strings.getStr(60065)?.to_owned();
        layout::text(
            scene,
            assets,
            font,
            "claim:label",
            &label,
            [left + 4, y, 32, font.height],
            [249, 233, 190, 255],
        )?;
        let width = WIDTH - 54;
        let edit = scene.add_control(
            Control::new(
                "claim:search",
                [left + 40, y],
                Parameters::EditBox(EditBox {
                    background: None,
                    size: [width, 16],
                    max_units: width as u32,
                    text_width_limit: width as u32,
                    string_id: 0,
                }),
            )?,
            assets,
        )?;
        scene.set_edit_skin(
            edit,
            Some(EditSkin {
                path: layout::COMMON.into(),
                frames: [63, 64, 65],
            }),
            assets,
        )?;
        scene.set_edit_scrollable(edit)?;
        scene.set_text(edit, &self.query, font)
    }

    /// 用共用窗口框、TabGroup 和列表组合图标与右侧操作列，滚动条覆盖完整目录。
    pub(super) fn build(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        win: &IRDWindow,
        focused: bool,
    ) -> Result<()> {
        let [x, y] = win.position;
        let frame = window::frame(
            scene,
            assets,
            font,
            win,
            window::FrameStyle {
                name: "game-window:claim",
                cells: CELLS,
                accessory: 0,
                title: TITLE,
            },
            focused,
        )?;
        let tab_width = assets.sprite(layout::COMMON, 86)?.canvas[0];
        let left = x + (WIDTH - TABS.len() as i32 * tab_width) / 2;
        let mut tabs = Vec::new();
        for (page, &(_, label)) in TABS.iter().enumerate() {
            let button = layout::button(
                scene,
                assets,
                font,
                &format!("claim:tab:{page}"),
                label,
                [left + page as i32 * tab_width, y + 15],
                86,
            )?;
            tabs.push(Tab {
                button,
                controls: Vec::new(),
            });
        }
        let group = scene.add_tab_group(tabs)?;
        scene.select_tab(group, self.page)?;

        self.search_box(scene, assets, font, [left, y + 44])?;
        let directory = self.directory.as_ref().context("物品目录未载入")?;
        let maximum = self.matches.len().saturating_sub(ROWS);
        let start = self.scroll[self.page].min(maximum);
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() as i64;
        let mut items = Vec::with_capacity(ROWS);
        let mut colors = Vec::with_capacity(ROWS);
        for &i in self.matches.iter().skip(start).take(ROWS) {
            let entry = &directory[self.page][i];
            colors.push(entry.color(assets)?);
            items.push(Item {
                text: entry.name.clone(),
                value: i64::from(entry.id),
                enabled: entry.deadline.is_none_or(|t| t <= 0 || i64::from(t) > now),
            });
        }
        let [bw, bh] = assets.sprite(layout::COMMON, 12)?.canvas;
        let top = y + LIST_TOP;
        let width = WIDTH - 2 * (left - x) - 12;
        let list = scene.add_control(
            Control::new(
                "claim:list",
                [left, top],
                Parameters::BasicListBox(ListBox {
                    width,
                    rows: ROWS as i32,
                    alignment: 0,
                    scroll_bar: false,
                    selection: -1,
                }),
            )?,
            assets,
        )?;
        scene.set_items(list, items)?;
        scene.states[list.index()].list_layout = Some(Box::new(list::PackageItemList {
            right: bw + 2 * list::ICON,
            colors,
        }));
        for row in 0..scene.state(list)?.items.len() {
            let id = scene.state(list)?.items[row].value as u32;
            let line = top + list::offset(row);
            item_inventory::item_icon(
                scene,
                assets,
                &format!("claim:icon:{id}"),
                id,
                [left + list::ICON, line + list::ICON],
            )?;
            let button = layout::button(
                scene,
                assets,
                font,
                &format!("claim:take:{id}"),
                "领取",
                [
                    left + width - bw - list::ICON,
                    line + (list::HEIGHT - bh) / 2,
                ],
                12,
            )?;
            scene.set_disabled(button, !scene.state(list)?.items[row].enabled)?;
        }
        layout::vertical_scroll(
            scene,
            assets,
            "claim:scroll",
            [left, top, width + 12, list::height(ROWS)],
            maximum.try_into()?,
            start,
        )?;
        frame.finish(scene, win.handle.generation, focused)
    }
}

impl GameUi {
    /// 性能信息下方的普通按钮使用共用字体、四态和命中规则，按实际底图宽度右对齐。
    pub(crate) fn build_claim_button(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
    ) -> Result<()> {
        if self.npc_dialog.is_some() || self.options.hidden || self.options.modal() {
            return Ok(());
        }
        let label = "物品领取";
        let first = crate::controls::basic_button_frame(label);
        let width = assets.sprite(layout::COMMON, first)?.canvas[0];
        let x = VIEW_WIDTH - i32::from(metrics::MARGIN) - width;
        let y = metrics::bottom(scene.hud_title_height, font);
        let id = scene.add_control(
            Control::new(
                "claim:open",
                [x, y],
                Parameters::BasicButton { string_id: 0 },
            )?,
            assets,
        )?;
        scene.set_text(id, label, font)
    }

    /// 离开城镇或关闭窗口时撤销尚未发送的操作。
    pub(crate) fn close_claim(&mut self) -> Result<()> {
        self.item_claim.request = None;
        if let Some(handle) = self.manager.find(WindowKind::ItemClaim) {
            self.manager.close(handle)?;
            self.manager.proc();
        }
        Ok(())
    }

    /// 一次点击只交付一个真实物品编号，交由角色线程发送。
    pub(crate) fn take_claim(&mut self) -> Option<u32> {
        self.item_claim.request.take()
    }

    /// 受理通过窗口代际检查的操作，保留五个分栏各自的滚动位置。
    pub(super) fn claim_event(
        &mut self,
        event: &UiEvent,
        scene: &Scene,
        assets: &Assets,
    ) -> Result<bool> {
        if let EventKind::TextChanged(text) = &event.kind
            && event.name == "claim:search"
        {
            if *text == self.item_claim.query {
                return Ok(false);
            }
            self.item_claim.query.clone_from(text);
            self.item_claim.scroll.fill(0);
            self.item_claim.filter();
            return Ok(true);
        }
        if let EventKind::ValueChanged(value) = event.kind
            && event.name == "claim:scroll"
        {
            self.item_claim.scroll[self.item_claim.page] = value.try_into()?;
            return Ok(true);
        }
        if !matches!(event.kind, EventKind::Clicked) {
            return Ok(false);
        }
        if event.name == "claim:open" {
            if self.manager.find(WindowKind::ItemClaim).is_some() {
                self.close_claim()?;
            } else {
                self.item_claim.load(assets)?;
                self.manager
                    .open(WindowKind::ItemClaim, [(VIEW_WIDTH - WIDTH) / 2, 38])?;
            }
        } else if event.name == "game-window:claim:close" {
            self.close_claim()?;
        } else if let Some(page) = event.name.strip_prefix("claim:tab:") {
            self.item_claim.page = page.parse()?;
            self.item_claim.filter();
        } else if let Some(value) = event.name.strip_prefix("claim:take:") {
            let id = value.parse::<u32>()?;
            let rows = &scene.state(scene.find("claim:list")?)?.items;
            if rows
                .iter()
                .any(|row| row.enabled && row.value == i64::from(id))
            {
                self.item_claim.request.get_or_insert(id);
            }
        } else {
            return Ok(false);
        }
        Ok(true)
    }
}
