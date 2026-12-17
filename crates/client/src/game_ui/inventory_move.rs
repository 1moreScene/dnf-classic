//! 975400、974D40 的普通装备穿脱和物品换位；快捷栏仍是主背包实体槽。
use super::{GameUi, WindowKind, item_info::ItemAddress};
use crate::{
    assets::Assets,
    characters::Modal,
    scene::{EventKind, UiEvent},
};
use anyhow::Result;
use dnf_game::{inventory, skill::SkillCollection};
use dnf_protocol::{
    avatar::{Cell, Command},
    inventory::{EQUIPMENT_SLOTS, QUICK_ITEM_SLOTS, equipment_bag_slot},
};

/// A42FAF 和 449CC4 共用设置表的六个快捷物品动作。
pub(super) const ITEM_ACTIONS: std::ops::Range<usize> = 32..38;

/// 右键和快捷键返回同一种操作，移动与使用分别等待各自频道回复。
pub(crate) enum InventoryCommand {
    Move(Command),
    Use(Cell),
}

impl GameUi {
    /// 44F593、A51010 按账户设置 32～37 取按下沿，同帧只处理首格。
    pub(crate) fn item_key(&mut self, key: &str, down: bool) -> bool {
        let Some(action) = super::options::index(key)
            .and_then(|k| self.options.current.keys.action(k))
            .filter(|a| ITEM_ACTIONS.contains(a))
        else {
            return false;
        };
        let index = action - ITEM_ACTIONS.start;
        let held = std::mem::replace(&mut self.inventory.item_keys[index], down);
        if down && !held {
            let slot = QUICK_ITEM_SLOTS.start + index as u16;
            self.inventory.quick_use = Some(self.inventory.quick_use.map_or(slot, |s| s.min(slot)));
        }
        true
    }

    /// 失焦和改键不保留上一次设备的按住状态或尚未消费的按下沿。
    pub(crate) fn clear_item_keys(&mut self) {
        self.inventory.item_keys.fill(false);
        self.inventory.quick_use = None;
    }

    /// 4887C0 第二次移动等首条回执与库存增量生效，再核对原来源和刚腾出的快捷格。
    pub(crate) fn finish_item_move(&mut self, accepted: bool) -> Option<Command> {
        let command = self.inventory.after_move.take()?;
        if accepted
            && let Command::Swap {
                space,
                source,
                destination,
            } = &command
            && self.avatar_cell(*space, source.slot) == *source
            && self.avatar_cell(*space, destination.slot) == *destination
        {
            return Some(command);
        }
        None
    }

    /// 488B3F..488BED：右键、双向拖动、解封确认都按部位、角色资格、净化和封装顺序检查。
    pub(crate) fn inventory_events(
        &mut self,
        assets: &Assets,
        events: &[UiEvent],
        scene: &mut crate::scene::Scene,
        player: &mut dnf_game::jobs::player::PlayerCharacter,
        modal: &mut Option<Modal>,
        quick_use: Option<u16>,
        dungeon: Option<&dnf_game::character::equipment::EquipmentCoolTimes>,
        now: i32,
    ) -> Result<Option<InventoryCommand>> {
        if self.inventory.inlay.is_some() {
            return Ok(self.emblem_events(assets, scene, events, modal)?.map(InventoryCommand::Move));
        }
        let confirmed = self.manager.find(WindowKind::Popup(40)).is_some();
        let command =
            self.inventory_command(assets, scene, events, quick_use, dungeon.is_none(), now)?;
        if let Some(InventoryCommand::Use(cell)) = &command {
            if dungeon.is_none() || player.runtime.hp.dead
                || !assets.equipped_catalog()?.1.stackables.get(&cell.id)
                    .is_some_and(|s| s.usable_in_dungeon(cell.id, player.runtime.level.into(), dnf_game::inventory::unix_seconds()))
            {
                return Ok(None);
            }
        }
        let Some(InventoryCommand::Move(Command::Equip { bag, equipped })) = &command else {
            return Ok(command);
        };
        if bag.id != 0
            && !self.can_equip(assets, scene, &player.runtime.skills, modal, *bag, *equipped, confirmed)?
        {
            return Ok(None);
        }
        // 488BED 在解封确认之后检查，卸下时以当前穿戴物所属的部位计时。
        if let Some(times) = dungeon
            && times.cooling(equipped.slot, now)
        {
            self.chatting
                .system_notice(16, assets.strings.getStr(0x19e)?.to_owned());
            player.runtime.resources.alert();
            player.runtime.resources.cool_time_failure();
            return Ok(None);
        }
        Ok(command)
    }

    /// 穿入需要核对资格、净化和封装，卸下到空格不受这些条件限制。
    fn can_equip(
        &mut self,
        assets: &Assets,
        scene: &mut crate::scene::Scene,
        skills: &SkillCollection,
        modal: &mut Option<Modal>,
        bag: Cell,
        equipped: Cell,
        confirmed: bool,
    ) -> Result<bool> {
        let catalog = assets.equipped_catalog()?;
        let (Some(equipment), Some(character), Some(item)) = (
            catalog.0.get(&bag.id),
            self.data.current.as_ref(),
            self.data
                .inventory
                .item(0, bag.slot)
                .filter(|i| i.id == bag.id),
        ) else {
            return Ok(false);
        };
        if inventory::check_worn(equipment, equipped.slot, character.job, character.level).is_err()
            || !inventory::meets_required_skill(equipment, |index| {
                Ok(skills.skills.get(&index).map(|skill| skill.levels().level))
            })?
        {
            return Ok(false);
        }
        if inventory::is_unpurified(item.enhance_type) {
            *modal = Some(Modal::Notice {
                message: assets.strings.getStr(0x4ac1)?.to_owned(),
            });
            return Ok(false);
        }
        if !confirmed
            && item.sealed != 0
            && catalog
                .item_info(&assets.pvf, item.id)?
                .value("[attach type]")
                == "[sealing]"
        {
            self.inventory.seal_remove = Some(bag);
            self.manager
                .open(WindowKind::Popup(40), scene.pointer.unwrap_or([320, 240]))?;
            return Ok(false);
        }
        Ok(true)
    }

    /// 释放端点从当前会话重新取物品，只生成待检查的移动请求。
    fn inventory_command(
        &mut self,
        assets: &Assets,
        scene: &mut crate::scene::Scene,
        events: &[UiEvent],
        quick_use: Option<u16>,
        town: bool,
        now: i32,
    ) -> Result<Option<InventoryCommand>> {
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
                            return Ok(Some(InventoryCommand::Move(Command::Equip {
                                bag,
                                equipped: self.avatar_cell(3, slot.into()),
                            })));
                        }
                    }
                }
            }
            return Ok(None);
        }
        self.inventory.seal_remove = None;
        if let Some(slot) = quick_use {
            return self.use_item(
                assets, scene, now,
                ItemAddress {
                    space: 0,
                    slot,
                    id: self.avatar_cell(0, slot).id,
                },
            );
        }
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
                        if !accepts(from, to.slot)? {
                            continue;
                        }
                        if accepts(to, from.slot)? {
                            return Ok(Some(InventoryCommand::Move(Command::Swap {
                                space: source.space,
                                source: from,
                                destination: to,
                            })));
                        }
                        // A46335..A463C5 跨页覆盖快捷格时先把原物品移回所属页首个空位。
                        if source.space == 0
                            && QUICK_ITEM_SLOTS.contains(&to.slot)
                            && let Some(slot) = inventory::destination(catalog, &assets.pvf, to.id)?
                                .slots
                                .find(|&s| self.data.inventory.item(0, s).is_none())
                        {
                            self.inventory.after_move = Some(Command::Swap {
                                space: 0,
                                source: from,
                                destination: Cell {
                                    slot: to.slot,
                                    id: 0,
                                },
                            });
                            return Ok(Some(InventoryCommand::Move(Command::Swap {
                                space: 0,
                                source: to,
                                destination: Cell { slot, id: 0 },
                            })));
                        }
                    } else if source.space == 0
                        && destination.space == 3
                        && equipment_bag_slot(from.slot)
                        && (9..19).contains(&to.slot)
                    {
                        return Ok(Some(InventoryCommand::Move(Command::Equip {
                            bag: from,
                            equipped: to,
                        })));
                    } else if source.space == 3
                        && destination.space == 0
                        && equipment_bag_slot(to.slot)
                    {
                        return Ok(Some(InventoryCommand::Move(Command::Equip {
                            bag: to,
                            equipped: from,
                        })));
                    }
                }
                EventKind::ItemRightClicked(source) => {
                    if let Some(command) = self.use_item(assets, scene, now, source)? {
                        return Ok(Some(command));
                    }
                }
                _ => {}
            }
        }
        if town {
            Ok(self.avatar_events(assets, events, scene)?.map(InventoryCommand::Move))
        } else {
            Ok(None)
        }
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
        let mut slots = EQUIPMENT_SLOTS;
        slots
            .find(|&slot| self.data.inventory.item(0, slot).is_none())
            .map(|slot| Cell { slot, id: 0 })
    }

    /// 974D8D、A510A3、4D1220 都经 48A720 按当前实例分派，不按快捷格推断物品类型。
    fn use_item(
        &mut self,
        assets: &Assets,
        scene: &mut crate::scene::Scene,
        now: i32,
        source: ItemAddress,
    ) -> Result<Option<InventoryCommand>> {
        let cell = self.avatar_cell(source.space, source.slot);
        if cell.id == 0 || cell.id != source.id {
            return Ok(None);
        }
        if source.space == 3 && (9..19).contains(&cell.slot) {
            return Ok(self.equipment_empty_slot().map(|bag| Command::Equip {
                bag,
                equipped: cell,
            }).map(InventoryCommand::Move));
        }
        if source.space == 0
            && let Some(stk) = assets.equipped_catalog()?.1.stackables.get(&cell.id)
        {
            // 48A4B4 在背包与快捷键分支共用。冷却拒绝不触发 +68C，也不发起 STK 使用事务。
            if self.stackable_cool_times.cooling(cell.id, stk.cool_time, now) {
                self.chatting
                    .system_notice(23, assets.strings.getStr(0x1a0)?.to_owned());
                scene.audio.play("ALERT_1");
            } else if (stk.recovery.is_some() || stk.consumable.is_some())
                && self.data.inventory.item(0, cell.slot).is_some_and(|item| item.additional > 0)
                && inventory::destination(assets.equipped_catalog()?, &assets.pvf, cell.id)?.accepts(0, cell.slot)
            {
                return Ok(Some(InventoryCommand::Use(cell)));
            }
            return Ok(None);
        }
        if source.space == 0 && equipment_bag_slot(cell.slot) {
            let Some(equipment) = assets.equipped_catalog()?.0.get(&cell.id) else {
                return Ok(None);
            };
            return Ok(Some(InventoryCommand::Move(Command::Equip {
                bag: cell,
                equipped: self.avatar_cell(3, equipment.slot.into()),
            })));
        }
        Ok(None)
    }
}
