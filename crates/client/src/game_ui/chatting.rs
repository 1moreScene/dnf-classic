//! CNRDChatting 的输入、收发、分页、筛选与左上角显示。
use crate::global::window::SetEnableControl;
mod input;
#[cfg(all(test, not(mobile_platform)))]
#[path = "chatting/chatting_test.rs"]
mod tests;
use crate::{
    assets::Assets,
    font::Font,
    input::contains,
    layout,
    scene::{EventKind, Scene, UiEvent},
};
use anyhow::Result;
use dnf_protocol::{
    Character, Frame,
    chat::{CHAT, Chat},
};
use dnf_pvf::ui::{
    Control, Parameters, TextStyle,
    parameters::{Button, Scroll, SpriteRef},
};
use serde::Serialize;
use std::{
    collections::{BTreeMap, VecDeque},
    rc::Rc,
};

const IMAGE: &str = "interface/chatting/chatting2.img";
const TABS: usize = 6;
const SYSTEM: usize = 5;
const CATEGORIES: usize = SYSTEM + 16;
const WIDTH: i32 = 290;
const CAPACITY: usize = 500;

/// A66E90 读不到账号配置时，附近接收五类，队伍、公会和师徒同时接收悄悄话。
fn default_filter() -> [u8; TABS * CATEGORIES] {
    let mut flags = [1; TABS * CATEGORIES];
    for category in 0..SYSTEM {
        for tab in 0..TABS {
            flags[category * TABS + tab] =
                u8::from(tab == 0 || tab == category || (category == 4 && tab < SYSTEM));
        }
    }
    flags
}

#[derive(Debug, Clone)]
struct Line {
    received_ms: u64,
    text: String,
    rgba: [u8; 4],
    tabs: [u8; TABS],
}

#[derive(Debug, Clone, Serialize)]
pub struct CNRDChatting {
    #[serde(skip)]
    input: input::ChatInput,
    pub selected: usize,
    pub expanded: bool,
    pub visible: bool,
    pub filter_tab: Option<usize>,
    pub system_menu: bool,
    #[serde(skip)]
    hover_row: Option<usize>,
    #[serde(skip)]
    pub(crate) filter: [u8; TABS * CATEGORIES],
    #[serde(skip)]
    pending: VecDeque<(Chat, Option<String>, [u8; 4])>,
    #[serde(skip)]
    lines: VecDeque<Rc<Line>>,
    #[serde(skip)]
    pages: [VecDeque<Rc<Line>>; TABS],
    scroll: [usize; 2],
    top: i32,
    party_enabled: bool,
    guild_enabled: bool,
    #[serde(skip)]
    now_ms: u64,
    #[serde(skip)]
    announcement:Option<(u64,String,[u8;4])>,
    #[serde(skip)]
    dungeon: bool,
}

impl Default for CNRDChatting {
    /// A5C7B0 清空各页历史，A5AC02 选中第一页。
    fn default() -> Self {
        Self {
            input: Default::default(),
            selected: 0,
            expanded: false,
            visible: false,
            filter_tab: None,
            system_menu: false,
            hover_row: None,
            filter: default_filter(),
            pending: Default::default(),
            lines: Default::default(),
            pages: Default::default(),
            scroll: [0; 2],
            top: 53,
            party_enabled: false,
            guild_enabled: false,
            now_ms: 0,
            announcement:None,
            dungeon: false,
        }
    }
}

impl CNRDChatting {
    /// 427480、42751A 使用主人的名字、原词条和宠物名组成普通频道前缀。
    pub(crate) fn creature_message(&mut self, chat: Chat, speaker: String) {
        self.enqueue(chat, Some(speaker), None);
    }

    /// A62C1A、A62CA1、A62D4D 共用 A5D4F0。播放收信声与名字能否解析、分页是否可见无关。
    fn receive_player(&mut self, chat: Chat, name: Option<String>, audio: &mut crate::audio::SceneAudio) {
        self.enqueue(chat, name, None);
        audio.play("CHAT_MESSAGE");
    }

    /// 42718E..4271AB 的零类型直接使用系统类别 31；普通发言在接收时取角色名，离场不改历史。
    pub(crate) fn receive(
        &mut self,
        frame: &Frame,
        actors: &BTreeMap<u16, Character>,
        local: u16,
        audio: &mut crate::audio::SceneAudio,
    ) -> Option<&Chat> {
        if frame.kind == 0 && frame.opcode == dnf_protocol::chat::SOCIAL_CHAT {
            let (name, chat) = Chat::group(&frame.body).ok()?;
            self.receive_player(chat, Some(name), audio);
            return self.pending.back().map(|(chat, _, _)| chat);
        }
        if frame.kind == 0 && frame.opcode == dnf_protocol::chat::MEGAPHONE {
            let (_, name, chat) = dnf_protocol::chat::Megaphone::receive(&frame.body).ok()?;
            self.enqueue(chat, Some(name), Some(0xff00f2ffu32.to_le_bytes()));
            return self.pending.back().map(|(chat, _, _)| chat);
        }
        if frame.kind != 0 || frame.opcode != CHAT {
            return None;
        }
        // 频道已经拆出完整帧，单条无效正文不应中断同批的区域确认或角色同步。
        let mut chat = Chat::parse(&frame.body).ok()?;
        if chat.text.is_empty() {
            return None;
        }
        let name = match chat.kind {
            0 => {
                chat.kind = 31;
                None
            }
            1 | 7 if chat.actor_id == local => return None,
            1..=3 | 5..=12 => actors.get(&chat.actor_id).map(|c| c.name.clone()),
            // 公告弹窗、特殊喊话、宠物等有独立消费者。
            _ => return None,
        };
        if chat.kind == 31 {
            self.enqueue(chat, name, None);
        } else {
            self.receive_player(chat, name, audio);
        }
        self.pending.back().map(|(chat, _, _)| chat)
    }

    /// 425CA0、4268B8 的本地组队提示直接入系统类别 22，不经类型 2 发言或零类型公告。
    pub(crate) fn party_notice(&mut self, text: String) {
        self.system_notice(22, text);
    }

    /// 42C708..42C9B6 按总量之差显示经验，仅当余额上升才加入 SP 系统页。
    pub(crate) fn progress_notice(
        &mut self,
        assets: &Assets,
        old: &dnf_protocol::inventory::Progress,
        new: &dnf_protocol::inventory::Progress,
    ) -> Result<()> {
        let strings = &assets.strings;
        let gain = i64::from(new.experience) - i64::from(old.experience);
        if gain > 0 {
            let mut detail = String::new();
            let parts = [
                (0xa4c9, new.party_experience),
                (0xa4ca, new.master_apprentice_experience),
                (0xa4cb, new.reward_experience),
            ];
            let base = gain - parts.iter().map(|(_, n)| i64::from(*n)).sum::<i64>();
            if base < gain {
                // D1660C、D16600、D165FC 是客户端使用的三段格式串。
                detail = format!("({}:{base}+", strings.getStr(0xa4c8)?);
                for (key, points) in parts {
                    if points > 0 {
                        detail.push_str(&format!("{}:{points}", strings.getStr(key)?));
                    }
                }
                detail.push(')');
            }
            self.system_notice(
                17,
                strings
                    .getStr(0xa4c7)?
                    .replacen("%d", &gain.to_string(), 1)
                    .replacen("%s", &detail, 1),
            );
        } else if gain < 0 {
            self.system_notice(
                17,
                strings
                    .getStr(0x28b)?
                    .replacen("%d", &(-gain).to_string(), 1),
            );
        }
        if new.skill_points > old.skill_points {
            self.system_notice(19, strings.getStr(0x28c)?.to_owned());
        }
        Ok(())
    }

    /// 944168..9441B1 本机和队友共用升级词条和类别 31。
    pub(crate) fn level_notice(&mut self, assets: &Assets, name: &str, level: u8) -> Result<()> {
        let text = assets
            .strings
            .getStr(0x1f6)?
            .replacen("%s", name, 1)
            .replacen("%d", &level.to_string(), 1);
        self.system_notice(31, text);
        Ok(())
    }

    /// 本地提示复用系统消息页的筛选和配色，不通过玩家发言协议发送。
    pub(crate) fn system_notice(&mut self, kind: u8, text: String) {
        self.system_notice_color(kind, text, None);
    }

    /// A5D3F0 覆盖限时正文并重启四秒计时，A5D4D1 仍把每条原文写入系统页。
    pub(crate) fn announce(&mut self,text:String,rgba:[u8;4]) {
        self.announcement=Some((self.now_ms,text.clone(),rgba));
        self.system_notice_color(31,text,Some(rgba));
    }

    /// A59FB0 前三秒全亮，最后一秒由 BC7400 插值。背景透明度另限制在 200。
    fn announcement_alpha(&self)->Option<u8> {
        let elapsed=self.now_ms.saturating_sub(self.announcement.as_ref()?.0);
        (elapsed<4000).then(|| (255*(4000-elapsed).min(1000)/1000) as u8)
    }

    /// A5BD20 接受调用处指定的颜色，未指定时沿用该消息类别的默认色。
    pub(crate) fn system_notice_color(&mut self, kind: u8, text: String, rgba: Option<[u8; 4]>) {
        self.enqueue(
            Chat {
                kind,
                actor_id: 0,
                text,
            },
            None,
            rgba,
        );
    }

    /// A5BD20 共用排版队列，保留本地系统信息与频道通知的到达次序。
    fn enqueue(&mut self, chat: Chat, name: Option<String>, rgba: Option<[u8; 4]>) {
        // A5BB63..A5BB98 只记有发言者的悄悄话。发送端回显、错误和筛选都不改回复对象。
        if matches!(chat.kind, 1 | 7) && name.is_some() {
            self.input.last_sender.clone_from(&name);
        }
        // 每条非空正文至少占一行；同帧大量到达时也限制待排版队列。
        if self.pending.len() == CAPACITY {
            self.pending.pop_front();
        }
        let color = rgba.unwrap_or_else(|| Self::color(chat.kind));
        self.pending.push_back((chat, name, color));
    }

    /// A5BB1E 的跳表决定普通消息分组，16..31 各占一行系统筛选值。
    fn category(kind: u8) -> usize {
        match kind {
            1 | 7 => 4,
            2 | 11 => 1,
            6 => 2,
            8 => 3,
            16..=31 => SYSTEM + usize::from(kind - 16),
            _ => 0,
        }
    }

    /// A59100 按原消息类型选择 ABGR 颜色，再将颜色传给公共文字控件。
    fn color(kind: u8) -> [u8; 4] {
        let abgr: u32 = match kind {
            1 | 7 => 0xffabffa9,
            2 | 11 => 0xffedd568,
            3 | 5 | 9 | 10 => 0xffffffff,
            6 => 0xfff54cff,
            8 => 0xff0092ff,
            12 => 0xff00fafa,
            _ => 0xff9bc8e6,
        };
        abgr.to_le_bytes()
    }

    /// A5B8F0 只在新行入队时读取过滤表；A5B770 淘汰最老记录及所有引用。
    fn append(&mut self, kind: u8, text: String, rgba: [u8; 4]) {
        let start = Self::category(kind) * TABS;
        let tabs = std::array::from_fn(|i| self.filter[start + i]);
        let line = Rc::new(Line {
            received_ms: self.now_ms,
            text,
            rgba,
            tabs,
        });
        for (page, flag) in self.pages.iter_mut().zip(tabs) {
            if flag != 0 {
                page.push_back(line.clone());
            }
        }
        self.lines.push_back(line);
        if self.lines.len() > CAPACITY
            && let Some(old) = self.lines.pop_front()
        {
            for (page, flag) in self.pages.iter_mut().zip(old.tabs) {
                if flag != 0 {
                    page.pop_front();
                }
            }
            if old.tabs[self.selected] != 0 {
                for pos in &mut self.scroll {
                    *pos = pos.saturating_sub(1);
                }
            }
        }
    }

    /// A5BD20 先扣除发送者宽度，续行按 EBC104 的十个空格重新排版。只在原来位于末尾时跟随。
    fn flush(&mut self, font: &mut Font) -> Result<bool> {
        if self.pending.is_empty() {
            return Ok(false);
        }
        let limits = self.limits();
        let at_end = std::array::from_fn::<_, 2, _>(|i| self.scroll[i] == limits[i]);
        while let Some((chat, name, rgba)) = self.pending.pop_front() {
            // 不让单条不可绘制的外部消息中断整个地图的刷新。
            if !chat
                .text
                .chars()
                .all(|c| matches!(c, '\r' | '\n') || font.accepts_input(c))
            {
                continue;
            }
            let rows = if let Some(name) = name {
                let prefix = format!("{name} : ");
                layout::lines_with_prefix(font, &chat.text, WIDTH, &prefix, "          ")?
            } else {
                layout::lines(font, &chat.text, WIDTH)?
            };
            for line in rows {
                self.append(chat.kind, line, rgba);
            }
        }
        for (i, limit) in self.limits().into_iter().enumerate() {
            if at_end[i] {
                self.scroll[i] = limit;
            }
        }
        Ok(true)
    }

    /// A592B0、A670A0 分别使用普通八行与展开十九行的范围。
    fn limits(&self) -> [usize; 2] {
        [8, 19].map(|rows| self.pages[self.selected].len().saturating_sub(rows))
    }

    /// 95194D、42641A 按实际队伍状态启用队伍页，退队后回到附近。副本沿用会话时钟。
    pub(crate) fn update(
        &mut self,
        font: &mut Font,
        now_ms: u64,
        dungeon: bool,
        in_party: bool,
    ) -> Result<bool> {
        self.now_ms = now_ms;
        let scene_changed = self.dungeon != dungeon;
        if scene_changed {
            self.dungeon = dungeon;
            self.place_below_bars(0);
        }
        let enabled = in_party || dungeon;
        let mut changed = self.party_enabled != enabled;
        if changed && !enabled {
            self.input.leave_party();
            self.selected = 0;
            self.scroll = self.limits();
        }
        self.party_enabled = enabled;
        changed |= self.flush(font)?;
        if self.announcement.is_some() {
            match self.announcement_alpha() {
                None => {self.announcement=None;changed=true;}
                Some(alpha) => changed|=alpha!=255,
            }
        }
        Ok(changed || scene_changed)
    }

    /// 副本预留怪物血条，决斗场只为实际排出的第二排血条让位，不改变发言频道或消息时效。
    pub(crate) fn place_below_bars(&mut self, extra_height: i32) {
        self.top = if self.dungeon { 85 } else { 53 + extra_height };
    }

    /// A67DF0 的页签悬停从 33 开始，早于正文面板的 53。连同悬停区一起避开救人气泡。
    pub(crate) fn place_below_revival(&mut self, bottom: i32) {
        self.top = self.top.max(bottom + (53 - 33));
    }

    /// 触屏聊天页签在血蓝槽、展开的状态图标下方，滚动条、正文和悬停范围同步移动。
    fn touch_offset(&self, scene: &Scene) -> i32 {
        if scene.touch_controls {
            (scene.touch_chat_top - self.top).max(0)
        } else {
            0
        }
    }

    /// 原版悬停区以画幅左缘为零点。仅手动判定时换算，公共控件直接使用移动后的坐标。
    fn local_pointer(&self, scene: &Scene) -> Option<[i32; 2]> {
        let [x, y] = scene.pointer?;
        Some([x - scene.screen_view().left, y - self.touch_offset(scene)])
    }

    /// A67DF0 的悬停区只覆盖左侧和标签带，A682C0 另保留两级菜单的命中范围。
    pub(crate) fn pointer(&mut self, scene: &Scene, enabled: bool) -> bool {
        let top = self.top;
        let offset = top - 53;
        let pointer = self.local_pointer(scene);
        let held = scene
            .drag
            .is_some_and(|(id, _, _)| scene.document().controls[id].name == "chat:scroll");
        let visible = enabled
            && scene.window_focused
            && (held
                || pointer.is_some_and(|p| {
                    if scene.pointer_over_window() {
                        return false;
                    }
                    contains(
                        [0, 39 + offset, 91, if self.expanded { 343 } else { 152 }],
                        p,
                    ) || contains([0, 33 + offset, 347, 26], p)
                        || self.filter_tab.is_some_and(|tab| {
                            let x = 18 + 43 * tab as i32;
                            contains([x, top - 3, 62, 108], p)
                                || self.system_menu && contains([x + 56, top + 79, 106, 256], p)
                        })
                }));
        let hover_row = self.filter_tab.zip(pointer).and_then(|(tab, p)| {
            (0..=SYSTEM).find(|&row| contains(Self::row_rect(tab, top, row), p))
        });
        let changed = visible != self.visible || hover_row != self.hover_row;
        self.hover_row = hover_row;
        crate::global::window::SetGlobalChattingVisible(self, visible);
        changed
    }

    /// A68E40 切页和移出时同时关闭两级筛选。
    pub(crate) fn close_filter(&mut self) {
        self.filter_tab = None;
        self.system_menu = false;
    }

    /// 公共控件已完成层级命中和释放检查。返回值只标记需要重建的变化。
    pub(crate) fn event(&mut self, event: &UiEvent) -> Result<bool> {
        let Some(action) = event.name.strip_prefix("chat:") else {
            return Ok(false);
        };
        if self.input.event(event, self.party_enabled, self.guild_enabled) {
            return Ok(true);
        }
        if let EventKind::ValueChanged(value) = event.kind
            && action == "scroll"
        {
            let i = usize::from(self.expanded);
            let next = usize::try_from(value)?.min(self.limits()[i]);
            return Ok(std::mem::replace(&mut self.scroll[i], next) != next);
        }
        let right = matches!(event.kind, EventKind::RightClicked);
        if !right && !matches!(event.kind, EventKind::Clicked) {
            return Ok(false);
        }
        if let Some(tab) = action.strip_prefix("tab:").filter(|_| !right) {
            self.selected = tab.parse()?;
            self.scroll = self.limits();
            self.close_filter();
        } else if let Some(tab) = action.strip_prefix(if right { "tab:" } else { "plus:" }) {
            self.filter_tab = Some(tab.parse()?);
            self.system_menu = false;
        } else if right {
            return Ok(false);
        } else if action == "resize" {
            self.expanded = !self.expanded;
        } else if let Some(tab) = self.filter_tab {
            if action == "system" {
                self.system_menu = !self.system_menu;
            } else if action == "all" {
                let value = u8::from(!self.all(tab));
                for category in SYSTEM..CATEGORIES {
                    self.filter[category * TABS + tab] = value;
                }
            } else if let Some(row) = action.strip_prefix("filter:") {
                self.filter[row.parse::<usize>()? * TABS + tab] ^= 1;
            } else {
                return Ok(false);
            }
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    /// 系统子菜单的全体勾选由十六个分项实时计算。
    fn all(&self, tab: usize) -> bool {
        (SYSTEM..CATEGORIES).all(|row| self.filter[row * TABS + tab] != 0)
    }

    /// A695B0 按原图帧组合按钮，使用公共 Scene 的四态命中、焦点和捕获。
    fn button(
        scene: &mut Scene,
        assets: &mut Assets,
        name: &str,
        position: [i32; 2],
        frames: [i32; 4],
    ) -> Result<crate::scene::ControlId> {
        scene.add_control(
            Control::new(
                format!("chat:{name}"),
                position,
                Parameters::Button(Button {
                    path: IMAGE.into(),
                    frames,
                }),
            )?,
            assets,
        )
    }

    /// A67EB0 按按钮画布宽度排布，选中标签上移两像素，系统页使用独立帧组。
    fn panel(&self, scene: &mut Scene, assets: &mut Assets) -> Result<()> {
        let y = self.top;
        let size = i32::from(self.expanded);
        let [w, h] = assets.sprite(IMAGE, size)?.canvas;
        Self::button(scene, assets, "background", [0, y], [size; 4])?;
        for tab in 0..TABS {
            let index = tab as i32;
            let first = if tab == SYSTEM { 95 } else { 18 + 6 * index };
            let active = tab == self.selected;
            let frames = if active {
                [first, first + 1, first + 1, first + 5]
            } else {
                [first + 2, first + 3, first + 4, first + 5]
            };
            let x = 18 + assets.sprite(IMAGE, first)?.canvas[0] * index;
            let top = y - if active { 18 } else { 16 };
            let id = Self::button(scene, assets, &format!("tab:{tab}"), [x, top], frames)?;
            if tab == 1 && !self.party_enabled {
                SetEnableControl(scene, id, false)?;
            }
            // A58F20 仅禁用页签本体，独立加号仍可设置该页的过滤。
            Self::button(
                scene,
                assets,
                &format!("plus:{tab}"),
                [x + 29, top + 5],
                [104, 105, 106, -1],
            )?;
        }
        let max = self.limits()[size as usize];
        let scroll = scene.add_control(
            Control::new(
                "chat:scroll",
                [3, y + 3],
                Parameters::VScroll(Scroll {
                    up: Button {
                        path: IMAGE.into(),
                        frames: [2, 3, 3, 2],
                    },
                    down: Button {
                        path: IMAGE.into(),
                        frames: [4, 5, 5, 4],
                    },
                    track: SpriteRef {
                        path: IMAGE.into(),
                        frame: 6 + size,
                    },
                    thumb_frame: if max == 0 { -1 } else { 9 },
                    range_max: max as u32,
                }),
            )?,
            assets,
        )?;
        scene.register_scroll_region(scroll, [-3, -3, w, h])?;
        scene.set_value(scroll, self.scroll[size as usize] as i32)?;
        Self::button(
            scene,
            assets,
            "resize",
            [3, y + if self.expanded { 295 } else { 126 }],
            [107, 108, 109, 107],
        )?;
        Ok(())
    }

    /// A68390 一级菜单每行只有中间三十三像素可选，命中和高亮共用。
    fn row_rect(tab: usize, top: i32, row: usize) -> [i32; 4] {
        [26 + 43 * tab as i32, top + 4 + 16 * row as i32, 33, 16]
    }

    /// A691A0 绘制筛选层；A68390、A674F0 的复选范围小于背景图。
    fn menu(&self, scene: &mut Scene, assets: &mut Assets, tab: usize) -> Result<()> {
        let x = 18 + 43 * tab as i32;
        let y = self.top - 3;
        Self::button(scene, assets, "menu", [x, y], [102; 4])?;
        for row in 0..=SYSTEM {
            let name = if row == SYSTEM {
                "system".to_owned()
            } else {
                format!("filter:{row}")
            };
            let dy = 16 * row as i32;
            let [left, top, w, h] = Self::row_rect(tab, self.top, row);
            let id = Self::button(scene, assets, &name, [left, top], [-1; 4])?;
            scene.set_size(id, [w, h])?;
            if row < SYSTEM && self.filter[row * TABS + tab] != 0 {
                layout::image(
                    scene,
                    assets,
                    &format!("chat:check:{row}"),
                    IMAGE,
                    15,
                    [x + 9, y + 10 + dy],
                )?;
            }
        }
        if let Some(row) = self.hover_row {
            let mark = layout::image(
                scene,
                assets,
                "chat:highlight",
                IMAGE,
                85,
                [x + 2, y + 4 + 16 * row as i32],
            )?;
            scene.set_alpha(mark, 0x80)?;
        }
        if self.system_menu {
            Self::button(scene, assets, "system-menu", [x + 56, y + 82], [103; 4])?;
            let all = Self::button(scene, assets, "all", [x + 57, y + 83], [-1; 4])?;
            scene.set_size(all, [81, 20])?;
            if self.all(tab) {
                layout::image(scene, assets, "chat:check:all", IMAGE, 15, [x + 64, y + 91])?;
            }
            for row in SYSTEM..CATEGORIES {
                let top = y + 108 + 14 * (row - SYSTEM) as i32;
                let id = Self::button(
                    scene,
                    assets,
                    &format!("filter:{row}"),
                    [x + 56, top],
                    [-1; 4],
                )?;
                scene.set_size(id, [82, 14])?;
                if self.filter[row * TABS + tab] != 0 {
                    layout::image(
                        scene,
                        assets,
                        &format!("chat:check:{row}"),
                        IMAGE,
                        15,
                        [x + 64, top + 3],
                    )?;
                }
            }
        }
        Ok(())
    }

    /// A675C0 的正文独立于悬停背景，A67F90 定位到左边二十一、顶边加八。
    pub(crate) fn build(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
    ) -> Result<()> {
        let first = scene.states.len();
        if self.visible {
            self.panel(scene, assets)?;
        }
        let offset = self.scroll[usize::from(self.expanded)];
        // 生存战的战绩和复活数字只挤占当前可见行，不改动聊天历史、筛选或滚动位置。
        let width = scene.touch_pvp_revival.or(scene.touch_pvp_info)
            .map(|[x, _]| x).or_else(|| scene.touch_war.as_ref()?.scores.map(|r| r[0]))
            .map_or(WIDTH, |x| (x - scene.screen_view().left - 21 - 5).clamp(1, WIDTH));
        let mut row = 0;
        let limit = if self.expanded { 19 } else { 8 };
        for line in self.pages[self.selected]
            .iter()
            .skip(offset)
            // 951B95、A67663 仅副本收起背景时跳过超过十秒的记录，展开仍可回看。
            .filter(|line| {
                !self.dungeon
                    || self.visible
                    || self.now_ms.saturating_sub(line.received_ms) <= 10_000
            })
            .take(limit)
        {
            if row == limit { break; }
            if width < WIDTH {
                for part in layout::lines(font, &line.text, width)?.iter().take(limit - row) {
                    self.draw_line(scene, assets, font, "chat", row, part, line.rgba)?;
                    row += 1;
                }
            } else {
                self.draw_line(scene, assets, font, "chat", row, &line.text, line.rgba)?;
                row += 1;
            }
        }
        if let Some(tab) = self.filter_tab {
            self.menu(scene, assets, tab)?;
        }
        // 正文与筛选、滚动条一起靠左，独立的发言栏仍然以底栏中点为准。
        scene.align_left_from(first);
        let dy = self.touch_offset(scene);
        if dy > 0 {
            for state in &mut scene.states[first..] {
                state.position[1] += dy;
            }
        }
        // A5A055…A5A0CA 用 A5A9E6 装入的 Chatting2.img，提示本身不随聊天记录滚动。
        if let Some((_,text,rgba))=&self.announcement && let Some(alpha)=self.announcement_alpha() {
            let bg=layout::image(scene,assets,"chat:announcement",IMAGE,68,[71,352])?;
            scene.set_alpha(bg,alpha.min(200))?;
            let width=font.width(text)?;
            let mut color=*rgba;
            color[3]=alpha;
            layout::text(scene,assets,font,"chat:announcement:text",text,[71,361,width,0],color)?;
        }
        self.input.build(scene, assets, font, self.party_enabled, self.guild_enabled)
    }

    /// 选图窗口只在前景重绘本次拒绝的正文，不把之前的城镇聊天和输入控件盖到地图上。
    pub(crate) fn build_entry_notices(
        &self, scene: &mut Scene, assets: &mut Assets, font: &mut Font, notices: &[String],
    ) -> Result<()> {
        let first = scene.states.len();
        let mut i = 0;
        for text in notices {
            for row in layout::lines(font, text, WIDTH)? {
                self.draw_line(scene, assets, font, "worldmap-chat", i, &row, Self::color(31))?;
                i += 1;
            }
        }
        scene.align_left_from(first);
        Ok(())
    }

    /// 系统消息与普通聊天共用描边、行距和位置。
    fn draw_line(
        &self, scene: &mut Scene, assets: &mut Assets, font: &mut Font,
        prefix: &str, i: usize, text: &str, rgba: [u8; 4],
    ) -> Result<()> {
        let id = layout::styled_text(
            scene,
            assets,
            font,
            &format!("{prefix}:line:{i}"),
            text,
            [21, self.top + 8 + 16 * i as i32],
            TextStyle {
                string_id: 0,
                width: WIDTH as u16,
                alignment: 0,
                bold: false,
                outline: false,
                line_limit: 1,
                rgba,
            },
        )?;
        scene.set_text_layout(
            id,
            crate::scene::TextLayout::TextBoxBorder {
                rgba: [0, 0, 0, 255],
            },
        )?;
        Ok(())
    }
}
