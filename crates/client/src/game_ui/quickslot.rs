//! CNRDBaseInterface 的两排技能槽。键帽控件同时提供绘制原点和原始命中区域。
use crate::global::draw::{releaseClip, setClip};
use dnf_game::global::skill::GetSkill;
use crate::{
    assets::Assets,
    canvas::{Canvas, SpriteStyle},
    font::Font,
    layout,
    scene::{Action, EventKind, Scene},
};
use anyhow::{Context, Result};
use dnf_game::{
    jobs::player::{ContextCommand, PlayerCharacter},
    skill::{SkillLevels, SkillType},
};
use dnf_protocol::skill::QUICK_SLOTS;
use dnf_pvf::ui::{TextStyle, parameters::SpriteRef};
use serde::Serialize;

#[cfg(test)]
#[path = "at_launcher_overheat_test.rs"]
mod at_launcher_overheat;
#[cfg(test)]
#[path = "battle_mage_slot_test.rs"]
mod battle_mage_slot_test;
#[cfg(test)]
#[path = "battle_mage_teana_slot_test.rs"]
mod battle_mage_teana_slot_test;
#[cfg(test)]
#[path = "quickslot_test.rs"]
mod quickslot_test;

const EXTENDED: &str = "interface/exskillquickslot.img";
const DESKTOP_SKILL_X: i32 = 378;
const DESKTOP_SKILL_STEP: i32 = 30;
const NORMAL_TOP: i32 = 441;
const EXTENDED_TOP: i32 = 405;
pub(super) const SIZE: i32 = 28;

#[derive(Serialize)]
pub(crate) struct SkillSlot {
    pub slot: u8,
    #[serde(skip)]
    read_only: bool,
    key: i32,
    icon: Option<SkillIcon>,
}

/// 72DEF0 在公共底栏之后画变身派生图标。两项由指令历史驱动，均没有快捷槽和鼠标命中。
pub(crate) struct BellatrixCommands {
    pub(crate) before: usize,
    slot_top: Option<i32>,
    icons: Option<[ContextCommand; 2]>,
}

impl BellatrixCommands {
    /// 记录可见技能槽的上边界。隐藏底栏时不使用任何一排的坐标。
    pub(super) fn new(scene: &Scene, hidden: bool) -> Self {
        let top = scene
            .hud_layout
            .skill_edge
            .map_or(NORMAL_TOP, |edge| edge[1]);
        Self {
            before: scene.states.len(),
            slot_top: (!hidden).then_some(top),
            icons: None,
        }
    }

    /// 72DF32…72DFC2 画底板和两项独立冷却，复用 483A20 的高度截断与冷却结束帧。
    pub(crate) fn draw(
        &self,
        assets: &mut Assets,
        font: &mut Font,
        canvas: &mut Canvas,
    ) -> Result<()> {
        let Some(icons) = self.icons else {
            return Ok(());
        };
        let plate = assets.sprite("character/mage/effect/bellatrix/ui.img", 0)?;
        // 72DF26、72DF2D 只区分底栏显示与隐藏。项目仅在重叠时将底板下沿贴齐最上排。
        let y = self
            .slot_top
            .map_or(445, |top| 389.min(top - plate.canvas[1]));
        canvas.sprite(&plate, 404, y);
        for (i, command) in icons.into_iter().enumerate() {
            let point = [412 + i as i32 * 31, y + 5];
            let image = assets.sprite(command.path, command.frame)?;
            canvas.sprite(&image, point[0], point[1]);
            draw_icon_cool_time(
                assets,
                font,
                canvas,
                point,
                [command.duration_ms, command.remaining_ms],
            )?;
        }
        Ok(())
    }
}

#[derive(Serialize)]
pub(crate) struct SkillIcon {
    pub(super) id: i32,
    #[serde(flatten)]
    pub(super) levels: SkillLevels,
    #[serde(skip)]
    kind: SkillType,
    #[serde(skip)]
    page: u8,
    #[serde(skip)]
    pub(super) has_command: bool,
    normal: SpriteRef,
    disabled: Option<SpriteRef>,
    pub(super) command_blocked: bool,
    #[serde(skip)]
    function_seal: Option<bool>,
    duration_ms: i32,
    remaining_ms: i32,
}

/// A1259 在快捷栏指定位置绘制技能图标、等级、封印标记和冷却遮罩。
#[allow(non_snake_case)]
pub(crate) fn DrawSkillIcon(
    skill: &SkillIcon,
    assets: &mut Assets,
    font: &mut Font,
    canvas: &mut Canvas,
    [x, y]: [i32; 2],
) -> Result<()> {
    let icon = skill.disabled.as_ref().unwrap_or(&skill.normal);
    canvas.sprite(&assets.sprite(&icon.path, icon.frame)?, x, y);
    super::skill_level::draw(
        assets,
        canvas,
        [x, y],
        skill.levels,
        skill.kind,
        skill.disabled.is_some(),
    )?;
    if skill.command_blocked {
        canvas.sprite(&assets.sprite("interface/base.img", 0x9c)?, x, y);
    }
    // 560FE4、561D49 仅允许封印的技能叠画原有两帧，开启和封印顺序为 0、1。
    if let Some(sealed) = skill.function_seal {
        canvas.sprite(&assets.sprite("interface/passive_sealing.img", i32::from(sealed))?, x, y);
    }
    draw_icon_cool_time(
        assets,
        font,
        canvas,
        [x, y],
        [skill.duration_ms, skill.remaining_ms],
    )
}

/// 正剩余时间按整秒向上取整，先减再加避免长时间物品冷却溢出。
fn seconds_left(remaining_ms: i32) -> i32 {
    1 + (remaining_ms - 1) / 1000
}

/// 读秒沿用技能环的整秒向上取整。最后一秒显示 0.9 至 0.1，直到实际到期才消失。
fn countdown(remaining_ms: i32) -> Option<String> {
    match remaining_ms {
        ..=0 => None,
        1..=999 => Some(format!("0.{}", ((remaining_ms + 99) / 100).min(9))),
        _ => Some(seconds_left(remaining_ms).to_string()),
    }
}

/// 快捷栏与触屏使用同一字形居中规则，描边覆盖图标和冷却遮罩，透明度跟随所在控件。
pub(crate) fn draw_countdown(
    assets: &mut Assets,
    canvas: &mut Canvas,
    font: &mut Font,
    [cx, cy]: [i32; 2],
    remaining_ms: i32,
    alpha: u8,
) -> Result<()> {
    let Some(text) = countdown(remaining_ms) else {
        return Ok(());
    };
    // 疲劳药等长冷却的整秒连同左右描边放不下时，改用原图标的小号数字组。
    if remaining_ms >= 1000 && font.width(&text)? + 2 > SIZE {
        let seconds = seconds_left(remaining_ms);
        let mut numbers = super::skill_level::level_numbers(SkillType::Active, seconds);
        numbers.digits = text.len() as u32;
        numbers.alignment = 1;
        let height = assets.sprite(&numbers.path, numbers.first_frame + 1)?.canvas[1];
        Scene::draw_numbers(assets, canvas, &numbers, seconds, [cx, cy - height / 2], alpha)?;
        return Ok(());
    }
    font.draw(
        canvas,
        &text,
        cx,
        cy - font.height / 2,
        TextStyle {
            string_id: 0,
            width: u16::MAX,
            alignment: 1,
            bold: false,
            outline: true,
            line_limit: 1,
            rgba: crate::global::draw::ALPHA(i32::from(alpha)).to_le_bytes(),
        },
    )
}

/// 技能、消耗品和换装共用遮罩与居中读秒。结束闪光和无限冷却不显示秒数。
pub(super) fn draw_icon_cool_time(
    assets: &mut Assets,
    font: &mut Font,
    canvas: &mut Canvas,
    [x, y]: [i32; 2],
    time: [i32; 2],
) -> Result<()> {
    draw_cool_time(assets, canvas, [x, y], time)?;
    if time[0] > 0 {
        draw_countdown(assets, canvas, font, [x + SIZE / 2, y + SIZE / 2], time[1], 255)?;
    }
    Ok(())
}

/// 483D1A、561DC6 共用 483A20 的截断高度和结束动画，负差值每 50 毫秒换一帧。
pub(super) fn draw_cool_time(
    assets: &mut Assets,
    canvas: &mut Canvas,
    position: [i32; 2],
    [duration_ms, remaining_ms]: [i32; 2],
) -> Result<()> {
    let [x, y] = position;
    if duration_ms == 0 {
        return Ok(());
    }
    if remaining_ms > 0 || duration_ms == -1 {
        let height = (i64::from(remaining_ms) * i64::from(SIZE) / i64::from(duration_ms))
            .clamp(0, i64::from(SIZE)) as i32;
        let mask = assets.sprite("interface/base.img", 0x54)?;
        let old = setClip(canvas, [x, y, SIZE, height]);
        canvas.sprite_styled(
            &mask,
            position,
            SpriteStyle {
                rgba: [255, 255, 255, 128],
                ..Default::default()
            },
        );
        releaseClip(canvas, old);
    } else if remaining_ms > -450 {
        canvas.sprite_styled(
            &assets.sprite("common/etc/cooltimeend.img", -remaining_ms / 50)?,
            position,
            SpriteStyle {
                effect: 2,
                ..Default::default()
            },
        );
    }
    Ok(())
}

impl super::GameUi {
    /// 正式会话与离屏回放都从已安装的 SKL 和当前槽位生成换位顺序。
    pub(crate) fn skill_moves(
        &self,
        player: &PlayerCharacter,
        from: u8,
        to: Option<u8>,
    ) -> Option<Vec<[u8; 2]>> {
        dnf_game::skill::slots::skill_moves(self.data.skill_info.as_ref()?, from, to, |id| {
            GetSkill(&player.runtime.skills, i32::from(id)).map(|skill| &skill.data)
        })
    }

    /// 正式服确认换位后和本地测试直接换位时，同步已学技能目录与输入引用。
    pub(crate) fn move_skill_slot(
        &mut self,
        player: &mut PlayerCharacter,
        slots: [u8; 2],
    ) -> Result<()> {
        let info = self
            .data
            .skill_info
            .as_mut()
            .context("missing SKILL_INFO")?;
        info.swap(slots);
        player
            .runtime
            .skill_input
            .entries
            .swap(usize::from(slots[0]), usize::from(slots[1]));
        Ok(())
    }
}

impl Scene {
    /// 98C255..98C2AD 的两种指令光标指定最终状态，重复点击同一状态不能翻转。
    pub(crate) fn apply_command_mode(&mut self, index: usize, blocked: bool) {
        if let Some(s) = self.skill_slots.get(&index)
            && let Some(icon) = &s.icon
            && icon.function_seal.unwrap_or(icon.command_blocked) != blocked
        {
            self.emit(
                index,
                crate::scene::EventKind::SkillCommandToggled {
                    slot: s.slot,
                    skill: icon.id,
                },
            );
        }
    }

    /// 98BC20、98C8C9 的图标命中面不显示键帽。透明控件只为 Scene 保存原点与所属窗口。
    pub(super) fn panel_skill_slot(
        &mut self,
        assets: &mut Assets,
        slot: u8,
        position: [i32; 2],
    ) -> Result<()> {
        self.information_slot(assets, slot, position, false)
    }

    /// A06FE0..A07117 本人资料页使用原技能说明，不接受交换、封印或快捷键投放。
    pub(super) fn profile_skill_slot(
        &mut self, assets: &mut Assets, slot: u8, position: [i32; 2],
    ) -> Result<()> {
        self.information_slot(assets, slot, position, true)
    }

    /// 技能栏和个人信息按同一个运行时技能槽绑定，名称区分可同时打开的两个窗口。
    fn information_slot(
        &mut self, assets: &mut Assets, slot: u8, position: [i32; 2], read_only: bool,
    ) -> Result<()> {
        let prefix = if read_only { "personal:power" } else { "skills" };
        let id = layout::image(
            self,
            assets,
            &format!("{prefix}:slot:{slot}"),
            layout::COMMON,
            57,
            position,
        )?;
        self.set_alpha(id, 0)?;
        self.skill_slots.insert(
            id.index(),
            SkillSlot {
                slot,
                read_only,
                key: -1,
                icon: None,
            },
        );
        Ok(())
    }

    /// 指令和被动功能分别检验封印资格，配置写入由有账号的会话处理。
    pub(crate) fn toggle_skill_command(
        &mut self,
        player: &mut PlayerCharacter,
        slot: u8,
        skill: i32,
    ) -> Result<bool> {
        let Some(blocked) = player.runtime.toggle_skill_command(slot, skill)? else {
            return Ok(false);
        };
        self.audio
            .play(if blocked { "SEAL_ON" } else { "SEAL_OFF" });
        Ok(true)
    }

    /// A42F90 的三排槽共用 ShortCut 帧。超过 0x6A 时不画键帽，保留槽位交互。
    pub(super) fn shortcut_key(
        &mut self,
        assets: &mut Assets,
        name: &str,
        action: usize,
        position: [i32; 2],
    ) -> Result<(crate::scene::ControlId, i32)> {
        let key = i32::from(assets.options.keys.0[action]);
        let visible = key <= 0x6a;
        let id = layout::image(
            self,
            assets,
            name,
            "interface/option/shortcut.img",
            if visible { key } else { 0 },
            position,
        )?;
        if !visible {
            self.set_alpha(id, 0)?;
        }
        Ok((id, key))
    }

    /// A4BD90 构造六个普通槽和六个扩展槽。键位取与输入同源的设置表，空位也保留键帽。
    pub(crate) fn build_skill_slots(&mut self, assets: &mut Assets, extended: bool) -> Result<()> {
        crate::global::window::SetExSkillSlotVisible(self, extended);
        for (column, slot) in QUICK_SLOTS.into_iter().enumerate() {
            crate::global::window::SetSkillSlotVisible(self, assets, slot, column, column < 6 || extended)?;
        }
        Ok(())
    }

    /// 每次场景重建从同一技能实例取得当前帧数据。拖动、换位和重绘均不重启冷却。
    pub(crate) fn update_skill_slots(&mut self, player: &mut PlayerCharacter) -> Result<()> {
        if let Some(window) = &self.skill_info {
            window
                .borrow_mut()
                .bind(&player.skill_environment, &player.runtime.skills, &player.usage.use_counts);
        }
        self.items.bind_actor(player);
        if let Some(c) = &mut self.bellatrix_commands {
            c.icons = player.bellatrix_commands();
        }
        for slot in self.skill_slots.values_mut() {
            let Some(id) = player
                .runtime
                .skill_input
                .entries
                .get(usize::from(slot.slot))
                .copied()
                .flatten()
            else {
                slot.icon = None;
                continue;
            };
            let unavailable = QUICK_SLOTS
                .iter()
                .position(|&n| n == slot.slot)
                .is_some_and(|index| player.shortcut_status(id, index).reason.is_some());
            let runtime = &player.runtime;
            let skill = GetSkill(&runtime.skills, id).context("skill slot without skill")?;
            let Some([normal, disabled]) = skill.data.icons.as_ref() else {
                slot.icon = None;
                continue;
            };
            let sprite = |(path, frame): &(String, i32)| SpriteRef {
                path: path.clone(),
                frame: *frame,
            };
            let mut icon = SkillIcon {
                id,
                levels: skill.levels(),
                kind: skill.data.skill_type,
                page: dnf_game::skill::slots::panel_class(u8::try_from(id)?, &skill.data),
                has_command: !skill.command_bindings.commands.is_empty(),
                normal: sprite(normal),
                disabled: None,
                command_blocked: skill.command_blocked,
                function_seal: (skill.data.seal_enable == Some(true)).then_some(skill.sealed),
                duration_ms: skill.cool_time_duration_ms,
                remaining_ms: skill.remaining_cool_time(runtime.resources.now_ms),
            };
            crate::global::window::SetSkillSlotEnable(&mut icon, !unavailable, || sprite(disabled));
            slot.icon = Some(icon);
        }
        Ok(())
    }

    /// 98C8E5..98C96A 教程外露出的技能栏仍可绘制空格高亮，点击和拖动由模态层拦截。
    fn skill_slot_hover(&self, index: usize, slot: u8, rect: [i32; 4]) -> bool {
        let Some(p) = self.pointer else { return false };
        if !self.window_focused
            || !crate::input::contains(self.hud_rect(index, rect), p)
            || !self.window_allows_hover(index, p)
        {
            return false;
        }
        if index >= self.modal_start {
            return true;
        }
        let Some(cover) = self.tutorial_cover.filter(|_| !QUICK_SLOTS.contains(&slot)) else {
            return false;
        };
        let state = &self.states[cover.index()];
        let [x, y] = state.position;
        state
            .size
            .is_some_and(|[w, h]| !crate::input::contains([x, y, w, h], p))
    }

    /// A53E8F..A54000 与 4839E0。源槽捕获时隐藏技能，悬停高亮仍受窗口和模态层遮挡。
    pub(crate) fn draw_skill_slot(
        &mut self,
        index: usize,
        assets: &mut Assets,
        font: &mut Font,
        canvas: &mut Canvas,
    ) -> Result<()> {
        let slot = &self.skill_slots[&index];
        let position = self.states[index].position;
        let [x, y] = position;
        if slot.slot >= 216 && !self.touch_controls {
            canvas.sprite(&assets.sprite(EXTENDED, 0)?, x, y);
        }
        if let Some(icon) = &slot.icon
            && (self.cursor_action.command().is_some() || self.pressed != Some((index, 0)))
        {
            crate::global::draw::DrawSkillIcon(icon, assets, font, canvas, position)?;
        }
        let rect = if self.touch_controls && QUICK_SLOTS.contains(&slot.slot) {
            [x - 5, y - 5, SIZE + 10, SIZE + 10]
        } else {
            [x, y, SIZE, SIZE]
        };
        let read_only = slot.read_only;
        if !read_only && self.skill_slot_hover(index, slot.slot, rect) {
            draw_slot_highlight(assets, canvas, position)?;
        }
        self.add_hit(index, 0, rect, if read_only { Action::Disabled } else { Action::SkillSlot });
        Ok(())
    }

    /// A6C1A5 用普通帧的逻辑画布中心跟随鼠标，图标只在捕获期间出现在窗口之上。
    pub(crate) fn draw_dragged_icon(&self, assets: &mut Assets, canvas: &mut Canvas) -> Result<()> {
        if self.cursor_action.command().is_some() {
            return Ok(());
        }
        if let Some((index, _)) = self.pressed
            && let Some([x, y]) = self.pointer
        {
            let sprite = if let Some(id) = self.dragged_item() {
                let catalog = assets.equipment()?;
                let icon = catalog.icon(id)?;
                assets.sprite(&icon.path, icon.frame)?
            } else if let Some(icon) = self.skill_slots.get(&index).and_then(|s| s.icon.as_ref()) {
                assets.sprite(&icon.normal.path, icon.normal.frame)?
            } else {
                return Ok(());
            };
            // 图标已离开底栏合成层，按来源槽的比例围绕实际指针缩放，不再投影指针本身。
            let scale = if self.hud_layout.contains(index) {
                f32::from(self.hud_layout.percent) / 100.
            } else {
                1.
            };
            canvas.sprite_anchored(
                &sprite,
                [x, y],
                sprite.canvas.map(|n| -(n / 2)),
                SpriteStyle { scale: [scale; 2], ..Default::default() },
            );
        }
        Ok(())
    }

    /// 94F3A0 同时保存技能与槽号。空槽不建立捕获，不能用于反向拖走其它技能。
    pub(crate) fn skill_source(&self, index: usize) -> Option<(u8, i32)> {
        let slot = self.skill_slots.get(&index)?;
        if slot.read_only { return None; }
        Some((slot.slot, slot.icon.as_ref()?.id))
    }

    /// 98C2C0 按当前命中的窗口与快捷栏捕获决定切页，遮挡或封印光标不触发。
    fn shortcut_over_panel(&self, source: usize) -> Option<(u8, usize)> {
        if !self.window_focused
            || self.cursor_action.command().is_some()
            || source < self.modal_start
        {
            return None;
        }
        let slot = self.skill_slots.get(&source)?;
        if !QUICK_SLOTS.contains(&slot.slot) {
            return None;
        }
        let window = &self.control_windows[self.control_window(self.hit()?.0)?];
        let (&first, panel) = self.skill_slots.range(window.first..window.end).next()?;
        if panel.read_only || QUICK_SLOTS.contains(&panel.slot) || !self.window_allows_hover(first, self.pointer?) {
            return None;
        }
        Some((slot.icon.as_ref()?.page, first))
    }

    /// 98C337..98C354 在悬停时就切到快捷技能所属页，重建后仍按槽号和技能号续接捕获。
    pub(crate) fn dragged_skill_page(&self) -> Option<usize> {
        let (page, _) = self.shortcut_over_panel(self.pressed?.0)?;
        Some(usize::from(page))
    }

    /// 98C1B8 调 98BC20(0)，按格序将图标左上各扩四像素，命中宽高为 37。
    fn panel_drop_slot(&self, page: u8, first: usize) -> Option<u8> {
        let pointer = self.pointer?;
        if dnf_game::skill::slots::panel_page(self.skill_slots[&first].slot) != Some(page) {
            return None;
        }
        self.skill_slots
            .range(first..)
            .take(42)
            .find_map(|(&index, slot)| {
                let [x, y] = self.states[index].position;
                crate::input::contains([x - 4, y - 4, 37, 37], pointer).then_some(slot.slot)
            })
    }

    /// 仅从快捷栏放回技能窗口时允许未命中格子，由技能管理器寻找所属页的空位。
    pub(crate) fn skill_drop(&self, source: usize, from: u8) -> Option<EventKind> {
        let to = if let Some((page, first)) = self.shortcut_over_panel(source) {
            self.panel_drop_slot(page, first)
        } else {
            let target = self.skill_slots.get(&self.hit()?.0)?;
            if target.read_only { return None; }
            Some(target.slot)
        };
        (to != Some(from)).then_some(EventKind::SkillSlotMoved { from, to })
    }

    /// 物品和技能说明窗按槽的上沿中心定位，弹窗本身保持原字号和尺寸。
    pub(super) fn slot_help_anchor(&self, index: usize, [x, y]: [i32; 2]) -> [i32; 2] {
        let [cx, top] = self.hud_point(index, [x + SIZE / 2, y]);
        [cx - SIZE / 2, top]
    }

    /// 与图标共用当前槽的等级及封印快照，换位期间不按旧索引查找技能。
    pub(super) fn hovered_skill(&self) -> Option<(&SkillIcon, [i32; 2])> {
        let (index, _) = self.hit()?;
        let icon = self.skill_slots.get(&index)?.icon.as_ref()?;
        let point = self.pointer?;
        self.window_allows_hover(index, point)
            .then(|| (icon, self.slot_help_anchor(index, self.states[index].position)))
    }

    /// 副本逐帧重建控件，只有地图和槽内技能都没变时才能继续原拖拽。
    pub(crate) fn inherit_skill_drag(&mut self, previous: &Self) {
        if self.path == previous.path
            && self.window_focused
            && self.modal_start == 0
            && let Some((old, _)) = previous.pressed
            && let Some(source) = previous.skill_source(old)
            && let Some(&index) = self
                .skill_slots
                .keys()
                .find(|&&i| self.skill_source(i) == Some(source))
        {
            self.pressed = Some((index, 0));
        }
    }
}

/// 原 4839E0 统一使用加法混合，在格子四侧各外扩一像素。
pub(crate) fn draw_slot_highlight(
    assets: &mut Assets,
    canvas: &mut Canvas,
    [x, y]: [i32; 2],
) -> Result<()> {
    canvas.sprite_styled(
        &assets.sprite("interface/iteminventorywindow.img", 6)?,
        [x - 1, y - 1],
        SpriteStyle {
            effect: 2,
            ..Default::default()
        },
    );
    Ok(())
}

/// A1252 根据桌面扩展技能栏的显示状态更新快捷栏上边界，供其他图标定位和界面缩放使用。
#[allow(non_snake_case)]
pub(crate) fn SetExSkillSlotVisible(scene: &mut Scene, extended: bool) {
    scene.hud_layout.skill_edge = (extended && !scene.touch_controls).then_some([
        DESKTOP_SKILL_X,
        EXTENDED_TOP,
        DESKTOP_SKILL_X + 5 * DESKTOP_SKILL_STEP + SIZE,
    ]);
}

/// A1253 在指定列创建技能快捷槽的按键控件，返回控件编号和绑定的键号。
#[allow(non_snake_case)]
pub(crate) fn SetSkillSlotPos(
    scene: &mut Scene, assets: &mut Assets, slot: u8, column: usize,
) -> Result<(crate::scene::ControlId, i32)> {
    let upper = column >= 6;
    let position = if scene.touch_controls {
        let x = scene.touch_slot_x(column % 6);
        let y = if upper { 376 } else { 416 };
        scene.touch_tile(assets, &format!("hud:skill-frame:{slot}"), [x, y, 38, 38], false)?;
        [x + 5, y + 5]
    } else {
        [
            DESKTOP_SKILL_X + DESKTOP_SKILL_STEP * (column % 6) as i32,
            if upper { EXTENDED_TOP } else { NORMAL_TOP },
        ]
    };
    scene.shortcut_key(assets, &format!("hud:skill:{slot}"), 20 + column, position)
}

/// A1254 构建快捷栏时为可见的技能槽创建并登记控件。隐藏槽位时跳过创建，保留角色的技能。
#[allow(non_snake_case)]
pub(crate) fn SetSkillSlotVisible(
    scene: &mut Scene, assets: &mut Assets, slot: u8, column: usize, visible: bool,
) -> Result<()> {
    if !visible {
        return Ok(());
    }
    let (id, key) = crate::global::window::SetSkillSlotPos(scene, assets, slot, column)?;
    if scene.touch_controls {
        scene.set_alpha(id, 0)?;
    }
    scene.skill_slots.insert(
        id.index(),
        SkillSlot {
            slot,
            read_only: false,
            key,
            icon: None,
        },
    );
    Ok(())
}

/// A1255 切换快捷栏技能图标的可用或禁用外观，不改变角色实际使用技能的权限。
#[allow(non_snake_case)]
pub(crate) fn SetSkillSlotEnable(icon: &mut SkillIcon, enabled: bool, disabled: impl FnOnce() -> SpriteRef) {
    icon.disabled = (!enabled).then(disabled);
}
