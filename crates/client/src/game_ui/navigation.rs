//! 95681F、A4E810、954010。底部按钮和子菜单共用一次命中、模式检查与动作映射。
use super::{GameUi, WindowKind, window};
use crate::{assets::Assets, layout, scene::Scene};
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

    /// 9503EB、9505DF、950A02。仅允许当前组内、当前模式下有消费者的命令。
    pub(crate) fn enabled(self, name: &str, ui: &GameUi, dungeon: bool) -> bool {
        self.rows().1.iter().any(|r| r.0 == name)
            && match name {
                "service:record" => false,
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
        let bottom = if cfg!(any(target_os = "android", target_os = "ios")) {
            435
        } else {
            435 - Self::PANEL_EDGE
        };
        [264, bottom - height, 108, height]
    }

    /// 原始行区与弹出菜单采用同一变换，禁用行不让点击传给下层。
    pub(crate) fn screen_rect(self, scene: &Scene) -> [i32; 4] {
        scene.hud_layout.rect(self.rect())
    }

    /// 菜单外捕获点击，禁用行仍遮挡下层控件。
    pub(super) fn build(
        self,
        scene: &mut Scene,
        assets: &mut Assets,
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
        if cfg!(any(target_os = "android", target_os = "ios")) {
            scene.set_size(outside, [640, 480])?;
        } else {
            let view = scene.screen_view();
            scene.set_position(outside, [view.left, 0])?;
            scene.set_size(outside, [view.width, crate::town::mobile::HEIGHT])?;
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
            scene.set_disabled(id, !enabled)?;
            if enabled && let Some(action) = key {
                let label = window::title(assets, 21166, assets.key_name(action)?)?;
                scene.register_help_text(id, [0, 0, w, 26], [120, 25], label)?;
            }
        }
        Self::buttons(scene, assets, false)?;
        if !cfg!(any(target_os = "android", target_os = "ios")) {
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
