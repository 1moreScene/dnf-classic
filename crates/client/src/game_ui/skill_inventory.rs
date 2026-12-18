//! CNRDSkillInventoryWindow。常驻 5 与底栏复用同一组技能对象和命令 30。
use super::{GameUi, IRDWindow, window};
use crate::{assets::Assets, font::Font, layout, scene::Scene, tabs::Tab};
use anyhow::{Context, Result};
use dnf_protocol::Character;

impl GameUi {
    pub(super) const SKILL_POSITION: [i32; 2] = [342, 80];

    /// 98ABC4 和 98CA50 使用同一组职业名、通用页和按钮宽度规则。
    pub(super) fn skill_tabs(
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        [x, y]: [i32; 2],
        job: u8,
        prefix: &str,
        selected: usize,
    ) -> Result<()> {
        let base = *[0x5226, 0x522b, 0x522f, 0x5233, 0x5237, 0x522f]
            .get(usize::from(job))
            .context("invalid skill job")?;
        let mut tabs = Vec::new();
        let mut left = x - 1;
        for page in 0..5 {
            let label = assets
                .strings
                .getStr(if page == 4 { 0x522a } else { base + page })?
                .to_owned();
            let first = if font.width(&label)? > assets.sprite(layout::COMMON, 82)?.canvas[0] - 2 {
                86
            } else {
                82
            };
            let button = layout::button(
                scene,
                assets,
                font,
                &format!("{prefix}:page:{page}"),
                &label,
                [left, y + 17],
                first,
            )?;
            left += assets.sprite(layout::COMMON, first)?.canvas[0];
            tabs.push(Tab {
                button,
                controls: Vec::new(),
            });
        }
        let group = scene.add_tab_group(tabs)?;
        scene.select_tab(group, selected)?;
        Ok(())
    }

    /// 98CA50、98D050。职业决定前四个页签的起始词条，通用页签为 21034。
    pub(super) fn skill_inventory(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        w: &IRDWindow,
        actor: &Character,
        town: bool,
    ) -> Result<()> {
        let [x, y] = w.position;
        scene.command_mode = self.command_mode;
        let focused = self.manager.focused(w.handle);
        let frame = window::frame(
            scene,
            assets,
            font,
            w,
            window::FrameStyle {
                name: "game-window:skills",
                cells: [19, 24],
                accessory: 0,
                title: &window::title(assets, 0x523d, assets.key_name(10)?)?,
            },
            focused,
        )?;
        Self::skill_tabs(
            scene,
            assets,
            font,
            [x, y],
            actor.job,
            "skills",
            self.skill_page,
        )?;
        // 98C7D1..98C8DF 每页六列七行，最后一页的末两行显示公会背景。
        for i in 0..42 {
            let slot = u8::try_from(6 + 42 * self.skill_page + i)?;
            let px = x + 16 + (i % 6) as i32 * 33;
            let py = y + 45 + (i / 6) as i32 * 30;
            let (path, index) = if slot >= 204 {
                ("interface/skillshop.img", 5)
            } else {
                (layout::COMMON, 57)
            };
            layout::image(
                scene,
                assets,
                &format!("skills:cell:{slot}"),
                path,
                index,
                [px - 1, py - 1],
            )?;
            scene.panel_skill_slot(assets, slot, [px, py])?;
        }
        // 98CC40..98CC97 使用物品栏图集 3..6，按实际按钮区域处理释放。
        use dnf_pvf::ui::{Control, Parameters, parameters::Button};
        let contract = scene.add_control(
            Control::new(
                "skills:contract",
                [x + 24, y + 263],
                Parameters::Button(Button {
                    path: "interface/newiteminventory.img".into(),
                    frames: [3, 4, 5, 6],
                }),
            )?,
            assets,
        )?;
        scene.set_disabled(contract, !town)?;
        let [width, height] = assets.sprite("interface/newiteminventory.img", 3)?.canvas;
        scene.register_help_text(
            contract,
            [0, 0, width, height],
            [0, 0],
            assets.strings.getStr(42096)?.to_owned(),
        )?;
        for (name, label, dx) in [("seal", 0x523b, 37), ("unseal", 0x523c, 119)] {
            layout::numbered_button(
                scene,
                assets,
                font,
                &format!("skills:{name}"),
                label,
                [x + dx, y + 289],
                90,
            )?;
        }
        frame.finish(scene, w.handle.generation, focused)
    }
}
