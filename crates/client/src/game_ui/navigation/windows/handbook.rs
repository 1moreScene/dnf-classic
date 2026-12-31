//! 973C30、989800。主线目录、事件与进行中的任务各自使用原版的格子布局。
use crate::global::window::SetEnableControl;
use super::*;
use crate::game_ui::quest::quest_name_color;
use dnf_pvf::ui::{Control, Parameters, parameters::Button};

pub(super) const IMG: &str = "interface/quest/reformquestwindow.img";
const TAG: &str = "interface/quest/quest_tag.img";

/// 554940、973840、9746A0。事件标题无进度，故事标题使用 40046、40047。
pub(super) fn chapter_title(assets: &Assets, ep: &Episode, story: bool) -> Result<String> {
    let [lo, hi] = ep.levels;
    let title = assets.script_text(&ep.name)?;
    if story {
        let template = assets.strings.getStr(if hi == 0 { 40047 } else { 40046 })?;
        return Ok(template
            .replacen("%d", &lo.to_string(), 1)
            .replacen("%d", &hi.to_string(), 1)
            .replace("%s", &title));
    }
    Ok(if hi == 0 {
        format!("[LV {lo}] {title}")
    } else {
        format!("[LV {lo}-{hi}] {title}")
    })
}

impl View<'_> {
    /// 989800、988B30。空行没有热区，右端追踪框独立于任务详情。
    pub(super) fn active_quests(&mut self, ui: &GameUi) -> Result<()> {
        let level = ui.data.current.as_ref().context("quest actor")?.level;
        let mut rows = ui.quest.order.iter().filter_map(|id| ui.quest.active.get(id).map(|n| (id, n)));
        for i in 0..crate::game_ui::quest::ACTIVE_LIMIT as i32 {
            let top = self.y + 18 + 24 * i;
            let Some((&id, &progress)) = rows.next() else {
                self.image(&format!("empty:{i}"), layout::COMMON, 46, 0, top - self.y)?;
                continue;
            };
            let q = ui.quest.table.get(&id).context("active quest")?;
            let key = format!("{}:row:{id}", self.name);
            let [x, y] =
                window::list_row(self.scene, self.assets, self.font, &key, [self.x, top], 0)?;
            let npc = if progress == 0 { q.complete } else { q.npc };
            self.image(
                &format!("grade:{id}"),
                TAG,
                if progress == 0 { 5 } else { q.tag_frame() },
                3,
                y - self.y + 3,
            )?;
            if let Some(Some((path, frame))) = ui.quest.faces.get(&npc) {
                self.image(&format!("face:{id}"), path, *frame, 47, y - self.y + 2)?;
            }
            let label = if progress == 0 {
                self.assets.strings.getStr(40032)?.to_owned()
            } else {
                self.assets.script_text(&q.name)?
            };
            layout::text(
                self.scene,
                self.assets,
                self.font,
                &format!("{key}:name"),
                &label,
                [x + 71, y + 6, 125, 14],
                if progress == 0 {
                    0xff03d5ffu32.to_le_bytes()
                } else {
                    quest_name_color(level, q)
                },
            )?;
            if q.definition.searching_information == Some(false) {
                continue;
            }
            let check = self.scene.add_control(
                Control::new(
                    &format!("{}:track:{id}", self.name),
                    [x + 198, y + 3],
                    Parameters::CheckBox {
                        checked: ui.quest.tracked.contains(&id),
                        button: Button {
                            path: layout::COMMON.into(),
                            frames: [49, 50, 51, 52],
                        },
                    },
                )?,
                self.assets,
            )?;
            let msg = if ui.quest.tracked.contains(&id) {
                42138
            } else {
                42136
            };
            let help = self
                .assets
                .strings
                .getStr(msg)?
                .replace("%d", &crate::game_ui::quest::TRACK_LIMIT.to_string())
                .replace("\\n", "\n");
            self.scene.register_help_at(
                check,
                [0, 0, 16, 15],
                crate::help::HelpAnchor::AboveRight([16, 0]),
                help,
            )?;
        }
        Ok(())
    }

    /// 973C30 的两个页签和公共分隔线。切页时只注册可见页的热区。
    pub(super) fn handbook(&mut self, ui: &GameUi) -> Result<()> {
        self.tabs(&[(40008, 29), (40009, 29)])?;
        self.scene.set_position(
            self.scene.find(&format!("{}:tab:1", self.name))?,
            [self.x + 60, self.y + 17],
        )?;
        self.image("divider", IMG, 1, -4, 35)?;
        if self.page.tab == 1 {
            return self.events(ui);
        }
        let rows = ui.handbook_rows();
        let start = self.list_scroll(rows.len(), 46, 212)?;
        let level = ui.data.current.as_ref().context("quest actor")?.level;
        for i in 0..5 {
            let y = 46 + i as i32 * 43;
            self.image(&format!("cell:{i}"), layout::COMMON, 26, 1, y)?;
            let Some(&q) = rows.get(start + i) else {
                continue;
            };
            let key = format!("{}:row:{}", self.name, q.id);
            let left = self.x + 1;
            let top = self.y + y;
            window::hover_hit(
                self.scene,
                self.assets,
                self.font,
                &key,
                [left, top, 216, 40],
                layout::COMMON,
                27,
            )?;
            let title = if let Some((ep, index)) = Episode::find(&ui.quest.episodes, q.id) {
                format!(
                    "{} ({index}/{})",
                    chapter_title(self.assets, ep, false)?,
                    ep.quests.len()
                )
            } else {
                self.assets.strings.getStr(40010)?.to_owned()
            };
            let width = self.font.width(&title)?;
            layout::text(
                self.scene,
                self.assets,
                self.font,
                &format!("{key}:chapter"),
                &title,
                [left + (216 - width).max(0) / 2, top + 4, 216, 14],
                [255; 4],
            )?;
            self.image(&format!("strip:{i}"), IMG, 2, 2, y + 19)?;
            self.image(&format!("grade:{i}"), TAG, q.tag_frame(), 6, y + 22)?;
            let name = self.assets.script_text(&q.name)?;
            layout::text(
                self.scene,
                self.assets,
                self.font,
                &format!("{key}:name"),
                &name,
                [left + 51, top + 24, 164, 14],
                quest_name_color(level, q),
            )?;
            if ui.quest.active.contains_key(&q.id) {
                let (path, n) = if ui.quest_ready(q) {
                    (layout::COMMON, 55)
                } else {
                    (IMG, 9)
                };
                self.image(&format!("status:{i}"), path, n, 0, y - 1)?;
                layout::additive_image(
                    self.scene,
                    self.assets,
                    &format!("{key}:glow"),
                    path,
                    n + 1,
                    [left - 1, top - 1],
                )?;
            }
        }
        Ok(())
    }

    /// 五行的滚动范围不包括页签和下方回顾列表。无可滚动内容仍保留箭头。
    fn list_scroll(&mut self, len: usize, top: i32, h: i32) -> Result<usize> {
        let max = len.saturating_sub(5);
        let start = self.page.start.min(max);
        let key = format!("{}:scroll", self.name);
        layout::vertical_scroll(
            self.scene,
            self.assets,
            &key,
            [self.x + 1, self.y + top, 227, h],
            max.try_into()?,
            start,
        )?;
        SetEnableControl(self.scene, self.scene.find(&key)?, !(max == 0))?;
        Ok(start)
    }

    /// 973840 上半显示整章完成的事件，下半按原章节的声明顺序每页五项。
    fn events(&mut self, ui: &GameUi) -> Result<()> {
        self.image("paper", IMG, 5, -1, 40)?;
        let rows: Vec<_> = ui.completed_episodes().collect();
        let start = self.list_scroll(rows.len(), 43, 90)?;
        let selected = self
            .page
            .selected
            .and_then(|i| rows.iter().find(|v| v.0 == i))
            .map(|v| v.1);
        let pages = selected.map_or(1, |ep| ep.quests.len().div_ceil(5));
        let page = self.page.chapter_page.min(pages - 1);
        for i in 0..5 {
            let y = 43 + i as i32 * 18;
            self.image(&format!("top:{i}"), IMG, 3, 1, y)?;
            self.image(&format!("bottom:{i}"), IMG, 4, 1, y + 93)?;
            if let Some(&(index, ep)) = rows.get(start + i) {
                self.event_row(
                    &format!("chapter:{index}"),
                    chapter_title(self.assets, ep, false)?,
                    y,
                    3,
                )?;
            }
            if let Some(id) = selected.and_then(|ep| ep.quests.get(page * 5 + i))
                && let Some(q) = ui.quest.table.get(id)
            {
                self.event_row(
                    &format!("replay:{id}"),
                    self.assets.script_text(&q.name)?,
                    y + 93,
                    4,
                )?;
            }
        }
        for (action, dx, n, disabled) in [
            ("prev", 71, 34, page == 0),
            ("next", 117, 38, page + 1 >= pages),
        ] {
            let button = self.scene.add_control(
                Control::new(
                    &format!("{}:{action}", self.name),
                    [self.x + dx, self.y + 236],
                    Parameters::Button(Button {
                        path: layout::COMMON.into(),
                        frames: [n, n + 1, n + 2, n + 3],
                    }),
                )?,
                self.assets,
            )?;
            SetEnableControl(self.scene, button, !(disabled))?;
        }
        layout::text(
            self.scene,
            self.assets,
            self.font,
            &format!("{}:page", self.name),
            &format!("{}/{pages}", page + 1),
            [self.x + 92, self.y + 239, 32, 14],
            [255; 4],
        )?;
        Ok(())
    }

    /// 章节和回顾的行高相同，分别由 3、4 号图块提供点击反馈。
    fn event_row(&mut self, action: &str, title: String, dy: i32, n: i32) -> Result<()> {
        let key = format!("{}:{action}", self.name);
        let (x, y) = (self.x + 1, self.y + dy);
        let w = if n == 3 { 216 } else { 226 };
        window::hover_hit(
            self.scene,
            self.assets,
            self.font,
            &key,
            [x, y, w, 16],
            IMG,
            n,
        )?;
        layout::text(
            self.scene,
            self.assets,
            self.font,
            &format!("{key}:name"),
            &title,
            [x + 3, y + 3, w - 6, 14],
            0xff8dc5ddu32.to_le_bytes(),
        )?;
        Ok(())
    }
}
