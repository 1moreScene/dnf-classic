//! 常驻 1 装扮栏与弹窗 157。所有图标从 EQU/STK 读取，使用实际槽号发送请求。
use super::{GameUi, IRDWindow, WindowKind, item_info::ItemAddress, window};
use crate::{
    assets::Assets,
    font::Font,
    layout,
    scene::{EventKind, Scene, UiEvent},
    tabs::Tab,
};
use anyhow::{Context, Result};
use dnf_protocol::avatar::{Cell, Command};
use dnf_pvf::ui::{
    Control, Parameters,
    parameters::{Button, Scroll, SpriteRef},
};

// 969D56 和 969D67 按 EQU 部位读取两张坐标表。
const X: [i32; 9] = [172, 139, 205, 172, 172, 205, 139, 139, 205];
const Y: [i32; 9] = [70, 70, 70, 104, 138, 138, 104, 138, 104];

/// 与普通图标共享资源解析，按钮的四态保留原图标帧。
fn button(
    scene: &mut Scene,
    assets: &mut Assets,
    name: &str,
    id: u32,
    position: [i32; 2],
) -> Result<()> {
    let catalog = assets.equipment()?;
    let icon = catalog.icon(id)?;
    scene.add_control(
        Control::new(
            name,
            position,
            Parameters::Button(Button {
                path: icon.path.clone(),
                frames: [icon.frame; 4],
            }),
        )?,
        assets,
    )?;
    Ok(())
}

impl GameUi {
    /// 969CA0、971A50 的七列滚动格。各页独立取空间、起始槽、容量与滚动位置。
    pub(super) fn scroll_inventory_window(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        w: &IRDWindow,
        character: &dnf_protocol::Character,
    ) -> Result<()> {
        let [x, y] = w.position;
        let pet = w.kind == WindowKind::Resident(2);
        let (kind, context, group) = if pet {
            (2, 3, "creature")
        } else {
            (1, 2, "avatar")
        };
        let frame = window::frame(
            scene,
            assets,
            font,
            w,
            window::FrameStyle {
                name: "game-window:inventory",
                cells: [20, 31],
                accessory: 0,
                title: &window::title(
                    assets,
                    if pet { 0x526f } else { 0x526e },
                    assets.key_name(if pet { 17 } else { 14 })?,
                )?,
            },
            self.manager.focused(w.handle),
        )?;
        for (i, dx, dy) in [
            (if pet { 12 } else { 11 }, -3, 40),
            (14, -4, 35),
            (13, -4, 356),
        ] {
            layout::image(
                scene,
                assets,
                &format!("inventory:decoration:{i}"),
                "interface/newiteminventory.img",
                i,
                [x + dx, y + dy],
            )?;
        }
        super::item_inventory::kinds(scene, assets, font, w.position, kind)?;
        let slots = if pet { 19..23 } else { 0..9 };
        for slot in slots {
            let position = if pet {
                [
                    x + [7, 205, 205, 205][slot - 19],
                    y + [50, 50, 96, 143][slot - 19],
                ]
            } else {
                [x + X[slot], y + Y[slot]]
            };
            let item = super::item_info::worn(&self.data, slot as u8);
            if let Some(i) = &item {
                let name = format!("inventory:worn:{slot}");
                if pet {
                    super::item_inventory::item_icon(scene, assets, &name, i.id, position)?;
                } else {
                    button(scene, assets, &name, i.id, position)?;
                }
            }
            scene.item_slot(
                frame.first,
                position,
                context,
                3,
                slot as u16,
                item.as_ref(),
            );
        }
        if !pet {
            // 96A22E..96A262 先以加法混合画脚下光环，再恢复普通混合。
            layout::additive_image(
                scene,
                assets,
                "inventory:circle",
                "interface/newiteminventory.img",
                18,
                [x + 5, y + 148],
            )?;
            // 96A285..96A2B2 取 +1A0 的 Rest，推进 ANI 后以脚点绘制全部装备层。
            let rest =
                crate::appearance::AppearanceMotion::load(assets, character, "[rest motion]")?;
            rest.add_named(
                scene,
                assets,
                &format!("inventory:preview:{}", character.slot),
                [x + 65, y + 177],
                true,
                false,
            )?;
        } else {
            super::item_inventory::currencies(scene, assets, font, [x, y + 41], &self.data)?;
        }
        // 972856..972939 宠物装备取独立词条，其余两页复用原物品页名称。
        let (page, labels, tab_y, grid_y, scroll_y) = if pet {
            (
                self.inventory.creature_page,
                &[0x525f, 0x526c, 0x5261][..],
                183,
                207,
                205,
            )
        } else {
            (
                self.inventory.avatar_page,
                &[0xa445, 0xa446][..],
                201,
                231,
                225,
            )
        };
        let mut tabs = Vec::new();
        for (i, &label) in labels.iter().enumerate() {
            let id = layout::numbered_button(
                scene,
                assets,
                font,
                &format!("inventory:{group}-page:{i}"),
                label,
                [x + i as i32 * 48, y + tab_y],
                110,
            )?;
            tabs.push(Tab {
                button: id,
                controls: vec![],
            });
        }
        let tab_group = scene.add_tab_group(tabs)?;
        scene.select_tab(tab_group, page)?;
        // EAE860 的三项容量分别为 140、49、49，97276F 按七列换算行数。
        let (space, start, rows, row) = if pet {
            (
                7,
                [0, 140, 189][page],
                [20, 7, 7][page],
                self.inventory.creature_scroll[page],
            )
        } else {
            let (space, start, rows) = if page == 0 { (1, 0, 15) } else { (0, 169, 9) };
            (space, start, rows, self.inventory.avatar_scroll[page])
        };
        for i in 0..28 {
            let slot = (start + row * 7 + i) as u16;
            let position = [
                x + 10 + (i % 7) as i32 * 30,
                y + grid_y + (i / 7) as i32 * 30,
            ];
            layout::image(
                scene,
                assets,
                &format!("inventory:{group}-slot:{slot}"),
                layout::COMMON,
                57,
                [position[0] - 1, position[1] - i32::from(pet)],
            )?;
            let item = self.data.inventory.item(space, slot);
            if let Some(i) = item {
                let name = format!("inventory:{group}-item:{slot}");
                if pet {
                    super::item_inventory::item_icon(scene, assets, &name, i.id, position)?;
                } else {
                    button(scene, assets, &name, i.id, position)?;
                }
            }
            scene.item_slot(frame.first, position, context, space, slot, item);
        }
        if !pet && self.inventory.jewel.is_none() && self.inventory.inlay.is_none() {
            // 968480 按整块穿戴区判定，格子之间的空隙也能穿戴。
            scene.item_route(
                frame.first,
                space,
                Some((3, [139, 70, 94, 96])),
                assets.equipped_catalog()?,
            );
        }
        if pet {
            scene.item_route(frame.first, space, None, assets.equipped_catalog()?);
        }
        let scroll = scene.add_control(
            Control::new(
                format!("inventory:{group}-scroll"),
                [x + 231, y + scroll_y],
                Parameters::VScroll(Scroll {
                    up: Button {
                        path: layout::COMMON.into(),
                        frames: [16, 17, 18, 19],
                    },
                    down: Button {
                        path: layout::COMMON.into(),
                        frames: [22, 23, 24, 25],
                    },
                    track: SpriteRef {
                        path: layout::COMMON.into(),
                        frame: 28,
                    },
                    thumb_frame: 20,
                    range_max: rows - 4,
                }),
            )?,
            assets,
        )?;
        // 96A6CC 的 114 只到下箭头的顶边。BC57A0 给轨道留 101 像素，
        // 公共 VScroll 的总高还包含下箭头，绘制、拖动和命中使用同一边界。
        let height = 114 + assets.sprite(layout::COMMON, 22)?.canvas[1];
        scene.set_size(scroll, [9, height])?;
        scene.set_value(scroll, row.try_into()?)?;
        scene.set_scroll_thumb_hover(scroll, 21, assets)?;
        scene.register_scroll_region(scroll, [-231, 0, 240, height])?;
        frame.finish(scene, w.handle.generation, self.manager.focused(w.handle))
    }

    /// 徽章确认前只保存选中的源槽和目标孔，不在客户端提前扣除或替换。
    pub(super) fn jewel_window(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        w: &IRDWindow,
    ) -> Result<()> {
        let [x, y] = w.position;
        let frame = window::frame(
            scene,
            assets,
            font,
            w,
            window::FrameStyle {
                name: "game-window:jewel",
                cells: [18, 13],
                accessory: 0,
                title: &assets
                    .strings
                    .get(&0xa457)
                    .context("missing emblem title")?
                    .clone(),
            },
            self.manager.focused(w.handle),
        )?;
        if let Some((avatar, jewel, index)) = self.inventory.inlay
            && let Some(item) = self
                .data
                .inventory
                .item(1, avatar.slot)
                .filter(|i| i.id == avatar.id)
        {
            super::item_inventory::item_icon(
                scene,
                assets,
                "jewel:target",
                avatar.id,
                [x + 23, y + 46],
            )?;
            scene.item_slot(frame.first, [x + 23, y + 46], 2, 1, avatar.slot, Some(item));
            for (i, cell) in item.avatar_sockets.chunks_exact(6).enumerate() {
                if cell[..2] == [0, 0] {
                    continue;
                }
                let pos = [x + 23 + 30 * i as i32, y + 78];
                let current = u32::from_le_bytes(cell[2..].try_into()?);
                let id = if usize::from(index) == i {
                    jewel.id
                } else {
                    current
                };
                let (path, image) = if id == 0 {
                    (layout::COMMON.to_owned(), 57)
                } else {
                    let catalog = assets.equipment()?;
                    let icon = catalog.icon(id)?;
                    (icon.path.clone(), icon.frame)
                };
                scene.add_control(
                    Control::new(
                        format!("jewel:socket:{i}"),
                        pos,
                        Parameters::Button(Button {
                            path,
                            frames: [image; 4],
                        }),
                    )?,
                    assets,
                )?;
                let socket = (id != 0).then(|| dnf_protocol::inventory::Item {
                    id,
                    slot: i as u16,
                    ..Default::default()
                });
                scene.item_slot(frame.first, pos, 2, 0, i as u16, socket.as_ref());
            }
            layout::numbered_button(
                scene,
                assets,
                font,
                "jewel:accept",
                0xa456,
                [x + 23, y + 126],
                86,
            )?;
        }
        layout::numbered_button(
            scene,
            assets,
            font,
            "jewel:cancel",
            0x5399,
            [x + 110, y + 126],
            86,
        )?;
        frame.finish(scene, w.handle.generation, self.manager.focused(w.handle))
    }

    /// 用当前窗口代数过滤旧控件。点徽章后选择装扮和目标孔，确认时才发命令。
    pub(crate) fn avatar_events(
        &mut self,
        assets: &Assets,
        events: &[UiEvent],
    ) -> Result<Option<Command>> {
        for e in events {
            let popup = self.manager.find(WindowKind::Popup(157));
            let handle = popup.or_else(|| self.manager.find(WindowKind::Resident(1)));
            if handle.is_none() || e.window_generation != handle.map(|h| h.generation) {
                continue;
            }
            if let EventKind::ItemDropped {
                source,
                destination,
            } = e.kind
            {
                if popup.is_none() && self.inventory.jewel.is_none() {
                    return self.avatar_drop(assets, source, destination);
                }
                continue;
            }
            if !matches!(e.kind, EventKind::Clicked | EventKind::RightClicked) {
                continue;
            }
            // 953DAA → 968850 在右键释放时分派穿脱，镶嵌弹窗仍走左键确认。
            let right = matches!(e.kind, EventKind::RightClicked);
            if let Some(h) = popup {
                if right {
                    continue;
                }
                if let Some((avatar, jewel, mut index)) = self.inventory.inlay {
                    if let Some(slot) = e.name.strip_prefix("jewel:socket:") {
                        index = slot.parse()?;
                        if self.compatible(assets, avatar, jewel, index)? {
                            self.inventory.inlay = Some((avatar, jewel, index));
                        }
                    } else if e.name == "jewel:accept"
                        && self.compatible(assets, avatar, jewel, index)?
                    {
                        self.manager.close(h)?;
                        self.inventory.inlay = None;
                        return Ok(Some(Command::Inlay {
                            avatar,
                            jewels: vec![(jewel, index)],
                        }));
                    }
                }
                if matches!(e.name.as_str(), "jewel:cancel" | "game-window:jewel:close") {
                    self.manager.close(h)?;
                    self.inventory.inlay = None;
                }
                continue;
            }
            // 携带徽章时只接受左键选取目标，避免在镶嵌过程中移动装扮。
            if right && self.inventory.jewel.is_some() {
                continue;
            }
            if right && let Some(slot) = e.name.strip_prefix("inventory:worn:") {
                let equipped = self.avatar_cell(3, slot.parse()?);
                if equipped.id != 0 {
                    return Ok(self.unequip(equipped, 105));
                }
            }
            if let Some(slot) = e.name.strip_prefix("inventory:avatar-item:") {
                let slot = slot.parse()?;
                if self.inventory.avatar_page == 1 {
                    if !right
                        && let Some(item) = self.data.inventory.item(0, slot)
                        && assets.equipped_catalog()?.1.jewels.contains_key(&item.id)
                    {
                        self.inventory.jewel = Some(Cell { slot, id: item.id });
                        self.inventory.avatar_page = 0;
                    }
                    continue;
                }
                let Some(item) = self.data.inventory.item(1, slot) else {
                    continue;
                };
                let bag = Cell { slot, id: item.id };
                if let Some(jewel) = self.inventory.jewel.take() {
                    for index in 0..5 {
                        if self.compatible(assets, bag, jewel, index)? {
                            self.inventory.inlay = Some((bag, jewel, index));
                            self.manager.open(WindowKind::Popup(157), [42, 88])?;
                            break;
                        }
                    }
                    continue;
                }
                if !right {
                    continue;
                }
                let slot = assets.equipped_catalog()?.get(item.id)?.slot;
                return Ok(Some(Command::Move {
                    bag,
                    equipped: self.avatar_cell(3, slot.into()),
                }));
            }
        }
        Ok(None)
    }

    /// 从最新会话重读两个端点，穿戴栏来自详情，背包来自物品列表。
    pub(super) fn avatar_cell(&self, space: u8, slot: u16) -> Cell {
        let id = if space == 3 {
            self.data
                .local_details()
                .and_then(|d| d.equipment.iter().find(|i| u16::from(i.slot) == slot))
                .map_or(0, |i| i.id)
        } else {
            self.data.inventory.item(space, slot).map_or(0, |i| i.id)
        };
        Cell { slot, id }
    }

    /// 右键卸下查找整个背包，96956B 的拖动失败重试只检查窗口格数。
    fn unequip(&self, equipped: Cell, limit: u16) -> Option<Command> {
        let slot = (0..limit).find(|&s| self.data.inventory.item(1, s).is_none())?;
        Some(Command::Move {
            bag: Cell { slot, id: 0 },
            equipped,
        })
    }

    /// 9694A0 按来源分派，装备只能进入自己的部位，同栏交换保留两个真实槽号。
    fn avatar_drop(
        &self,
        assets: &Assets,
        source: ItemAddress,
        destination: ItemAddress,
    ) -> Result<Option<Command>> {
        let from = self.avatar_cell(source.space, source.slot);
        let to = self.avatar_cell(destination.space, destination.slot);
        if from.id == 0 || from.id != source.id || to.id != destination.id {
            return Ok(None);
        }
        let catalog = assets.equipped_catalog()?;
        let command = match (source.space, destination.space, self.inventory.avatar_page) {
            (1, 1, 0) | (0, 0, 1) if from.slot != to.slot => Some(Command::Swap {
                space: source.space,
                source: from,
                destination: to,
            }),
            (1, 3, 0) if u16::from(catalog.get(from.id)?.slot) == to.slot => Some(Command::Move {
                bag: from,
                equipped: to,
            }),
            (3, 1, 0) => {
                if to.id != 0 {
                    let item = catalog.get(to.id)?;
                    if u16::from(item.slot) != from.slot
                        || self.data.current.as_ref().is_some_and(|c| {
                            item.check_job(c.job).is_err()
                                || item.minimum_level.is_some_and(|l| u32::from(c.level) < l)
                        })
                    {
                        return Ok(self.unequip(from, 28));
                    }
                }
                Some(Command::Move {
                    bag: to,
                    equipped: from,
                })
            }
            _ => None,
        };
        Ok(command)
    }
    /// 校验物品仍在原格子，且孔色相交、不是重复镶入相同编号。
    fn compatible(&self, assets: &Assets, avatar: Cell, jewel: Cell, index: u8) -> Result<bool> {
        let Some(target) = self
            .data
            .inventory
            .item(1, avatar.slot)
            .filter(|i| i.id == avatar.id)
        else {
            return Ok(false);
        };
        let Some(cell) = target.avatar_sockets.chunks_exact(6).nth(index.into()) else {
            return Ok(false);
        };
        let mask = u16::from_le_bytes(cell[..2].try_into()?);
        Ok(self
            .data
            .inventory
            .item(0, jewel.slot)
            .is_some_and(|item| item.id == jewel.id && item.additional > 0)
            && assets
                .equipped_catalog()?
                .1
                .jewels
                .get(&jewel.id)
                .is_some_and(|j| j.mask & mask != 0)
            && cell[2..] != jewel.id.to_le_bytes())
    }
}
