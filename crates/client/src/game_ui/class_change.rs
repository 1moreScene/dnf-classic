//! 9ED600 按城镇角色的职业变化类型创建 58 号窗口。展示数据不参与技能结算。
use crate::global::window::OpenPopupWindow;
use super::{GameUi, IRDWindow, WindowKind, skill_level, window};
use crate::{
    assets::Assets,
    font::Font,
    layout,
    scene::{ControlId, EventKind, Scene, UiEvent},
};
use anyhow::{Context, Result};
use dnf_game::skill::{SkillDataTables, SkillType, learning::load};
use dnf_pvf::ui::{Control, Parameters};

const CLASS: &str = "interface/classchange.img";
const AWAKENING: &str = "interface/awakening/awakening.img";

#[derive(Clone, Debug)]
struct Skill {
    name: String,
    icon: (String, i32),
    kind: SkillType,
    level: i32,
}

impl Skill {
    /// 读取中文名称，保留普通状态的技能图标。
    fn read(assets: &Assets, table: SkillDataTables, level: i32) -> Result<Option<Self>> {
        let (Some(name), Some([icon, _])) = (table.description.name, table.icons) else {
            return Ok(None);
        };
        let Some(name) = assets.optional_script_text(&name)? else {
            return Ok(None);
        };
        Ok(Some(Self {
            name,
            icon,
            kind: table.skill_type,
            level,
        }))
    }

    /// 9EBE50 调用 C5ABCD 统计 UTF-16 单元。中文过宽时还须避开相邻图标。
    fn short_name(&self, font: &mut Font, width: i32) -> Result<String> {
        let mut name = self.name.clone();
        if name.encode_utf16().count() > 14 || font.width(&name)? > width {
            let available = width - font.width("..")?;
            while name.encode_utf16().count() > 12 || font.width(&name)? > available {
                name.pop();
            }
            name.push_str("..");
        }
        Ok(name)
    }
}

#[derive(Clone, Debug)]
pub(super) struct CNRDClassChangeWindow {
    image: &'static str,
    frame: i32,
    groups: [Vec<Skill>; 3],
    scroll: usize,
}

impl CNRDClassChangeWindow {
    /// 9EC850、9ECD80 的图集顺序不同，女枪手转职共用枪手图。
    fn title(job: u8, grow: u8, awake: u8) -> (&'static str, i32) {
        let g = i32::from(grow);
        if awake == 0 {
            return (CLASS, 4 + 4 * i32::from(if job == 5 { 2 } else { job }) + g);
        }
        let frame = match (job, grow) {
            (1, 2) => 17,
            (1, 3) => 18,
            (3, 4) => 26,
            (4, _) => g + 18,
            (5, 1) => 25,
            (5, _) => g + 20,
            _ => i32::from(job) * 4 + g,
        };
        (AWAKENING, frame)
    }

    /// 赠送和取消的技能按 CHR 顺序列出，可学习的职业技能按 SKL 编号排序。
    fn read(assets: &Assets, job: u8, growth: u8) -> Result<Self> {
        let (grow, awake) = (growth & 15, (growth >> 4) & 7);
        let (_, doc) = dnf_pvf::character::Document::for_job(&assets.pvf, job)?;
        let career = doc
            .growtypes
            .get(&(grow + 1))
            .context("missing CHR growtype")?;
        let skills = if awake == 0 {
            career.attributes.skills.as_deref()
        } else {
            career
                .awakenings
                .get(&awake)
                .and_then(|a| a.awakening_skills.as_deref())
        }
        .unwrap_or_default();
        let (image, frame) = Self::title(job, grow, awake);
        let mut groups = [vec![], vec![], vec![]];
        for entry in skills {
            let table = load(&assets.pvf, job, entry.skill.try_into()?)?;
            if let Some(skill) = Skill::read(assets, table, entry.level)? {
                groups[if entry.level > 0 { 0 } else { 2 }].push(skill);
            }
        }
        // 9EC9E5、9ECD80 只看适用职业和上限，不按当前等级、SP 或导师过滤。
        for id in 0..=221u8 {
            if skills
                .iter()
                .any(|s| s.skill == i32::from(id) && s.level > 0)
            {
                continue;
            }
            let Ok(table) = load(&assets.pvf, job, id) else {
                continue;
            };
            let learn = &table.learning;
            let available = if awake == 0 {
                learn.growtype_maximum_level.unwrap_or_default()[0] == 0
                    && learn.skill_fitness_growtype.contains(&i32::from(grow))
            } else {
                learn.second_growtype_maximum_level.unwrap_or_default()[usize::from(grow)]
                    .get(usize::from(awake - 1))
                    .is_some_and(|&max| max > 0)
                    && learn
                        .skill_fitness_second_growtype
                        .contains(&i32::from(awake))
            };
            if available && let Some(skill) = Skill::read(assets, table, 0)? {
                groups[1].push(skill);
            }
        }
        Ok(Self {
            image,
            frame,
            groups,
            scroll: 0,
        })
    }

    /// 9EBEF0 每行两项，超过六行后改用十三像素步长的滚动条。
    fn rows(&self) -> i32 {
        self.groups
            .iter()
            .map(|g| g.len().div_ceil(2) as i32)
            .sum::<i32>()
            + i32::from(!self.groups[2].is_empty())
    }

    /// 结果框以十二乘十三像素为一个单元格。
    fn cells(&self) -> [i32; 2] {
        [23, 32.min(14 + 3 * self.rows())]
    }

    /// 9EBEF0..9EC621 三组共用裁剪区，技能等级仅用于已学会一栏。
    fn draw_groups(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        [x, y]: [i32; 2],
    ) -> Result<()> {
        let left = x + if self.rows() > 6 { 0 } else { 5 };
        let top = y + 92;
        let bottom = y + 153 + self.rows().min(6) * 39;
        let mut header = y + 94 - 13 * self.scroll as i32;
        for (group, skills) in self.groups.iter().enumerate() {
            if group > 0 && skills.is_empty() {
                header += 39;
                continue;
            }
            let prefix = format!("class-change:{group}");
            if header >= top && header + 16 <= bottom {
                let bar = layout::image(
                    scene,
                    assets,
                    &format!("{prefix}:bar"),
                    CLASS,
                    1,
                    [left + 5, header],
                )?;
                scene.set_alpha(bar, 35)?;
                let title = assets.strings.getStr(918 + group as i32)?.to_owned();
                layout::text(
                    scene,
                    assets,
                    font,
                    &format!("{prefix}:heading"),
                    &title,
                    [left + 17, header + 3, 238, 13],
                    0xff97bad1u32.to_le_bytes(),
                )?;
            }
            for (i, skill) in skills.iter().enumerate() {
                let sx = left + 5 + 126 * (i % 2) as i32;
                let sy = header + 29 + 39 * (i / 2) as i32;
                if sy + 29 <= top || sy >= bottom {
                    continue;
                }
                let key = format!("{prefix}:{i}");
                let icon = layout::image(
                    scene,
                    assets,
                    &format!("{key}:icon"),
                    &skill.icon.0,
                    skill.icon.1,
                    [sx, sy],
                )?;
                scene.set_image_clip(icon, Some([0, top - sy, 30, bottom - top]))?;
                if skill.level > 0 && sy >= top && sy + 10 <= bottom {
                    let digits = skill_level::level_numbers(skill.kind, skill.level);
                    layout::image(
                        scene,
                        assets,
                        &format!("{key}:label"),
                        &digits.path,
                        digits.first_frame,
                        [sx + 9, sy],
                    )?;
                    scene.add_control(
                        Control::new(
                            format!("{key}:level"),
                            [sx + 27, sy],
                            Parameters::NumberSet(digits),
                        )?,
                        assets,
                    )?;
                }
                if sy + 9 >= top && sy + 22 <= bottom {
                    let width = if i % 2 == 0 && i + 1 == skills.len() {
                        222
                    } else {
                        96
                    };
                    let name = skill.short_name(font, width)?;
                    layout::text(
                        scene,
                        assets,
                        font,
                        &format!("{key}:name"),
                        &name,
                        [sx + 30, sy + 9, width, 13],
                        [255; 4],
                    )?;
                }
            }
            header += 39 * (1 + skills.len().div_ceil(2) as i32);
        }
        Ok(())
    }
}

impl GameUi {
    /// 4B778F 只有本人的城镇对象在动画计时结束时创建窗口。
    pub(crate) fn open_class_change(
        &mut self,
        assets: &mut Assets,
        job: u8,
        growth: u8,
    ) -> Result<()> {
        assets.mount("class-change-resources.json")?;
        let result = CNRDClassChangeWindow::read(assets, job, growth)?;
        let [cols, rows] = result.cells();
        OpenPopupWindow(
            &mut self.manager,
            58,
            [(640 - cols * 12) / 2, (480 - rows * 13) / 2],
        )?;
        self.class_change = Some(result);
        Ok(())
    }

    /// 9EBDC0 关闭结果框，不重复执行任务奖励。
    pub(super) fn close_class_change(&mut self) -> Result<()> {
        self.manager.close_popup_type(58)?;
        self.manager.proc();
        self.class_change = None;
        Ok(())
    }

    /// 只接收本代窗口的确认、关闭及滚动事件，屏蔽下层控件。
    pub(super) fn class_change_events(&mut self, events: &[UiEvent]) -> Result<bool> {
        let Some(handle) = self.manager.find(WindowKind::Popup(58)) else {
            return Ok(false);
        };
        for event in events
            .iter()
            .filter(|e| e.window_generation.is_none_or(|g| g == handle.generation))
        {
            match (event.name.as_str(), &event.kind) {
                ("class-change:close" | "class-change:accept", EventKind::Clicked) => {
                    self.close_class_change()?;
                    break;
                }
                ("class-change:scroll", EventKind::ValueChanged(n)) => {
                    if let Some(view) = &mut self.class_change {
                        view.scroll = (*n as usize).min((3 * view.rows() - 18).max(0) as usize);
                    }
                }
                _ => {}
            }
        }
        Ok(true)
    }

    /// 9EC630 复用公共弹窗边框，标题与职业名称取对应图集。
    pub(super) fn draw_class_change(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        w: &IRDWindow,
    ) -> Result<()> {
        let view = self
            .class_change
            .as_ref()
            .context("missing class change view")?;
        let focused = self.manager.focused(w.handle);
        scene.begin_modal();
        let first = ControlId(scene.document().controls.len());
        let rect = crate::dialog::popup_frame(
            scene,
            assets,
            font,
            "",
            view.cells(),
            w.position,
            "class-change:close",
            "class-change:window",
            focused,
        )?;
        let [x, y, width, height] = rect;
        layout::image(
            scene,
            assets,
            "class-change:title",
            view.image,
            0,
            [x + 6, y + 4],
        )?;
        layout::image(
            scene,
            assets,
            "class-change:career",
            view.image,
            view.frame,
            [x + 43, y + 43],
        )?;
        layout::image(scene, assets, "class-change:top", CLASS, 2, [x + 1, y + 90])?;
        let rows = view.rows();
        for i in 0..rows.min(6) {
            layout::image(
                scene,
                assets,
                &format!("class-change:row:{i}"),
                CLASS,
                3,
                [x + 1, y + 123 + 39 * i],
            )?;
        }
        layout::image(
            scene,
            assets,
            "class-change:bottom",
            CLASS,
            4,
            [x + 1, y + 123 + 39 * rows.min(6)],
        )?;
        view.draw_groups(scene, assets, font, [x, y])?;
        if rows > 6 {
            layout::vertical_scroll(
                scene,
                assets,
                "class-change:scroll",
                [x + 1, y + 93, 274, height - 123],
                (3 * rows - 18) as u32,
                view.scroll,
            )?;
        }
        window::popup_buttons(
            scene,
            assets,
            font,
            rect,
            &[("class-change:accept", 0x5398)],
        )?;
        scene.register_window(
            first,
            w.handle.generation,
            rect,
            [x, y - 25, width, 25],
            focused,
        )
    }
}
/// 用当前客户端的 CHR、SKL 和图集实际渲染所有开放路线的首尾两屏。
#[test]
fn class_change_windows() -> Result<()> {
    let mut assets =
        Assets::open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    let mut font = Font::new(assets.font()?)?;
    let mut ui = GameUi::default();
    let mut count = 0;
    for job in 0..6 {
        for grow in 1..=4 {
            if job == 4 && grow == 4 {
                continue;
            }
            for growth in [grow, grow | 0x10] {
                ui.open_class_change(&mut assets, job, growth)
                    .with_context(|| format!("job {job}, growth {growth}"))?;
                let view = ui.class_change.as_ref().unwrap();
                let end = (3 * view.rows() - 18).max(0);
                assert!(!view.groups[0].is_empty(), "{job} {growth}");
                for skill in view.groups.iter().flatten() {
                    assets
                        .sprite(&skill.icon.0, skill.icon.1)
                        .with_context(|| skill.name.clone())?;
                }
                for row in (0..=end).filter(|&i| i == 0 || i == end) {
                    ui.reward_events(&[UiEvent {
                        control: ControlId(0),
                        name: "class-change:scroll".into(),
                        kind: EventKind::ValueChanged(row as _),
                        window_generation: None,
                    }])?;
                    let mut scene = Scene::from_document(
                        "town",
                        dnf_pvf::ui::Document {
                            encoding: "utf-8-bom",
                            controls: vec![],
                        },
                        &mut assets,
                    )?;
                    let w = ui
                        .manager
                        .visible()
                        .find(|w| w.kind == WindowKind::Popup(58))
                        .unwrap();
                    ui.draw_class_change(&mut scene, &mut assets, &mut font, w)?;
                    scene.find("class-change:accept")?;
                    assert_eq!(scene.find("class-change:scroll").is_ok(), end > 0);
                    window::snapshot(
                        &mut scene,
                        &mut assets,
                        &mut font,
                        &format!("class-{job}-{growth}-{row}"),
                    )?;
                }
                assert!(ui.key("Escape")?);
                assert!(ui.manager.find(WindowKind::Popup(58)).is_none());
                count += 1;
            }
        }
    }
    assert_eq!(count, 46);
    Ok(())
}
