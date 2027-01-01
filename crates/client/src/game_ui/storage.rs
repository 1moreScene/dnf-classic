//! CNRDStorageWindow 个人金库。物品由会话列表持有，窗口仅保存滚动位置。
use crate::global::window::{IsPopupWindowOpened, OpenPopupWindow, SetEnableControl};
use super::{
    GameUi, IRDWindow, WindowKind, guild_storage::Contents, item_info::ItemAddress, item_inventory::item_icon, window,
};
use crate::{assets::Assets, font::Font, layout, scene::Scene};
use anyhow::{Context, Result};
use dnf_game::inventory;
use dnf_protocol::avatar::Command;

/// CFC750 的档位名称与房间 NPC 共用。
pub(crate) fn name(assets: &Assets, tier: u16) -> Result<&str> {
    let id = [0x488, 0x489, 0x19e1, 0x48a, 0x19e2, 0x19e3, 0x48b, 0x15c2][usize::from(tier)];
    assets.strings.getStr(id)
}

/// A285A4 按档位选择窗口行数，非标准旧存档也保留实际可见格数。
fn dimensions(capacity: u16) -> (u16, i32) {
    let tier = inventory::cargo_tier(capacity)
        .unwrap_or_else(|| capacity.saturating_sub(8).div_ceil(16).min(7));
    (
        tier,
        if tier < 4 {
            10 + 5 * i32::from(tier)
        } else {
            26
        },
    )
}

impl GameUi {
    /// 只允许可见的个人金库改变右键动作。
    pub(crate) fn storage_open(&self) -> bool {
        IsPopupWindowOpened(&self.manager, 24)
    }

    /// A26A10 贴齐底边、滚至首行并打开物品栏。
    pub(crate) fn open_storage(&mut self) -> Result<()> {
        let Some(capacity) = self.data.inventory.cargo_capacity else {
            return Ok(());
        };
        let (_, rows) = dimensions(capacity);
        if self.storage_open() {
            return Ok(());
        }
        self.open_storage_contents(Contents::Personal, rows)
    }

    /// 两种仓库共用窗口和物品栏。公会快照不会写入个人金库的空间 2。
    pub(super) fn open_storage_contents(&mut self, contents: Contents, rows: i32) -> Result<()> {
        self.close_npc()?;
        self.inventory.storage_contents = contents;
        self.inventory.storage_scroll = 0;
        self.inventory.storage_action = None;
        if self.manager.find(WindowKind::Resident(0)).is_none() {
            self.close_emblem()?;
            self.manager.open(WindowKind::Resident(0), [334, 40])?;
        }
        OpenPopupWindow(&mut self.manager, 24, [50, 400 - rows * 13])?;
        Ok(())
    }

    /// 与金库一同打开的物品栏在关闭时退出，换区不延续旧窗口。
    pub(crate) fn close_storage(&mut self) -> Result<()> {
        if let Some(handle) = self.manager.find(WindowKind::Popup(24)) {
            self.inventory.storage_action = None;
            self.inventory.storage_contents = Contents::Personal;
            self.cancel_stack_number();
            self.manager.close(handle)?;
            if let Some(bag) = self.manager.find(self.inventory_kind()) {
                self.manager.close(bag)?;
            }
            self.manager.proc();
        }
        Ok(())
    }

    /// A26A75 和 A26B14 只在实际切换可见性时播放开关声。
    pub(crate) fn storage_sound(&self, scene: &mut Scene, before: bool) {
        let open = self.storage_open();
        if open != before {
            let diamond = !self.guild_storage_open() && self.data.inventory.cargo_capacity == Some(120);
            scene.audio.play(match (open, diamond) {
                (true, false) => "SAFE_OPEN",
                (false, false) => "SAFE_CLOSE",
                (true, true) => "SAFE_DIA_OPEN",
                (false, true) => "SAFE_DIA_CLOSE",
            });
        }
    }

    /// A28540 每行八格，最多显示六十四个真实槽，滚动单位为整行。
    pub(super) fn storage_window(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        window: &IRDWindow,
    ) -> Result<()> {
        let shared = match self.inventory.storage_contents {
            Contents::Personal => None,
            _ => Some(self.data.guild_storage.as_ref().context("missing guild storage")?),
        };
        let capacity = shared.map(|s| s.capacity).or(self.data.inventory.cargo_capacity)
            .context("missing storage capacity")?;
        let (tier, rows) = if shared.is_some() {
            (0, self.inventory.storage_contents.rows(capacity))
        } else {
            dimensions(capacity)
        };
        let [x, y] = window.position;
        let focused = self.manager.focused(window.handle);
        let title = match self.inventory.storage_contents {
            Contents::Personal => name(assets, tier)?,
            Contents::Guild => assets.strings.getStr(21590)?,
            Contents::Log => assets.strings.getStr(21599)?,
        }.to_owned();
        let decoration = match tier {
            0 | 1 => 0,
            2 | 3 => 1,
            4..=6 => 2,
            _ => 3,
        };
        let frame = window::frame_with_decoration(
            scene,
            assets,
            font,
            window,
            window::FrameStyle {
                name: "game-window:storage",
                cells: [21, rows],
                accessory: 0,
                title: &title,
            },
            focused,
            Some(("interface/newwindowui/storagewindowtitle.img", decoration)),
        )?;
        if self.inventory.storage_contents == Contents::Log {
            self.guild_storage_log(scene, assets, font, [x, y])?;
            return frame.finish(scene, window.handle.generation, focused);
        }
        let max = usize::from(capacity.div_ceil(8).saturating_sub(8));
        let start = self.inventory.storage_scroll.min(max);
        let dx = if max == 0 { 6 } else { 2 };
        let bag = shared.map(|s| &s.items).or_else(|| self.data.inventory.spaces.get(&2))
            .context("missing storage list")?;
        for n in 0..i32::from(capacity.min(64)) {
            let slot = (start * 8 + n as usize) as u16;
            if slot >= capacity {
                break;
            }
            let pos = [x + dx + 30 * (n % 8), y + 18 + 30 * (n / 8)];
            layout::image(
                scene,
                assets,
                &format!("storage:slot:{slot}"),
                layout::COMMON,
                57,
                [pos[0] - 1, pos[1] - 1],
            )?;
            let item = bag.get(&slot);
            if let Some(item) = item {
                item_icon(scene, assets, &format!("storage:item:{slot}"), item.id, pos)?;
            }
            // A27EC9 向 42 号说明窗传入上下文 7。
            scene.item_slot(frame.first, pos, 7, 2, slot, item);
        }
        scene.item_route(frame.first, 2, None, assets.equipped_catalog()?);
        if max > 0 {
            layout::vertical_scroll(
                scene,
                assets,
                "storage:scroll",
                [x + 2, y + 18, 249, 240],
                max.try_into()?,
                start,
            )?;
        }
        if let Some(snapshot) = shared {
            self.guild_storage_footer(scene, assets, font, [x, y], snapshot)?;
            return frame.finish(scene, window.handle.generation, focused);
        }
        let footer = y + 18 + 30 * i32::from(capacity.min(64).div_ceil(8));
        let image = "interface/newwindowui/storagewindow.img";
        layout::image(scene, assets, "storage:footer", image, 0, [x, footer])?;
        let slots = assets
            .strings
            .getStr(0x546c)?
            .replacen("%d", &bag.len().to_string(), 1)
            .replacen("%d", &capacity.to_string(), 1);

        let weight = assets.strings.getStr(0x5265)?.to_owned();
        for (suffix, text, offset) in [("count", slots, 9), ("weight", weight, 35)] {
            layout::text(
                scene,
                assets,
                font,
                &format!("storage:{suffix}"),
                &text,
                [x + 10, footer + offset, 226, 16],
                [230, 200, 155, 255],
            )?;
        }
        let pos = [x + 39, footer + 35];
        if capacity == 8 {
            let catalog = assets.equipped_catalog()?;
            let grams = bag.values().try_fold(0i32, |sum, i| -> Result<_> {
                Ok(sum.saturating_add(inventory::item_grams(catalog, i.id, i.additional)?))
            })?;
            let bar = layout::image(scene, assets, "storage:weight-track", image, 2, pos)?;
            let fill = layout::image(scene, assets, "storage:weight-fill", image, 1, pos)?;
            let gauge = super::hud::GaugeValue {
                current: grams,
                maximum: inventory::INITIAL_CARGO_LIMIT,
            };
            scene.set_image_clip(fill, Some([0, 0, gauge.extent(123), 10]))?;
            let values = [gauge.current, gauge.maximum].map(|n| f64::from(n) / 1000.);
            scene.register_help_text(
                bar,
                [0, 0, 123, 10],
                [61, 0],
                crate::help::format_numbers(assets.strings.getStr(0x48e)?, &values)?,
            )?;
        } else {
            layout::image(scene, assets, "storage:unlimited", image, 3, pos)?;
        }
        layout::numbered_button(
            scene,
            assets,
            font,
            "storage:sort",
            0x5264,
            [x + 171, footer + 1],
            90,
        )?;
        let upgrade = layout::numbered_button(
            scene,
            assets,
            font,
            "storage:upgrade",
            0x541c,
            [x + 171, footer + 29],
            90,
        )?;
        SetEnableControl(scene, upgrade, inventory::cash_shop::cargo_offer(Some(capacity)).is_some())?;
        let bottom = y + rows * 13 - 23;
        layout::numbered_button(
            scene,
            assets,
            font,
            "storage:deposit",
            0x546a,
            [x + 69, bottom],
            12,
        )?;
        layout::numbered_button(
            scene,
            assets,
            font,
            "storage:withdraw",
            0x546b,
            [x + 126, bottom],
            12,
        )?;
        frame.finish(scene, window.handle.generation, focused)
    }

    /// A27D68 按物品原分栏自动取出。指定格拖动和右键共享实例校验，等待通知后刷新图标。
    pub(super) fn storage_move(
        &mut self,
        assets: &Assets,
        src: ItemAddress,
        destination: Option<ItemAddress>,
        pointer: [i32; 2],
        selected: Option<u32>,
    ) -> Result<Option<Command>> {
        let catalog = assets.equipped_catalog()?;
        let inv = &self.data.inventory;
        let Some(item) = inv.item(src.space, src.slot).filter(|i| i.id == src.id) else {
            return Ok(None);
        };
        let Some(rule) = inventory::cargo_item(catalog, &assets.pvf, src.id) else {
            if catalog
                .1
                .stackables
                .get(&src.id)
                .is_some_and(|s| s.kind == "[quest]")
            {
                self.inventory_notice(assets, 0x48d)?;
            }
            return Ok(None);
        };
        let from = src.space;
        if from != 2 && !rule.accepts(from, src.slot) {
            return Ok(None);
        }
        let to = destination.map_or(if from == 2 { rule.space } else { 2 }, |v| v.space);
        let capacity = inv.cargo_capacity.context("missing cargo capacity")?;
        let Some(target) = rule.cargo_target(to, capacity) else {
            return Ok(None);
        };
        let Some(bag) = inv.spaces.get(&to) else {
            return Ok(None);
        };
        let mut maximum = if target.stackable { item.additional } else { 1 };
        if from == 2 && to != 2 {
            maximum = maximum.min(target.remaining_capacity(src.id, bag.values()));
            if maximum == 0 {
                self.inventory_notice(assets, 6222)?;
                return Ok(None);
            }
        }
        let swap = destination.is_some_and(|dest| from == to && dest.id != 0 && dest.id != src.id);
        if let Some(dst) = destination
            && (!target.accepts(to, dst.slot)
                || self.avatar_cell(to, dst.slot).id != dst.id
                || (from == to && src.slot == dst.slot)
                || (from != to && dst.id != 0 && (!target.stackable || dst.id != src.id)))
        {
            return Ok(None);
        }
        if maximum > 1 && !swap && selected.is_none() {
            self.inventory.stack_number = Some(super::stack_number::CNRDStackNumberSet {
                action: super::stack_number::StackAction::Storage(src, destination),
                pointer,
                maximum,
                text: maximum.to_string(),
            });
            return Ok(None);
        }
        let amount = selected.unwrap_or(maximum);
        if amount == 0 || amount > maximum {
            return Ok(None);
        }
        if to == 2 && from != 2 {
            let excess = inventory::cargo_excess(catalog, capacity, bag.values(), src.id, amount)?;
            if excess > 0 {
                let msg = assets
                    .strings
                    .getStr(0x48c)?
                    .replace("%.3f", &format!("{:.3}", excess as f64 / 1000.));
                self.chatting.system_notice(16, msg);
                return Ok(None);
            }
        }
        let dst = if let Some(dst) = destination {
            self.avatar_cell(to, dst.slot)
        } else {
            let Some(plan) = inventory::try_plan(&target, item, amount, bag)? else {
                self.inventory_notice(assets, 0x4a42)?;
                return Ok(None);
            };
            self.avatar_cell(to, plan[0].slot)
        };
        let amount = if from == to && (!target.stackable || swap) {
            0
        } else {
            amount
        };
        Ok(Some(Command::Cargo {
            from,
            source: self.avatar_cell(from, src.slot),
            to,
            destination: dst,
            amount,
        }))
    }
}
