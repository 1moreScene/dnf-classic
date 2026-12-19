//! 552420、A21070、A21740。提示窗只观察在途任务，不接管频道任务进度。
use super::{GameUi, Quest, quest_name_color};
use crate::{
    assets::Assets,
    font::Font,
    game_ui::{IRDWindow, window},
    layout,
    scene::{ControlId, Scene},
};
use anyhow::{Context, Result};
use dnf_pvf::ui::{Control, Parameters, TextStyle, parameters::Button};
use std::sync::Arc;
const GUIDE: &str = "interface/quest/questguide.img";

impl GameUi {
    /// 555FBC 从角色配置恢复追踪，过滤已交付、已放弃及脚本不允许追踪的任务。
    pub(crate) fn restore_quest_guide(&mut self, assets: &Assets, ids: Vec<u16>) -> Result<()> {
        self.quest.tracked.clear();
        if !ids.is_empty() && self.quest.table.is_empty() {
            self.quest.table = Arc::new(Quest::catalog(&assets.pvf)?);
        }
        for id in ids {
            self.track_quest(assets, id, true)?;
        }
        self.quest.tracking_changed = false;
        Ok(())
    }

    /// A21070 用第 11 帧推导窗口尺寸，A212DE 以实际目标行数向下排布。
    pub(in crate::game_ui) fn draw_quest_guide(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        win: &IRDWindow,
    ) -> Result<()> {
        let [x, y] = win.position;
        let [w, h] = assets.sprite(GUIDE, 11)?.canvas;
        let width = ((w - 11) as u32).div_ceil(12) as i32 * 12;
        let height = (h * 6 + 12) / 13 * 13;
        let first = ControlId(scene.document().controls.len());
        let prefix = "game-window:guide";
        layout::panel(
            scene,
            assets,
            &format!("{prefix}:body"),
            [x - 11, y - 11, width + 22, height + 22],
            layout::COMMON,
            97,
        )?;
        let mut pen = x - 12;
        for (i, n) in std::iter::once(94)
            .chain(std::iter::repeat_n(95, (width / 12 - 2) as usize))
            .chain(std::iter::once(96))
            .enumerate()
        {
            layout::image(
                scene,
                assets,
                &format!("{prefix}:bar:{i}"),
                layout::COMMON,
                n,
                [pen, y - 25],
            )?;
            pen += assets.sprite(layout::COMMON, n)?.canvas[0];
        }
        let title = assets.strings.getStr(42139)?.to_owned();
        let tx = x + (width - font.width(&title)?) / 2;
        layout::text(
            scene,
            assets,
            font,
            &format!("{prefix}:title"),
            &title,
            [tx, y - 17, width, 14],
            [255; 4],
        )?;
        let frame_end = scene.document().controls.len();
        let level = self
            .data
            .current
            .as_ref()
            .context("quest guide actor")?
            .level;
        let mut top = y + 5;
        for &id in &self.quest.tracked {
            let Some(q) = self.quest.table.get(&id) else {
                continue;
            };
            let left = x - 1;
            let key = format!("{prefix}:row:{id}");
            window::hover_hit(scene, assets, font, &key, [left, top, w, h], GUIDE, 11)?;
            let ready = self.quest.active.get(&id) == Some(&0);
            // 5522E0、A20D10 按事件、转职和任务等级映射小图标。
            let icon = match q.tag_frame() {
                _ if ready => 9,
                9 => 6,
                4 => 3,
                8 => 5,
                11 => 8,
                0 => 0,
                7 => 4,
                _ => 1,
            };
            layout::image(
                scene,
                assets,
                &format!("{key}:icon"),
                GUIDE,
                icon,
                [left + 2, top + 3],
            )?;
            // A21846..A218BE 在完成图标上叠加第 10 帧，透明度每 400 毫秒走半周期。
            if ready {
                let light = layout::image(
                    scene, assets, &format!("{key}:light"), GUIDE, 10, [left + 2, top + 3],
                )?;
                scene.alpha_cycles.push((light, 400, [0, 255]));
            }
            let name = if ready {
                assets.strings.getStr(40032)?.to_owned()
            } else {
                assets.script_text(&q.name)?
            };
            let color = if ready {
                0xff03d5ffu32.to_le_bytes()
            } else {
                quest_name_color(level, q)
            };
            guide_text(
                scene,
                assets,
                font,
                &key,
                &name,
                [left + 17, top + 4, w - 31],
                color,
            )?;
            scene.add_control(
                Control::new(
                    &format!("{prefix}:remove:{id}"),
                    [left + w - 12, top + 5],
                    Parameters::Button(Button {
                        path: layout::COMMON.into(),
                        frames: [42, 43, 44, 45],
                    }),
                )?,
                assets,
            )?;
            top += 16;
            for (i, line) in self.quest_progress(assets, q, true)?.iter().enumerate() {
                for (j, part) in layout::lines(font, line, w - 18)?.iter().enumerate() {
                    guide_text(
                        scene,
                        assets,
                        font,
                        &format!("{key}:progress:{i}:{j}"),
                        part,
                        [left + 17, top + 4, w - 18],
                        0xff8dc5ddu32.to_le_bytes(),
                    )?;
                    top += 16;
                }
            }
        }
        scene.register_window(
            first,
            win.handle.generation,
            [x, y, width, height],
            [x - 12, y - 25, width + 24, 26],
            self.manager.focused(win.handle),
        )?;
        scene.control_windows.last_mut().context("missing quest guide")?.hover_frame_end = Some(frame_end);
        Ok(())
    }
}

/// A20DA0 在场景文字下描黑边。
fn guide_text(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    key: &str,
    text: &str,
    [x, y, w]: [i32; 3],
    rgba: [u8; 4],
) -> Result<()> {
    layout::styled_text(
        scene,
        assets,
        font,
        &format!("{key}:name"),
        text,
        [x, y],
        TextStyle {
            string_id: 0,
            width: w.try_into()?,
            alignment: 0,
            bold: false,
            outline: true,
            line_limit: 1,
            rgba,
        },
    )?;
    Ok(())
}
