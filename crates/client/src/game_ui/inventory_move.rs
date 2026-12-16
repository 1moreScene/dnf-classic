//! 975400、974D40 的普通装备穿脱和物品换位；快捷栏仍是主背包实体槽。
use super::{GameUi, WindowKind, item_info::ItemAddress};
use crate::{
    assets::Assets,
    characters::Modal,
    scene::{EventKind, UiEvent},
};
use anyhow::Result;
use dnf_game::{inventory, skill::SkillCollection};
use dnf_protocol::avatar::{Cell, Command};

impl GameUi {
    /// 488B3F..488BED：右键、双向拖动、解封确认都按部位、角色资格、净化和封装顺序检查。
    pub(crate) fn inventory_events(
        &mut self,
        assets: &Assets,
        events: &[UiEvent],
        scene: &mut crate::scene::Scene,
        skills: &SkillCollection,
        modal: &mut Option<Modal>,
    ) -> Result<Option<Command>> {
        if self.inventory.inlay.is_some() {
            return self.emblem_events(assets, scene, events, modal);
        }
        let confirmed = self.manager.find(WindowKind::Popup(40)).is_some();
        let command = self.inventory_command(assets, scene, events)?;
        let Some(Command::Equip { bag, equipped }) = &command else {
            return Ok(command);
        };
        if bag.id == 0 {
            return Ok(command);
        }
        let catalog = assets.equipped_catalog()?;
        let (Some(equipment), Some(character), Some(item)) = (
            catalog.0.get(&bag.id),
            self.data.current.as_ref(),
            self.data
                .inventory
                .item(0, bag.slot)
                .filter(|i| i.id == bag.id),
        ) else {
            return Ok(None);
        };
        if inventory::check_worn(equipment, equipped.slot, character.job, character.level).is_err()
            || !inventory::meets_required_skill(equipment, |index| {
                Ok(skills.skills.get(&index).map(|skill| skill.levels().level))
            })?
        {
            return Ok(None);
        }
        if inventory::is_unpurified(item.enhance_type) {
            *modal = Some(Modal::Notice {
                message: assets.strings.getStr(0x4ac1)?.to_owned(),
            });
            return Ok(None);
        }
        if !confirmed
            && item.sealed != 0
            && catalog
                .item_info(&assets.pvf, item.id)?
                .value("[attach type]")
                == "[sealing]"
        {
            self.inventory.seal_remove = Some(*bag);
            self.manager
                .open(WindowKind::Popup(40), scene.pointer.unwrap_or([320, 240]))?;
            return Ok(None);
        }
        Ok(command)
    }

    /// 释放端点从当前会话重新取物品，只生成待检查的移动请求。
    fn inventory_command(
        &mut self,
        assets: &Assets,
        scene: &mut crate::scene::Scene,
        events: &[UiEvent],
    ) -> Result<Option<Command>> {
        if let Some(handle) = self.manager.find(WindowKind::Popup(40)) {
            for event in events.iter().filter(|event| {
                event.window_generation == Some(handle.generation)
                    && matches!(event.kind, EventKind::Clicked)
            }) {
                if matches!(
                    event.name.as_str(),
                    "seal:accept" | "seal:cancel" | "seal:close"
                ) {
                    let pending = self.inventory.seal_remove.take();
                    self.manager.close(handle)?;
                    self.manager.proc();
                    if event.name == "seal:accept"
                        && let Some(bag) = pending
                    {
                        let slot = assets.equipped_catalog()?.get(bag.id)?.slot;
                        if self.avatar_cell(0, bag.slot) == bag {
                            return Ok(Some(Command::Equip {
                                bag,
                                equipped: self.avatar_cell(3, slot.into()),
                            }));
                        }
                    }
                }
            }
            return Ok(None);
        }
        self.inventory.seal_remove = None;
        for event in events {
            if let Some(generation) = event.window_generation {
                let valid = [0, 1, 2]
                    .into_iter()
                    .filter_map(|i| self.manager.find(WindowKind::Resident(i)))
                    .any(|handle| handle.generation == generation);
                if !valid {
                    continue;
                }
            }
            match event.kind {
                EventKind::ItemDropped {
                    source,
                    destination,
                } if source.space == 0
                    || source.space == 7
                    || (source.space == 3 && source.slot >= 9) =>
                {
                    let from = self.avatar_cell(source.space, source.slot);
                    let to = self.avatar_cell(destination.space, destination.slot);
                    if from.id == 0 || from.id != source.id || to.id != destination.id {
                        continue;
                    }
                    if source.space == destination.space && from.slot != to.slot {
                        let catalog = assets.equipped_catalog()?;
                        let accepts = |cell: Cell, slot| -> Result<bool> {
                            Ok(cell.id == 0
                                || dnf_game::inventory::destination(catalog, &assets.pvf, cell.id)?
                                    .accepts(source.space, slot))
                        };
                        if accepts(from, to.slot)? && accepts(to, from.slot)? {
                            return Ok(Some(Command::Swap {
                                space: source.space,
                                source: from,
                                destination: to,
                            }));
                        }
                    } else if source.space == 0
                        && destination.space == 3
                        && (9..19).contains(&to.slot)
                    {
                        return Ok(Some(Command::Equip {
                            bag: from,
                            equipped: to,
                        }));
                    } else if source.space == 3
                        && destination.space == 0
                        && (9..41).contains(&to.slot)
                    {
                        return Ok(Some(Command::Equip {
                            bag: to,
                            equipped: from,
                        }));
                    }
                }
                EventKind::ItemRightClicked(source) => {
                    if let Some(command) = self.equipment_click(assets, source)? {
                        return Ok(Some(command));
                    }
                }
                _ => {}
            }
        }
        self.avatar_events(assets, events, scene)
    }

    /// 9A9C00、9A9DB0 复用公共十四列消息框、454 正文和 5398/5399 按钮。
    pub(super) fn seal_window(
        &self,
        scene: &mut crate::scene::Scene,
        assets: &mut Assets,
        font: &mut crate::font::Font,
        window: &super::IRDWindow,
    ) -> Result<()> {
        use crate::{dialog, layout};
        use anyhow::Context;
        let item = self
            .inventory
            .seal_remove
            .context("missing sealed equipment")?;
        let fields = assets.equipped_catalog()?.item_info(&assets.pvf, item.id)?;
        let name = assets.script_text(
            fields
                .field("[name]")
                .and_then(|f| f.text.as_ref())
                .context("missing equipment name")?,
        )?;
        let message = assets.strings.getStr(0x454)?.replacen("%s", &name, 1);
        let lines = layout::lines(font, &message, 144)?;
        let rows = i32::try_from(lines.len())? + 4;
        let height = rows * 13;
        let [px, py] = window.position;
        let position = [
            (px - 55).clamp(0, 640 - 14 * 12),
            (py + 15 - height).clamp(0, (480 - height).max(0)),
        ];
        scene.begin_modal();
        let title = assets.strings.getStr(21080)?.to_owned();
        let [x, y, width, height] = dialog::frame_at(
            scene,
            assets,
            font,
            &title,
            [14, rows],
            position,
            "seal:close",
        )?;
        for (i, line) in lines.iter().enumerate() {
            layout::text(
                scene,
                assets,
                font,
                &format!("seal:message:{i}"),
                line,
                [x + 10, y + 18 + i as i32 * 13, 144, 13],
                [255; 4],
            )?;
        }
        for (name, string, dx) in [("seal:accept", 0x5398, 25), ("seal:cancel", 0x5399, 86)] {
            layout::numbered_button(
                scene,
                assets,
                font,
                name,
                string,
                [x + dx, y + height - 23],
                12,
            )?;
        }
        scene.register_window(
            scene.id(scene.modal_start)?,
            window.handle.generation,
            [x, y, width, height],
            [0; 4],
            true,
        )
    }

    /// 486720 升序查找装备分栏的空位，背包已满时不发送卸下命令。
    fn equipment_empty_slot(&self) -> Option<Cell> {
        (9..41)
            .find(|&slot| self.data.inventory.item(0, slot).is_none())
            .map(|slot| Cell { slot, id: 0 })
    }

    /// 974D40 右键穿脱复用同一条背包与穿戴空间的命令。
    fn equipment_click(&self, assets: &Assets, source: ItemAddress) -> Result<Option<Command>> {
        let cell = self.avatar_cell(source.space, source.slot);
        if cell.id == 0 || cell.id != source.id {
            return Ok(None);
        }
        if source.space == 3 && (9..19).contains(&cell.slot) {
            return Ok(self.equipment_empty_slot().map(|bag| Command::Equip {
                bag,
                equipped: cell,
            }));
        }
        if source.space == 0
            && (9..41).contains(&cell.slot)
            && let Some(equipment) = assets.equipped_catalog()?.0.get(&cell.id)
        {
            return Ok(Some(Command::Equip {
                bag: cell,
                equipped: self.avatar_cell(3, equipment.slot.into()),
            }));
        }
        Ok(None)
    }
}
