//! 项目城镇自助领取窗。目录来自当前客户端的 EQU/STK，正式库存只接收频道通知。
use dnf_game::jobs::constants::job;
use crate::global::window::SetEnableControl;
use super::{GameUi, IRDWindow, WindowKind, item_info, item_inventory, window};
use super::stack_number::{CNRDStackNumberSet, StackAction};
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
use dnf_game::inventory::{ClaimCategory, destination, template};
use dnf_protocol::inventory::ClaimItem;
use dnf_pvf::equipment::{Equipment, JOBS};
use dnf_pvf::ui::{
    Control, Parameters,
    parameters::{ComboBox, EditBox, ListBox},
};
use std::{
    collections::BTreeSet,
    sync::{Arc, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};

const TITLE: &str = "物品自助领取";
const TABS: [(ClaimCategory, i32); 7] = [
    (ClaimCategory::Equipment, 0x5406),
    (ClaimCategory::Consumable, 0x5407),
    (ClaimCategory::Material, 0x5408),
    (ClaimCategory::ExpertMaterial, 0x5409),
    (ClaimCategory::Avatar, 0xa445),
    (ClaimCategory::Emblem, 0xa446),
    (ClaimCategory::Creature, 0x525f),
];
const CELLS: [i32; 2] = [30, 28];
const WIDTH: i32 = CELLS[0] * 12;
// 窗体内从搜索框下方起，按礼盒列表的实际步长安排整行。
const LIST_TOP: i32 = 66;
const ROWS: usize = list::rows_in(CELLS[1] * 13 - LIST_TOP);

// 中文编号表的「全部」既是各级的首项，也表示该级不限制。
const ALL: i32 = 60064;
const WEAPON: i32 = 6281;
const ARMOR: i32 = 6282;
const ACCESSORY: i32 = 6283;
const FILTERS: [&str; 3] = ["claim:category", "claim:kind", "claim:subtype"];

/// 用装备说明同一套部位、职业和子类词条建立索引。分类只决定展示，不改变发放类型。
fn equipment_types(equ: &Equipment) -> [i32; 3] {
    let sub = equ
        .parameters
        .as_ref()
        .and_then(|p| p.sub_type)
        .unwrap_or_default();
    match equ.slot {
        9 => {
            let job = JOBS
                .iter()
                .position(|&j| equ.jobs.first().is_some_and(|s| s == j));
            if let Some(job) = job {
                // 两种神枪手的武器表相同，归入同一职业。
                let family = if job == job::AT_GUNNER as usize { job::GUNNER as usize } else { job };
                [WEAPON, 5165 + family as i32, item_info::weapon_type(job, sub)]
            } else {
                [WEAPON, ALL, ALL]
            }
        }
        11..=15 => [ARMOR, item_info::armor_type(sub), item_info::part(equ.slot)],
        16..=18 => [ACCESSORY, item_info::part(equ.slot), ALL],
        _ => [item_info::part(equ.slot), ALL, ALL],
    }
}

#[derive(Debug)]
struct Preview {
    color: [u8; 4],
    space: u8,
    item: dnf_protocol::inventory::Item,
}

#[derive(Debug)]
struct Entry {
    id: u32,
    category: ClaimCategory,
    name: String,
    search: String,
    deadline: Option<i32>,
    types: [i32; 3],
    preview: OnceLock<Box<Preview>>,
}

impl Entry {
    /// 可见行按发放所用的模板生成只读预览，滚动返回时复用初始耐久、封装和品级色。
    fn preview(&self, assets: &Assets) -> Result<&Preview> {
        if let Some(preview) = self.preview.get() {
            return Ok(preview);
        }
        let catalog = assets.equipped_catalog()?;
        let fields = catalog.item_info(&assets.pvf, self.id)?;
        let slot = catalog.0.get(&self.id).map(|equ| equ.slot);
        let color = item_info::name_color(&fields, slot).to_le_bytes();
        let (space, item) = template(catalog, &assets.pvf, self.id, 0, 0)?;
        Ok(self
            .preview
            .get_or_init(|| Box::new(Preview { color, space, item })))
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct ItemClaim {
    page: usize,
    scroll: [usize; TABS.len()],
    directory: Option<Arc<[Vec<Entry>; TABS.len()]>>,
    query: String,
    selected: [Option<i32>; 3],
    choices: [Vec<i32>; 3],
    matches: Vec<usize>,
    pub(super) request: Option<ClaimItem>,
}

impl ItemClaim {
    /// 首次打开时用已经注册的 EQU/STK 建立名称和编号索引，不为搜索重复解包。
    fn load(&mut self, assets: &Assets) -> Result<()> {
        if self.directory.is_some() {
            return Ok(());
        }
        let catalog = assets.equipped_catalog()?;
        let tickets = dnf_pvf::town::dungeon::DungeonScript::entry_consumables(&assets.pvf)?;
        let mut pages = [const { Vec::new() }; TABS.len()];
        for &id in catalog.0.keys().chain(catalog.1.stackables.keys()) {
            let Some(category) = destination(catalog, &assets.pvf, id)
                .ok()
                .and_then(|dest| dest.claim_category(id, &tickets))
            else {
                continue;
            };
            // 本体、蛋、装备与消耗品在一个宠物目录下检索，数量输入仍按单件的实际类别决定。
            let tab = match category {
                ClaimCategory::CreatureConsumable => ClaimCategory::Creature,
                other => other,
            };
            let Some(index) = TABS.iter().position(|t| t.0 == tab) else {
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
                    (stk.material.is_some() || stk.booster.is_some() || category == ClaimCategory::CreatureConsumable)
                        .then_some(stk.expiration_date).flatten(),
                )
            };
            // 部分礼包 STK 直写英文，原版 stackable.txt 另有同编号中文名，保留两种检索。
            let localized = if category == ClaimCategory::CreatureConsumable {
                item_info::creature_text(assets, id, "name")?
            } else if matches!(name, Some(dnf_pvf::character::TextValue::Literal { .. }))
                && catalog.1.stackables.get(&id).is_some_and(|s| s.booster.is_some())
            {
                assets.optional_script_text(&dnf_pvf::character::TextValue::Reference {
                    table: 13, key: format!("name_{id}"),
                })?.filter(|s| !s.is_empty())
            } else {
                None
            };
            let name = name
                .map(|n| assets.optional_script_text(n))
                .transpose()?
                .flatten()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| id.to_string());
            let mut search = format!("{id} {}", name.to_lowercase());
            let name = if let Some(localized) = localized {
                search.push(' ');
                search.push_str(&localized.to_lowercase());
                localized
            } else {
                name
            };
            pages[index].push(Entry {
                id,
                category,
                name,
                search,
                deadline,
                types: if category == ClaimCategory::Equipment {
                    equipment_types(&catalog.0[&id])
                } else {
                    [ALL; 3]
                },
                preview: OnceLock::new(),
            });
        }
        self.directory = Some(Arc::new(pages));
        self.update_choices();
        self.filter();
        Ok(())
    }

    /// 下拉选项只随上级分类变化，输入搜索词或切到其他页不会丢失分类。
    fn update_choices(&mut self) {
        let Some(directory) = &self.directory else {
            return;
        };
        let mut options = [const { BTreeSet::new() }; 3];
        for entry in &directory[0] {
            for (level, &value) in entry.types.iter().enumerate() {
                if value != ALL {
                    options[level].insert(value);
                }
                if self.selected[level].is_some_and(|v| v != value) {
                    break;
                }
            }
        }
        // 按武器、防具、首饰、称号排序。选定职业后再展开该职业的武器表。
        self.choices[0] = [WEAPON, ARMOR, ACCESSORY, item_info::part(10)]
            .into_iter()
            .filter(|v| options[0].contains(v))
            .collect();
        self.choices[1].clear();
        self.choices[2].clear();
        if let Some(category) = self.selected[0] {
            self.choices[1].extend(&options[1]);
            if category != WEAPON || self.selected[1].is_some() {
                self.choices[2].extend(&options[2]);
            }
        }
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
            if TABS[self.page].0 == ClaimCategory::Equipment
                && self
                    .selected
                    .iter()
                    .zip(entry.types)
                    .any(|(selected, value)| selected.is_some_and(|v| v != value))
            {
                continue;
            }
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
        let mut offset = 0;
        if TABS[self.page].0 == ClaimCategory::Equipment {
            for (level, name) in FILTERS.iter().enumerate() {
                let width = [58, 68, 80][level];
                let options = &self.choices[level];
                let selected = self.selected[level].unwrap_or(ALL);
                let items = std::iter::once(ALL)
                    .chain(options.iter().copied())
                    .map(|id| {
                        Ok(Item {
                            text: assets.strings.getStr(id)?.trim().to_owned(),
                            value: i64::from(id),
                            enabled: true,
                        })
                    })
                    .collect::<Result<Vec<_>>>()?;
                let selection = items
                    .iter()
                    .position(|i| i.value == i64::from(selected))
                    .context("装备分类不在选项中")?;
                let combo = scene.add_control(
                    Control::new(
                        *name,
                        // ComboBox 从控件原点绘制，编辑框的边缘在文字基线上方。
                        [left + offset, y - 5],
                        Parameters::BasicComboBox(ComboBox {
                            list: ListBox {
                                width,
                                rows: items.len().try_into()?,
                                alignment: 0,
                                scroll_bar: false,
                                selection: selection.try_into()?,
                            },
                            editable: false,
                            max_units: width,
                        }),
                    )?,
                    assets,
                )?;
                scene.set_items(combo, items)?;
                // 没有下级分类时沿用道场的灰色箭头和文字，避免禁用时显示按下帧。
                scene.states[combo.index()].grey_disabled_combo = true;
                SetEnableControl(scene, combo, !options.is_empty())?;
                offset += width + 3;
            }
        }
        let left = left + offset;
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
        let width = WIDTH - 54 - offset;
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
        // 四字页签沿用宽框，其他页签使用宠物栏的窄框，列表和搜索框沿用原边距。
        let wide = assets.sprite(layout::COMMON, 29)?.canvas[0];
        let narrow = assets.sprite(layout::COMMON, 110)?.canvas[0];
        let mut tab_left = x + (WIDTH - wide - (TABS.len() as i32 - 1) * narrow) / 2;
        let mut tabs = Vec::new();
        for (page, &(category, label)) in TABS.iter().enumerate() {
            let (tab_frame, width) = if category == ClaimCategory::ExpertMaterial {
                (29, wide)
            } else {
                (110, narrow)
            };
            let button = layout::numbered_button(
                scene,
                assets,
                font,
                &format!("claim:tab:{page}"),
                label,
                [tab_left, y + 15],
                tab_frame,
            )?;
            tab_left += width;
            tabs.push(Tab {
                button,
                controls: Vec::new(),
            });
        }
        let group = scene.add_tab_group(tabs)?;
        scene.select_tab(group, self.page)?;

        let left = x + list::ICON;
        self.search_box(scene, assets, font, [left, y + 44])?;
        let directory = self.directory.as_ref().context("物品目录未载入")?;
        let maximum = self.matches.len().saturating_sub(ROWS);
        let start = self.scroll[self.page].min(maximum);
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() as i64;
        let mut items = Vec::with_capacity(ROWS);
        let mut colors = Vec::with_capacity(ROWS);
        let visible = &self.matches[start..self.matches.len().min(start + ROWS)];
        for &i in visible {
            let entry = &directory[self.page][i];
            colors.push(entry.preview(assets)?.color);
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
        for (row, &i) in visible.iter().enumerate() {
            let entry = &directory[self.page][i];
            let id = entry.id;
            let line = top + list::offset(row);
            let position = [left + list::ICON, line + list::ICON];
            item_inventory::item_icon(scene, assets, &format!("claim:icon:{id}"), id, position)?;
            // 586260 只向说明窗提供物品，不为列表注册任何背包操作。
            let preview = entry.preview(assets)?;
            scene.item_slot(
                list,
                position,
                item_info::PACKAGE_ITEM,
                preview.space,
                row.try_into()?,
                Some(&preview.item),
            );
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
            SetEnableControl(scene, button, !(!scene.state(list)?.items[row].enabled))?;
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
        scene.align_hud_right_from(id.index());
        scene.set_text(id, label, font)
    }

    /// 离开城镇或关闭窗口时撤销尚未发送的操作。
    pub(crate) fn close_claim(&mut self) -> Result<()> {
        self.cancel_avatar_ability()?;
        if matches!(
            self.inventory.stack_number.as_ref().map(|w| &w.action),
            Some(StackAction::Claim(_))
        ) {
            self.cancel_stack_number();
        }
        self.item_claim.request = None;
        if let Some(handle) = self.manager.find(WindowKind::ItemClaim) {
            self.manager.close(handle)?;
            self.manager.proc();
        }
        Ok(())
    }

    /// 数量框绑定点击时的物品，关闭领取窗口后不再提交。
    pub(super) fn confirm_claim_amount(&mut self, id: u32, amount: u32) {
        if self.manager.find(WindowKind::ItemClaim).is_some() {
            self.item_claim.request.get_or_insert(ClaimItem {
                id,
                selection: None,
                amount,
            });
        }
    }

    /// 每次确认只交付一次领取请求，交由角色线程发送。
    pub(crate) fn take_claim(&mut self) -> Option<ClaimItem> {
        self.item_claim.request.take()
    }

    /// 受理通过窗口代际检查的操作，保留各分栏的滚动位置。
    pub(super) fn claim_event(
        &mut self,
        event: &UiEvent,
        scene: &Scene,
        assets: &Assets,
    ) -> Result<bool> {
        if let EventKind::Selection(index) = event.kind
            && let Some(level) = FILTERS.iter().position(|&name| name == event.name)
            && let Some(item) = scene
                .state(scene.find(&event.name)?)?
                .items
                .get(index as usize)
        {
            let value = i32::try_from(item.value)?;
            let next = (value != ALL).then_some(value);
            let claim = &mut self.item_claim;
            if claim.selected[level] == next {
                return Ok(false);
            }
            claim.selected[level] = next;
            claim.selected[level + 1..].fill(None);
            claim.scroll[claim.page] = 0;
            claim.update_choices();
            claim.filter();
            return Ok(true);
        }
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
            if let Some(row) = rows
                .iter()
                .find(|row| row.enabled && row.value == i64::from(id))
            {
                if let Some(avatar) = assets
                    .equipped_catalog()?
                    .0
                    .get(&id)
                    .and_then(|e| e.avatar.as_ref())
                {
                    self.open_avatar_ability(assets, id, &row.text, avatar)?;
                } else {
                    let dest = destination(assets.equipped_catalog()?, &assets.pvf, id)?;
                    let items = self.data.inventory.spaces.get(&dest.space)
                        .into_iter().flat_map(|bag| bag.values());
                    let maximum = dest.remaining_capacity(id, items);
                    if maximum == 0 {
                        self.inventory_notice(assets, 6222)?;
                    } else if self.item_claim.directory.as_ref().is_some_and(|pages|
                        pages[self.item_claim.page].iter().any(|e| e.id == id && e.category.allows_quantity()))
                    {
                        self.inventory.stack_number = Some(CNRDStackNumberSet {
                            action: StackAction::Claim(id),
                            pointer: scene.pointer.unwrap_or_default(),
                            maximum,
                            text: 1.to_string(),
                        });
                    } else {
                        self.confirm_claim_amount(id, 1);
                    }
                }
            }
        } else {
            return Ok(false);
        }
        Ok(true)
    }
}
