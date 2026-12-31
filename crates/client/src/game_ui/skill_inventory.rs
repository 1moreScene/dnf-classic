//! CNRDSkillInventoryWindow。常驻 5 与底栏复用同一组技能对象和命令 30。
use crate::global::window::SetEnableControl;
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
            let (path, index) = if slot >= dnf_protocol::skill::GUILD_SLOT_FIRST {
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
        SetEnableControl(scene, contract, !(!town))?;
        let [width, height] = assets.sprite("interface/newiteminventory.img", 3)?.canvas;
        scene.register_help_text(
            contract,
            [0, 0, width, height],
            [0, 0],
            assets.strings.getStr(42096)?.to_owned(),
        )?;
        // 98CC9C..98CE5B 两个按钮始终创建。98C5BE..98C65F 读取遗忘之契约状态。
        let lethe = self.data.premium_seconds(dnf_pvf::equipment::LETHE) > 0;
        let [bw, bh] = assets.sprite(layout::COMMON, 90)?.canvas;
        let [left, top] = scene.state(frame.first)?.position;
        for (name, label, dx, anchor) in [
            ("skills:reset", 0xa46c, 48, 50),
            ("skills:confirm", 0xa46d, 126, 0),
        ] {
            let at = [x + dx, y + 263];
            let button = layout::numbered_button(scene, assets, font, name, label, at, 90)?;
            SetEnableControl(scene, button, !(!town || !lethe))?;
            if lethe {
                continue;
            }
            // 原版直接检查禁用控件的矩形，提示挂到窗口上，不给按钮开放点击。
            let [rx, ry] = [at[0] - left, at[1] - top];
            scene.register_help_text(
                frame.first,
                [rx, ry, bw + 1, bh + 1],
                [rx + anchor, ry],
                assets.strings.getStr(0xa46e)?.to_owned(),
            )?;
        }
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
