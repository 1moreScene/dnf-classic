//! 954010 对应的常驻窗、弹窗与只读页面。没有业务数据时不构造玩家、频道、竞拍记录。
use crate::global::window::SetEnableControl;
use super::super::{IRDWindow, mail};
use super::{GameUi, WindowKind, town_map::TownMap, window};
use crate::{
    assets::Assets,
    font::Font,
    layout,
    scene::{EventKind, Scene, UiEvent},
    tabs::Tab,
};
mod handbook;
use WindowKind::{Popup, Resident};
use anyhow::{Context, Result};
use dnf_pvf::{
    quest::{Episode, Quest},
    ui::Document,
};
use std::{collections::BTreeMap, sync::Arc};

// 640×480 进行中的任务窗口，首行位于 (370,157)。
const ACTIVE_POSITION: [i32; 2] = [370, 139];

#[derive(Clone, Debug, Default)]
pub(crate) struct Windows {
    pub(crate) pvp_channels: Vec<(u8, String)>,
    /// 由本机入座和离房通知更新。仅浏览决斗场目录时仍使用城镇菜单。
    pub(crate) in_pvp_room: bool,
    pub(crate) shortcut: Option<(super::Menu, &'static str)>,
    pub(crate) map: Option<TownMap>,
    pub(super) regions: Vec<Arc<super::town_map::Region>>,
    pages: BTreeMap<WindowKind, Page>,
    book: Vec<(String, String)>,
}
#[derive(Clone, Debug, Default)]
struct Page {
    npc: Option<u32>,
    tab: usize,
    start: usize,
    fields: BTreeMap<String, String>,
    selected: Option<usize>,
    owner: Option<WindowKind>,
    chapter_page: usize,
}

const WINDOWS: &[(WindowKind, &str)] = &[
    (Popup(0), "guide"),
    (Popup(2), "partner"),
    (Popup(16), "community"),
    (Popup(151), "rapid"),
    (Popup(79), "pvp"),
    (Popup(86), "war"),
    (Resident(18), "auction"),
    (Resident(21), "tutorial"),
    (Resident(22), "explain"),
    (Resident(16), "quests"),
    (Resident(14), "active"),
    (Resident(9), "quest-info"),
    (Resident(17), "episode"),
];

impl Windows {
    /// 子控件带窗口前缀，焦点和拖动仍由公共窗口管理器按代际校验。
    pub(crate) fn kind(name: &str) -> Option<WindowKind> {
        let prefix = name.strip_prefix("game-window:")?.split_once(':')?.0;
        WINDOWS.iter().find(|r| r.1 == prefix).map(|r| r.0)
    }
    /// 同一登记表用于构造控件名和事件反查。
    pub(crate) fn name(kind: WindowKind) -> Option<&'static str> {
        WINDOWS.iter().find(|r| r.0 == kind).map(|r| r.1)
    }
}

impl GameUi {
    /// ESC 或另一常驻窗口占用同侧槽时，目录外的说明页不能继续引用旧的选择。
    pub(crate) fn sync_navigation_windows(&mut self) -> Result<()> {
        self.sync_enchant_windows()?;
        if self.quest.tracked.is_empty() {
            if self.manager.find(Popup(0)).is_some() {
                self.close_navigation_window(Popup(0))?;
            }
        } else if self.manager.find(Popup(0)).is_none() {
            self.manager.open(Popup(0), [483, 133])?;
            self.navigation.pages.insert(Popup(0), Page::default());
        }
        if self.navigation.pages.is_empty() {
            return Ok(());
        }
        if let Some(owner) = self
            .navigation
            .pages
            .get(&Resident(9))
            .and_then(|p| p.owner)
            && (self.manager.find(owner).is_none()
                || (matches!(owner, Resident(14) | Popup(0))
                    && self.navigation.pages[&Resident(9)].npc.is_none()
                    && self
                        .navigation
                        .pages
                        .get(&Resident(9))
                        .and_then(|p| p.selected)
                        .is_none_or(|id| !self.quest.active.contains_key(&(id as u16)))))
        {
            self.close_navigation_window(Resident(9))?;
        }
        for (parent, child) in [(21, 22), (16, 17)] {
            if self.manager.find(Resident(parent)).is_none()
                && self.manager.find(Resident(child)).is_some()
            {
                self.close_navigation_window(Resident(child))?;
            }
        }
        self.navigation
            .pages
            .retain(|&kind, _| self.manager.find(kind).is_some());
        Ok(())
    }

    /// 953440(14, 0) 只打开右栏，不能像快捷键那样切换窗口或关闭左侧 NPC 委托。
    pub(in crate::game_ui) fn show_active_quests(&mut self, assets: &Assets) -> Result<()> {
        self.load_quest_faces(assets)?;
        if self.manager.find(Resident(14)).is_none() {
            self.manager.open(Resident(14), ACTIVE_POSITION)?;
            self.navigation.pages.insert(Resident(14), Page::default());
        }
        Ok(())
    }

    /// 4A28E0 定位进行中任务、详情和 107 号对白。点击标记与拜访回包共用。
    pub(in crate::game_ui) fn open_npc_quest_detail(
        &mut self, assets: &Assets, npc: u32, id: u16, now: u64,
    ) -> Result<()> {
        self.close_npc()?;
        self.close_storage()?;
        self.close_emblem()?;
        self.show_active_quests(assets)?;
        self.show_quest_detail(assets, npc, id, now, Some(Resident(14)))
    }

    /// A2245E..A2247D 复用常驻 9 与 107。续接沿用当前目录，不额外打开进行中列表。
    pub(in crate::game_ui) fn show_quest_detail(
        &mut self, assets: &Assets, npc: u32, id: u16, now: u64, owner: Option<WindowKind>,
    ) -> Result<()> {
        let right = owner == Some(Resident(16));
        let point = if right { [333, 153] } else { [78, 153] };
        self.manager.open_on_side(Resident(9), point, usize::from(right))?;
        self.navigation.pages.insert(Resident(9), Page {
            selected: Some(usize::from(id)),
            owner,
            npc: Some(npc),
            ..Page::default()
        });
        self.select_manual_quest(id, assets, now, !self.quest.active.contains_key(&id))
    }

    /// 限定头顶和续接创建的委托详情，普通进行中列表不能借此接取新任务。
    pub(in crate::game_ui) fn npc_offer_detail(&self, id: u16, npc: u32) -> bool {
        self.manager.find(Resident(9)).is_some() && self.navigation.pages.get(&Resident(9))
            .is_some_and(|page| page.npc == Some(npc) && page.selected == Some(usize::from(id)))
    }

    /// 仅回收频道已确认结束且仍指向该任务的详情，列表继续显示其余任务。
    pub(crate) fn close_resolved_detail(&mut self, id: u16) -> Result<()> {
        if self
            .navigation
            .pages
            .get(&Resident(9))
            .is_some_and(|p| p.selected == Some(usize::from(id)))
        {
            self.close_navigation_window(Resident(9))?;
        }
        Ok(())
    }

    /// 已加入公会的角色通过原公会窗口请求成员，菜单与社区页签共用同一次刷新。
    fn open_navigation_guild(&mut self) -> Result<()> {
        self.close_navigation_window(Popup(16))?;
        self.open_guild()?;
        self.guild_window.refresh = true;
        Ok(())
    }

    /// 954299、954306 的打开参数分别选择伙伴、社区的初始页。
    pub(super) fn open_navigation_window(&mut self, name: &str, assets: &Assets) -> Result<()> {
        let (kind, tab, point) = match name {
            "community:guild" if self.data.guild.is_some() => return self.open_navigation_guild(),
            "community:cafe" | "community:partner" => {
                (Popup(2), usize::from(name == "community:cafe"), [334, 153])
            }
            "community:friends" | "community:guild" | "community:mentor" | "community:block" => {
                let tab = match name {
                    "community:guild" => 1,
                    "community:mentor" => 2,
                    "community:block" => 3,
                    _ => 0,
                };
                (Popup(16), tab, [214, 82])
            }
            "community:rapid" => (Popup(151), 0, [(640 - 13 * 12) / 2, (480 - 8 * 13) / 2]),
            "contents:pvp" => (Popup(79), 0, [32, 62]),
            "contents:war" => (Popup(86), 0, [334, 160]),
            "contents:auction" => (Resident(18), 0, [30, 120]),
            "service:tutorial" => {
                if self.navigation.book.is_empty() {
                    self.navigation.book =
                        dnf_pvf::town::tutorial::book(&assets.pvf.read("etc/tutorialbook.etc")?)?
                            .iter()
                            .map(|(a, b)| Ok((assets.script_text(a)?, assets.script_text(b)?)))
                            .collect::<Result<_>>()?;
                }
                (Resident(21), 0, [78, 153])
            }
            "myinfo:quests" | "myinfo:active" => {
                if self.quest.table.is_empty() {
                    self.quest.table = Arc::new(Quest::catalog(&assets.pvf)?);
                }
                if name == "myinfo:quests" {
                    self.load_quest_episodes(assets)?;
                }
                self.refresh_quest_creature(assets)?;
                if name == "myinfo:active" {
                    self.load_quest_faces(assets)?;
                }
                (
                    if name == "myinfo:quests" {
                        Resident(16)
                    } else {
                        Resident(14)
                    },
                    0,
                    if name == "myinfo:quests" {
                        // 本版 640×480 任务手册截屏中的左窗原点。
                        [86, 155]
                    } else {
                        ACTIVE_POSITION
                    },
                )
            }
            _ => anyhow::bail!("unknown navigation action {name}"),
        };
        if let Some(h) = self.manager.find(kind) {
            if matches!(kind, Resident(_)) {
                self.close_navigation_window(kind)?;
                return Ok(());
            }
            self.manager.focus(h)?;
            self.manager.raise(h)?;
        } else {
            if matches!(kind, Resident(_)) {
                self.close_npc()?;
                self.close_storage()?;
            }
            self.manager.open(kind, point)?;
        }
        self.navigation.pages.insert(
            kind,
            Page {
                tab,
                start: if kind == Resident(16) {
                    self.handbook_start()
                } else {
                    0
                },
                ..Page::default()
            },
        );
        Ok(())
    }

    /// 关闭目录时一同回收其所属说明页。关闭说明页则保留目录位置。
    pub(in crate::game_ui) fn close_navigation_window(&mut self, kind: WindowKind) -> Result<()> {
        if let Some(h) = self.manager.find(kind) {
            self.manager.close(h)?;
            self.manager.proc();
        }
        self.navigation.pages.remove(&kind);
        if self
            .navigation
            .pages
            .get(&Resident(9))
            .is_some_and(|p| p.owner == Some(kind))
        {
            self.close_navigation_window(Resident(9))?;
        }
        match kind {
            Resident(21) => self.close_navigation_window(Resident(22))?,
            Resident(9) => self.quest.confirm_giveup = None,
            Resident(16) => self.close_navigation_window(Resident(17))?,
            _ => {}
        }
        Ok(())
    }

    /// 页签、列表、滚动和本地查询条件只修改本窗口状态，未接入的提交按钮不产生请求。
    pub(crate) fn navigation_window_event(
        &mut self,
        kind: WindowKind,
        event: &UiEvent,
        assets: &Assets,
        now: u64,
    ) -> Result<bool> {
        if kind == Resident(9)
            && event.name.starts_with("quest:choice:pick:")
            && matches!(event.kind, EventKind::Clicked)
        {
            return Ok(self
                .navigation
                .pages
                .get(&kind)
                .and_then(|p| p.selected)
                .is_some_and(|id| self.choose_reward(id as u16, &event.name, false)));
        }
        let Some((_, action)) = event
            .name
            .strip_prefix("game-window:")
            .and_then(|v| v.split_once(':'))
        else {
            return Ok(false);
        };
        let Some(page) = self.navigation.pages.get_mut(&kind) else {
            return Ok(false);
        };
        match &event.kind {
            EventKind::Checked(on) if kind == Resident(14) && action.starts_with("track:") => {
                self.track_quest(assets, action[6..].parse()?, *on)?;
            }
            EventKind::ValueChanged(n) if action == "scroll" => page.start = (*n).try_into()?,
            EventKind::TextChanged(t) => {
                page.fields.insert(action.to_owned(), t.clone());
            }
            EventKind::Clicked => {
                if kind == Popup(0)
                    && let Some(id) = action.strip_prefix("remove:")
                {
                    self.track_quest(assets, id.parse()?, false)?;
                    return Ok(true);
                }
                if kind == Resident(9) && matches!(action, "accept" | "giveup" | "finish") {
                    let id = u16::try_from(page.selected.context("missing quest selection")?)?;
                    return Ok(self.manual_action(id, action));
                }
                if matches!(action, "close" | "cancel button")
                    || (matches!(kind, Resident(9 | 17)) && action == "back")
                {
                    self.close_navigation_window(kind)?;
                } else if let Some(tab) = action.strip_prefix("tab:") {
                    page.tab = tab.parse()?;
                    page.start = 0;
                    page.selected = None;
                    if kind == Popup(16) && page.tab == 1 && self.data.guild.is_some() {
                        self.open_navigation_guild()?;
                    }
                    if kind == Resident(16) {
                        self.close_navigation_window(Resident(17))?;
                        if self
                            .navigation
                            .pages
                            .get(&Resident(9))
                            .is_some_and(|p| p.owner == Some(kind))
                        {
                            self.close_navigation_window(Resident(9))?;
                        }
                    }
                } else if let Some(id) = action.strip_prefix("replay:") {
                    let id = id.parse()?;
                    if let Some(q) = self.quest.table.get(&id)
                        && self.completed_quests.contains(&id)
                    {
                        let text = assets.script_text(&q.depend)?;
                        self.open_dialog_lines(assets, &text, q.npc, now, None)?;
                    }
                } else if let Some(index) = action.strip_prefix("chapter:") {
                    let index = index.parse()?;
                    page.selected = Some(index);
                    page.chapter_page = 0;
                    self.close_storage()?;
                    self.manager.open(Resident(17), [334, 153])?;
                    self.navigation.pages.insert(
                        Resident(17),
                        Page {
                            selected: Some(index),
                            ..Default::default()
                        },
                    );
                } else if matches!(action, "prev" | "next") {
                    if action == "next" {
                        page.chapter_page += 1;
                    } else {
                        page.chapter_page = page.chapter_page.saturating_sub(1);
                    }
                } else if let Some(row) = action.strip_prefix("row:") {
                    let selected = Some(row.parse()?);
                    let (detail, point) = match kind {
                        Resident(21) => (Resident(22), [334, 153]),
                        Resident(16) => (Resident(9), [333, 153]),
                        Resident(14) | Popup(0) => (Resident(9), [78, 153]),
                        _ => return Ok(false),
                    };
                    self.close_emblem()?;
                    self.close_storage()?;
                    if detail == Resident(9) {
                        let id = u16::try_from(selected.context("quest selection")?)?;
                        // 989757 从右侧列表点开详情时，常驻 9 替换左侧的 NPC 委托。
                        if kind == Resident(14) && self.quest.owner.is_some() {
                            self.close_quests();
                        }
                        self.manager.open_on_side(
                            detail,
                            point,
                            usize::from(kind == Resident(16)),
                        )?;
                        self.select_manual_quest(id, assets, now, kind == Resident(16))?;
                    } else {
                        self.manager.open(detail, point)?;
                    }
                    self.navigation.pages.insert(
                        detail,
                        Page {
                            selected,
                            owner: Some(kind),
                            ..Page::default()
                        },
                    );
                } else if action == "help" || action == "back" {
                    page.selected = (action == "help").then_some(0);
                    page.start = 0;
                } else if action == "reset" {
                    page.fields.clear();
                } else {
                    return Ok(false);
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// 以工厂类型确定外框。各页持有的选择和滚动不随场景重建而消失。
    pub(crate) fn draw_navigation_window(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        win: &IRDWindow,
    ) -> Result<()> {
        let kind = win.kind;
        let page = self
            .navigation
            .pages
            .get(&kind)
            .context("missing navigation state")?;
        let name = format!(
            "game-window:{}",
            Windows::name(kind).context("navigation window")?
        );
        let [x, y] = win.position;
        let key = |id, action| window::title(assets, id, assets.key_name(action)?);
        let mut detail = None;
        let (cells, accessory, title) = match kind {
            Popup(0) => return self.draw_quest_guide(scene, assets, font, win),
            Popup(2) => ([19, 20], 0, key(21227, 50)?),
            Popup(16) => (
                [20, if matches!(page.tab, 1 | 2) { 27 } else { 19 }],
                0,
                assets.strings.getStr(21230)?.into(),
            ),
            Popup(151) => ([13, 8], 0, key(19081, 56)?),
            Popup(79) => ([48, 27], 0, assets.strings.getStr(25034)?.into()),
            Popup(86) => ([19, 7], 0, key(21290, 57)?),
            Resident(18) => ([48, 23], 13, key(21228, 58)?),
            Resident(21) => ([19, 20], 10, assets.strings.getStr(46022)?.into()),
            Resident(22) => {
                let (title, text) = self
                    .navigation
                    .book
                    .get(page.selected.context("tutorial row")?)
                    .context("tutorial")?;
                detail = Some(text.clone());
                ([19, 20], 0, title.clone())
            }
            Resident(17) => {
                let ep = self
                    .quest
                    .episodes
                    .get(page.selected.context("episode selection")?)
                    .context("missing episode")?;
                detail = assets.optional_script_text(&ep.complete)?;
                ([19, 20], 11, handbook::chapter_title(assets, ep, true)?)
            }
            Resident(9) => {
                let id = u16::try_from(page.selected.context("quest row")?)?;
                let q = self.quest.table.get(&id).context("quest detail")?;
                return self.draw_quest_detail(scene, assets, font, q, Some((win, page.start)));
            }
            Resident(16) => ([19, 20], 11, key(40011, 19)?),
            Resident(14) => ([18, 20], 10, key(40007, 13)?),
            _ => unreachable!(),
        };
        let focused = self.manager.focused(win.handle);
        let frame = window::frame(
            scene,
            assets,
            font,
            win,
            window::FrameStyle {
                name: &name,
                cells,
                accessory,
                title: &title,
            },
            focused,
        )?;
        let [w, h] = frame.size;
        let mut view = View {
            scene,
            assets,
            font,
            name: &name,
            page,
            x,
            y,
            w,
            h,
        };
        match kind {
            Popup(2) => {
                view.tabs(&[(40038, 29), (40039, 124)])?;
                if page.tab == 1 {
                    view.image("bonus", "interface/community_comrade.img", 1, -1, 42)?;
                    view.label("bonus-title", 40042, 5, 50)?;
                    view.image("divider", "interface/community_comrade.img", 0, -4, 115)?;
                }
                view.empty_rows(
                    if page.tab == 0 { 42 } else { 123 },
                    if page.tab == 0 { 9 } else { 5 },
                )?;
            }
            Popup(16) => view.community()?,
            Popup(151) => view.rapid()?,
            Popup(79) => {
                view.button("all", 25022, 5, 20, 86, false)?;
                let path = "interface/pvp/pvp_channel_window.img";
                view.image("header", path, 8, 4, 43)?;
                for (i, (number, title)) in self.navigation.pvp_channels.iter().enumerate() {
                    use dnf_pvf::ui::{Control, Parameters, parameters::Button};
                    // A2B975 按频道分类表 EB8FD0 读按钮，A2BA0D 列距 188，行距 44。
                    let kind=(25012..=25021).find(|id|view.assets.strings.get(id).is_some_and(|s|s==title)).context("unknown PVP channel type")?;
                    let frame=[0,1,2,2,4,4,5,6,3,3][(kind-25012) as usize];
                    let i = i as i32;
                    view.scene.add_control(Control::new(
                        format!("{}:channel:{number}", view.name),
                        [view.x + 5 + 188 * (i % 3), view.y + 87 + 44 * (i / 3)],
                        Parameters::Button(Button { path: path.into(), frames: [frame, frame, frame+9, frame+9] }),
                    )?, view.assets)?;
                    layout::text(view.scene, view.assets, view.font, &format!("{}:channel-title:{number}",view.name),
                        title, [view.x+47+188*(i%3), view.y+95+44*(i/3), 142,16], [131,197,211,255])?;
                }
            }
            Popup(86) => {
                view.empty_rows(18, 1)?;
                view.button("join", 21293, (w - 70) / 2, h - 23, 86, false)?;
            }
            Resident(18) => view.auction()?,
            Resident(17) => {
                view.image("paper", handbook::IMG, 6, -1, 17)?;
                view.paragraph(detail.as_deref().unwrap_or_default(), 24, 13)?;
                view.button("back", 44005, 86, 236, 12, true)?;
            }
            Resident(22) => {
                view.image("paper", "interface/quest/reformquestwindow.img", 7, -1, 17)?;
                view.paragraph(detail.as_deref().unwrap_or_default(), 24, 14)?;
            }
            Resident(21) => view.rows(
                self.navigation
                    .book
                    .iter()
                    .enumerate()
                    .map(|(id, (title, _))| (id, title.as_str())),
                18,
                10,
            )?,
            Resident(16) => view.handbook(self)?,
            Resident(14) => view.active_quests(self)?,
            _ => unreachable!(),
        }
        frame.finish(scene, win.handle.generation, focused)
    }
}

/// 所有子控件都相对 IRDWindow 定位。
struct View<'a> {
    scene: &'a mut Scene,
    assets: &'a mut Assets,
    font: &'a mut Font,
    name: &'a str,
    page: &'a Page,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}
impl View<'_> {
    /// 保留原始 IMG 偏移。
    fn image(&mut self, key: &str, path: &str, frame: i32, x: i32, y: i32) -> Result<()> {
        layout::image(
            self.scene,
            self.assets,
            &format!("{}:{key}", self.name),
            path,
            frame,
            [self.x + x, self.y + y],
        )?;
        Ok(())
    }
    /// 仅从已挂载词条取文案。
    fn label(&mut self, key: &str, id: i32, x: i32, y: i32) -> Result<()> {
        let s = self.assets.strings.getStr(id)?.to_owned();
        layout::text(
            self.scene,
            self.assets,
            self.font,
            &format!("{}:{key}", self.name),
            &s,
            [self.x + x, self.y + y, self.w - x, 14],
            [221, 197, 141, 255],
        )?;
        Ok(())
    }
    /// 业务未开放时的禁用帧和命中都交给公共按钮。
    fn button(
        &mut self,
        key: &str,
        id: i32,
        x: i32,
        y: i32,
        first: i32,
        enabled: bool,
    ) -> Result<()> {
        let control = layout::numbered_button(
            self.scene,
            self.assets,
            self.font,
            &format!("{}:{key}", self.name),
            id,
            [self.x + x, self.y + y],
            first,
        )?;
        SetEnableControl(self.scene, control, !(!enabled))
    }
    /// 以实际按钮画布宽度排列页签。
    fn tabs(&mut self, labels: &[(i32, i32)]) -> Result<()> {
        let mut tabs = vec![];
        let mut x = self.x;
        for (i, &(id, first)) in labels.iter().enumerate() {
            let button = layout::numbered_button(
                self.scene,
                self.assets,
                self.font,
                &format!("{}:tab:{i}", self.name),
                id,
                [x, self.y + 17],
                first,
            )?;
            x += self.assets.sprite(layout::COMMON, first)?.canvas[0];
            tabs.push(Tab {
                button,
                controls: vec![],
            });
        }
        let group = self.scene.add_tab_group(tabs)?;
        self.scene.select_tab(group, self.page.tab)
    }
    /// 无服务端列表时只绘制行底图。
    fn empty_rows(&mut self, y: i32, count: i32) -> Result<()> {
        for i in 0..count {
            self.image(
                &format!("empty:{i}"),
                layout::COMMON,
                46,
                (self.w - 216) / 2,
                y + i * 24,
            )?;
        }
        Ok(())
    }
    /// 同一范围负责列表滚轮与滚动条。
    fn scroll(&mut self, top: i32, height: i32, max: usize) -> Result<usize> {
        let start = self.page.start.min(max);
        if max > 0 {
            layout::vertical_scroll(
                self.scene,
                self.assets,
                &format!("{}:scroll", self.name),
                [self.x, self.y + top, self.w, height],
                max.try_into()?,
                start,
            )?;
        }
        Ok(start)
    }
    /// 说明正文按字形宽度换行。
    fn paragraph(&mut self, text: &str, top: i32, visible: usize) -> Result<()> {
        let lines = layout::lines(self.font, text, self.w - 30)?;
        let start = self.scroll(
            top,
            visible as i32 * 14,
            lines.len().saturating_sub(visible),
        )?;
        for (i, line) in lines.iter().skip(start).take(visible).enumerate() {
            layout::text(
                self.scene,
                self.assets,
                self.font,
                &format!("{}:line:{i}", self.name),
                line,
                [self.x + 10, self.y + top + i as i32 * 14, self.w - 30, 14],
                [255; 4],
            )?;
        }
        Ok(())
    }
    /// 目录按脚本编号保留选择，滚动后不把行号用作任务号。
    fn rows<'a>(
        &mut self,
        rows: impl ExactSizeIterator<Item = (usize, &'a str)>,
        top: i32,
        visible: usize,
    ) -> Result<()> {
        let start = self.scroll(
            top,
            visible as i32 * 24 - 3,
            rows.len().saturating_sub(visible),
        )?;
        for (i, (id, title)) in rows.skip(start).take(visible).enumerate() {
            let key = format!("{}:row:{id}", self.name);
            let [x, y] = window::list_row(
                self.scene,
                self.assets,
                self.font,
                &key,
                [self.x, self.y + top],
                i,
            )?;
            layout::text(
                self.scene,
                self.assets,
                self.font,
                &format!("{key}:name"),
                title,
                [x + 5, y + 5, self.w - 20, 14],
                [255; 4],
            )?;
        }
        Ok(())
    }
    /// 9DE160 四个页面，仅展示本地说明，不请求未支持的社交关系。
    fn community(&mut self) -> Result<()> {
        self.tabs(&[(21239, 29), (21240, 29), (21241, 29), (21242, 29)])?;
        if self.page.tab == 2 && self.page.selected.is_some() {
            let text = self.assets.strings.getStr(1525)?.to_owned();
            self.paragraph(&text, 43, 19)?;
            return self.button("back", 21243, (self.w - 56) / 2, self.h - 23, 12, true);
        }
        let actions: &[i32] = match self.page.tab {
            0 => &[21231, 21232],
            1 => &[21244],
            2 => &[21234, 21235, 21236],
            _ => &[21237, 21238],
        };
        self.empty_rows(42, (self.h - 65) / 24)?;
        let left = (self.w - 70 * actions.len() as i32) / 2;
        for (i, &id) in actions.iter().enumerate() {
            let key = if id == 21236 {
                "help".to_string()
            } else {
                format!("action:{i}")
            };
            self.button(&key, id, left + 70 * i as i32, self.h - 23, 86, id == 21236)?;
        }
        Ok(())
    }
    /// A3AAE4 从原始 UI 装入未登记状态，未收到人数和等待时间前不显示待机数字。
    fn rapid(&mut self) -> Result<()> {
        for mut c in
            Document::parse(&self.assets.pvf.read("ui/rapidparty/rapidparty2nd.ui")?)?.controls
        {
            if !matches!(
                &*c.name,
                "frame image" | "explain text" | "register button" | "cancel button"
            ) {
                continue;
            }
            let disabled = c.name == "register button";
            c.name = format!("{}:{}", self.name, c.name);
            c.position[0] += self.x;
            c.position[1] += self.y;
            let id = self.scene.add_control(c, self.assets)?;
            SetEnableControl(self.scene, id, !(disabled))?;
        }
        Ok(())
    }
    /// 原拍卖行的搜索、个人记录和列头。条件可编辑，所有涉及服务器的按钮禁用。
    fn auction(&mut self) -> Result<()> {
        const IMG: &str = "interface/auctionwindow.img";
        self.tabs(&[(60061, 29), (60062, 29)])?;
        let search = self.page.tab == 0;
        self.image(
            "body",
            IMG,
            if search { 0 } else { 1 },
            -1,
            if search { 62 } else { 39 },
        )?;
        if search {
            for (key, x, w, limit) in [
                ("name", 5, 157, 30),
                ("min", 200, 30, 3),
                ("max", 239, 30, 3),
                ("reinforce", 316, 30, 2),
            ] {
                let text = self
                    .page
                    .fields
                    .get(key)
                    .map(String::as_str)
                    .unwrap_or_default();
                let name = format!("{}:{key}", self.name);
                mail::editor(
                    self.scene,
                    self.assets,
                    self.font,
                    &name,
                    text,
                    [self.x + x, self.y + 43, w],
                    limit,
                )?;
                let index = self.scene.find(&name)?.index();
                if key != "name"
                    && let Some(edit) = self.scene.states[index].editor.as_mut()
                {
                    edit.digits_only = true;
                }
            }
            self.label("level", 60072, 177, 44)?;
            self.label("upgrade", 60073, 282, 44)?;
            self.button("search", 60065, 370, 39, 12, false)?;
            self.button("reset", 60066, 437, 39, 124, true)?;
            for (i, id) in [60069, 60070, 60071, 60063].into_iter().enumerate() {
                self.label(&format!("filter:{i}"), id, 4, 68 + i as i32 * 32)?;
            }
        } else {
            for (i, id) in (60074..=60081).enumerate() {
                self.label(&format!("record:{i}"), id, 3, 49 + i as i32 * 20)?;
            }
        }
        let mut left = 100;
        for (i, first) in [3, 7, 11, 15, 19, 23].into_iter().enumerate() {
            let key = format!("{}:column:{i}", self.name);
            let id = self.scene.add_control(
                dnf_pvf::ui::Control::new(
                    &key,
                    [self.x + left, self.y + 64],
                    dnf_pvf::ui::Parameters::TextButton {
                        button: dnf_pvf::ui::parameters::Button {
                            path: IMG.into(),
                            frames: [first, first + 1, first + 2, first + 3],
                        },
                        string_id: 60152 + i as i32,
                    },
                )?,
                self.assets,
            )?;
            SetEnableControl(self.scene, id, false)?;
            left += self.assets.sprite(IMG, first)?.canvas[0];
        }
        for (i, id) in (60056..=60058).enumerate() {
            self.button(
                &format!("action:{i}"),
                id,
                302 + i as i32 * 92,
                274,
                86,
                false,
            )?;
        }
        Ok(())
    }
}
