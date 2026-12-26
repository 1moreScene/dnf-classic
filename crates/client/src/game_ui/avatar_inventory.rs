//! 常驻 1 装扮栏。所有图标从 EQU/STK 读取，使用实际槽号发送请求。
use super::{GameUi, IRDWindow, WindowKind, item_info::ItemAddress, window};
use crate::{
    assets::Assets,
    font::Font,
    layout,
    scene::{EventKind, Scene, UiEvent},
    tabs::Tab,
};
use anyhow::Result;
use dnf_protocol::avatar::{Cell, Command};
use dnf_pvf::ui::{
    Control, Parameters,
    parameters::Button,
};

// 969D56 和 969D67 按 EQU 部位读取两张坐标表。
const X: [i32; 9] = [172, 139, 205, 172, 172, 205, 139, 139, 205];
const Y: [i32; 9] = [70, 70, 70, 104, 138, 138, 104, 138, 104];

/// 两张原底图均为三列三行，旧格框内含韩文。保留外围及列间的原图，包括下沿穿过格缝的纹样。
pub(super) fn background(
    scene: &mut Scene,
    assets: &mut Assets,
    name: &str,
    path: &str,
    frame: i32,
    [x, y]: [i32; 2],
    [left, top, side]: [i32; 3],
) -> Result<()> {
    let [width, height] = assets.sprite(path, frame)?.canvas;
    let step = X[0] - X[1];
    let h = Y[4] - Y[0] + side;
    let right = left + step * 2 + side;
    let bottom = top + h;
    for (suffix, clip) in [
        ("", [0, 0, width, top]),
        (":left", [0, top, left, h]),
        (":gap-left", [left + side, top, step - side, h]),
        (":gap-right", [left + step + side, top, step - side, h]),
        (":right", [right, top, width - right, h]),
        (":bottom", [0, bottom, width, height - bottom]),
    ] {
        let id = layout::image(scene, assets, &format!("{name}{suffix}"), path, frame, [x, y])?;
        scene.set_image_clip(id, Some(clip))?;
    }
    // 两帧行间的每个像素都是 0x80000000，按列统一绘制，避免重复混合格缝。
    for column in 0..3 {
        let base = layout::image(
            scene,
            assets,
            &format!("{name}:grid:{column}"),
            layout::COMMON,
            129,
            [x + left + column * step, y + top],
        )?;
        scene.set_image_clip(base, Some([0, 0, side, h]))?;
        scene.set_alpha(base, 0x80)?;
    }
    Ok(())
}

/// 按原格框中心放置物品栏格底，只为空位绘制编号文字。图标与鼠标命中仍用各窗口原坐标。
pub(super) fn worn_slot(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &Font,
    group: &str,
    slot: u8,
    [x, y]: [i32; 2],
    empty: bool,
) -> Result<()> {
    super::item_inventory::slot_background(
        scene,
        assets,
        &format!("{group}:avatar-worn-slot:{slot}"),
        [x, y],
    )?;
    if empty {
        scene.add_control(
            Control::new(
                format!("{group}:avatar-worn-label:{slot}"),
                [x, y + (30 - font.height) / 2],
                Parameters::Text(dnf_pvf::ui::TextStyle {
                    string_id: super::cash_shop::part_string_id(slot)?,
                    width: 30,
                    alignment: 1,
                    bold: false,
                    outline: false,
                    line_limit: 1,
                    // 两张原底图的部位文字均为 ARGB FF4D4B42。
                    rgba: [0x4d, 0x4b, 0x42, 0xff],
                }),
            )?,
            assets,
        )?;
    }
    Ok(())
}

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
        status: Option<&super::PlayerStatus<'_>>,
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
        const IMAGE: &str = "interface/newiteminventory.img";
        if pet {
            layout::image(scene, assets, "inventory:decoration:12", IMAGE, 12, [x - 3, y + 40])?;
        } else {
            // NewItemInventory 第 11 帧中九个 32×32 格框的外接矩形。
            background(
                scene, assets, "inventory:decoration:11", IMAGE, 11,
                [x - 3, y + 40], [139, 27, 32],
            )?;
        }
        for (i, dx, dy) in [(14, -4, 35), (13, -4, 356)] {
            layout::image(
                scene,
                assets,
                &format!("inventory:decoration:{i}"),
                IMAGE,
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
            if !pet {
                // 旧框从图标左上偏移 (-3,-3) 开始，32×32 缩至 30×30 时四边各收一像素。
                worn_slot(
                    scene, assets, font, "inventory", slot as u8,
                    [position[0] - 2, position[1] - 2], item.is_none(),
                )?;
            }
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
                IMAGE,
                18,
                [x + 5, y + 148],
            )?;
            // 96A285..96A2B2 取 +1A0 的 Rest，推进 ANI 后以脚点绘制全部装备层。
            crate::appearance::AppearanceMotion::add_rest_preview(
                scene,
                assets,
                character,
                "inventory:preview",
                [x + 65, y + 177],
            )?;
        } else {
            super::item_inventory::currencies(scene, assets, font, [x, y + 41], &self.data, status)?;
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
            super::item_inventory::slot_background(
                scene,
                assets,
                &format!("inventory:{group}-slot:{slot}"),
                [position[0] - 1, position[1] - i32::from(pet)],
            )?;
            let mut item = scene.items.visible_item(&self.data, space, slot).map(|i| i.into_owned());
            if !pet
                && space == 0
                && let Some(window) = &self.inventory.inlay
            {
                item = item.and_then(|mut i| {
                    i.additional = i.additional.saturating_sub(window.reserved(slot));
                    (i.additional > 0).then_some(i)
                });
            }
            let item = item.as_ref();
            if let Some(i) = item {
                let name = format!("inventory:{group}-item:{slot}");
                if pet {
                    super::item_inventory::item_icon(scene, assets, &name, i.id, position)?;
                } else {
                    button(scene, assets, &name, i.id, position)?;
                }
            }
            scene.item_slot(frame.first, position, context, space, slot, item);
            if pet {
                scene.draw_disjoint_selection(assets, space, slot, item, position)?;
            }
        }
        if !pet {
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
        // 96A6CC 的 114 只到下箭头的顶边。BC57A0 给轨道留 101 像素，
        // 公共 VScroll 的总高还包含下箭头，绘制、拖动和命中使用同一边界。
        let height = 114 + assets.sprite(layout::COMMON, 22)?.canvas[1];
        layout::vertical_scroll(scene, assets, &format!("inventory:{group}-scroll"),
            [x, y + scroll_y, 240, height], rows - 4, row)?;
        frame.finish(scene, w.handle.generation, self.manager.focused(w.handle))
    }

    /// 968850 在装扮页右键释放时先检查 Shift；成功打开 157 时自动切换至徽章页。
    pub(crate) fn avatar_events(
        &mut self,
        assets: &Assets,
        events: &[UiEvent],
        scene: &mut Scene,
    ) -> Result<Option<Command>> {
        let Some(handle) = self.manager.find(WindowKind::Resident(1)) else {
            return Ok(None);
        };
        for e in events
            .iter()
            .filter(|e| e.window_generation == Some(handle.generation))
        {
            if let EventKind::ItemDropped {
                source,
                destination,
            } = e.kind
            {
                return self.avatar_drop(assets, source, destination);
            }
            let touch = if scene.touch_controls && let EventKind::ItemRightClicked(source) = e.kind
                && self.avatar_cell(source.space, source.slot).id == source.id {
                Some(source)
            } else { None };
            if scene.touch_controls && e.name == "inventory:touch-inlay" && matches!(e.kind, EventKind::Clicked)
                && self.inventory.avatar_page == 0
                && let Some(source) = scene.items.touch_selected.filter(|a| a.space == 1)
            {
                let bag = self.avatar_cell(1, source.slot);
                if source.id == bag.id && self.open_emblem(assets, bag)? {
                    scene.audio.play("CLICK_BUTTON1");
                }
                // 镶嵌是独立操作。没有有效孔位时不回落到穿戴路径。
                return Ok(None);
            }
            if touch.is_none() && !matches!(e.kind, EventKind::RightClicked) {
                continue;
            }
            if let Some(slot) = touch.filter(|a| a.space == 3 && a.slot < 9).map(|a| a.slot)
                .or(e.name.strip_prefix("inventory:worn:").map(str::parse).transpose()?) {
                let equipped = self.avatar_cell(3, slot);
                if equipped.id != 0 {
                    return Ok(self.unequip(equipped, 105));
                }
            }
            if self.inventory.avatar_page == 0
                && let Some(slot) = touch.filter(|a| a.space == 1).map(|a| a.slot)
                    .or(e.name.strip_prefix("inventory:avatar-item:").map(str::parse).transpose()?)
            {
                let bag = self.avatar_cell(1, slot);
                if bag.id == 0 {
                    continue;
                }
                if self.inventory.shift.contains(&true) && self.open_emblem(assets, bag)? {
                    scene.audio.play("CLICK_BUTTON1");
                    return Ok(None);
                }
                let slot = assets.equipped_catalog()?.get(bag.id)?.slot;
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
                                || item.minimum_level.is_some_and(|l| {
                                    u32::from(catalog.1.premium.equip_level(
                                        item.slot,
                                        c.level,
                                        self.data.premium_seconds(dnf_pvf::equipment::MONARCH) > 0,
                                    )) < l
                                })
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
}
