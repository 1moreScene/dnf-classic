//! 970420、971A50 的宠物物品栏，19 号槽与个人信息共用 A0AE80 的预览和状态条。
use super::{
    GameUi, IRDWindow, InventoryCommand, WindowHandle, WindowKind,
    item_info::{self, ItemAddress},
};
use crate::{
    assets::Assets,
    font::Font,
    global::window::OpenPopupWindow,
    help::{HelpAnchor, format_numbers},
    layout,
    scene::{EventKind, Scene, UiEvent},
};
use anyhow::{Context, Result};
use dnf_game::inventory::{self, CreatureConsumable};
use dnf_protocol::{
    avatar::{Cell, Command as Move},
    creature::{Command, Record},
    inventory::{ARTIFACT_SLOTS, CREATURE_CONSUMABLE_SLOTS, CREATURE_SLOTS},
    player::PlayerData,
};
use dnf_pvf::{
    equipment::{CreatureGrowth, CreatureSkillInfo},
    names::{CreatureNameError, CreatureNameRules},
    ui::{Control, Parameters, parameters::Button},
};

/// 98 号窗绑定打开时的宠物实例，避免换入同种宠物后误用改名卡。
#[derive(Debug, Clone, Copy)]
pub(super) enum Action {
    Hatch(Cell),
    Wear(Cell, Cell),
    Rename(Cell, u32),
}

impl Action {
    /// 9A9CD0 的确认区分解封与孵化。
    pub(super) fn hatch(self) -> bool {
        matches!(self, Self::Hatch(_))
    }

    /// 取打开窗口时的真实物品格，确认时还需重查。
    pub(super) fn source(self) -> Cell {
        match self {
            Self::Hatch(cell) | Self::Wear(cell, _) | Self::Rename(cell, _) => cell,
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct Pending {
    handle: WindowHandle,
    action: Action,
    text: String,
}

/// CRE 的种类和 EQU 模板号是两个独立编号。
fn definition(assets: &Assets, item: u32) -> Result<Option<CreatureSkillInfo>> {
    let fields = assets.equipped_catalog()?.item_info(&assets.pvf, item)?;
    let Some(id) = fields.number("[creature species]") else {
        return Ok(None);
    };
    CreatureSkillInfo::load(&assets.pvf, id.try_into()?)
}

/// 44C919、44DDDF 的两重过滤与频道共用 4 号中文词条。只在改名确认时检查。
fn name_rules(assets: &Assets) -> Result<CreatureNameRules> {
    CreatureNameRules::load(&assets.pvf, &assets.chinese_strings("Strings/etc.txt")?)
}

/// 双击、右键和触屏使用同一份出战实例。权限书不接受普通限时物品。
pub(super) fn usable(assets: &Assets, data: &PlayerData, id: u32, town: bool) -> Result<bool> {
    let catalog = assets.equipped_catalog()?;
    if let Some(stack) = catalog.1.stackables.get(&id) {
        let (Some(kind), Some(pet)) = (CreatureConsumable::kind(id, stack), data.active_creature()) else {
            return Ok(false);
        };
        return Ok((town || kind != CreatureConsumable::Rename)
            && (kind == CreatureConsumable::Feed || data.item_lock(3, 19).is_none())
            && kind.permits(&catalog.item_info(&assets.pvf, id)?, pet.level, pet.trial()));
    }
    Ok(catalog.0.get(&id).is_some_and(|e| e.slot == 19)
        && catalog.item_info(&assets.pvf, id)?.number("[sub type]") == Some(1))
}

/// 530E20 以相邻阈值计算本级经验和跨度。530BB0、A09646 先截到千分位再求像素数。
pub(super) fn experience_tenths(record: &Record, rules: &CreatureGrowth) -> i32 {
    let Some(index) = usize::from(record.level).checked_sub(1) else {
        return 0;
    };
    let Some(&[base, next]) = rules.thresholds.get(index..=index + 1) else {
        return 0;
    };
    let progress = record.experience.clamp(base, next) - base;
    (u64::from(progress) * 1000 / u64::from(next - base)) as i32
}

/// 只在穿戴模板或经验改变时回查 EQU 和经验表，避免移动重绘每帧解包。
#[derive(Clone, Copy, Debug)]
pub(super) struct Hud {
    item: u32,
    progress: Option<(u8, u32)>,
    species: i32,
    width: i32,
}

/// A54754 → A46C50。底栏右侧按种类编号取头像，使用同一份本级经验及 65 像素裁剪。
pub(super) fn hud(
    scene: &mut Scene,
    assets: &mut Assets,
    data: &PlayerData,
    cache: &std::cell::Cell<Option<Hud>>,
) -> Result<()> {
    let Some(item) = item_info::worn(data, 19) else {
        cache.set(None);
        return Ok(());
    };
    let record = data.active_creature();
    let progress = record.map(|r| (r.level, r.experience));
    let hud = if let Some(hud) = cache
        .get()
        .filter(|h| h.item == item.id && h.progress == progress)
    {
        hud
    } else {
        let fields = assets.equipped_catalog()?.item_info(&assets.pvf, item.id)?;
        let Some(species) = fields.number("[creature species]").filter(|&v| v > 0) else {
            return Ok(());
        };
        let width = if let Some(record) = record {
            let value = experience_tenths(record, &CreatureGrowth::load(&assets.pvf)?);
            super::hud::interpolate(65, value, 1000)
        } else {
            0
        };
        let hud = Hud {
            item: item.id,
            progress,
            species,
            width,
        };
        cache.set(Some(hud));
        hud
    };
    const MAIN: &str = "interface/mainhud.img";
    layout::image(scene, assets, "hud:creature-frame", MAIN, 54, [551, 387])?;
    layout::image(
        scene,
        assets,
        "hud:creature-base",
        "interface/creature.img",
        29,
        [620, 395],
    )?;
    layout::image(
        scene,
        assets,
        "hud:creature-icon",
        "interface/creatureheadicon.img",
        hud.species - 1,
        [620, 395],
    )?;
    if hud.width > 0 {
        let id = layout::image(scene, assets, "hud:creature-exp", MAIN, 55, [556, 392])?;
        scene.set_image_clip(
            id,
            Some([0, 0, hud.width, assets.sprite(MAIN, 55)?.canvas[1]]),
        )?;
    }
    Ok(())
}

/// 534180 的恢复状态及 533804..533944 的绘制分支。单技能用满条，两段技能在 40 处衔接。
pub(crate) fn charge(elapsed: i32, [normal, extra]: [i32; 2], learned: bool) -> Option<(i32, i32)> {
    let total = normal.max(0).saturating_add(if learned { extra.max(0) } else { 0 });
    if elapsed >= total {
        return None;
    }
    charge_ring(elapsed, [normal, extra], learned)
}

/// 手机按钮在蓄满时保留完整外圈。头顶条仍按 5336E0 在蓄满时隐藏。
pub(crate) fn charge_ring(elapsed: i32, [normal, extra]: [i32; 2], learned: bool) -> Option<(i32, i32)> {
    let first = normal.max(0);
    let second = if learned { extra.max(0) } else { 0 };
    let elapsed = elapsed.clamp(0, first.saturating_add(second));
    let (frame, width) = match (first > 0, second > 0) {
        (true, true) if elapsed < first => (36, super::hud::interpolate(40, elapsed, first)),
        (true, true) => (
            36,
            40 + super::hud::interpolate(64 - 40, elapsed - first, second),
        ),
        (true, false) => (57, super::hud::interpolate(64, elapsed, first)),
        (false, true) => (58, super::hud::interpolate(64, elapsed, second)),
        (false, false) => return None,
    };
    Some((frame, width))
}

/// 532200 → 虚表 +3B0 在对象上方提交蓄气条。只在世界对象有实际恢复计时时调用。
pub(crate) fn draw_creature_charge(
    assets: &mut Assets,
    scene: &mut Scene,
    [x, y]: [i32; 2],
    height: i32,
    elapsed: i32,
    times: [i32; 2],
    learned: bool,
) -> Result<()> {
    let Some((frame, width)) = charge(elapsed, times, learned) else {
        return Ok(());
    };
    const IMAGE: &str = "interface/creature.img";
    let at = [x - 21, y - height - 5];
    let index = scene.states.len();
    layout::image(
        scene,
        assets,
        &format!("creature:charge-track:{index}"),
        IMAGE,
        35,
        at,
    )?;
    if width > 0 {
        let id = layout::image(
            scene,
            assets,
            &format!("creature:charge:{index}"),
            IMAGE,
            frame,
            [at[0] + 1, at[1] + 1],
        )?;
        scene.set_image_clip(
            id,
            Some([0, 0, width, assets.sprite(IMAGE, frame)?.canvas[1]]),
        )?;
    }
    Ok(())
}

/// 971A50 宠物物品栏的穿戴锚点，图标、命中区与穿戴连线共用。
pub(super) fn worn_position(slot: usize) -> [i32; 2] {
    [[7, 50], [205, 50], [205, 96], [205, 143]][slot - 19]
}

/// A0AE80 先绘制底部光圈及基本动作，再依等级显示三色装备连线。
pub(super) fn panel(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    data: &PlayerData,
    prefix: &str,
    window: &IRDWindow,
) -> Result<()> {
    // 971B77 只在物品栏上移 152 像素，个人信息页沿用原坐标。
    let [x, origin_y] = window.position;
    let inventory = window.kind == WindowKind::Resident(2);
    let y = if inventory { origin_y - 152 } else { origin_y };
    preview(
        scene,
        assets,
        font,
        data,
        prefix,
        [x, y],
        Some((inventory, origin_y)),
    )
}

/// 触屏详情页只有选中出战宠物时才显示预览，右页与穿戴格分开布局，不能照搬连线。
pub(super) fn touch_preview(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    data: &PlayerData,
    [x, y, w, _]: [i32; 4],
) -> Result<()> {
    preview(
        scene,
        assets,
        font,
        data,
        "inventory:detail",
        [x + (w - 227) / 2, y + 8 - 195],
        None,
    )
}

/// 共用 A0AE80 的坐标系、预览裁剪和实例值。桌面物品栏与个人信息有各自的装备格。
fn preview(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    data: &PlayerData,
    prefix: &str,
    [x, y]: [i32; 2],
    links: Option<(bool, i32)>,
) -> Result<()> {
    let Some(item) = item_info::worn(data, 19) else {
        return Ok(());
    };
    let Some(info) = definition(assets, item.id)? else {
        return Ok(());
    };
    const PROFILE: &str = "interface/newwindowui/profile.img";
    layout::additive_image(
        scene,
        assets,
        &format!("{prefix}:creature-circle"),
        PROFILE,
        13,
        [x + 56, y + 276],
    )?;
    // A0A7A0 按层从下往上分别推进，各层共用同一锚点和窗口裁剪矩形。
    let [ax, ay] = [118 + info.revision[0], 285 + info.revision[1]];
    let mut layers = info.layers[0]
        .iter()
        .map(|(&index, path)| (index, path))
        .collect::<Vec<_>>();
    layers.push((0, &info.motions[0]));
    layers.sort_by_key(|&(index, _)| index);
    for (index, path) in layers {
        if path.is_empty() {
            continue;
        }
        let control = scene.add_control(
            Control::new(
                format!("{prefix}:creature-preview:{}:{index}", item.additional),
                [x + ax, y + ay],
                Parameters::Animation { path: path.clone() },
            )?,
            assets,
        )?;
        scene.use_game_animation(control, assets, false)?;
        scene.set_clip(control, Some([-ax, 195 - ay, 227, 129]))?;
    }
    let record = data.active_creature();
    let level = record.map(|r| r.level).or_else(|| {
        data.local_details()
            .map(|d| d.creature_level)
            .filter(|&v| v > 0)
    });
    let Some(level) = level else { return Ok(()) };
    for slot in 20..=22 {
        let Some((inventory, origin_y)) = links else {
            break;
        };
        let Some(artifact) = item_info::worn(data, slot) else {
            continue;
        };
        if !inventory::allows_artifact(
            assets.equipped_catalog()?,
            &assets.pvf,
            &info,
            level,
            artifact.id,
        )? {
            continue;
        }
        let i = usize::from(slot);
        let [dx, dy] = if inventory {
            worn_position(i)
        } else {
            [
                super::catalog::PERSONAL_EQUIPMENT_X[i],
                super::catalog::PERSONAL_EQUIPMENT_Y[i],
            ]
        };
        layout::additive_image(
            scene,
            assets,
            &format!("{prefix}:creature-link:{slot}"),
            "interface/newiteminventory.img",
            i32::from(slot) - 5,
            [x + dx - 28, origin_y + dy - 6],
        )?;
    }
    if let Some(record) = record {
        if !record.name.is_empty() && record.name != assets.strings.getStr(0x26f)? {
            layout::text(
                scene,
                assets,
                font,
                &format!("{prefix}:creature-name"),
                &record.name,
                [x + 3, y + 283, 110, font.height],
                0xffedd568_u32.to_le_bytes(),
            )?;
        }
        let rules = CreatureGrowth::load(&assets.pvf)?;
        let experience = experience_tenths(record, &rules);
        for (key, dy, frame, help, text_width, value, max) in [
            ("exp", 298, 9, 0x8d4, 150, experience, 1000),
            (
                "stomach",
                312,
                11,
                0x8d5,
                200,
                i32::from(record.stomach),
                100,
            ),
        ] {
            let pos = [x + 45, y + dy];
            let name = format!("{prefix}:creature-{key}");
            let track = layout::image(scene, assets, &format!("{name}-track"), PROFILE, 10, pos)?;
            let fill = layout::image(scene, assets, &name, PROFILE, frame, pos)?;
            let width = super::GaugeValue {
                current: value,
                maximum: max,
            }
            .extent(69)
                + 1;
            scene.set_image_clip(
                fill,
                Some([0, 0, width, assets.sprite(PROFILE, frame)?.canvas[1]]),
            )?;
            let number = if key == "exp" { value / 10 } else { value };
            // A09A50、A09AD3 分别指定 150 与 200 的断行宽度，模式 1 在槽上方左对齐。
            let text = format_numbers(assets.strings.getStr(help)?, &[f64::from(number)])?
                .replace("%%", "%");
            scene.register_help_at(
                track,
                [0, 0, 71, 7],
                HelpAnchor::AboveLeft([0, 0]),
                font.dialog_lines(&text, text_width)?.join("\n"),
            )?;
        }
    }
    for (key, dy, text) in [
        (
            "level",
            297,
            format_numbers(assets.strings.getStr(0xa414)?, &[f64::from(level)])?,
        ),
        ("fill", 311, assets.strings.getStr(0xa415)?.to_owned()),
    ] {
        layout::text(
            scene,
            assets,
            font,
            &format!("{prefix}:creature-{key}"),
            &text,
            [x + 3, y + dy, 42, font.height],
            [255; 4],
        )?;
    }
    Ok(())
}

impl GameUi {
    /// 488A20 先检查背包与目标部位，解封和孵化都由四十号窗口再次确认。
    pub(super) fn creature_move(
        &mut self,
        assets: &Assets,
        scene: &Scene,
        bag: Cell,
        equipped: Cell,
    ) -> Result<Option<InventoryCommand>> {
        let catalog = assets.equipped_catalog()?;
        if !matches!(equipped.slot, 19..=22)
            || self.avatar_cell(7, bag.slot) != bag
            || self.avatar_cell(3, equipped.slot) != equipped
            || bag.id == 0 && equipped.id == 0
        {
            return Ok(None);
        }
        if equipped.id != 0
            && !inventory::destination(catalog, &assets.pvf, equipped.id)?.accepts(7, bag.slot)
        {
            return Ok(None);
        }
        if bag.id != 0 {
            let Some(equ) = catalog.0.get(&bag.id) else {
                return Ok(None);
            };
            if u16::from(equ.slot) != equipped.slot
                || !inventory::destination(catalog, &assets.pvf, bag.id)?.accepts(7, bag.slot)
            {
                return Ok(None);
            }
            let fields = catalog.item_info(&assets.pvf, bag.id)?;
            if equipped.slot == 19 {
                if fields.number("[sub type]") == Some(1) {
                    return self.hatch_prompt(scene, bag);
                }
                if fields.number("[sub type]") != Some(0) {
                    return Ok(None);
                }
            } else {
                let Some(active) = item_info::worn(&self.data, 19) else {
                    return Ok(None);
                };
                let Some(record) = self.data.active_creature() else {
                    return Ok(None);
                };
                let Some(info) = definition(assets, active.id)? else {
                    return Ok(None);
                };
                if !inventory::allows_artifact(catalog, &assets.pvf, &info, record.level, bag.id)? {
                    return Ok(None);
                }
            }
            if self
                .data
                .inventory
                .item(7, bag.slot)
                .is_some_and(|i| i.sealed != 0)
                && fields.value("[attach type]") == "[sealing]"
            {
                self.open_creature_popup(scene, Action::Wear(bag, equipped))?;
                return Ok(None);
            }
        }
        Ok(Some(InventoryCommand::Move(Move::Move { bag, equipped })))
    }

    /// 9708BD 按 EQU 或 STK 实例分派右键。触屏使用和穿戴也走这一入口。
    pub(super) fn creature_item(
        &mut self,
        assets: &Assets,
        scene: &Scene,
        source: ItemAddress,
        town: bool,
    ) -> Result<Option<InventoryCommand>> {
        let cell = self.avatar_cell(source.space, source.slot);
        if cell.id == 0 || cell.id != source.id {
            return Ok(None);
        }
        let catalog = assets.equipped_catalog()?;
        let dest = inventory::destination(catalog, &assets.pvf, cell.id)?;
        if source.space == 3 {
            if let Some(slot) = dest
                .slots
                .into_iter()
                .find(|&slot| self.data.inventory.item(7, slot).is_none())
            {
                return self.creature_move(assets, scene, Cell { slot, id: 0 }, cell);
            }
            return Ok(None);
        }
        if source.space != 7 || !dest.accepts(7, cell.slot) {
            return Ok(None);
        }
        if CREATURE_CONSUMABLE_SLOTS.contains(&cell.slot) {
            let Some(pet) = self.data.active_creature() else {
                return Ok(None);
            };
            if self.data.item_lock(7, cell.slot).is_some() || !usable(assets, &self.data, cell.id, town)? {
                return Ok(None);
            }
            if CreatureConsumable::kind(cell.id, &catalog.1.stackables[&cell.id]) != Some(CreatureConsumable::Rename) {
                return Ok(Some(InventoryCommand::Creature(Command::UseStackable {
                    slot: cell.slot,
                })));
            }
            self.open_creature_popup(scene, Action::Rename(cell, pet.uid))?;
        } else if CREATURE_SLOTS.contains(&cell.slot) && usable(assets, &self.data, cell.id, town)? {
            return self.hatch_prompt(scene, cell);
        } else if CREATURE_SLOTS.contains(&cell.slot) || ARTIFACT_SLOTS.contains(&cell.slot) {
            let slot = catalog.get(cell.id)?.slot;
            return self.creature_move(assets, scene, cell, self.avatar_cell(3, slot.into()));
        }
        Ok(None)
    }

    /// 9A9E04 孵化前不预测物品变化，锁定的蛋不进入确认流程。
    fn hatch_prompt(&mut self, scene: &Scene, egg: Cell) -> Result<Option<InventoryCommand>> {
        if self.data.item_lock(7, egg.slot).is_none() {
            self.open_creature_popup(scene, Action::Hatch(egg))?;
        }
        Ok(None)
    }

    /// 40 为解封及孵化，98 为 CNRDRenameCard。绑定代际，避免复用旧的确认目标。
    fn open_creature_popup(&mut self, scene: &Scene, action: Action) -> Result<()> {
        let (popup, pos) = match action {
            Action::Rename(..) => (98, [200, 150]),
            _ => (40, scene.pointer.unwrap_or([320, 240])),
        };
        let handle = OpenPopupWindow(&mut self.manager, popup, pos)?;
        self.inventory.creature_action = Some(Pending {
            handle,
            action,
            text: String::new(),
        });
        Ok(())
    }

    /// 只有最初创建的窗口可以提交当前请求。
    pub(super) fn creature_popup(&self) -> Option<(Action, WindowHandle)> {
        let p = self.inventory.creature_action.as_ref()?;
        self.manager
            .window(p.handle)
            .ok()?
            .visible
            .then_some((p.action, p.handle))
    }

    /// 编辑期间保留输入法和退格等编辑键，将 Esc 交回对应模态窗口。
    pub(crate) fn creature_modal(&self) -> bool {
        self.creature_popup().is_some()
    }

    /// 关闭后清空尚未提交的名字与物品坐标。
    pub(super) fn close_creature_popup(&mut self, handle: WindowHandle) -> Result<()> {
        self.inventory.creature_action = None;
        self.manager.close(handle)?;
        self.manager.proc();
        Ok(())
    }

    /// 9A9CD0 和 A22960 在确认时重读背包。改名必须仍使用同一个出战实例。
    pub(super) fn creature_confirmation(
        &mut self,
        assets: &Assets,
        scene: &Scene,
        events: &[UiEvent],
        action: Action,
        handle: WindowHandle,
        town: bool,
    ) -> Result<Option<InventoryCommand>> {
        for event in events
            .iter()
            .filter(|e| e.window_generation == Some(handle.generation))
        {
            let name = event.name.as_str();
            if let EventKind::TextChanged(value) = &event.kind
                && name == "creature-rename:edit"
            {
                if let Some(p) = &mut self.inventory.creature_action {
                    p.text.clone_from(value);
                }
                continue;
            }
            let accept = match (&event.kind, name) {
                (EventKind::Clicked, "seal:accept" | "creature-rename:accept") => true,
                (EventKind::Submitted(_), "creature-rename:edit") => true,
                (
                    EventKind::Clicked,
                    "seal:cancel"
                    | "seal:close"
                    | "creature-rename:cancel"
                    | "creature-rename:close",
                ) => false,
                _ => continue,
            };
            let source = action.source();
            let slot = source.slot;
            let command = if !accept || self.avatar_cell(7, slot) != source {
                None
            } else {
                match action {
                    Action::Hatch(_)
                        if self.data.item_lock(7, slot).is_none()
                            && usable(assets, &self.data, source.id, town)? =>
                    {
                        Some(InventoryCommand::Creature(Command::Hatch { slot }))
                    }
                    Action::Wear(bag, equipped)
                        if self.avatar_cell(3, equipped.slot) == equipped =>
                    {
                        Some(InventoryCommand::Move(Move::Move { bag, equipped }))
                    }
                    Action::Rename(_, uid)
                        if town
                            && self.data.item_lock(7, slot).is_none()
                            && self.data.active_creature_uid() == Some(uid) =>
                    {
                        let edit = scene.find("creature-rename:edit")?;
                        let name = scene
                            .state(edit)?
                            .editor
                            .as_ref()
                            .context("missing creature name")?
                            .text
                            .clone();
                        if scene.is_composing() {
                            return Ok(None);
                        }
                        let error = if dnf_protocol::creature::encoded_name(&name).is_err() {
                            Some(CreatureNameError::Reserved)
                        } else {
                            name_rules(assets)?.rejection(&name)
                        };
                        if let Some(error) = error {
                            let notice = match error {
                                CreatureNameError::Reserved => 0x8a2,
                                CreatureNameError::Slang => 0x8a1,
                            };
                            self.inventory_notice(assets, notice)?;
                            return Ok(None);
                        }
                        Some(InventoryCommand::Creature(Command::Rename { slot, name }))
                    }
                    _ => None,
                }
            };
            self.close_creature_popup(handle)?;
            return Ok(command);
        }
        Ok(None)
    }

    /// A22D30 建立 17×10 窗体，A228B8 取 Creature.img 第 49 帧，输入限制按 GBK 字节计算。
    pub(super) fn creature_rename_window(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        w: &IRDWindow,
    ) -> Result<()> {
        if scene.touch_controls {
            return self.touch_creature_popup(scene, assets, font, w, None);
        }
        let p = self
            .inventory
            .creature_action
            .as_ref()
            .context("missing creature rename action")?;
        scene.begin_modal();
        let rect = crate::dialog::frame_at(
            scene,
            assets,
            font,
            "",
            [17, 10],
            w.position,
            "creature-rename:close",
        )?;
        let [x, y, _, _] = rect;
        layout::image(
            scene,
            assets,
            "creature-rename:background",
            "interface/creature.img",
            49,
            [x + 9, y + 12],
        )?;
        if let Some(pet) = item_info::worn(&self.data, 19) {
            super::item_inventory::item_icon(
                scene,
                assets,
                "creature-rename:icon",
                pet.id,
                [x + 30, y + 53],
            )?;
        }
        let key = "creature-rename:edit";
        super::mail::editor(scene, assets, font, key, &p.text, [x + 71, y + 69, 100], 12)?;
        let edit = scene.find(key)?;
        scene.states[edit.index()]
            .editor
            .as_mut()
            .context("missing creature editor")?
            .gbk_limit = Some(12);
        scene.set_focus(Some(edit));
        for (label, dx, frame) in [("accept", 50, 9), ("cancel", 114, 12)] {
            // A22DDA..A22E39 的预载 16 号图是 Popup.img，禁用时也用普通帧。
            scene.add_control(
                Control::new(
                    format!("creature-rename:{label}"),
                    [x + dx, y + 92],
                    Parameters::Button(Button {
                        path: "interface/popup.img".into(),
                        frames: [frame, frame + 1, frame + 2, frame],
                    }),
                )?,
                assets,
            )?;
        }
        scene.register_window(
            scene.id(scene.modal_start)?,
            w.handle.generation,
            rect,
            [0; 4],
            true,
        )
    }

    /// 40、98 号窗沿用相同提示、控件名与代际。宽屏触控直接命中整块按钮和编辑区。
    pub(super) fn touch_creature_popup(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        window: &IRDWindow,
        message: Option<&str>,
    ) -> Result<()> {
        let pending = self
            .inventory
            .creature_action
            .as_ref()
            .context("missing creature action")?;
        let prefix = if message.is_some() {
            "seal"
        } else {
            "creature-rename"
        };
        let lines = layout::lines(font, message.unwrap_or_default(), 300)?;
        let view = scene.screen_view();
        let width = 340;
        let height = (94 + 18 * lines.len() as i32).max(172);
        let x = view.left + (view.width - width) / 2;
        let y = (crate::town::mobile::HEIGHT - height) / 2;
        let rect = [x, y, width, height];
        scene.begin_modal();
        let owner = scene.touch_panel(assets, &format!("{prefix}:body"), rect)?;
        if message.is_some() {
            for (i, text) in lines.iter().enumerate() {
                layout::text(
                    scene,
                    assets,
                    font,
                    &format!("{prefix}:message:{i}"),
                    text,
                    [x + 20, y + 20 + i as i32 * 18, width - 40, 18],
                    [255; 4],
                )?;
            }
        } else {
            let title = item_info::creature_text(assets, pending.action.source().id, "name")?
                .context("missing rename card name")?;
            layout::text(
                scene,
                assets,
                font,
                "creature-rename:title",
                &title,
                [x + 22, y + 20, width - 44, 18],
                [255; 4],
            )?;
            if let Some(pet) = item_info::worn(&self.data, 19) {
                scene.touch_tile(
                    assets,
                    "creature-rename:slot",
                    [x + 20, y + 51, 46, 46],
                    false,
                )?;
                super::item_inventory::item_icon(
                    scene,
                    assets,
                    "creature-rename:icon",
                    pet.id,
                    [x + 29, y + 60],
                )?;
            }
            let key = "creature-rename:edit";
            let edit_width = width - 104;
            super::mail::editor(
                scene,
                assets,
                font,
                key,
                &pending.text,
                [x + 82, y + 53, edit_width],
                12,
            )?;
            let edit = scene.find(key)?;
            scene.set_size(edit, [edit_width, 42])?;
            scene.states[edit.index()]
                .editor
                .as_mut()
                .context("missing creature editor")?
                .gbk_limit = Some(12);
            scene.set_focus(Some(edit));
        }
        for (i, (name, string)) in [("accept", 0x5398), ("cancel", 0x5399)]
            .into_iter()
            .enumerate()
        {
            let label = assets.strings.getStr(string)?.to_owned();
            super::touch_inventory::button(
                scene,
                assets,
                font,
                &format!("{prefix}:{name}"),
                &label,
                [x + 20 + i as i32 * 156, y + height - 60, 144, 44],
                i == 0,
            )?;
        }
        scene.register_window(owner, window.handle.generation, rect, [0; 4], true)
    }
}

#[cfg(test)]
#[path = "creature_inventory_test.rs"]
mod tests;
