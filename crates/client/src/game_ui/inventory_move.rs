//! 975400、974D40 的普通装备穿脱和物品换位；快捷栏仍是主背包实体槽。
use crate::global::window::{IsPopupWindowOpened, OpenPopupWindow};
use dnf_game::global::skill::GetSkill;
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

#[cfg(test)]
#[path = "inventory_move/gunner_switch_test.rs"]
mod gunner_switch;

/// A42FAF 和 449CC4 共用设置表的六个快捷物品动作。
pub(super) const ITEM_ACTIONS: std::ops::Range<usize> = 32..38;

/// 右键和快捷键返回同一种操作，移动与使用分别等待各自频道回复。
pub(crate) enum InventoryCommand {
    Move(Command),
    Exchange(dnf_protocol::exchange::Command),
    Creature(dnf_protocol::creature::Command),
    Use(Cell),
    Booster(Cell),
    Disguise(Cell, dnf_pvf::equipment::DisguiseItem),
    Lottery(Cell, u16, dnf_pvf::equipment::LotteryRule),
    Megaphone(dnf_protocol::chat::Megaphone),
    IncreaseStatus(Cell, bool),
    GuildExperience(Cell),
    GuildStorage(dnf_protocol::guild::storage::Action),
    Discard(dnf_protocol::inventory::Material, inventory::DiscardKind),
}

impl GameUi {
    /// 58A1F2 读取本人公开身份。触屏操作区和桌面发包前都检查同一份变身与首堆。
    pub(super) fn disguise_source(
        &self,
        id: u32,
        slot: u16,
        item: &dnf_pvf::equipment::Stackable,
    ) -> Option<Cell> {
        if item.disguise.is_none()
            || self.personal.profile.disguise != dnf_protocol::town::Disguise::None
            || self.data.item_lock(0, slot).is_some()
        {
            return None;
        }
        inventory::permanent_item_source(&self.data, id, item)
    }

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
        self.inventory.alt.fill(false);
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
        if self.exchange.open() {
            return Ok(None);
        }
        // 同栏手动换位不得把锁定物品挤到另一格。穿脱时锁随实例迁移。
        if events.iter().any(|e| matches!(e.kind, EventKind::ItemDropped { source, destination }
            if source.space == destination.space && [source, destination].iter()
                .any(|s| self.data.item_lock(s.space, s.slot).is_some())))
        {
            return Ok(None);
        }
        if self.inventory.inlay.is_some() {
            return Ok(self.emblem_events(assets, scene, events, modal)?.map(InventoryCommand::Move));
        }
        let confirmed = IsPopupWindowOpened(&self.manager, 40);
        let tower = player.skill_environment.tower_consumables_only;
        let command =
            self.inventory_command(assets, scene, events, quick_use, dungeon.is_none(), tower, now)?;
        if let Some(InventoryCommand::Use(cell)) = &command {
            let catalog = assets.equipped_catalog()?;
            if let Some(stk) = catalog.1.stackables.get(&cell.id)
                && let Some(item) = stk.disguise
            {
                if dungeon.is_some() || player.runtime.hp.dead {
                    return Ok(None);
                }
                return Ok(self.disguise_source(cell.id, cell.slot, stk)
                    .map(|source| InventoryCommand::Disguise(source, item)));
            }
            if let Some(mut command) = dnf_protocol::chat::Megaphone::from_item(cell.id, cell.slot) {
                if !player.runtime.hp.dead
                    && let Some(stk) = catalog.1.stackables.get(&cell.id)
                    && let Some(source) = inventory::permanent_item_source(&self.data, cell.id, stk)
                {
                    command.slot = source.slot;
                    return Ok(Some(InventoryCommand::Megaphone(command)));
                }
                return Ok(None);
            }
            let guild_book = assets.guild_rules()?.book_experience(cell.id).is_some();
            if let Some(stk) = catalog.1.stackables.get(&cell.id)
                && ((guild_book && stk.kind == "[etc]") || inventory::permanent_item(cell.id, stk)
                    || (dungeon.is_none() && stk.cera_voucher.is_some()))
            {
                if player.runtime.hp.dead {
                    return Ok(None);
                }
                let Some(source) = inventory::increase_status_source(&self.data, cell.id, stk, cell.slot) else {
                    return Ok(None);
                };
                let growth = inventory::permanent_growth(cell.id, stk);
                // 489129 直接把当前槽写入命令 32，副本内也能在阵亡前补充。
                if growth.is_some_and(|(effect, _)| effect.is_revival_coin()) {
                    return Ok(Some(InventoryCommand::IncreaseStatus(source, false)));
                }
                let town_potion = stk.kind == "[expert town potion]";
                if dungeon.is_some() {
                    // 47D96E 非城镇返回 0，类型 11 才进入 5AAD32 的提示。
                    if town_potion {
                        return Ok(None);
                    }
                    self.inventory_notice(assets, 0x4b1)?;
                    scene.audio.play("RECIPE_NOTICE");
                    return Ok(None);
                }
                if guild_book {
                    return Ok(Some(InventoryCommand::GuildExperience(source)));
                }
                if matches!(growth, Some((dnf_protocol::inventory::IncreaseEffect::SkillReset, _))) {
                    *modal = Some(Modal::LetheItem { slot: source.slot, item: source.id });
                    return Ok(None);
                }
                // 5AAC90 先调 47F700 播放使用音，再以首堆槽号发送命令。
                if let Some(tag) = &stk.use_wav {
                    scene.audio.play(tag);
                }
                return Ok(Some(InventoryCommand::IncreaseStatus(source, town_potion)));
            }
            if let Some(stk) = catalog.1.stackables.get(&cell.id)
                && (stk.booster.is_some() || stk.lottery_window().is_some())
            {
                let Some(character) = self.data.current.as_ref() else {return Ok(None)};
                let lottery = stk.lottery_window();
                if dungeon.is_some() && lottery.is_some() {
                    self.chatting.system_notice(20, assets.strings.getStr(1202)?.to_owned());
                    scene.audio.play("RECIPE_NOTICE");
                    return Ok(None);
                }
                if dungeon.is_some() || player.runtime.hp.dead
                    || !stk.meets_level_and_enabled(player.runtime.level.into())
                    || stk.usable_jobs.get(character.job as usize) != Some(&true)
                {
                    return Ok(None);
                }
                // A05360 的预览和使用资格共用同一次读表，轮播不在每帧重新解析 STK。
                let lottery = if let Some(window) = lottery {
                    if stk.expiration_date.is_some_and(|t| t > 0 && i64::from(t) <= inventory::unix_seconds()) {
                        return Ok(None);
                    }
                    let Ok(rule) = dnf_pvf::equipment::LotteryRule::read(catalog, &assets.pvf, cell.id)
                        else { return Ok(None) };
                    Some((window, rule))
                } else {
                    if inventory::booster_info(catalog, &assets.pvf, cell.id, inventory::unix_seconds()).is_err() {
                        return Ok(None);
                    }
                    None
                };
                if !inventory::InventoryWeight::calculate(catalog, &self.data, &player.runtime.attributes)?.can_open() {
                    self.chatting.system_notice(20, assets.strings.getStr(0x4b3)?.to_owned());
                    scene.audio.play("RECIPE_NOTICE");
                    return Ok(None);
                }
                // 58A574 以编号重查主背包首格，快捷栏与右键走同一条路径。
                let first = self.data.inventory.first_stack(cell.id);
                if let Some(item) = first && self.data.item_lock(0, item.slot).is_none() {
                    if let Some((window, rule)) = lottery {
                        return Ok(Some(InventoryCommand::Lottery(Cell { slot: item.slot, id: item.id }, window, rule)));
                    }
                    scene.audio.play("GIFT_OPEN");
                    return Ok(Some(InventoryCommand::Booster(Cell {slot:item.slot,id:item.id})));
                }
                return Ok(None);
            }
            if cell.id == dnf_protocol::avatar::AVATAR_DRILL {
                if dungeon.is_some() {
                    self.inventory_notice(assets, 0x4b1)?;
                } else if self.data.item_lock(0, cell.slot).is_none()
                    && catalog.1.stackables[&cell.id].meets_level_and_enabled(player.runtime.level.into())
                {
                    self.open_drill()?;
                }
                return Ok(None);
            }
            if inventory::is_kaleido(assets.equipped_catalog()?, cell.id) {
                if dungeon.is_some() {
                    self.inventory_notice(assets, 0x4b1)?;
                } else {
                    self.open_item_box()?;
                }
                return Ok(None);
            }
            if dungeon.is_none() || player.runtime.hp.dead
                || !assets.equipped_catalog()?.1.stackables.get(&cell.id)
                    .is_some_and(|s| s.usable_in_room(cell.id, player.runtime.level.into(), dnf_game::inventory::unix_seconds(), tower))
            {
                return Ok(None);
            }
        }
        let equipped = match &command {
            Some(InventoryCommand::Move(Command::Equip { bag, equipped })) => {
                if bag.id != 0
                    && !self.can_equip(assets, scene, &player.runtime.skills, modal, *bag, *equipped, confirmed)?
                {
                    return Ok(None);
                }
                equipped
            }
            // 488BF4..488D31 在穿戴资格及解封之后共用副本部位冷却和动作判断。
            Some(InventoryCommand::Move(Command::Move { equipped, .. }))
                if (19..=22).contains(&equipped.slot) => {
                    if player.runtime.hp.dead {
                        return Ok(None);
                    }
                    equipped
                }
            _ => return Ok(command),
        };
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
        // 488CB0…488CF0 在部位冷却之后检查当前动作，主动穿入、替换和卸下共用此入口。
        if dungeon.is_some() && !player.can_change_equipment(equipped.slot) {
            self.chatting.system_notice(16, assets.strings.getStr(0x19f)?.to_owned());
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
        if inventory::check_worn(
            equipment,
            equipped.slot,
            character.job,
            catalog.1.premium.equip_level(
                equipment.slot,
                character.level,
                self.data.premium_seconds(dnf_pvf::equipment::MONARCH) > 0,
            ),
        )
        .is_err()
            || !inventory::meets_equip_requirements(equipment, item.durability, |index| {
                Ok(GetSkill(skills, index).map(|skill| skill.levels().level))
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
            OpenPopupWindow(&mut self.manager, 40, scene.pointer.unwrap_or([320, 240]))?;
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
        tower: Option<bool>,
        now: i32,
    ) -> Result<Option<InventoryCommand>> {
        if let Some((action, handle)) = self.creature_popup() {
            return self.creature_confirmation(assets, scene, events, action, handle, town);
        }
        self.inventory.creature_action = None;
        if self.confirming_discard() || events.iter().any(|e| matches!(e.kind, EventKind::ItemDiscarded(_))) {
            return self.discard_events(assets, scene, events, !town);
        }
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
        if events.iter().any(|e| e.name == "inventory:sort" && matches!(e.kind, EventKind::Clicked)) {
            return Ok(Some(InventoryCommand::Move(Command::Sort { space: 0 })));
        }
        if town && self.storage_open() && quick_use.is_none() {
            for event in events {
                let (from, to) = match event.kind {
                    EventKind::Clicked if event.name == "storage:sort" && !self.guild_storage_open() => {
                        return Ok(Some(InventoryCommand::Move(Command::Sort { space: 2 })));
                    }
                    EventKind::ItemPicked(source)
                        if (self.guild_storage_open() && source.space == 1 &&
                            self.inventory.storage_action == Some(crate::cursor::CursorAction::Deposit)) || matches!(
                            (self.inventory.storage_action, source.space),
                            (Some(crate::cursor::CursorAction::Deposit), 0 | 7)
                                | (Some(crate::cursor::CursorAction::Withdraw), 2)
                        ) =>
                    {
                        scene.cancel_item_drag();
                        (source, None)
                    }
                    EventKind::ItemRightClicked(source) if matches!(source.space, 0 | 2 | 7)
                        || (source.space == 1 && self.guild_storage_open()) => {
                        (source, None)
                    }
                    EventKind::ItemDropped {
                        source,
                        destination,
                    } if source.space == 2 || destination.space == 2 => (source, Some(destination)),
                    _ => continue,
                };
                if let Some(generation) = event.window_generation
                    && !self.manager.visible().any(|w| {
                        w.handle.generation == generation
                            && matches!(w.kind, WindowKind::Popup(24) | WindowKind::Resident(_))
                    })
                {
                    continue;
                }
                self.inventory.storage_action = None;
                if self.guild_storage_open() {
                    return Ok(self.guild_storage_move(assets, from, to, scene.pointer.unwrap_or_default(), None)?
                        .map(InventoryCommand::GuildStorage));
                }
                return Ok(self
                    .storage_move(assets, from, to, scene.pointer.unwrap_or_default(), None)?
                    .map(InventoryCommand::Move));
            }
        }
        if let Some(slot) = quick_use {
            return self.use_item(
                assets, scene, now, town, tower,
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
                    if source.space == 7 || (source.space == 3 && from.slot >= 19) {
                        match (source.space, destination.space) {
                            (7, 3) => return self.creature_move(assets, scene, from, to),
                            (3, 7) => return self.creature_move(assets, scene, to, from),
                            (7, 7) => {}
                            _ => continue,
                        }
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
                EventKind::ItemRightClicked(source) if source.space == 7
                    || source.space == 3 && (19..=22).contains(&source.slot) =>
                {
                    return self.use_item(assets, scene, now, town, tower, source);
                }
                EventKind::ItemRightClicked(source) => {
                    if let Some(command) = self.use_item(assets, scene, now, town, tower, source)? {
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

    /// 9A8B10、9A9C00 复用十四列消息框和 5398/5399 按钮，分别读取丢弃或解封正文。
    pub(super) fn inventory_confirmation(
        &self,
        scene: &mut crate::scene::Scene,
        assets: &mut Assets,
        font: &mut crate::font::Font,
        window: &super::IRDWindow,
    ) -> Result<()> {
        use crate::{dialog, layout};
        use anyhow::Context;
        if window.kind==WindowKind::Popup(49){
            if matches!(&self.npc.recipe,Some((dnf_protocol::production::Production::Expert{..}|dnf_protocol::production::Production::Compound{..},_))){
                self.compound_window(scene,assets,font,window)?;
                if self.npc.amount.is_none(){return Ok(())}
            }
            if let Some(text)=&self.npc.amount{
                return super::stack_number::CNRDStackNumberSet::amount_dialog(scene,assets,font,window.position,text,window.handle.generation);
            }
        }else if window.kind==WindowKind::Popup(188){
            let (_,ms)=self.npc.making.context("missing production clock")?;
            return self.expert_progress(scene,assets,font,window,ms);
        }
        let (prefix, message, offset) = if window.kind == WindowKind::Popup(32) {
            ("learn", self.learn_message(assets)?, 55)
        } else if window.kind == WindowKind::Popup(142) {
            ("travel", assets.strings.getStr(19054)?.to_owned(), 55)
        } else if window.kind == WindowKind::Popup(100) {
            ("vending",self.vending_message(assets)?,55)
        } else if window.kind == WindowKind::Popup(155) {
            ("convert", assets.strings.getStr(42051)?.to_owned(), 55)
        } else if window.kind == WindowKind::Popup(41) {
            ("gift", self.gift_message(assets)?, 55)
        } else if window.kind == WindowKind::Popup(84) {
            ("upgrade", self.upgrade_message(assets)?, 55)
        } else if window.kind == WindowKind::Popup(49) {
            ("production", self.production_message(assets)?, 55)
        } else if matches!(window.kind, WindowKind::Popup(34 | 35)) {
            ("trade", self.trade_message(assets)?, 55)
        } else if window.kind == WindowKind::Popup(37) {
            // 9A9AF4 / 9A9B19 单件带装备名，全修带实际变化数，9A9B82 横向偏移 55。
            let quote = self.npc.repair.as_ref().context("missing repair quote")?;
            let message = if quote.target.slot == u16::MAX {
                assets
                    .strings
                    .getStr(1105)?
                    .replacen("%d", &quote.changes.len().to_string(), 1)
            } else {
                let id = quote.changes.first().context("missing repair item")?.id;
                let name = assets.script_text(
                    assets.equipped_catalog()?.0[&id]
                        .name
                        .as_ref()
                        .context("missing equipment name")?,
                )?;
                assets.strings.getStr(1104)?.replacen("%s", &name, 1)
            };
            (
                "repair",
                message.replacen("%d", &quote.cost.to_string(), 1),
                55,
            )
        } else {
            let (prefix, id, string, amount, offset) = if window.kind == WindowKind::Popup(36) {
                let row = self.inventory.discard.as_ref().context("missing discard")?;
                let stack = assets
                    .equipped_catalog()?
                    .1
                    .stackables
                    .contains_key(&row.id);
                (
                    "discard",
                    row.id,
                    if stack { 0x3bd } else { 0x3bc },
                    row.amount,
                    110,
                )
            } else {
                let (item, string) = if let Some((action, _)) = self.creature_popup() {
                    (action.source(), if action.hatch() { 0x8a0 } else { 0x454 })
                } else {
                    (self.inventory.seal_remove.context("missing sealed equipment")?, 0x454)
                };
                ("seal", item.id, string, 1, 55)
            };
            let fields = assets.equipped_catalog()?.item_info(&assets.pvf, id)?;
            let name = assets.script_text(
                fields
                    .field("[name]")
                    .and_then(|f| f.text.as_ref())
                    .context("missing equipment name")?,
            )?;
            let message = assets
                .strings
                .getStr(string)?
                .replacen("%s", &name, 1)
                .replacen("%d", &amount.to_string(), 1);
            // 落地同样经过手指确认，复用物品名与数量行，不展示仅适用于永久销毁的警告。
            let message = if prefix == "discard" && self.inventory.discard_kind == Some(dnf_game::inventory::DiscardKind::Drop) {
                format!("{}？", message.lines().next().unwrap_or_default())
            } else { message };
            (prefix, message, offset)
        };
        if scene.touch_controls && prefix == "seal" && self.creature_popup().is_some() {
            return self.touch_creature_popup(scene, assets, font, window, Some(&message));
        }
        let lines = layout::lines(font, &message, 144)?;
        let rows = i32::try_from(lines.len())? + 4;
        let height = rows * 13;
        let [px, py] = window.position;
        let position = [
            (px - offset).clamp(0, 640 - 14 * 12),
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
            &format!("{prefix}:close"),
        )?;
        for (i, line) in lines.iter().enumerate() {
            layout::text(
                scene,
                assets,
                font,
                &format!("{prefix}:message:{i}"),
                line,
                [x + 10, y + 18 + i as i32 * 13, 144, 13],
                [255; 4],
            )?;
        }
        for (name, string, dx) in [("accept", 0x5398, 25), ("cancel", 0x5399, 86)] {
            layout::numbered_button(
                scene,
                assets,
                font,
                &format!("{prefix}:{name}"),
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
        town: bool,
        tower: Option<bool>,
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
        if matches!(source.space, 0 | 7)
            && let Some(stk) = assets.equipped_catalog()?.1.stackables.get(&cell.id)
        {
            // 48A400 先过 +45C。塔内禁用品不弹冷却提示，也不进入后续使用分支。
            if !dnf_pvf::equipment::meets_tower_item_limit(cell.id, tower) {
                return Ok(None);
            }
            // 48A4B4 在背包与快捷键分支共用。冷却拒绝不触发 +68C，也不发起 STK 使用事务。
            if self.stackable_cool_times.cooling(cell.id, stk.cool_time, now) {
                self.chatting
                    .system_notice(23, assets.strings.getStr(0x1a0)?.to_owned());
                scene.audio.play("ALERT_1");
            } else if source.space == 7 {
                return self.creature_item(assets, scene, source, town);
            } else if (stk.disguise.is_some() || stk.cera_voucher.is_some() || stk.projectile.is_some() || dnf_game::global::status::IsItemRecover(stk) || stk.consumable.is_some() || stk.booster.is_some() || stk.lottery_window().is_some()
                || dnf_protocol::chat::Megaphone::from_item(cell.id, cell.slot).is_some()
                || inventory::permanent_item(cell.id, stk)
                || (stk.kind == "[etc]" && assets.guild_rules()?.book_experience(cell.id).is_some())
                || cell.id == dnf_protocol::avatar::AVATAR_DRILL
                || inventory::is_kaleido(assets.equipped_catalog()?, cell.id))
                && self.data.inventory.item(0, cell.slot).is_some_and(|item| item.additional > 0)
                && inventory::destination(assets.equipped_catalog()?, &assets.pvf, cell.id)?.accepts(0, cell.slot)
            {
                return Ok(Some(InventoryCommand::Use(cell)));
            }
            return Ok(None);
        }
        if source.space == 7 || source.space == 3 && (19..=22).contains(&source.slot) {
            return self.creature_item(assets, scene, source, town);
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
