//! CNRDNewNPCDialogWindow 在城镇门未解锁时使用的教程模式。
use super::{GameUi, IRDWindow, WindowKind};
use crate::{
    assets::Assets,
    font::Font,
    layout,
    scene::{Scene, TextLayout},
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::{
    town::tutorial::{DialogWindowImageIndex, TutorialTable},
    ui::{Control, Parameters, TextStyle, parameters::Button},
};
use serde::Serialize;

const UI: &str = "Interface/NPC_Dialog_UI.img";
const KIND: WindowKind = WindowKind::Popup(107);
// A18D5A 将当前窗口置为发言方。A0E971、A104F1 和 A1285D 的参数按内存中的 RGBA 字节排列。
const COLOR: [u8; 4] = 0xff9bc8e6_u32.to_le_bytes();

#[derive(Clone, Debug, Serialize)]
pub struct CNRDNewNPCDialogWindow {
    pub tutorial: i32,
    pub title: String,
    pub message: String,
    pub face: (String, i32),
    pub opened_ms: u64,
    pub complete: bool,
}
impl CNRDNewNPCDialogWindow {
    /// A11AF7 的显示时间按 UTF-16 单元数计算，A1276E 的时间差以当前区域为起点。
    fn duration(&self) -> u64 {
        (self.message.encode_utf16().count() as u64 * 30).clamp(400, 80000)
    }
    /// A10410 绘底板，A0E829 使用 NPC 左侧头像及教程标题，正文交给公共字体换行。
    pub fn build(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        window: &IRDWindow,
    ) -> Result<()> {
        scene.begin_modal();
        let [x, y] = window.position;
        layout::image(scene, assets, "npc-dialog:background", UI, 0, [x, y])?;
        layout::image(
            scene,
            assets,
            "npc-dialog:face",
            &self.face.0,
            self.face.1,
            [x - 14, y - 92],
        )?;
        layout::image(scene, assets, "npc-dialog:line", UI, 4, [x + 166, y + 41])?;
        // A148EB..A14939 的标题样式绑定 1087288，单行限宽 0xE4。
        let height = assets.dialog_fonts()?.title.height;
        let title = layout::text(
            scene,
            assets,
            font,
            "npc-dialog:title",
            &self.title,
            [x + 176, y + 16, 228, height],
            COLOR,
        )?;
        scene.set_text_layout(title, TextLayout::DialogTitle)?;
        let body = layout::styled_text(
            scene,
            assets,
            font,
            "npc-dialog:body",
            "",
            [x + 177, y + 50],
            TextStyle {
                string_id: 0,
                width: 400,
                alignment: 0,
                bold: false,
                // BC20E7 使用行记录 +A，BC2E40 设置的是 +9，不启用缓存描边。
                outline: false,
                line_limit: 5,
                rgba: COLOR,
            },
        )?;
        scene.set_text_layout(body, TextLayout::DialogBody { line_gap: 3 })?;
        let arrow = [x + 536, y + 127];
        layout::additive_image(scene, assets, "npc-dialog:light", UI, 15, arrow)?;
        layout::image(scene, assets, "npc-dialog:arrow", UI, 16, arrow)?;
        let size = assets.sprite(UI, 0)?.canvas;
        let id = scene.add_control(
            Control::new(
                "npc-dialog:advance",
                [x, y],
                Parameters::Button(Button {
                    path: UI.into(),
                    frames: [-1; 4],
                }),
            )?,
            assets,
        )?;
        // 正文上的透明命中区仅推进文字，不能套用普通按钮点击音。
        scene.set_button_audio(id, "", None)?;
        scene.set_size(id, size)
    }
    /// 同一次提示重建控件时保留文字进度。显示完毕后再绘制原继续标志。
    pub fn update(&mut self, scene: &mut Scene, font: &mut Font) -> Result<()> {
        let elapsed = scene.elapsed_ms.saturating_sub(self.opened_ms);
        let duration = self.duration();
        self.complete |= elapsed >= duration;
        // A11B29、A128DE：提前展开和自然显示完毕共用同一次停组与提示音。
        if scene
            .audio
            .interface_loop(5, (!self.complete).then_some("WRITE_CHAR_LOOP"))
            && self.complete
        {
            scene.audio.play("LETTER_FADE_IN_01");
        }
        let units = self.message.encode_utf16().count() as u64;
        let count = if self.complete {
            units
        } else {
            elapsed * units / duration
        };
        let mut used = 0;
        let text = self
            .message
            .chars()
            .take_while(|c| {
                used += c.len_utf16() as u64;
                used <= count
            })
            .collect::<String>();
        scene.set_text(scene.find("npc-dialog:body")?, &text, font)?;
        for name in ["npc-dialog:light", "npc-dialog:arrow"] {
            scene.set_visible(scene.find(name)?, self.complete)?;
        }
        let phase = crate::animation::triangle_phase(elapsed.saturating_sub(duration), 400)?;
        scene.set_alpha(
            scene.find("npc-dialog:light")?,
            (70 + phase * 80 / 400) as u8,
        )
    }
}
impl GameUi {
    /// 跟随窗口实例而非控件的生命周期。取消、退回选角等提前离开不触发完成提示。
    pub fn update_dialog(&mut self, scene: &mut Scene, font: &mut Font) -> Result<()> {
        if let Some(dialog) = &mut self.npc_dialog {
            dialog.update(scene, font)?;
        } else {
            scene.audio.interface_loop(5, None);
        }
        Ok(())
    }

    /// B20F28 → A79610 → A785C0 优先派发引导；只有未接管的目标城镇继续走通用分支。
    pub fn open_gate_tutorial(
        &mut self,
        assets: &mut Assets,
        town: u8,
        level: u8,
        now: u64,
    ) -> Result<bool> {
        let Some(tutorial) = dnf_game::town::gate_tutorial(town, level) else {
            return Ok(false);
        };
        if self.npc_dialog.is_some() {
            return Ok(true);
        }
        assets.mount("town-guide-resources.json")?;
        let table = TutorialTable::parse(&assets.pvf.read("etc/tutorialinfo.etc")?)?;
        let row = table
            .entries
            .get(&tutorial)
            .context("missing town tutorial")?;
        ensure!(
            row.dialogs.len() == 1 && row.position >= 0,
            "expected one town guide dialog"
        );
        let images =
            DialogWindowImageIndex::parse(&assets.pvf.read("etc/dialogwindowimageindex.etc")?)?;
        let raw = assets.script_text(&row.dialogs[0])?;
        let (path, frame, body) = images.npc_line(&raw)?;
        let dialog = CNRDNewNPCDialogWindow {
            tutorial,
            title: assets.script_text(&row.title)?,
            message: body.to_owned(),
            face: (path.to_owned(), frame),
            opened_ms: now,
            complete: false,
        };
        // A11DAB、A1229A 的教程位置 0/2 分别停靠上方和下方。
        self.manager
            .open(KIND, [13, if row.position == 0 { 40 } else { 297 }])?;
        self.npc_dialog = Some(dialog);
        Ok(true)
    }
    /// 先展开当前段。读完或取消后经 951000 对应的公共回收队列释放窗口。
    pub fn advance_dialog(&mut self, cancel: bool) -> Result<()> {
        if let Some(dialog) = self.npc_dialog.as_mut() {
            if !cancel && !dialog.complete {
                dialog.complete = true;
                return Ok(());
            }
            self.manager.close_popup_type(107)?;
            self.manager.proc();
            self.npc_dialog = None;
        }
        Ok(())
    }
}
