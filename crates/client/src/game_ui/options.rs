//! CNRDOptionWindow 的两种入口以及 CNKeyMapper 编辑副本。
use crate::global::window::SetEnableControl;
mod repeat;
#[cfg(not(mobile_platform))]
mod hud_scale;
#[cfg(not(mobile_platform))]
pub(crate) use hud_scale::HudScale;
pub(crate) use repeat::RepeatSettings;
use repeat::RepeatEditor;
use super::{GameUi, WindowKind, window};
use crate::{
    assets::Assets,
    dialog,
    font::Font,
    layout,
    scene::{EventKind, Scene, UiEvent},
};
use anyhow::{Result, ensure};
use dnf_protocol::options::{GameOptions, GameSettings, KEY_COUNT, KeyMap, NOT_USE};
use dnf_pvf::ui::{
    Control, Parameters as P, TextStyle,
    parameters::{Button, ComboBox, ListBox, RadioOption, Scroll, SpriteRef},
};
use serde::Serialize;

const WINDOW: WindowKind = WindowKind::Popup(60);
const IMAGE: &str = "interface/newwindowui/newoptionwindow.img";
const GROUPS: [usize; 10] = [0, 9, 20, 26, 32, 38, 44, 49, 61, KEY_COUNT];
const CHECKS: [(&str, usize); 11] = [
    ("shad on", 0),
    ("zoom on", 1),
    (
        "vertical synchro",
        GameSettings::VERTICAL_SYNCHRONIZATION_OFF,
    ),
    ("part on", 6),
    ("pvp on", 7),
    ("war inv on", 8),
    ("war notice on", 9),
    ("name type on", 10),
    ("dungeon process on", 12),
    ("skill cutscene on", GameSettings::SKILL_CUTSCENE),
    ("extended skill slot on", 14),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub(crate) enum Page {
    Game,
    Keyboard,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct CNRDOptionWindow {
    #[cfg(not(mobile_platform))]
    pub(crate) hud_scale: HudScale,
    pub(crate) repeat: RepeatSettings,
    pub(crate) repeat_editor: Option<RepeatEditor>,
    pub current: GameOptions,
    pub draft: GameOptions,
    pub(crate) menu: Option<super::navigation::Menu>,
    pub(crate) page: Option<Page>,
    #[serde(skip)]
    next_page: Option<Page>,
    pub group: usize,
    pub capture: Option<usize>,
    pub prompt: Option<i32>,
    pub hidden: bool,
    pub level_label: bool,
    #[serde(skip)]
    cooldown: Option<(&'static str, u64)>,
    #[serde(skip)]
    pub(crate) next_label_ms: u64,
    #[serde(skip)]
    positions: [[i32; 2]; 2],
}

impl CNRDOptionWindow {
    /// 登录后安装账号快照，窗口定位取本次挂载的 SD。
    pub fn install(&mut self, assets: &Assets) -> Result<()> {
        self.current = assets.options;
        self.level_label = self.current.game.0[11] != 0;
        self.next_label_ms = 5000;
        self.draft = self.current;
        self.positions = [
            assets.option_sd.pair("set window pos")?,
            assets.option_sd.pair("key window pos")?,
        ];
        Ok(())
    }
    /// 60 号普通窗口只占用自身命中区域。系统菜单和二次确认框单独捕获输入。
    pub fn modal(&self) -> bool {
        self.menu.is_some() || self.prompt.is_some() || self.repeat_editor.is_some()
    }
    /// 键位行等待新按键时暂停角色输入，鼠标仍可交给其他窗口。
    pub fn captures_keys(&self) -> bool {
        self.modal() || self.capture.is_some()
    }
    /// 改键在确认前不改变角色输入，游戏设置允许即时预览。
    pub fn preview(&self) -> GameOptions {
        if self.page == Some(Page::Game) {
            self.draft
        } else {
            self.current
        }
    }
    /// 本机快捷栏与账号设置共享提交时机，但不占用协议中的保留字段。
    fn game_changed(&self) -> bool {
        #[cfg(not(mobile_platform))]
        if self.hud_scale.draft != self.hud_scale.current {
            return true;
        }
        self.draft.game != self.current.game
    }
    /// 保存按钮和离开设置页时的肯定答复走同一个入口。
    fn apply_game(&mut self) {
        self.current.game = self.draft.game;
        #[cfg(not(mobile_platform))]
        self.hud_scale.apply();
    }
    /// 关闭时丢弃未提交的即时预览，保留已确认的本机写入请求。
    fn reset_draft(&mut self) {
        self.draft = self.current;
        #[cfg(not(mobile_platform))]
        {
            self.hud_scale.draft = self.hud_scale.current;
        }
    }
    /// A1CB80 改键后前进到下一项，跨组时同步滚动条。Pause 在 A1E5BF 被排除。
    pub(crate) fn capture_key(&mut self, key: &str) -> bool {
        let Some(action) = self.capture else {
            return false;
        };
        if let Some(index) = index(key).filter(|&v| v != 107) {
            self.draft.keys.bind(action, index);
            self.capture = (action + 1 < KEY_COUNT).then_some(action + 1);
            if self.capture == Some(GROUPS[self.group + 1]) {
                self.group += 1;
            }
        }
        true
    }
    /// A1B49C 的两路音量使用不同的左端值，最低音乐档会暂停解码。
    fn volume(&mut self, channel: usize, px: i32, assets: &Assets) -> Result<bool> {
        let sd = &assets.option_sd;
        let left = sd.int("volume l edge")?;
        let width = sd.int("volume r edge")? - left;
        ensure!(width > 0, "invalid volume range");
        let min = if channel == 0 { 0 } else { 30 };
        let level = min + ((px - left).clamp(0, width) * (100 - min) + width / 2) / width;
        let old = std::mem::replace(&mut self.draft.game.0[4 + channel], level as u32);
        Ok(old != level as u32)
    }
}

pub(crate) use dnf_game::input::keyboard_setting as index;

impl GameUi {
    /// 底栏仍可打开系统菜单。重选当前页保留草稿，离开已修改的游戏设置先走关闭确认。
    pub(super) fn change_options(&mut self, next: Option<Page>) -> Result<()> {
        self.options.menu = None;
        if self.options.page == next
            && let Some(handle) = self.manager.find(WINDOW)
        {
            self.manager.focus(handle)?;
            return self.manager.raise(handle);
        }
        if self.options.page == Some(Page::Game) && self.options.game_changed() {
            self.options.next_page = next;
            self.options.prompt = Some(21265);
            return Ok(());
        }
        self.close_options()?;
        let Some(page) = next else { return Ok(()) };
        self.manager.open(
            WINDOW,
            self.options.positions[usize::from(page == Page::Keyboard)],
        )?;
        self.options.page = Some(page);
        self.options.group = 0;
        self.options.hidden = false;
        self.clear_info_input();
        Ok(())
    }
    /// 未提交的键位和音量均从已确认快照恢复。
    pub(crate) fn close_options(&mut self) -> Result<()> {
        if let Some(handle) = self.manager.find(WINDOW) {
            self.manager.close(handle)?;
            self.manager.proc();
        }
        self.options.menu = None;
        self.options.page = None;
        self.options.repeat_editor = None;
        self.options.next_page = None;
        self.options.cooldown = None;
        self.options.prompt = None;
        self.options.capture = None;
        self.options.reset_draft();
        Ok(())
    }
    /// 104、152 和 43 号弹窗共用确认、否决、关闭按钮。
    fn answer_option(&mut self, yes: bool) -> Result<()> {
        match self.options.prompt.take() {
            Some(21226) => {
                self.options.draft.game.0[10] = u32::from(yes);
                if yes {
                    self.level_label_from_settings();
                } else {
                    self.options.draft.game.0[11] = self.options.current.game.0[11];
                }
            }
            Some(20011 | 20012) if yes => {
                self.options.current.keys = self.options.draft.keys;
                self.close_options()?;
            }
            Some(21265) => {
                let next = self.options.next_page.take();
                if yes {
                    self.options.apply_game();
                    self.change_options(next)?;
                }
            }
            Some(20011 | 20012) => self.options.draft.keys = self.options.current.keys,
            _ => {}
        }
        Ok(())
    }
    /// 9E907E 确认昵称类型后立即采用该显示形式。
    fn level_label_from_settings(&mut self) {
        self.options.level_label = self.options.draft.game.0[11] != 0;
    }
    /// 页面快捷键、关闭键和改键捕获在同一层仲裁。
    pub(crate) fn option_key(&mut self, key: &str) -> Result<bool> {
        if self.options.repeat_editor.is_some() {
            if key == "Escape" {
                self.options.repeat_editor = None;
            }
            return Ok(true);
        }
        if self.options.prompt.is_some() {
            if matches!(key, "Enter" | "Escape") {
                self.answer_option(key == "Enter")?;
            }
            return Ok(true);
        }
        if self.options.capture_key(key) {
            return Ok(true);
        }
        let action = index(key).and_then(|k| self.options.current.keys.action(k));
        if self.options.menu.is_some() && (key == "Escape" || action == Some(48)) {
            self.options.menu = None;
            return Ok(true);
        }
        if let Some(page) = self.options.page.filter(|_| self.options.menu.is_none()) {
            if key == "Escape"
                || action == Some(48)
                || matches!(
                    (page, action),
                    (Page::Game, Some(12)) | (Page::Keyboard, Some(60))
                )
            {
                self.change_options(None)?;
                return Ok(true);
            }
            if !matches!(action, Some(12 | 60)) {
                return Ok(false);
            }
        }
        if self.options.hidden {
            if key == "Escape" || action == Some(39) {
                self.options.hidden = false;
            }
            return Ok(true);
        }
        match action {
            Some(12) => self.change_options(Some(Page::Game))?,
            Some(60) => self.change_options(Some(Page::Keyboard))?,
            Some(48) => {
                if self.manager.visible().any(|w|w.kind!=WindowKind::Popup(0)) {
                    self.manager.close_all()?;
                    self.another = None;
                    self.manager.proc();
                    self.learning = Default::default();
                    self.command_mode = None;
                    self.options.menu = None;
                } else {
                    self.options.menu = Some(super::navigation::Menu::System);
                }
            }
            Some(40) if self.options.menu.is_none() && self.options.current.game.0[10] != 0 => {
                self.options.level_label = !self.options.level_label
            }
            Some(39) if self.options.menu.is_none() => self.options.hidden = true,
            _ if self.options.menu.is_some() => {}
            _ => return Ok(false),
        }
        Ok(true)
    }
    /// A1B472 按住横向滑块时持续采样，移出轨道仍钳制在两端。
    pub(crate) fn drag_volume(&mut self, scene: &Scene, assets: &Assets) -> Result<bool> {
        if self.options.page != Some(Page::Game) || self.options.prompt.is_some() {
            return Ok(false);
        }
        if let (Some((id, _)), Some([px, _])) = (scene.pressed, scene.pointer) {
            let name = &scene.document().controls[id].name;
            #[cfg(not(mobile_platform))]
            if name == hud_scale::SLIDER && self.options.menu.is_none() {
                return self.options.hud_scale.sample(px - scene.states[id].position[0], assets);
            }
            if let Some(channel) = name.strip_prefix("option:volume:") {
                let x = scene.states[id].position[0] - assets.option_sd.int("volume l edge")?;
                return self.options.volume(channel.parse()?, px - x, assets);
            }
        }
        Ok(false)
    }
    /// 处理菜单和设置页自身控件，窗口激活和拖动交由公共窗口分发。
    pub(super) fn option_events(
        &mut self,
        events: &[UiEvent],
        scene: &Scene,
        assets: &Assets,
    ) -> Result<bool> {
        let mut changed = self.drag_volume(scene, assets)?;
        if self.options.capture.is_some()
            && !scene.control_window_focus.is_some_and(|i| {
                let first = scene.control_windows[i].first;
                scene.document().controls[first]
                    .name
                    .starts_with("game-window:option:")
                    && (!scene.right_pressed
                        || scene
                            .hit()
                            .is_some_and(|(id, _)| scene.control_window(id) == Some(i)))
            })
        {
            self.options.capture = None;
            changed = true;
        }
        if self
            .options
            .cooldown
            .is_some_and(|(_, until)| scene.elapsed_ms > until)
        {
            self.options.cooldown = None;
            changed = true;
        }
        for e in events {
            let click = matches!(e.kind, EventKind::Clicked);
            if let Some(editor) = &mut self.options.repeat_editor {
                if !self.manager.find(WINDOW).is_some_and(|w| e.window_generation == Some(w.generation)) {
                    continue;
                }
                if click && matches!(e.name.as_str(), "repeat:close" | "repeat:cancel") {
                    self.options.repeat_editor = None;
                    return Ok(true);
                }
                changed |= editor.event(e)?;
                continue;
            }
            if self.options.prompt.is_some() {
                if self.options.prompt == Some(21226)
                    && e.name == "option:name-type"
                    && let EventKind::Selection(selection) = e.kind
                {
                    self.options.draft.game.0[11] = u32::from(selection == 0);
                    changed = true;
                }
                if click
                    && matches!(
                        e.name.as_str(),
                        "party-yes" | "party-no" | "dialog-ok" | "dialog-close"
                    )
                {
                    self.answer_option(e.name == "party-yes")?;
                    return Ok(true);
                }
                continue;
            }
            if click && let Some(menu) = super::navigation::Menu::button(&e.name) {
                self.options.menu = (self.options.menu != Some(menu)).then_some(menu);
                return Ok(true);
            }
            if self.options.menu.is_some() {
                continue;
            }
            if !e.name.starts_with("option:") && !e.name.starts_with("game-window:option:") {
                continue;
            }
            let Some(handle) = self.manager.find(WINDOW) else {
                continue;
            };
            if e.window_generation != Some(handle.generation) {
                continue;
            }
            match e.kind {
                EventKind::Checked(value) => {
                    let Some(number) = e.name.strip_prefix("option:check:") else {
                        continue;
                    };
                    let number: usize = number.parse()?;
                    if number == 10 && value {
                        self.options.prompt = Some(21226);
                    } else if number == 14
                        && !value
                        && (self.hud.pending_skill_change.is_some()
                            || self
                                .data
                                .skill_info
                                .as_ref()
                                .is_some_and(|info| info.skills.iter().any(|row| row[0] >= 216)))
                    {
                        self.options.prompt = Some(21266);
                    } else {
                        self.options.draft.game.0[number] = u32::from(value);
                    }
                }
                EventKind::Selection(value) if value >= 0 => {
                    let Some(number) = e.name.strip_prefix("option:choice:") else {
                        continue;
                    };
                    self.options.draft.game.0[number.parse::<usize>()?] = value as u32;
                }
                EventKind::ValueChanged(value) if e.name == "option:scroll" => {
                    self.options.capture = None;
                    self.options.group = value.try_into()?;
                }
                EventKind::Clicked => match e.name.as_str() {
                    "option:repeat" if self.options.page == Some(Page::Keyboard) => {
                        self.options.capture = None;
                        self.options.repeat_editor = Some(RepeatEditor::new(&self.options.repeat));
                        self.manager.focus(handle)?;
                        self.manager.raise(handle)?;
                        return Ok(true);
                    }
                    "game-window:option:close" => self.change_options(None)?,
                    "option:cancel" => self.close_options()?,
                    "option:reset" => {
                        self.options.capture = None;
                        // A1D1EE 恢复默认直接保存，三秒内禁止重复提交同一按钮。
                        self.options.cooldown =
                            Some(("reset", scene.elapsed_ms.saturating_add(3000)));
                        self.options.draft.keys = KeyMap::default();
                        self.options.current.keys = self.options.draft.keys;
                    }
                    "option:save" => {
                        self.options.capture = None;
                        if self.options.page == Some(Page::Game) {
                            self.options.apply_game();
                            self.close_options()?;
                        } else if self.options.draft.keys == self.options.current.keys {
                            self.close_options()?;
                        } else {
                            self.options.cooldown =
                                Some(("save", scene.elapsed_ms.saturating_add(3000)));
                            self.options.prompt =
                                Some(if self.options.draft.keys.0.contains(&NOT_USE) {
                                    20012
                                } else {
                                    20011
                                });
                        }
                    }
                    name if name.starts_with("option:key:") => {
                        self.options.capture = Some(name[11..].parse()?)
                    }
                    #[cfg(not(mobile_platform))]
                    hud_scale::SLIDER if self.options.page == Some(Page::Game) => {
                        if let Some([px, _]) = scene.pointer {
                            let x = self.manager.window(handle)?.position[0];
                            let (left, _) = hud_scale::track(assets)?;
                            self.options.hud_scale.sample(px - x - left, assets)?;
                        }
                    }
                    name if name.starts_with("option:volume:") => {
                        if let Some([px, _]) = scene.pointer {
                            let x = self.manager.window(handle)?.position[0];
                            self.options.volume(name[14..].parse()?, px - x, assets)?;
                        }
                    }
                    _ => continue,
                },
                _ => continue,
            }
            changed = true;
        }
        Ok(changed)
    }
}

impl CNRDOptionWindow {
    /// 两种子页共用原 60 号窗口标题、焦点和关闭按钮。
    pub(crate) fn build(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        win: &super::IRDWindow,
        focused: bool,
    ) -> Result<()> {
        let Some(page) = self.page else { return Ok(()) };
        if let Some(editor) = &self.repeat_editor {
            return editor.build(scene, assets, font, win.handle.generation);
        }
        let (size, accessory, label, action) = match page {
            Page::Game => ("set window size", 16, 21145, 12),
            Page::Keyboard => ("key window size", 7, 21146, 60),
        };
        let cells = assets.option_sd.pair(size)?;
        let title = window::title(assets, label, assets.key_name(action)?)?;
        let frame = window::frame(
            scene,
            assets,
            font,
            win,
            window::FrameStyle {
                name: "game-window:option",
                cells,
                accessory,
                title: &title,
            },
            focused,
        )?;
        match page {
            Page::Game => self.game(scene, assets, font, win.position, cells)?,
            Page::Keyboard => self.keyboard(scene, assets, font, win.position)?,
        }
        frame.finish(scene, win.handle.generation, focused)?;
        if let Some(prompt) = self.prompt {
            scene.begin_modal();
            if prompt == 21226 {
                return self.name_type(scene, assets, font, win.handle.generation);
            }
            let message = assets.strings.getStr(prompt)?.to_owned();
            if prompt == 21266 {
                dialog::message(scene, assets, font, &message)?
            } else {
                dialog::question(scene, assets, font, &message, win.handle.generation)?
            }
        }
        Ok(())
    }

    /// 99 号昵称类型窗口，9E8E90、9E8EDC、9E9250 中的单元数、示例和按钮位置。
    fn name_type(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        generation: u64,
    ) -> Result<()> {
        let title = assets.strings.getStr(21226)?.to_owned();
        let [x, y, width, height] = dialog::frame_at(
            scene,
            assets,
            font,
            &title,
            [25, 15],
            [288, 263],
            "dialog-close",
        )?;
        let image = "interface/option/option.img";
        let mut buttons = Vec::new();
        for (i, left) in [19, 153].into_iter().enumerate() {
            layout::image(
                scene,
                assets,
                &format!("option:sample:{i}"),
                image,
                38 + i as i32,
                [x + left, y + 39],
            )?;
            buttons.push(RadioOption {
                position: [[62, 195][i], 123],
                frames: [40, 40, 41, -1],
            });
        }
        scene.add_control(
            Control::new(
                "option:name-type",
                [x, y],
                P::RadioButton {
                    path: image.into(),
                    options: buttons,
                    selection: i32::from(self.draft.game.0[11] == 0),
                },
            )?,
            assets,
        )?;
        for (id, dx, dy) in [
            (3600, 34, 18),
            (3601, 19, 146),
            (3602, 77, 123),
            (3603, 210, 123),
        ] {
            let text = if id == 3601 {
                // 昵称显示键未绑定时省略整条快捷键提示。
                if assets.options.keys.0[40] == NOT_USE {
                    continue;
                }
                assets.strings.getStr(id)?.replacen("%s", assets.key_name(40)?, 1)
            } else {
                assets.strings.getStr(id)?.to_owned()
            };
            for (row, line) in layout::lines(font, &text, width - dx - 19)?
                .into_iter()
                .enumerate()
            {
                layout::text(
                    scene,
                    assets,
                    font,
                    &format!("option:name:{id}:{row}"),
                    &line,
                    [x + dx, y + dy + row as i32 * 13, width - dx, 13],
                    if id == 3601 {
                        [128, 128, 128, 255]
                    } else {
                        [255; 4]
                    },
                )?;
            }
        }
        for (i, (name, label)) in [("party-yes", 0x5398), ("party-no", 0x5399)]
            .into_iter()
            .enumerate()
        {
            let button_width = assets.sprite(layout::COMMON, 12)?.canvas[0];
            layout::numbered_button(
                scene,
                assets,
                font,
                name,
                label,
                [
                    x + width / 2 + (i as i32 - 1) * button_width,
                    y + height - 23,
                ],
                12,
            )?;
        }
        scene.register_window(
            scene.id(scene.modal_start)?,
            generation,
            [x, y, width, height],
            [0; 4],
            true,
        )
    }

    /// A1E5E0 构建原复选、单选、滑块及视频格式列表。背景 36 的逻辑画布为零，保留真实裁剪像素。
    fn game(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        [x, y]: [i32; 2],
        _cells: [i32; 2],
    ) -> Result<()> {
        let values = &self.draft.game.0;
        layout::image(
            scene,
            assets,
            "option:background",
            IMAGE,
            36,
            [x - 1, y + 19],
        )?;
        for (key, number) in CHECKS {
            let [dx, dy] = assets.option_sd.pair(key)?;
            let id = scene.add_control(
                Control::new(
                    format!("option:check:{number}"),
                    [x + dx, y + dy],
                    P::BasicCheckBox {
                        checked: values[number] != 0,
                    },
                )?,
                assets,
            )?;
            if number == GameSettings::VERTICAL_SYNCHRONIZATION_OFF {
                scene.register_help_text(
                    id,
                    [0, 0, 16, 16],
                    [15, 15],
                    assets.strings.getStr(0x5352)?.to_owned(),
                )?;
            }
        }
        for (number, ys, names) in [
            (
                18,
                "screen mode y",
                &["window mode x", "window mode(full) x", "full screen x"][..],
            ),
            (
                3,
                "effect rate y",
                &[
                    "effect rate low x",
                    "effect rate mid x",
                    "effect rate high x",
                    "effect rate auto x",
                ][..],
            ),
            (
                15,
                "space distort effect quality y",
                &[
                    "space distort effect rate low x",
                    "space distort effect rate mid x",
                    "space distort effect rate high x",
                ][..],
            ),
        ] {
            let row = assets.option_sd.int(ys)?;
            let mut options = Vec::new();
            for (i, name) in names.iter().enumerate() {
                let first = if number == 18 {
                    22 + 3 * i as i32
                } else if i == 3 {
                    33
                } else {
                    1 + 3 * i as i32
                };
                let mut dx = assets.option_sd.int(name)?;
                if number == 15 {
                    // 中文 IMG 第 36 帧中 1/4/7 三帧不透明像素的起点（含底图 trim.x-1）。
                    // 原 SD 第二行仍按旧版分隔符定位，直接叠图会在“效果”右侧重复绘制。
                    dx = [101, 146, 188][i] - assets.sprite(IMAGE, first)?.trim[0];
                }
                options.push(RadioOption {
                    frames: [first, first + 1, first + 2, -1],
                    position: [dx, row],
                });
            }
            let id = scene.add_control(
                Control::new(
                    format!("option:choice:{number}"),
                    [x, y],
                    P::RadioButton {
                        path: IMAGE.into(),
                        options,
                        selection: values[number] as i32,
                    },
                )?,
                assets,
            )?;
            if number == 3 {
                for (i, label) in [21452, 21451, 21450, 21462].into_iter().enumerate() {
                    let dx = assets.option_sd.int(names[i])?;
                    let image = assets.sprite(IMAGE, [1, 4, 7, 33][i])?;
                    let dx = dx + image.trim[0];
                    let width = image.width as i32;
                    scene.register_help_text(
                        id,
                        [dx, row, width, 16],
                        [dx, row],
                        assets.strings.getStr(label)?.to_owned(),
                    )?;
                }
            }
        }
        let left = assets.option_sd.int("volume l edge")?;
        let width = assets.option_sd.int("volume r edge")? - left;
        ensure!(width > 0, "invalid volume range");
        for (i, ys) in ["sound volume y", "music volume y"].iter().enumerate() {
            let top = y + assets.option_sd.int(ys)?;
            let min = if i == 0 { 0 } else { 30 };
            let offset = width * (values[4 + i] as i32 - min).max(0) / (100 - min);
            let bar = layout::image(
                scene,
                assets,
                &format!("option:bar:{i}"),
                IMAGE,
                10,
                [x + left, top],
            )?;
            scene.set_image_clip(bar, Some([0, 0, offset, 3]))?;
            layout::image(
                scene,
                assets,
                &format!("option:thumb:{i}"),
                IMAGE,
                11,
                [x + left + offset, top - 6],
            )?;
            let slider = scene.add_control(
                Control::new(
                    format!("option:volume:{i}"),
                    [x + left, top - 6],
                    P::Button(Button {
                        path: IMAGE.into(),
                        frames: [-1; 4],
                    }),
                )?,
                assets,
            )?;
            scene.set_size(slider, [150, 25])?;
        }
        let [dx, dy] = assets.option_sd.pair("file format")?;
        let combo = scene.add_control(
            Control::new(
                "option:choice:20",
                [x + dx, y + dy],
                P::BasicComboBox(ComboBox {
                    list: ListBox {
                        width: 197,
                        rows: 8,
                        alignment: 0,
                        scroll_bar: false,
                        selection: -1,
                    },
                    editable: false,
                    max_units: 0,
                }),
            )?,
            assets,
        )?;
        scene.set_items(
            combo,
            (21454..=21461)
                .map(|id| {
                    Ok(crate::scene::Item {
                        text: assets.strings.getStr(id)?.to_owned(),
                        value: i64::from(id - 21454),
                        enabled: true,
                    })
                })
                .collect::<Result<_>>()?,
        )?;
        if values[20] < 8 {
            scene.set_selection(combo, values[20] as i32)?;
        }
        let save_y = y + assets.option_sd.int("return menu btn y")?;
        let width = assets.sprite(layout::COMMON, 12)?.canvas[0];
        #[cfg(not(mobile_platform))]
        let save_x = {
            let (start, end) = hud_scale::track(assets)?;
            let button = x + start + end + THUMB_WIDTH;
            let gap = (x + dx + 197 - button - width).max(0) / 2;
            let height = assets.sprite(layout::COMMON, 12)?.canvas[1];
            self.hud_scale
                .build(scene, assets, font, x, save_y + (height - THUMB_HEIGHT) / 2)?;
            button + gap
        };
        #[cfg(mobile_platform)]
        let save_x = x + (_cells[0] * 12 - width) / 2;
        layout::numbered_button(
            scene,
            assets,
            font,
            "option:save",
            0x527c,
            [save_x, save_y],
            12,
        )?;
        Ok(())
    }

    /// A1C790 选中项绿色闪烁，未选中项悬停时使用黄色。
    pub fn update_labels(&self, scene: &mut Scene) {
        if self.page != Some(Page::Keyboard) {
            return;
        }
        for i in scene.modal_start..scene.states.len() {
            let Some(key) = scene.document.controls[i]
                .name
                .strip_prefix("option:label:")
            else {
                continue;
            };
            let [x, y] = scene.states[i].position;
            let hovered = scene
                .pointer
                .is_some_and(|[px, py]| (x..x + 66).contains(&px) && (y..y + 12).contains(&py));
            if let P::Text(style) = &mut scene.specs[i] {
                style.rgba = if self.capture.is_some() && self.capture == key.parse().ok() {
                    if scene.elapsed_ms % 1000 < 500 {
                        [0, 255, 0, 255]
                    } else {
                        [255; 4]
                    }
                } else if hovered {
                    [255, 255, 0, 255]
                } else {
                    [255; 4]
                };
            }
        }
    }

    /// A1C790、A1D6E0 的九组底图，行命中与行文字共用 SD 坐标。
    fn keyboard(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        [x, y]: [i32; 2],
    ) -> Result<()> {
        layout::image(
            scene,
            assets,
            "option:background",
            IMAGE,
            17,
            [x - 1, y + 19],
        )?;
        let frame = 12 + self.group as i32 + i32::from(self.group >= 5);
        layout::image(scene, assets, "option:group", IMAGE, frame, [x + 9, y + 26])?;
        let left = x + assets.option_sd.int("key char x")?;
        let top = y + assets.option_sd.int("key char sy")?;
        let step = assets.option_sd.int("key char y term")?;
        for (line, action) in (GROUPS[self.group]..GROUPS[self.group + 1]).enumerate() {
            let pos = [left, top + line as i32 * step];
            let key = self.draft.keys.0[action];
            let selected = self.capture == Some(action);
            let label = if key == NOT_USE {
                "__".to_owned()
            } else {
                assets.keyboard_names[usize::from(key)].clone()
            };
            let name = format!("option:key:{action}");
            let id = scene.add_control(
                Control::new(
                    &name,
                    pos,
                    P::Button(Button {
                        path: IMAGE.into(),
                        frames: [-1; 4],
                    }),
                )?,
                assets,
            )?;
            scene.set_size(id, [66, 12])?;
            layout::styled_text(
                scene,
                assets,
                font,
                &format!("option:label:{action}"),
                &label,
                pos,
                TextStyle {
                    string_id: 0,
                    width: 66,
                    alignment: 1,
                    bold: false,
                    outline: false,
                    line_limit: 1,
                    rgba: if selected { [0, 255, 0, 255] } else { [255; 4] },
                },
            )?;
        }
        let scroll = scene.add_control(
            Control::new(
                "option:scroll",
                [x + 254, y + 21],
                P::VScroll(Scroll {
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
                    range_max: 8,
                }),
            )?,
            assets,
        )?;
        scene.set_size(scroll, [9, 253])?;
        scene.set_scroll_thumb_hover(scroll, 21, assets)?;
        scene.set_value(scroll, self.group as i32)?;
        scene.register_scroll_region(scroll, [-254, -2, 264, 253])?;
        layout::button(scene, assets, font, "option:repeat", "按键连发", [x + 57, y + 276], 12)?;
        for (name, id, dx) in [
            ("reset", 270, 0),
            ("save", 0x527c, 151),
            ("cancel", 0x5399, 208),
        ] {
            let id = layout::numbered_button(
                scene,
                assets,
                font,
                &format!("option:{name}"),
                id,
                [x + dx, y + 276],
                12,
            )?;
            SetEnableControl(
                scene,
                id,
                !(self.cooldown.is_some_and(|(button, _)| button == name)),
            )?;
        }
        Ok(())
    }
}

// newoptionwindow.img 的 11 号帧画布与实际像素均为 10×15。
pub(crate) const THUMB_WIDTH: i32 = 10;
pub(crate) const THUMB_HEIGHT: i32 = 15;

/// 通用设置滑杆沿用原音量轨道、填充和滑块。调用方按自己的数值范围换算位置。
pub(crate) fn draw_slider(
    scene: &mut Scene,
    assets: &mut Assets,
    key: &str,
    [x, y]: [i32; 2],
    width: i32,
    offset: i32,
) -> Result<()> {
    let top = y + 6;
    // 原背景位于 (-1,19)，取轨道及上下各一像素描边，避开左侧原音效字形。
    let sx = assets.option_sd.int("volume l edge")? + 1;
    let sy = assets.option_sd.int("sound volume y")? - 19;
    let rail = layout::image(
        scene,
        assets,
        &format!("{key}-rail"),
        IMAGE,
        36,
        [x - sx, top - sy],
    )?;
    scene.set_image_clip(rail, Some([sx, sy, width + THUMB_WIDTH, 5]))?;
    let fill = layout::image(scene, assets, &format!("{key}-bar"), IMAGE, 10, [x, top])?;
    scene.set_image_clip(fill, Some([0, 0, offset, 3]))?;
    layout::image(
        scene,
        assets,
        &format!("{key}-thumb"),
        IMAGE,
        11,
        [x + offset, y],
    )?;
    let slider = scene.add_control(
        Control::new(
            key,
            [x, y],
            P::Button(Button {
                path: IMAGE.into(),
                frames: [-1; 4],
            }),
        )?,
        assets,
    )?;
    scene.set_size(slider, [width + THUMB_WIDTH, THUMB_HEIGHT])
}
