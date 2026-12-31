//! 4839E0 的格子命中与 42、119 号无焦点说明窗。格子不依赖图标控件存在。
use crate::global::draw::releaseClip;
mod content;
pub(super) use content::{armor_type, gem_text, part, weapon_type};
pub(crate) use content::{instance_name, name_color, rarity, skill_name};
mod drag;
mod icon;
use super::{GameUi, PlayerStatus, info::InfoPage, quickslot::SIZE};
use crate::{
    assets::Assets,
    canvas::Canvas,
    font::Font,
    scene::{ControlId, Scene},
};
use anyhow::{Context, Result};
use dnf_protocol::{Character, inventory::Item, player::PlayerData};
pub use drag::ItemAddress;
pub(crate) use icon::IconDecoration;
use serde::Serialize;
use std::{cell::RefCell, rc::Rc};

pub(crate) type ItemInfoWindow = Rc<RefCell<CNRDItemInfoWindow>>;

/// A07275 传给 42 号说明窗口的个人信息上下文。
pub(super) const PERSONAL_INFO: u8 = 19;
/// 97B370 的商店商品格，按释放目标取商品。
pub(super) const SHOP_ITEM: u8 = 5;

/// A8762C 商城右侧物品栏和衣柜使用同一个物品实例上下文。
pub(super) const CASH_INVENTORY: u8 = 21;

/// A95348 试穿部位显示商品预览，不能取穿戴实例的已选属性。
pub(super) const CASH_TRIAL: u8 = 6;

/// 9FC4CD 为寄信页临时槽传给物品说明窗的上下文。
pub(super) const MAIL_ITEM: u8 = 13;

/// 986017 任务详情中的固定与可选奖励共用上下文 17。
pub(super) const QUEST_ITEM: u8 = 17;

/// 586260 的礼盒物品行向 42 号说明窗口传递的上下文。
pub(super) const PACKAGE_ITEM: u8 = 24;

#[derive(Debug, Default, PartialEq, Eq, Clone)]
struct Viewer {
    monarch: bool,
    job: u8,
    level: u8,
    creature_level: Option<u8>,
    equipped: Vec<WornItem>,
    /// 9CC109 只比较生效等级是否大于零。无角色技能资料的离屏预览保留中性颜色。
    skill_levels: Option<Vec<(i32, i32)>>,
}

impl Viewer {
    /// 两处等级着色和实际穿戴按同一部位表判断，不更改物品显示的原始等级。
    fn equip_level(&self, assets: &Assets, item: u32) -> Result<u8> {
        if !self.monarch {
            return Ok(self.level);
        }
        let catalog = assets.equipped_catalog()?;
        Ok(catalog.0.get(&item).map_or(self.level, |e| {
            catalog.1.premium.equip_level(e.slot, self.level, true)
        }))
    }

    /// 技能表按编号排序。说明比较正等级，+45C 比较非零等级。
    fn skill_level(&self, id: i32) -> Option<i32> {
        let levels = self.skill_levels.as_ref()?;
        let index = levels.binary_search_by_key(&id, |&(key, _)| key).ok()?;
        Some(levels[index].1)
    }
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
struct WornItem {
    slot: u8,
    id: u32,
    durability: u16,
}
#[derive(Debug, Default)]
pub(crate) struct ItemLayer {
    /// 展开的移动物品栏占用右侧说明栏；暂放时记录选中的实际孔号。
    pub(crate) touch_bag: Option<usize>,
    pub(crate) touch_hole: Option<ItemAddress>,
    pub(crate) touch_selected: Option<ItemAddress>,
    pub(super) window: Option<ItemInfoWindow>,
    viewer: Option<Viewer>,
    another: Option<(usize, Viewer)>,
    pause: dnf_game::character::state::PauseKind,
    slots: Vec<Slot>,
    routes: Vec<drag::Route>,
    locks: Vec<dnf_protocol::item_attr::ItemLockState>,
    pub(super) box_started: Option<u64>,
    pub(crate) lock_selection: bool,
    pub(super) reserved: Option<(ItemAddress, u32)>,
    capture: Option<drag::Capture>,
    pub(super) upgrade_drop: Option<ControlId>,
    pub(super) disjoint_selection: Vec<ItemAddress>,
}

#[derive(Debug)]
struct Slot {
    safe_tap: bool,
    hover_rect: Option<[i32; 4]>,
    equip_slot: Option<u16>,
    stackable: Option<dnf_pvf::equipment::StackableCoolTime>,
    cool_time: Option<[i32; 2]>,
    jewel_mask: u16,
    socket: Option<super::emblem::SocketDisplay>,
    owner: usize,
    offset: [i32; 2],
    hit: ItemHover,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct ItemHover {
    #[serde(skip)]
    after: usize,
    #[serde(skip)]
    another: bool,
    #[serde(skip)]
    pending: bool,
    pub(crate) position: [i32; 2],
    context: u8,
    space: u8,
    slot: u16,
    item: Option<Item>,
}

impl ItemHover {
    /// 一次触摸可能经历多次整页重建，比较实例正文而非随图标变化的绘制序号。
    pub(crate) fn same_item(&self, other: &Self) -> bool {
        (self.space, self.slot, self.context, &self.item, self.pending)
            == (other.space, other.slot, other.context, &other.item, other.pending)
    }
    /// A89574 商城物品格使用专用的第 80 帧高亮。
    pub(crate) fn draw_highlight(&self, assets: &mut Assets, canvas: &mut Canvas) -> Result<()> {
        if !matches!(self.context, CASH_INVENTORY | CASH_TRIAL) {
            return super::quickslot::draw_slot_highlight(assets, canvas, self.position);
        }
        canvas.sprite_styled(
            &assets.sprite(super::cash_shop::SHOP, 80)?,
            self.position,
            crate::canvas::SpriteStyle { effect: 2, ..Default::default() },
        );
        Ok(())
    }

    /// 个人信息、礼盒和任务奖励各自绘制边框，不叠加背包的 4839E0 高亮。
    pub(crate) fn highlight_after(&self, index: usize) -> bool {
        self.after == index && !matches!(self.context, PERSONAL_INFO | PACKAGE_ITEM | QUEST_ITEM)
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct ItemInfoReport {
    id: u32,
    detailed: bool,
    #[serde(skip)]
    equipment: bool,
    #[serde(flatten)]
    page: InfoPage,
    set: Option<InfoPage>,
    pub(crate) cursor_alpha: u8,
}

#[derive(Debug, Default)]
pub(crate) struct CNRDItemInfoWindow {
    current: Option<(ItemHover, Viewer, ItemInfoReport)>,
    pressed: bool,
    detailed: bool,
}

impl GameUi {
    /// 33 和 42 共用说明键，两个窗口都要看到释放沿。
    pub(crate) fn info_key(&self, key: &str, down: bool) -> bool {
        let Some(key) =
            super::options::index(key).and_then(|k| self.options.current.keys.action(k))
        else {
            return false;
        };
        let skill = self.skill_info.borrow_mut().key_state(key, down);
        if key != 18 {
            return skill;
        }
        let mut window = self.item_info.borrow_mut();
        let previous = std::mem::replace(&mut window.pressed, down);
        let active = window
            .current
            .as_ref()
            .is_some_and(|(_, _, report)| report.equipment);
        if active && down && !previous {
            window.detailed = !window.detailed;
        }
        active || skill
    }

    /// 模态窗口、失焦和编辑器接管时同步丢弃旧目标与按键捕获。
    pub(crate) fn clear_info_input(&self) {
        self.skill_info.borrow_mut().clear_input();
        *self.item_info.borrow_mut() = Default::default();
    }
}
impl ItemLayer {
    /// 483D06 经物品实例取总时长和剩余时间，快捷栏和背包读取同一截止点。
    pub(crate) fn bind_item_cool_times(
        &mut self,
        equipment: Option<&dnf_game::character::equipment::EquipmentCoolTimes>,
        stackables: &dnf_game::character::item_cool_time::StackableCoolTimes,
        now: i32,
    ) {
        for slot in &mut self.slots {
            slot.cool_time = match (&slot.hit.item, slot.stackable) {
                (Some(item), Some(rule)) => stackables.time(item.id, rule, now),
                _ => slot.equip_slot.and_then(|part| equipment?.time(part, now)),
            };
        }
    }

    /// 临时槽位不改写协议库存，只为拆分后的源堆分配副本。
    pub(super) fn visible_item<'a>(
        &self,
        data: &'a PlayerData,
        space: u8,
        slot: u16,
    ) -> Option<std::borrow::Cow<'a, Item>> {
        use std::borrow::Cow;
        let item = data.inventory.item(space, slot)?;
        if let Some((source, remaining)) = self.reserved
            && (source.space, source.slot, source.id) == (space, slot, item.id)
        {
            return (remaining > 0).then(|| Cow::Owned(Item {
                additional: remaining,
                ..item.clone()
            }));
        }
        Some(Cow::Borrowed(item))
    }

    /// 当前角色属性及全身装备变化都可能改变需求颜色和套装显示。
    pub(super) fn bind(
        &mut self,
        ui: &GameUi,
        character: &Character,
        status: Option<&PlayerStatus>,
    ) {
        self.locks.clone_from(&ui.data.item_locks);
        ui.disjoint_selection(&mut self.disjoint_selection);
        self.viewer = Some(Self::viewer(character, &ui.data, status));
    }

    /// 他人信息的穿戴、套装和等级独立于本机。只有本机 Viewer 会绑定本机被动技能。
    pub(super) fn bind_another(
        &mut self,
        owner: ControlId,
        character: &Character,
        data: &PlayerData,
        status: Option<&PlayerStatus>,
    ) {
        self.another = Some((owner.index(), Self::viewer(character, data, status)));
    }

    /// 按窗口所属角色建立说明窗需要的资格和装备列表。
    fn viewer(character: &Character, data: &PlayerData, status: Option<&PlayerStatus>) -> Viewer {
        Viewer {
            monarch: data.premium_seconds(dnf_pvf::equipment::MONARCH) > 0,
            job: character.job,
            skill_levels: None,
            level: status
                .map(|p| p.attributes.level as u8)
                .or_else(|| data.progress.as_ref().map(|p| p.level))
                .unwrap_or(character.level),
            creature_level: data
                .local_details()
                .map(|d| d.creature_level)
                .filter(|&n| n > 0),
            equipped: data
                .local_details()
                .into_iter()
                .flat_map(|d| {
                    d.equipment.iter().map(|i| WornItem {
                        slot: i.slot,
                        id: i.id,
                        durability: i.durability,
                    })
                })
                .collect(),
        }
    }

    /// 角色资格在没有悬停窗口时仍生效。复用技能列表，保留未放到快捷栏的被动技能。
    pub(crate) fn bind_actor(&mut self, runtime: &dnf_game::character::runtime::CharacterRuntime) {
        let Some(viewer) = &mut self.viewer else {
            return;
        };
        self.pause = runtime.movement.pause_kind;
        viewer.level = runtime.level as u8;
        let levels = viewer.skill_levels.get_or_insert_with(Vec::new);
        levels.clear();
        levels.extend(runtime.skills.skills.iter().map(|(&id, skill)| (id, skill.levels().level)));
    }
}

/// USERINFO 穿戴行不携带封装位；其余实例字段按原值传给同一个详情消费者。
pub(super) fn worn(data: &PlayerData, slot: u8) -> Option<Item> {
    let i = data
        .local_details()?
        .equipment
        .iter()
        .find(|i| i.slot == slot)?;
    Some(Item {
        slot: slot.into(),
        id: i.id,
        additional: i.additional,
        attribute: i.attribute,
        durability: i.durability,
        enchant: i.enchant,
        enhance_type: i.enhance_type,
        enhance_value: i.enhance_value,
        avatar_sockets: i.avatar_sockets.clone(),
        ..Default::default()
    })
}

impl Scene {
    /// 用同一份物品说明和同部位已穿戴实例组装常驻详情，保留套装说明。
    pub(super) fn touch_item_pages(&self, assets: &mut Assets, font: &mut Font, source: ItemAddress)
        -> Result<Vec<InfoPage>>
    {
        let Some(viewer) = self.items.viewer.as_ref() else { return Ok(Vec::new()) };
        let slots = self.items.slots.iter().filter(|s| Some(s.owner) == self.items.touch_bag);
        let Some(selected) = slots.clone().find(|s| s.hit.address() == source) else { return Ok(Vec::new()) };
        let Some(item) = selected.hit.item.as_ref() else { return Ok(Vec::new()) };
        let info = content::populate(assets, font, item, &selected.hit, viewer, true)?;
        let mut pages = Vec::new();
        if source.space != 3 && let Some(slot) = selected.equip_slot
            && let Some(other) = slots.into_iter().find(|s| s.hit.space == 3 && s.hit.slot == slot)
            && let Some(worn) = other.hit.item.as_ref()
        {
            let equipped = content::populate(assets, font, worn, &other.hit, viewer, true)?;
            let mut diff = content::compare(assets, &info.page, &equipped.page)?;
            if diff.rows > 0 {
                let mut label = InfoPage::default();
                if let Some((_, name, _, _)) = equipped.page.entries().next() {
                    label.line(&format!("对比　{name}"), 0xff8dd6f5);
                }
                diff.rows += 1;
                pages.extend([label, diff]);
            }
        }
        pages.push(info.page);
        pages.extend(info.set);
        Ok(pages)
    }
    /// 使用真实窗口与物品格区分底栏、背包、仓库，其他业务窗口保留自身点击语义。
    pub(crate) fn touch_item(&self) -> Option<(usize, ItemHover, bool)> {
        let hit = self.hovered_item()?;
        let slot = self.items.slots.iter().find(|s| s.hit.after == hit.after && s.hit.address() == hit.address())?;
        Some((slot.owner, hit, slot.safe_tap))
    }
    /// 手机格子采用整格命中，图标、角标、冷却仍沿用原来二十八像素坐标。
    pub(super) fn touch_cell_size(&mut self, width: i32, height: i32) {
        if let Some(slot) = self.items.slots.last_mut() {
            slot.hover_rect = Some([(SIZE - width) / 2, (SIZE - height) / 2, width, height]);
        }
    }

    /// 大孔行用于接收拖拽，按原图标坐标保留偏移量。
    pub(super) fn touch_socket_area(&mut self, area: [i32; 4]) {
        if let Some(slot) = self.items.slots.last_mut() {
            slot.hover_rect = Some(area);
        }
    }
    /// 物品和技能说明窗可以分别启用，模态窗口仍以所属控件范围截断命中。
    pub(crate) fn has_info_window(&self) -> bool {
        self.skill_info.is_some() || self.items.window.is_some()
    }

    /// 模态窗口接管输入后停止悬停、命中与拖放，保留 483750 的图标装饰和冷却绘制所需的格子。
    pub(crate) fn disable_item_input(&mut self) {
        self.cancel_item_drag();
        self.items.window = None;
        self.items.routes.clear();
    }

    /// 在对应图标后登记高亮绘制位置。相对父控件记录偏移，窗口拖动时无需重新取格。
    pub(super) fn item_slot(
        &mut self,
        owner: ControlId,
        position: [i32; 2],
        context: u8,
        space: u8,
        slot: u16,
        item: Option<&Item>,
    ) -> [i32; 2] {
        let [x, y] = self.states[owner.0].position;
        let offset = [position[0] - x, position[1] - y];
        let another = self.items.another.as_ref().is_some_and(|(id, _)| *id == owner.0);
        self.items.slots.push(Slot {
            safe_tap: false,
            hover_rect: (self.touch_controls && context == 0 && space == 0 && (3..=8).contains(&slot))
                .then_some([-5, -5, 38, 38]),
            // 穿戴空间的槽号就是部位，没有拖放路由的窗口也要读取同一装备冷却。
            equip_slot: (!another && space == 3 && item.is_some()).then_some(slot),
            stackable: None,
            cool_time: None,
            jewel_mask: 0,
            socket: None,
            owner: owner.0,
            offset,
            hit: ItemHover {
                after: self.states.len() - 1,
                another,
                pending: false,
                position,
                context,
                space,
                slot,
                item: item.cloned(),
            },
        });
        offset
    }

    /// 98628E、A0F424 分别以槽框和图标为命中起点，显示尺寸均为 34，格距分别为 35 和 38。
    pub(super) fn quest_item_slot(&mut self, owner: ControlId, at: [i32; 2], item: &Item, dialog: bool) {
        self.item_slot(owner, at, QUEST_ITEM, 0, item.slot, Some(item));
        let d = if dialog { 0 } else { -1 };
        self.items.slots.last_mut().unwrap().hover_rect = Some([d, d, 34, 34]);
    }

    /// A2A740 的说明上下文是 23，临时容器 10 不属于角色正式背包。
    pub(super) fn emblem_slot(
        &mut self,
        owner: ControlId,
        position: [i32; 2],
        display: super::emblem::SocketDisplay,
        item: Option<&Item>,
    ) {
        self.item_slot(
            owner,
            position,
            23,
            super::emblem::TEMP_SPACE,
            display.index.into(),
            item,
        );
        let slot = self.items.slots.last_mut().unwrap();
        slot.hit.pending = display.pending;
        slot.socket = Some(display);
    }

    /// 按最终窗口顺序进行半开矩形命中，保留两像素格间空隙。
    pub(crate) fn hovered_item(&self) -> Option<ItemHover> {
        let p = self.pointer?;
        if self.items.window.is_none() || !self.window_focused || self.open_combo.is_some() {
            return None;
        }
        if self.items.capture.is_some() {
            return self.item_target(false);
        }
        self.items.slots.iter().rev().find_map(|s| {
            let state = &self.states[s.owner];
            let [x, y] = s.position(self);
            let rect = if let Some([dx, dy, w, h]) = s.hover_rect {
                [x + dx, y + dy, w, h]
            } else {
                let pad = if s.hit.space == 2 || matches!(s.hit.context, 23 | PACKAGE_ITEM | MAIL_ITEM) { 2 } else { 0 };
                [x - pad, y - pad, SIZE + 2 * pad, SIZE + 2 * pad]
            };
            if s.owner < self.modal_start
                || !state.alive
                || !state.visible
                || !crate::input::contains(self.hud_rect(s.owner, rect), p)
                || !self.window_allows_hover(s.owner, p)
            {
                return None;
            }
            Some(s.current(self))
        })
    }

    /// 只有命中带物品的格子才生成说明，不登记可点击区域或获取焦点。
    pub(crate) fn draw_item_info(
        &self,
        assets: &mut Assets,
        font: &mut Font,
        canvas: &mut Canvas,
        visible: bool,
        hit: Option<&ItemHover>,
    ) -> Result<Option<ItemInfoReport>> {
        let Some(window) = &self.items.window else {
            return Ok(None);
        };
        let mut w = window.borrow_mut();
        let Some(hit) = hit.filter(|h| visible && self.pressed.is_none() && h.item.is_some()
            && !(self.items.touch_hole.is_some() && h.context == 23)
            && !self.items.slots.iter().any(|s| Some(s.owner) == self.items.touch_bag && s.hit.after == h.after))
        else {
            w.current = None;
            w.detailed = false;
            return Ok(None);
        };
        let item = hit.item.as_ref().context("missing hovered item")?;
        let viewer = if hit.another {
            self.items.another.as_ref().map(|(_, viewer)| viewer)
        } else {
            self.items.viewer.as_ref()
        }.context("missing item viewer")?;
        if w.current.as_ref().is_none_or(|(old, _, _)| {
            (old.another, old.context, old.space, old.slot, &old.item, old.pending)
                != (hit.another, hit.context, hit.space, hit.slot, &hit.item, hit.pending)
        }) {
            w.current = None;
            w.detailed = false;
        }
        if w.current
            .as_ref()
            .is_none_or(|(_, v, r)| v != viewer || r.detailed != w.detailed)
        {
            let report = content::populate(assets, font, item, hit, viewer, w.detailed)?;
            w.current = Some((hit.clone(), viewer.clone(), report));
        }
        let (_, _, report) = w.current.as_mut().context("missing item description")?;
        // 高亮在底栏内绘制，保留图标原坐标。说明窗在底栏合成后才投影锚点。
        report.anchor(
            self.slot_help_anchor(hit.after, hit.position),
            self.pointer.context("missing pointer")?,
        );
        let clip = releaseClip(canvas, None);
        let result = report.draw(assets, font, canvas);
        releaseClip(canvas, clip);
        result?;
        Ok(Some(report.clone()))
    }
}

impl ItemInfoReport {
    /// 9C0CD0 的附窗与主窗相隔三像素，9CEE00 按光标下方三十像素判断透明度。
    fn anchor(&mut self, position: [i32; 2], [px, py]: [i32; 2]) {
        self.page.anchor(position);
        if let Some(set) = &mut self.set {
            set.anchor(position);
            let [x, y, w, _] = self.page.rect;
            let [_, _, sw, sh] = set.rect;
            let right = x + w + 3;
            if right + sw <= 640 {
                set.rect[0] = right;
            } else if x >= sw + 3 {
                set.rect[0] = x - sw - 3;
            } else {
                self.page.rect[0] = (640 - w - sw - 3).max(0);
                set.rect[0] = self.page.rect[0] + w + 3;
            }
            // 9C0DED..9C0E71 先移动主窗让整组放得下，再把套装窗放在主窗下移 10 像素处。
            self.page.rect[1] = y.min(480 - 10 - sh);
            set.rect[1] = self.page.rect[1] + 10;
        }
        let [x, y, w, h] = self.page.rect;
        self.cursor_alpha = if x < px && px < x + w && y < py + 30 && py + 30 < y + h {
            120
        } else {
            255
        };
    }

    /// 说明及套装同帧提交，关闭主说明时一起消失。
    fn draw(&self, assets: &mut Assets, font: &mut Font, canvas: &mut Canvas) -> Result<()> {
        self.page.draw(assets, font, canvas)?;
        if let Some(set) = &self.set {
            set.draw(assets, font, canvas)?;
        }
        Ok(())
    }
}

/// 离屏预览复用 42、119 号说明窗的组行、字体和绘制，不另译一套物品属性。
pub fn render_item_info(
    assets: &mut Assets,
    font: &mut Font,
    item: &Item,
    space: u8,
    viewer: Option<(&Character, &[Item])>,
    detailed: bool,
) -> Result<Canvas> {
    assets.begin_frame();
    font.begin_frame();
    let result = render_item_info_frame(assets, font, item, space, viewer, detailed);
    // 错误预览也结束本次资源使用区间，不把之前浏览的字体和图像永久留在当前帧。
    assets.finish_frame();
    result
}

/// 单次离屏输出复用同一组行和绘制入口，缓存边界由外层统一管理。
fn render_item_info_frame(
    assets: &mut Assets,
    font: &mut Font,
    item: &Item,
    space: u8,
    viewer: Option<(&Character, &[Item])>,
    detailed: bool,
) -> Result<Canvas> {
    let viewer = viewer.map_or_else(Viewer::default, |(character, equipped)| Viewer {
        job: character.job,
        level: character.level,
        monarch: false,
        skill_levels: None,
        creature_level: None,
        equipped: equipped
            .iter()
            .map(|i| WornItem {
                slot: i.slot as u8,
                id: i.id,
                durability: i.durability,
            })
            .collect(),
    });
    let hit = ItemHover {
        after: 0,
        another: false,
        pending: false,
        position: [0; 2],
        context: 1,
        space,
        slot: item.slot,
        item: Some(item.clone()),
    };
    let mut report = content::populate(assets, font, item, &hit, &viewer, detailed)?;
    report.anchor([320, 480], [0, -100]);
    let mut left = report.page.rect[0];
    let mut top = report.page.rect[1];
    let mut right = left + report.page.rect[2];
    let mut bottom = top + report.page.rect[3];
    if let Some(set) = &report.set {
        left = left.min(set.rect[0]);
        top = top.min(set.rect[1]);
        right = right.max(set.rect[0] + set.rect[2]);
        bottom = bottom.max(set.rect[1] + set.rect[3]);
    }
    report.page.rect[0] -= left;
    report.page.rect[1] -= top;
    if let Some(set) = &mut report.set {
        set.rect[0] -= left;
        set.rect[1] -= top;
    }
    let mut canvas = Canvas::new((right - left).try_into()?, (bottom - top).try_into()?)?;
    report.draw(assets, font, &mut canvas)?;
    Ok(canvas)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 真实 EQU/STK 的职业、等级、技能、设计图、脚本禁用、宠物及暂停边界，含图层逐像素比较。
    #[test]
    #[ignore]
    fn item_icon_eligibility() -> Result<()> {
        use crate::canvas::SpriteStyle;
        use dnf_game::character::state::PauseKind;
        let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client"));
        let mut assets = Assets::open(root)?;
        GameUi::mount(&mut assets)?;
        let mut font = Font::new(assets.font()?)?;
        let catalog = assets.equipment()?;
        let mut scene = Scene::from_document(
            "test",
            dnf_pvf::ui::Document {
                encoding: "UTF-8",
                controls: vec![],
            },
            &mut assets,
        )?;
        let icon = catalog.icon(1004)?;
        let owner = crate::layout::image(
            &mut scene, &mut assets, "test", &icon.path, icon.frame, [0, 0],
        )?;
        let item = Item { id: 1004, slot: 3, additional: 123, ..Default::default() };
        scene.item_slot(owner, [0, 0], 0, 0, 3, Some(&item));
        scene.item_route(owner, 0, None, &catalog);
        let mut normal = Canvas::desktop()?;
        normal.clear(0xffffff);
        scene.draw_item_decorations(owner.0, &mut assets, &mut font, &mut normal)?;
        let mut player = dnf_game::jobs::player::PlayerCharacter::load_job(
            &assets.pvf, 0, [0.; 3], 0, 0, 1, 0,
        )?;
        scene.items.viewer = Some(Viewer::default());
        scene.disable_item_input();
        let mut actual = Canvas::desktop()?;
        for pause in [PauseKind::Partial, PauseKind::Full, PauseKind::None] {
            player.runtime.movement.pause_kind = pause;
            scene.items.bind_actor(&player.runtime);
            actual.clear(0xffffff);
            scene.draw_item_decorations(owner.0, &mut assets, &mut font, &mut actual)?;
            if pause == PauseKind::Full {
                let mut expected = Canvas::desktop()?;
                expected.pixels.copy_from_slice(&normal.pixels);
                expected.sprite_styled(
                    &assets.sprite("interface/iteminventorywindow.img", 4)?,
                    [0, 0],
                    SpriteStyle { rgba: [255, 255, 255, 77], ..Default::default() },
                );
                assert!(expected.pixels != normal.pixels);
                assert!(actual.pixels == expected.pixels);
                scene.items.slots[0].cool_time = Some([10000, 3000]);
                actual.clear(0xffffff);
                scene.draw_item_decorations(owner.0, &mut assets, &mut font, &mut actual)?;
                super::super::quickslot::draw_icon_cool_time(
                    &mut assets, &mut font, &mut expected, [0, 0], [10000, 3000],
                )?;
                assert!(actual.pixels == expected.pixels);
                scene.items.slots[0].cool_time = None;
            } else {
                assert!(actual.pixels == normal.pixels);
            }
        }
        let allowed = |id, job, level, pet, skill| {
            dnf_game::inventory::meets_item_requirements(
                &catalog, &Item { id, durability: 1, ..Default::default() },
                job, level, PauseKind::None, pet, |index| {
                    assert_eq!(index, 33);
                    skill
                },
            )
        };
        for (id, job, level, expected) in [
            (27044, 0, 4, false), (27044, 0, 5, true), (27044, 1, 60, false),
            (4041, 0, 1, true), (4041, 1, 60, false), (5001, 0, 1, true),
            (7377, 0, 60, false), (7429, 0, 60, false), (7440, 0, 60, false),
            (3037, 0, 1, true),
        ] {
            assert_eq!(allowed(id, job, level, false, None)?, expected, "{id}");
        }
        for id in [24, 25] {
            assert!(!allowed(id, 0, 60, false, None)?);
            assert!(allowed(id, 0, 60, true, None)?);
        }
        for rank in [None, Some(0), Some(1), Some(-1)] {
            assert_eq!(allowed(28200, 0, 18, false, rank)?, rank.is_some_and(|n| n != 0));
        }
        Ok(())
    }

    /// 按真实注册号逐件绘制说明，解析背包图标、角标以及地面实际使用帧。
    #[test]
    #[ignore]
    fn material_items() -> Result<()> {
        let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client"));
        let mut a = Assets::open(root)?;
        a.load_chinese_numbered_strings()?;
        GameUi::mount(&mut a)?;
        a.mount("dungeon-monsters-resources.json")?;
        a.mount("dungeon-breakable-resources.json")?;
        let mut font = Font::new(a.font()?)?;
        let catalog = a.equipment()?;
        let mut counts = [0; 3];
        for (&id, stk) in &catalog.1.stackables {
            let Some(material) = &stk.material else { continue };
            let (group, first) = match stk.kind.as_str() {
                "[material]" => (0, 73),
                "[material expert job]" => (1, 137),
                "[quest]" => (2, 105),
                _ => panic!("unexpected material {id}"),
            };
            counts[group] += 1;
            let dest = dnf_game::inventory::destination(&catalog, &a.pvf, id)?;
            assert_eq!((dest.space, dest.slots), (0, first..first + 32));
            assert!(stk.recovery.is_none() && !a.missing_item_icons.contains(&id), "{id}");
            for image in [stk.icon.as_ref(), stk.field_image.as_ref(), material.icon_mark.as_ref()]
                .into_iter().flatten()
            {
                a.sprite(&image.path, image.frame).with_context(|| format!("item {id}: {image:?}"))?;
            }
            let item = Item { id, slot: first, additional: dest.stack_limit, ..Default::default() };
            render_item_info(&mut a, &mut font, &item, 0, None, false)
                .with_context(|| format!("item description {id}"))?;
        }
        assert_eq!(counts, [376, 142, 395]);
        Ok(())
    }

    /// 用工作区原始客户端逐项构建说明，检查未翻译键、特殊格式与跨表引用。
    #[test]
    #[ignore]
    fn all_item_descriptions() -> Result<()> {
        let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client"));
        let mut a = Assets::open(root)?;
        a.load_chinese_numbered_strings()?;
        GameUi::mount(&mut a)?;
        let mut font = Font::new(a.font()?)?;
        let catalog = a.equipment()?;
        let viewer = Viewer {
            level: 1,
            ..Default::default()
        };
        let mut failures = std::collections::BTreeMap::new();
        for &id in catalog.0.keys().chain(catalog.1.stackables.keys()) {
            let item = Item {
                id,
                ..Default::default()
            };
            let hit = ItemHover {
                context: 1,
                space: 0,
                slot: 9,
                item: Some(item.clone()),
                after: 0,
                another: false,
                pending: false,
                position: [334, 206],
            };
            for detailed in [false, true] {
                if let Err(err) =
                    content::populate(&mut a, &mut font, &item, &hit, &viewer, detailed)
                {
                    failures.entry(format!("{err:#}")).or_insert(id);
                }
            }
        }
        anyhow::ensure!(failures.is_empty(), "{failures:?}");
        Ok(())
    }
}
