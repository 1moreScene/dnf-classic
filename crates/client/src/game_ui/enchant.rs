//! 个人附魔及覆盖确认。使用现有背包、窗口管理器、词条与频道快照，预览不改动物品。
use crate::global::window::{IsPopupWindowOpened, OpenPopupWindow, SetEnableControl};
use super::{GameUi, IRDWindow, WindowKind};
use crate::{
    assets::Assets,
    dialog,
    font::Font,
    layout,
    scene::{ControlId, EventKind, Scene, UiEvent},
};
use anyhow::{Context, Result};
use dnf_game::inventory::EnchantPlan;
use dnf_protocol::enchant::{Reply, Request};

#[derive(Clone, Debug)]
pub(super) struct PersonalEnchant {
    recipe: u32,
    pending: Option<EnchantPlan>,
}

impl GameUi {
    /// 关闭 141 与 142，离开库存或更换角色后不得复用上一次选中的装备。
    pub(crate) fn close_enchant(&mut self) -> Result<()> {
        if self.inventory.enchant.take().is_some() || IsPopupWindowOpened(&self.manager, 141) {
            for id in [142, 141] {
                if let Some(handle) = self.manager.find(WindowKind::Popup(id)) {
                    self.manager.close(handle)?;
                }
            }
            self.manager.proc();
        }
        Ok(())
    }

    /// 常驻侧被替换时，回收无法再选卡或选装备的窗口。
    pub(crate) fn sync_enchant_windows(&mut self) -> Result<()> {
        if IsPopupWindowOpened(&self.manager, 141)
            && (self.manager.find(WindowKind::Resident(0)).is_none()
                || (self.inventory.enchant.is_none()
                    && self.manager.find(WindowKind::Resident(23)).is_none()))
        {
            self.close_enchant()?;
        }
        Ok(())
    }

    /// 41E479 先区分请求是否受理，再看本次概率是否成功。
    pub(crate) fn enchant_reply(&mut self, assets: &Assets, reply: Reply) -> Result<()> {
        let id = match reply {
            Reply::Learned => 0xac59,
            Reply::Attempt { success: true, .. } => 0x4a44,
            Reply::Attempt { success: false, .. } => 0x4a45,
            Reply::Rejected(0x17) => 0x4a4d,
            Reply::Rejected(0x15) => 0x4a4e,
            Reply::Rejected(_) => 0x4a4f,
        };
        self.inventory_notice(assets, id)
    }

    /// 仅已学配方且背包中有对应卡片时允许从附魔列表进入装备选择。
    pub(super) fn has_enchant_card(&self, assets: &Assets, recipe: u32) -> Result<bool> {
        let table = &assets.equipped_catalog()?.1.enchanter;
        let Some(&[_, card, _]) = table.items.get(&recipe) else {
            return Ok(false);
        };
        Ok(self.data.expert_recipes.contains(&recipe)
            && table.cards.contains_key(&card)
            && self.material_count(assets, card)? > 0)
    }

    /// 右键背包卡片与附魔列表复用选卡流程，确认前不提交。
    pub(super) fn select_enchant_card(&mut self, recipe: u32) -> Result<()> {
        self.close_enchant()?;
        OpenPopupWindow(&mut self.manager, 141, [42, 88])?;
        self.inventory.enchant = Some(PersonalEnchant {
            recipe,
            pending: None,
        });
        self.inventory.page = 0;
        Ok(())
    }

    /// 个人附魔入口使用背包的右键事件。选卡后按已学配方匹配背包装备，确认时重新检查整份计划。
    pub(crate) fn enchant_events(
        &mut self,
        assets: &Assets,
        events: &[UiEvent],
        town: bool,
    ) -> Result<(bool, Option<Request>)> {
        let skip = (false, None);
        let handled = (true, None);
        if self.inventory.inlay.is_some() || IsPopupWindowOpened(&self.manager, 40) {
            return Ok(skip);
        }
        if self.inventory.enchant.is_some()
            && (!town || self.manager.find(WindowKind::Resident(0)).is_none())
        {
            self.close_enchant()?;
            return Ok(handled);
        }
        if self.inventory.enchant.is_none()
            && let Some(h) = self.manager.find(WindowKind::Popup(141))
            && events.iter().any(|e| {
                e.name == "enchant:close"
                    && matches!(e.kind, EventKind::Clicked)
                    && e.window_generation == Some(h.generation)
            })
        {
            self.close_enchant()?;
            return Ok(handled);
        }
        if self.inventory.enchant.is_none()
            && !events
                .iter()
                .any(|e| matches!(e.kind, EventKind::ItemRightClicked(_)))
        {
            return Ok(skip);
        }
        let Some(current) = self.data.current.as_ref() else {
            return Ok(skip);
        };
        let (job, exp) = (current.expert_job, current.expert_experience);
        let catalog = assets.equipped_catalog()?;
        let table = &catalog.1.enchanter;
        for e in events {
            if matches!(e.kind, EventKind::Clicked) && e.name.starts_with("enchant:") {
                let confirm = self
                    .inventory
                    .enchant
                    .as_ref()
                    .is_some_and(|w| w.pending.is_some());
                let kind = WindowKind::Popup(if confirm { 142 } else { 141 });
                if !self
                    .manager
                    .find(kind)
                    .is_some_and(|h| Some(h.generation) == e.window_generation)
                {
                    continue;
                }
                let plan = self
                    .inventory
                    .enchant
                    .as_ref()
                    .and_then(|w| w.pending.clone());
                self.close_enchant()?;
                if e.name == "enchant:accept"
                    && let Some(plan) = plan
                    && self.data.expert_recipes.contains(&plan.recipe)
                    && EnchantPlan::prepare(
                        catalog,
                        &self.data.inventory,
                        plan.recipe,
                        plan.slot,
                        exp,
                    )
                    .as_ref()
                        == Some(&plan)
                {
                    return Ok((
                        true,
                        Some(Request::Personal {
                            recipe: plan.recipe,
                            slot: plan.slot,
                        }),
                    ));
                }
                return Ok(handled);
            }
            if IsPopupWindowOpened(&self.manager, 142) {
                continue;
            }
            let EventKind::ItemRightClicked(cell) = e.kind else {
                continue;
            };
            if cell.space != 0
                || self
                    .manager
                    .find(WindowKind::Resident(0))
                    .is_none_or(|h| e.window_generation.is_some_and(|g| g != h.generation))
            {
                continue;
            }
            let Some(item) = self
                .data
                .inventory
                .item(0, cell.slot)
                .filter(|i| i.id == cell.id)
            else {
                continue;
            };
            if table.recipes.contains_key(&item.id) {
                if !town {
                    self.inventory_notice(assets, 0x4a41)?;
                } else if self.data.expert_recipes.contains(&item.id) {
                    self.inventory_notice(assets, 0xac47)?;
                } else if job != 1 || !table.can_learn(item.id, exp) {
                    self.inventory_notice(assets, 0xac48)?;
                } else {
                    return Ok((true, Some(Request::Learn { slot: cell.slot })));
                }
                return Ok(handled);
            }
            if table.cards.contains_key(&item.id) {
                if !town {
                    self.inventory_notice(assets, 0x4a41)?;
                    return Ok(handled);
                }
                if job != 1 {
                    self.inventory_notice(assets, 0xac48)?;
                    return Ok(handled);
                }
                let Some(recipe) = self
                    .data
                    .expert_recipes
                    .iter()
                    .copied()
                    .find(|id| table.items.get(id).is_some_and(|row| row[1] == item.id))
                else {
                    self.inventory_notice(assets, 44130)?;
                    return Ok(handled);
                };
                self.select_enchant_card(recipe)?;
                return Ok(handled);
            }
            if let Some(w) = &mut self.inventory.enchant
                && let Some(equ) = catalog.0.get(&item.id)
            {
                let card = table.items[&w.recipe][1];
                if !table.cards[&card].slots.contains(&equ.slot) {
                    self.inventory_notice(assets, 0x4a4c)?;
                } else if let Some(plan) =
                    EnchantPlan::prepare(catalog, &self.data.inventory, w.recipe, item.slot, exp)
                {
                    w.pending = Some(plan);
                    OpenPopupWindow(&mut self.manager, 142, [42, 88])?;
                } else {
                    self.inventory_notice(assets, 44076)?;
                }
                return Ok(handled);
            }
        }
        Ok((self.inventory.enchant.is_some(), None))
    }

    /// 共用 98FEC0 拼窗和 9BBE37 的覆盖提示，所有物品名从对应脚本文本读取。
    pub(super) fn enchant_window(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        window: &IRDWindow,
    ) -> Result<()> {
        let Some(w) = &self.inventory.enchant else {
            // A385A0。尚未选卡时保留装备槽和说明，两段就绪动画都不启动。
            let title = assets.strings.getStr(21295)?.to_owned();
            let focused = self.manager.focused(window.handle);
            let frame = super::window::frame(
                scene,
                assets,
                font,
                window,
                super::window::FrameStyle {
                    name: "enchant",
                    cells: [19, 9],
                    accessory: 0,
                    title: &title,
                },
                focused,
            )?;
            let [x, y] = window.position;
            layout::image(
                scene,
                assets,
                "enchant:base",
                "interface/newwindowui/new2enchantwindow.img",
                8,
                [x, y],
            )?;
            let document = dnf_pvf::ui::Document::parse(
                &assets.pvf.read("ui/expertjob/new2enchanttoolforself.ui")?,
            )?;
            for mut control in document.controls {
                if !matches!(control.name.as_str(), "equipment slot" | "equipment text") {
                    continue;
                }
                let slot = control.name == "equipment slot";
                control.name = format!("enchant:{}", control.name);
                control.position[0] += x;
                control.position[1] += y;
                let id = scene.add_control(control, assets)?;
                if slot {
                    SetEnableControl(scene, id, false)?;
                }
            }
            return frame.finish(scene, window.handle.generation, focused);
        };
        let confirm = window.kind == WindowKind::Popup(142);
        if confirm != w.pending.is_some() {
            return Ok(());
        }
        let catalog = assets.equipped_catalog()?;
        let table = &catalog.1.enchanter;
        let name = |id| -> Result<String> {
            let f = catalog.item_info(&assets.pvf, id)?;
            assets.script_text(
                f.field("[name]")
                    .and_then(|f| f.text.as_ref())
                    .context("missing enchant item name")?,
            )
        };
        let mut labels = vec![name(table.items[&w.recipe][1])?];
        if let Some(plan) = &w.pending {
            labels.push(name(plan.equipment)?);
            let prompt = if plan.previous != 0 { 0x4a52 } else { 0x4a4b };
            labels.push(assets.strings.getStr(prompt)?.to_owned());
            let chance = match plan.rate[1] {
                100 => 0xac5a,
                70 => 0xac5b,
                50 => 0xac5c,
                _ => anyhow::bail!("unknown EXJ chance"),
            };
            labels.push(format!(
                "{} {}",
                assets.strings.getStr(0x4a5c)?,
                assets.strings.getStr(chance)?
            ));
        } else {
            labels.push(assets.strings.getStr(44136)?.to_owned());
        }
        let mut lines = Vec::new();
        for label in labels {
            lines.extend(layout::lines(font, &label, 192)?);
        }
        let rows = i32::try_from(lines.len())? + 5;
        let first = ControlId(scene.document().controls.len());
        if confirm {
            scene.begin_modal();
        }
        let title = assets.strings.getStr(44131)?.to_owned();
        let [x, y, width, height] = dialog::popup_frame(
            scene,
            assets,
            font,
            &title,
            [18, rows],
            window.position,
            "enchant:close",
            "enchant:window",
            self.manager.focused(window.handle),
        )?;
        for (i, line) in lines.iter().enumerate() {
            layout::text(
                scene,
                assets,
                font,
                &format!("enchant:line:{i}"),
                line,
                [x + 12, y + 18 + i as i32 * 13, 192, 13],
                [255; 4],
            )?;
        }
        let left = x + (width - 2 * 57 + 1) / 2;
        if confirm {
            layout::numbered_button(
                scene,
                assets,
                font,
                "enchant:accept",
                0x5398,
                [left, y + height - 23],
                12,
            )?;
        }
        layout::numbered_button(
            scene,
            assets,
            font,
            "enchant:cancel",
            0x5399,
            [
                if confirm {
                    left + 57
                } else {
                    x + (width - 57) / 2
                },
                y + height - 23,
            ],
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
