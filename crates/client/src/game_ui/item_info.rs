//! 4839E0 的格子命中与 42、119 号无焦点说明窗。格子不依赖图标控件存在。
mod content;
pub(super) use content::rarity;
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

#[derive(Debug, Default, PartialEq, Eq, Clone)]
struct Viewer {
    job: u8,
    level: u8,
    equipped: Vec<WornItem>,
    /// 9CC109 只比较生效等级是否大于零。无角色技能资料的离屏预览保留中性颜色。
    positive_skills: Option<Vec<i32>>,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
struct WornItem {
    slot: u8,
    id: u32,
    durability: u16,
}
#[derive(Debug, Default)]
pub(crate) struct ItemLayer {
    window: Option<ItemInfoWindow>,
    viewer: Viewer,
    slots: Vec<Slot>,
    routes: Vec<drag::Route>,
    capture: Option<drag::Capture>,
}

#[derive(Debug)]
struct Slot {
    equip_slot: Option<u16>,
    jewel_mask: u16,
    socket: Option<super::emblem::SocketDisplay>,
    owner: usize,
    offset: [i32; 2],
    hit: ItemHover,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct ItemHover {
    #[serde(skip)]
    pub(crate) after: usize,
    #[serde(skip)]
    pending: bool,
    pub(crate) position: [i32; 2],
    context: u8,
    space: u8,
    slot: u16,
    item: Option<Item>,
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
    /// 当前角色属性及全身装备变化都可能改变需求颜色和套装显示。
    pub(super) fn bind(
        &mut self,
        ui: &GameUi,
        character: &Character,
        status: Option<&PlayerStatus>,
    ) {
        self.window = Some(ui.item_info.clone());
        self.viewer = Viewer {
            job: character.job,
            positive_skills: None,
            level: status
                .map(|p| p.attributes.level as u8)
                .or_else(|| ui.data.progress.as_ref().map(|p| p.level))
                .unwrap_or(character.level),
            equipped: ui
                .data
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
        };
    }

    /// 绑定本帧技能实例，包含未放在快捷栏的被动技能；技能变动使悬停缓存失效。
    pub(super) fn bind_skills(&mut self, skills: &dnf_game::skill::SkillCollection) {
        if self.window.is_some() {
            self.viewer.positive_skills = Some(
                skills
                    .skills
                    .iter()
                    .filter_map(|(&id, skill)| (skill.levels().level > 0).then_some(id))
                    .collect(),
            );
        }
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
        self.items.slots.push(Slot {
            equip_slot: None,
            jewel_mask: 0,
            socket: None,
            owner: owner.0,
            offset,
            hit: ItemHover {
                after: self.states.len() - 1,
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
            let pad = if s.hit.context == 23 { 2 } else { 0 };
            if s.owner < self.modal_start
                || !state.alive
                || !state.visible
                || !crate::input::contains([x - pad, y - pad, SIZE + 2 * pad, SIZE + 2 * pad], p)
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
        let Some(hit) = hit.filter(|h| visible && self.pressed.is_none() && h.item.is_some())
        else {
            w.current = None;
            w.detailed = false;
            return Ok(None);
        };
        let item = hit.item.as_ref().context("missing hovered item")?;
        let viewer = &self.items.viewer;
        if w.current.as_ref().is_none_or(|(old, _, _)| {
            (old.context, old.space, old.slot, &old.item, old.pending)
                != (hit.context, hit.space, hit.slot, &hit.item, hit.pending)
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
        report.anchor(hit.position, self.pointer.context("missing pointer")?);
        let clip = canvas.clip(None);
        let result = report.draw(assets, font, canvas);
        canvas.clip(clip);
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
            set.rect[1] = (y + 10).min((480 - sh).max(0));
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

/// GM Tool 等离屏消费者复用 42、119 号说明窗的组行、字体和绘制，不另译一套物品属性。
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
        positive_skills: None,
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
