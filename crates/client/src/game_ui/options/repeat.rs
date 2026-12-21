//! 项目按键连发设置。复用 60 号窗口、CNTabGroup、复选框和 BCE900 键号。
use super::*;
use crate::tabs::Tab;
use std::collections::BTreeSet;

/// 每一行按草图的左边距、键距和原键盘编号布局。左右修饰键使用各自的物理编号。
type Row = (i32, i32, &'static [u16]);
const PAGES: [(&str, &[Row]); 3] = [
    (
        "主键盘",
        &[
            (14, 40, &[46, 47, 48, 49, 50, 51, 52, 53, 54, 45, 24, 14]),
            (24, 40, &[71, 77, 59, 72, 74, 79, 75, 63, 69, 70, 104, 105]),
            (34, 40, &[55, 73, 58, 60, 61, 62, 64, 65, 66, 27, 106]),
            (50, 40, &[80, 78, 57, 76, 56, 68, 67, 29, 28, 34]),
            (14, 70, &[5, 8, 12, 13, 11, 9, 6]),
        ],
    ),
    (
        "功能键",
        &[
            (14, 80, &[81, 82, 83, 84, 85, 86]),
            (14, 80, &[87, 88, 89, 90, 91, 92]),
            (14, 80, &[26, 31, 32, 15, 16, 93]),
            (14, 80, &[17, 21, 19, 18, 22, 20]),
            (14, 80, &[0, 2, 3, 1, 107, 108]),
        ],
    ),
    (
        "小键盘",
        &[
            (78, 98, &[30, 25, 33, 23]),
            (78, 98, &[42, 43, 44]),
            (78, 98, &[39, 40, 41]),
            (78, 98, &[36, 37, 38]),
            (78, 98, &[35]),
        ],
    ),
];

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub(crate) struct RepeatSettings {
    pub enabled: bool,
    pub keys: BTreeSet<u16>,
}

impl RepeatSettings {
    /// 排除键盘编号表中的手柄及修饰键别名，只接收三个页签可编辑的物理键。
    pub(crate) fn selectable() -> impl Iterator<Item = u16> {
        PAGES
            .iter()
            .flat_map(|(_, rows)| rows.iter().flat_map(|(_, _, keys)| keys.iter().copied()))
    }
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct RepeatEditor {
    pub draft: RepeatSettings,
    pub saving: bool,
    tab: usize,
    position: [i32; 2],
}

impl RepeatEditor {
    /// 保留外层改键草稿，连发编辑期间单独持有窗口位置和复选项。
    pub(super) fn new(settings: &RepeatSettings) -> Self {
        Self {
            draft: settings.clone(),
            saving: false,
            tab: 0,
            position: [68, 132],
        }
    }

    /// 只接受当前窗口的点击和拖动，初始化页签发出的 Selection 不视为一次点击。
    pub(super) fn event(&mut self, event: &UiEvent) -> Result<bool> {
        match event.kind {
            EventKind::WindowMoved(position) => self.position = position,
            EventKind::Checked(value) if event.name == "repeat:enabled" => {
                self.draft.enabled = value
            }
            EventKind::Checked(value) => {
                let Some(id) = event.name.strip_prefix("repeat:check:") else {
                    return Ok(false);
                };
                let key = id.parse()?;
                if value {
                    self.draft.keys.insert(key);
                } else {
                    self.draft.keys.remove(&key);
                }
            }
            EventKind::Clicked => match event.name.as_str() {
                "repeat:reset" => self.draft = RepeatSettings::default(),
                "repeat:save" => self.saving = true,
                name => {
                    let Some(tab) = name.strip_prefix("repeat:tab:") else {
                        return Ok(false);
                    };
                    self.tab = tab.parse()?;
                }
            },
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// 勾选框和相邻键名使用相同的点击区域，保留原四态贴图和选中音效。
    fn checkbox(
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        name: &str,
        label: &str,
        [x, y]: [i32; 2],
        checked: bool,
        color: [u8; 4],
    ) -> Result<()> {
        let id = scene.add_control(
            Control::new(name, [x, y], P::BasicCheckBox { checked })?,
            assets,
        )?;
        let width = font.width(label)?;
        scene.set_size(id, [19 + width, 16])?;
        layout::text(
            scene,
            assets,
            font,
            &format!("{name}:label"),
            label,
            [x + 19, y + 1, width + 1, 16],
            color,
        )?;
        Ok(())
    }

    /// 用户确认的三页布局。取消汇总行后收回两行窗口单元，按钮跟随下边缘。
    pub(super) fn build(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        generation: u64,
    ) -> Result<()> {
        let [x, y] = self.position;
        scene.begin_modal();
        let frame = window::frame_at(
            scene,
            assets,
            font,
            self.position,
            false,
            window::FrameStyle {
                name: "repeat",
                cells: [42, 17],
                accessory: 7,
                title: "按键连发",
            },
            true,
            None,
        )?;
        let mut tabs = Vec::new();
        for (i, (label, _)) in PAGES.iter().enumerate() {
            let button = layout::button(
                scene,
                assets,
                font,
                &format!("repeat:tab:{i}"),
                label,
                [x + 3 + i as i32 * 60, y + 17],
                29,
            )?;
            tabs.push(Tab {
                button,
                controls: Vec::new(),
            });
        }
        let group = scene.add_tab_group(tabs)?;
        scene.select_tab(group, self.tab)?;
        Self::checkbox(
            scene,
            assets,
            font,
            "repeat:enabled",
            "启用连发",
            [x + 430, y + 20],
            self.draft.enabled,
            [255; 4],
        )?;
        for (row, &(offset, pitch, keys)) in PAGES[self.tab].1.iter().enumerate() {
            let top = y + 55 + row as i32 * 28;
            let bg = layout::image(
                scene,
                assets,
                &format!("repeat:band:{row}"),
                layout::COMMON,
                118,
                [x + 3, top - 5],
            )?;
            scene.set_image_tiling(bg, [498, 26])?;
            for (i, &key) in keys.iter().enumerate() {
                let left = x + offset + pitch * i as i32;
                let checked = self.draft.keys.contains(&key);
                let label = assets.keyboard_names[usize::from(key)].clone();
                Self::checkbox(
                    scene,
                    assets,
                    font,
                    &format!("repeat:check:{key}"),
                    &label,
                    [left, top],
                    checked,
                    if checked {
                        [255, 220, 80, 255]
                    } else {
                        [255; 4]
                    },
                )?;
            }
        }
        for (name, id, dx) in [
            ("reset", 270, 3),
            ("save", 0x527c, 389),
            ("cancel", 0x5399, 446),
        ] {
            layout::numbered_button(
                scene,
                assets,
                font,
                &format!("repeat:{name}"),
                id,
                [x + dx, y + frame.size[1] - 23],
                12,
            )?;
        }
        frame.finish(scene, generation, true)
    }
}
