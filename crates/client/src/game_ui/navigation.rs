//! 95681F、A4E810、954010。底部按钮和子菜单共用一次命中、模式检查与动作映射。
use crate::global::window::SetEnableControl;
use super::{
    GameUi, WindowKind,
    mobile_hud::{EMBLEM_STEP, Emblem, GOLD, MENU_INSET, Skin},
    window,
};
use crate::{assets::Assets, font::Font, layout, scene::Scene};
use anyhow::Result;
use dnf_pvf::ui::{Control, Parameters, parameters::Button};
use serde::Serialize;
mod windows;
pub(crate) use windows::Windows;
mod town_map;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub(crate) enum Menu {
    MyInfo,
    Community,
    Contents,
    Service,
    System,
}

/// 956910..956BDB 的构造顺序。服务菜单保留原帧号，按项目要求移除哥布林密保。
type Row = (&'static str, i32, Option<usize>);
impl Menu {
    const ALL: [Self; 5] = [
        Self::MyInfo,
        Self::Community,
        Self::Contents,
        Self::Service,
        Self::System,
    ];

    /// A4E828 从 +58 起按四字节指针步进。
    pub(crate) fn button(name: &str) -> Option<Self> {
        if name == "hud:menu" {
            return Some(Self::MyInfo);
        }
        Self::ALL
            .get(
                name.strip_prefix("hud:navigation:")?
                    .parse::<usize>()
                    .ok()?,
            )
            .copied()
    }
    /// 四态帧组和快捷键动作号分别取自按钮构造与目标窗口，未分配键由账号设置决定。
    fn rows(self) -> (&'static str, &'static [Row]) {
        match self {
            Self::MyInfo => (
                "myinfo",
                &[
                    ("myinfo:inventory", 0, Some(11)),
                    ("myinfo:skills", 4, Some(10)),
                    ("myinfo:personal", 8, Some(9)),
                    ("myinfo:favor", 12, None),
                    ("myinfo:quests", 16, Some(19)),
                    ("myinfo:active", 20, Some(13)),
                    ("myinfo:expert", 24, Some(64)),
                    ("myinfo:map", 28, Some(16)),
                ],
            ),
            Self::Community => (
                "community",
                &[
                    ("community:cafe", 0, None),
                    ("community:partner", 4, Some(50)),
                    ("community:party", 8, Some(51)),
                    ("community:friends", 12, Some(52)),
                    ("community:guild", 16, Some(53)),
                    ("community:mentor", 20, Some(54)),
                    ("community:block", 24, Some(55)),
                    ("community:mail", 28, None),
                    ("community:rapid", 32, Some(56)),
                ],
            ),
            Self::Contents => (
                "contents",
                &[
                    ("contents:pvp", 0, None),
                    ("contents:war", 4, Some(57)),
                    ("contents:auction", 8, Some(58)),
                ],
            ),
            Self::Service => (
                "service",
                &[
                    ("service:record", 12, None),
                    ("service:shop", 0, None),
                    ("service:tutorial", 16, None),
                ],
            ),
            Self::System => (
                "system",
                &[
                    ("system:game", 0, Some(12)),
                    ("system:keyboard", 4, Some(60)),
                    ("system:character", 8, None),
                    ("system:channel", 12, None),
                    ("system:town", 16, None),
                    ("system:exit", 20, None),
                ],
            ),
        }
    }

    /// 只查找未由设置、物品栏、组队与副职业独立处理的窗口快捷键。
    pub(crate) fn shortcut(action: usize) -> Option<(Self, &'static str)> {
        if !matches!(action, 13 | 16 | 19 | 50 | 52..=58) {
            return None;
        }
        Self::ALL.into_iter().find_map(|group| {
            group
                .rows()
                .1
                .iter()
                .find(|r| r.2 == Some(action))
                .map(|r| (group, r.0))
        })
    }

    /// 9505F1、950690..9506D9 在场景 4 禁用社区九行，A47FDA 同样限制快捷键。
    pub(crate) fn enabled(self, name: &str, ui: &GameUi, dungeon: bool) -> bool {
        self.rows().1.iter().any(|r| r.0 == name)
            && !(self == Self::Community && ui.navigation.in_pvp_room)
            && match name {
                "service:record" => false,
                "contents:auction" => !dungeon && !ui.navigation.in_pvp_room && !ui.private_store.active()
                    && !ui.exchange.open() && !ui.exchange.asking(),
                "myinfo:expert" => {
                    !dungeon
                        && ui
                            .data
                            .current
                            .as_ref()
                            .is_some_and(|c| matches!(c.expert_job, 1..=4))
                }
                "system:character" | "system:channel" | "system:exit" | "service:shop" => !dungeon,
                "system:town" => dungeon,
                _ => !dungeon || !matches!(self, Self::Community | Self::Contents),
            }
    }

    /// A4BD90、A53650。模态层重建时仍只登记一组底栏按钮，允许直接切换和再次点击收起。
    pub(super) fn buttons(scene: &mut Scene, assets: &mut Assets, show_help: bool) -> Result<()> {
        if scene.touch_controls {
            let view = scene.screen_view();
            let right = view.left + view.width - scene.hud_right_reserve;
            let [menu_x, center_y] = scene.touch_pvp_menu
                .unwrap_or([right - MENU_INSET, scene.touch_pvp_toolbar_y.unwrap_or(40)]);
            for (name, emblem, offset) in [
                ("hud:touch-settings", Emblem::Gear, 2 * EMBLEM_STEP),
                ("hud:inventory", Emblem::Bag, EMBLEM_STEP),
                ("hud:menu", Emblem::Menu, 0),
            ] {
                scene.touch_emblem(assets, name, [menu_x - offset, center_y], emblem)?;
            }
            return Ok(());
        }
        for index in 0..5 {
            let first = 5 + index * 3;
            let id = scene.add_control(
                Control::new(
                    format!("hud:navigation:{index}"),
                    [280 + index * 17, 449],
                    Parameters::Button(Button {
                        path: "interface/mainhud.img".into(),
                        frames: [first, first + 1, first + 2, first],
                    }),
                )?,
                assets,
            )?;
            if show_help {
                scene.register_help_text(
                    id,
                    [0, 0, 17, 17],
                    [-20, -30],
                    assets.strings.getStr(21140 + index)?.to_owned(),
                )?;
            }
        }
        Ok(())
    }

    const PANEL_EDGE: i32 = 11;

    /// 956C0A 以 435 为行区下沿。桌面端让外框下沿落在这里，给下面的疲劳条留出空间。
    fn rect(self) -> [i32; 4] {
        let height = self.rows().1.len() as i32 * 26;
        let bottom = if cfg!(mobile_platform) {
            435
        } else {
            435 - Self::PANEL_EDGE
        };
        [264, bottom - height, 108, height]
    }

    /// 原始行区与弹出菜单采用同一变换，禁用行不让点击传给下层。
    pub(crate) fn screen_rect(self, scene: &Scene) -> [i32; 4] {
        if scene.touch_controls {
            let view = scene.screen_view();
            let rows = self.rows().1.len().div_ceil(3) as i32;
            // 跟随触控入口下移，沿用原菜单中心到弹窗上沿的间距，点击检测也读取同一矩形。
            let [x, y] = scene.touch_pvp_menu
                .unwrap_or([view.left + view.width - MENU_INSET, scene.touch_pvp_toolbar_y.unwrap_or(40)]);
            let top = (y + (67 - 40)).max(scene.touch_pvp_bottom);
            return [x - (524 - MENU_INSET), top, 416, 60 + 40 * rows];
        }
        scene.hud_layout.rect(self.rect())
    }

    /// 五个入口集中在弹层页签中。原菜单图片在触屏行内居中，空白边缘也属于同一按钮。
    fn build_touch(
        self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        ui: &GameUi,
        dungeon: bool,
    ) -> Result<()> {
        let [x, y, w, h] = self.screen_rect(scene);
        let (group, rows) = self.rows();
        scene.touch_panel(assets, &format!("{group}:panel"), [x, y, w, h])?;
        for (i, menu) in Self::ALL.into_iter().enumerate() {
            let x = x + 10 + 80 * i as i32;
            let tab =
                scene.touch_button(assets, &format!("hud:navigation:{i}"), [x, y + 9, 76, 37])?;
            if self == menu {
                scene.touch_sprite(tab, Skin::Selected.sprite(76, 37)?);
            }
            let label = assets.strings.getStr(21140 + i as i32)?.to_owned();
            scene.touch_label(
                assets,
                font,
                &format!("hud:tab-label:{i}"),
                &label,
                [x, y + 21, 76],
                GOLD,
            )?;
        }
        for (i, &(name, frame, _)) in rows.iter().enumerate() {
            let x = x + 10 + 133 * (i % 3) as i32;
            let y = y + 53 + 40 * (i / 3) as i32;
            let enabled = self.enabled(name, ui, dungeon);
            let id = scene.touch_button(assets, name, [x, y, 129, 36])?;
            scene.touch_sprite(id, Skin::Slot.sprite(129, 36)?);
            SetEnableControl(scene, id, !(!enabled))?;
            let path = format!("interface/globalnavigation/{group}menu.img");
            let label = if enabled { frame } else { frame + 3 };
            let [w, h] = assets.sprite(&path, label)?.canvas;
            layout::image(
                scene,
                assets,
                &format!("{name}:label"),
                &path,
                label,
                [x + (129 - w) / 2, y + (36 - h) / 2],
            )?;
        }
        Ok(())
    }

    /// 菜单外捕获点击，禁用行仍遮挡下层控件。
    pub(super) fn build(
        self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        ui: &GameUi,
        dungeon: bool,
    ) -> Result<()> {
        scene.begin_modal();
        let [x, y, w, h] = self.rect();
        let (group, rows) = self.rows();
        let outside = scene.add_control(
            Control::new(
                format!("{group}:dismiss"),
                [0, 0],
                Parameters::Button(Button {
                    path: layout::COMMON.into(),
                    frames: [-1; 4],
                }),
            )?,
            assets,
        )?;
        // 两侧扩展画幅也属于菜单外部，点在下层摇杆或动作键处同样只收起菜单。
        let view = scene.screen_view();
        scene.set_position(outside, [view.left, 0])?;
        scene.set_size(outside, [view.width, crate::town::mobile::HEIGHT])?;
        if scene.touch_controls {
            scene.modal_tint = Some((outside, [0, 0, 0, 96]));
            return self.build_touch(scene, assets, font, ui, dungeon);
        }
        let first = scene.states.len();
        let edge = Self::PANEL_EDGE;
        layout::panel(
            scene,
            assets,
            &format!("{group}:panel"),
            [x - edge, y - edge, w + 2 * edge, h + 2 * edge],
            layout::COMMON,
            0,
        )?;
        for (i, &(name, f, key)) in rows.iter().enumerate() {
            let id = scene.add_control(
                Control::new(
                    name,
                    [x, y + i as i32 * 26],
                    Parameters::Button(Button {
                        path: format!("interface/globalnavigation/{group}menu.img"),
                        frames: [f, f + 1, f + 2, f + 3],
                    }),
                )?,
                assets,
            )?;
            let enabled = self.enabled(name, ui, dungeon);
            SetEnableControl(scene, id, !(!enabled))?;
            if enabled && let Some(action) = key {
                let label = window::title(assets, 21166, assets.key_name(action)?)?;
                scene.register_help_text(id, [0, 0, w, 26], [120, 25], label)?;
            }
        }
        Self::buttons(scene, assets, false)?;
        if !cfg!(mobile_platform) {
            scene.hud_layout.menu = [first, scene.states.len()];
        }
        Ok(())
    }
}

impl GameUi {
    /// 95407F 和 9532F0 共用 27 号窗。异页切换，同页收起。
    fn toggle_personal_page(&mut self, page: usize) -> Result<()> {
        if let Some(handle) = self.manager.find(WindowKind::Popup(27))
            && self.personal.page != page
        {
            self.manager.focus(handle)?;
            self.manager.raise(handle)?;
        } else {
            self.toggle_action(Some(9))?;
        }
        self.personal.select(page)
    }

    /// 95403B..95455C。复用键盘、NPC 和设置窗口的打开逻辑，不合成可被改键的按键。
    pub(crate) fn open_navigation(&mut self, name: &str, assets: &Assets, job: u8) -> Result<()> {
        use super::options::Page;
        match name {
            "system:game" => self.change_options(Some(Page::Game))?,
            "system:keyboard" => self.change_options(Some(Page::Keyboard))?,
            "myinfo:inventory" => {
                self.toggle_action(Some(11))?;
            }
            "myinfo:skills" => {
                self.toggle_action(Some(10))?;
            }
            "myinfo:personal" => self.toggle_personal_page(0)?,
            "myinfo:favor" => self.toggle_personal_page(2)?,
            "myinfo:expert" => {
                self.toggle_expert()?;
            }
            "service:shop" => self.open_cash_shop(assets, job)?,
            _ => self.open_navigation_window(name, assets)?,
        }
        Ok(())
    }
}


/// 9DE9E2..9DE9F7 的四个社区页签。成员页和其他社交页共用控件尺寸及切页行为。
pub(super) fn community_tabs(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    prefix: &str,
    [mut x, y]: [i32; 2],
    selected: usize,
) -> Result<()> {
    let mut tabs = Vec::new();
    for (index, id) in [21239, 21240, 21241, 21242].into_iter().enumerate() {
        let button = layout::numbered_button(
            scene, assets, font, &format!("{prefix}:tab:{index}"), id, [x, y + 17], 29,
        )?;
        x += assets.sprite(layout::COMMON, 29)?.canvas[0];
        tabs.push(crate::tabs::Tab { button, controls: vec![] });
    }
    let group = scene.add_tab_group(tabs)?;
    scene.select_tab(group, selected)
}
