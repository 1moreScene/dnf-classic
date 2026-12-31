//! CNRDNewNPCDialogWindow 的教程、NPC 对话和任务分段。
use crate::global::window::{IsPopupWindowOpened, OpenPopupWindow, SetVisibleControl};
use super::{GameUi, IRDWindow, WindowKind};
use crate::{
    assets::Assets,
    font::Font,
    layout,
    scene::{Scene, TextLayout},
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::town::{ChangeTutorialFlag, USE_SKILL_TUTORIAL};
use dnf_pvf::{
    town::tutorial::{DialogEffects, DialogSpeaker, DialogWindowImageIndex, TutorialTable},
    ui::{Control, Parameters, TextStyle, parameters::Button},
};
use serde::Serialize;

const UI: &str = "Interface/NPC_Dialog_UI.img";
const KIND: WindowKind = WindowKind::Popup(107);
// A18D5A 将当前窗口置为发言方。A0E971、A104F1 和 A1285D 的参数按内存中的 RGBA 字节排列。
pub(super) const COLOR: [u8; 4] = 0xff9bc8e6_u32.to_le_bytes();

#[derive(Clone, Debug, Serialize)]
pub struct CNRDNewNPCDialogWindow {
    pub tutorial: i32,
    pub title: String,
    pub message: String,
    pub face: (String, i32),
    pub opened_ms: u64,
    pub complete: bool,
    #[serde(skip)]
    speaker: DialogSpeaker,
    #[serde(skip)]
    effects: DialogEffects,
    #[serde(skip)]
    dock: i32,
    #[serde(skip)]
    slide: Option<u64>,
}
impl CNRDNewNPCDialogWindow {
    /// A79B80 排除城镇通道提示，普通 NPC 对话不参与教程记录。
    fn module(&self) -> Option<u8> {
        // 教学零号位于上方，普通 NPC 发言使用 (0, 2)。
        if self.tutorial == 0 && self.dock == 0 {
            return Some(0);
        }
        u8::try_from(self.tutorial)
            .ok()
            .filter(|id| matches!(id, 1..=18 | 20 | 23..=65))
    }

    /// A1229A..A122C8 共用横坐标，位置 1、4 保留初始纵坐标零。
    fn origin(&self) -> [i32; 2] {
        [
            13,
            match self.dock {
                0 | 3 => 40,
                2 | 5 => 297,
                _ => 0,
            },
        ]
    }

    /// A121BA..A12291 入场 500 毫秒。以背景控件的当前位置求差量，重建不叠加偏移。
    fn move_pane(&self, scene: &mut Scene, active: bool) -> Result<()> {
        let Some(start) = self.slide else {
            return Ok(());
        };
        let prefix = if active {
            "npc-dialog:"
        } else {
            "npc-listener:"
        };
        let id = scene.find(&format!("{prefix}background"))?;
        let state = scene.state(id)?;
        let width = state.size.context("missing dialog width")?[0];
        // 入场从扩展后的同侧画外开始，保留原来的额外行程和终点。
        let from = if self.right() {
            480 + width + scene.right_offset()
        } else {
            scene.screen_view().left - width
        };
        let ms = scene.elapsed_ms.saturating_sub(start).min(500) as i64;
        let left = ((500 - ms) * i64::from(from) + ms * i64::from(self.origin()[0])) / 500;
        let dx = left as i32 - state.position[0];
        if dx != 0 {
            for (control, state) in scene.document.controls.iter().zip(scene.states.iter_mut()) {
                if control.name.starts_with(prefix) {
                    state.position[0] += dx;
                }
            }
        }
        Ok(())
    }

    /// A11AF7 的显示时间按 UTF-16 单元数计算，A1276E 的时间差以当前区域为起点。
    fn duration(&self) -> u64 {
        self.effects.duration(&self.message)
    }
    /// A10410 绘底板，A0E829 使用 NPC 左侧头像及教程标题，正文交给公共字体换行。
    pub fn build(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        window: &IRDWindow,
    ) -> Result<()> {
        self.draw_pane(scene, assets, font, window, true)
    }

    /// A11F6C 两个位置成对停靠。右侧头像以裁剪宽度的一半作镜像中心。
    pub(super) fn right(&self) -> bool {
        self.dock >= 3
    }

    /// A1045C、A0E560 在非发言窗上叠加黑色遮罩。它不生成按钮或独立输入捕获。
    fn draw_pane(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        window: &IRDWindow,
        active: bool,
    ) -> Result<()> {
        if active {
            scene.begin_modal();
        }
        let [x, y] = window.position;
        let prefix = if active { "npc-dialog" } else { "npc-listener" };
        let color = if active {
            COLOR
        } else {
            0xff677682u32.to_le_bytes()
        };
        let right = self.right();
        let face = assets.sprite(&self.face.0, self.face.1)?;
        let face_at = if right {
            [x + 438 + face.canvas[0] - (face.width as i32 % 2), y - 95]
        } else {
            [x - 14, y - 92]
        };
        for (key, path, frame, pos, mirror) in [
            ("background", UI, 0, [x, y], false),
            ("face", self.face.0.as_str(), self.face.1, face_at, right),
        ] {
            for shadow in [false, true] {
                if shadow && active {
                    break;
                }
                let suffix = if shadow { "-shade" } else { "" };
                let id = layout::image(
                    scene,
                    assets,
                    &format!("{prefix}:{key}{suffix}"),
                    path,
                    frame,
                    pos,
                )?;
                if key == "background" && !shadow {
                    let sprite = assets.sprite(path, frame)?;
                    scene.set_size(id, [sprite.width.try_into()?, sprite.height.try_into()?])?;
                }
                if shadow || mirror {
                    let mut style = crate::canvas::SpriteStyle::default();
                    if mirror {
                        style.scale[0] = -1.;
                    }
                    if shadow {
                        style.effect = 5;
                        style.rgba[3] = 0x60;
                    }
                    scene.sprite_styles.insert(id.index(), style);
                }
            }
        }
        let [line_x, title_x, body_x, arrow_x] = if right {
            [-8, 18, 19, 363]
        } else {
            [166, 176, 177, 536]
        };
        layout::image(
            scene,
            assets,
            &format!("{prefix}:line"),
            UI,
            4,
            [x + line_x, y + 41],
        )?;
        let height = assets.dialog_fonts()?.title.height;
        let title = layout::text(
            scene,
            assets,
            font,
            &format!("{prefix}:title"),
            &self.title,
            [x + title_x, y + 16, 228, height],
            color,
        )?;
        scene.set_text_layout(title, TextLayout::DialogTitle)?;
        let body = layout::styled_text(
            scene,
            assets,
            font,
            &format!("{prefix}:body"),
            if active { "" } else { &self.message },
            [x + body_x, y + 50],
            TextStyle {
                string_id: 0,
                width: 400,
                alignment: 0,
                bold: false,
                outline: false,
                line_limit: 5,
                rgba: color,
            },
        )?;
        scene.set_text_layout(body, TextLayout::DialogBody { line_gap: 3 })?;
        if !self.effects.colors.is_empty() {
            scene
                .dialog_colors
                .insert(body.index(), self.effects.colors.clone());
        }
        if !active {
            return Ok(());
        }
        if let Some(module) = self.module() {
            super::tutorial_keys::draw(scene, assets, module, [x, y])?;
        }
        let arrow = [x + arrow_x, y + 127];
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
        scene.set_size(id, size)?;
        if self.module().is_some() {
            scene.tutorial_cover = Some(id);
            // A14752..A14783 的四态同帧按钮及 A10370 的叠加光层。
            let at = [x + 0x1d0, y + 127];
            scene.add_control(
                Control::new(
                    "npc-dialog:skip",
                    at,
                    Parameters::Button(Button {
                        path: UI.into(),
                        frames: [19; 4],
                    }),
                )?,
                assets,
            )?;
            layout::additive_image(scene, assets, "npc-dialog:skip-light", UI, 18, at)?;
        }
        Ok(())
    }
    /// 同一次提示重建控件时保留文字进度。显示完毕后再绘制原继续标志。
    pub fn update(&mut self, scene: &mut Scene, font: &mut Font) -> Result<()> {
        let elapsed = scene.elapsed_ms.saturating_sub(self.opened_ms);
        if let Some(module) = self.module() {
            super::tutorial_keys::update(scene, module, elapsed)?;
        }
        if self.module() == Some(USE_SKILL_TUTORIAL) {
            // A77F05..A77F8F 使用全局毫秒时钟，翻页时不重置快捷栏闪光。
            let degrees = (scene.elapsed_ms / 2 % 360) as f64;
            let alpha = (191.0 + 64.0 * dnf_game::global::math::Sin(dnf_game::global::math::ToRadian(degrees))) as u8;
            scene.set_alpha(scene.find("tutorial:skill-bar")?, alpha)?;
        }
        if self.module().is_some() {
            let skip = scene.find("npc-dialog:skip")?;
            let light = scene.find("npc-dialog:skip-light")?;
            let phase = crate::animation::triangle_phase(elapsed, 400)?;
            let alpha = if scene.focus == Some(skip) {
                255
            } else {
                (70 + phase * 80 / 400) as u8
            };
            scene.set_alpha(light, alpha)?;
        }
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
        let show_arrow = scene.find("npc-dialog:gift").is_err()
            && scene.find("npc-dialog:reward").is_err()
            && self.complete;
        for name in ["npc-dialog:light", "npc-dialog:arrow"] {
            SetVisibleControl(scene, scene.find(name)?, show_arrow)?;
        }
        let phase = crate::animation::triangle_phase(elapsed.saturating_sub(duration), 400)?;
        scene.set_alpha(
            scene.find("npc-dialog:light")?,
            (70 + phase * 80 / 400) as u8,
        )
    }
}
impl GameUi {
    /// 移动、冲刺、攻击、跳跃、技能和快捷栏教学可以实操。129 号跳过确认仍独占输入。
    pub(super) fn tutorial_practice(&self) -> bool {
        self.npc_dialog.as_ref()
            .and_then(CNRDNewNPCDialogWindow::module)
            .is_some_and(|module| matches!(module, 5..=9 | 33))
            && !IsPopupWindowOpened(&self.manager, 129)
    }

    /// A0F0AE 同时处理跳过按钮与动作 48。
    pub(super) fn can_skip_tutorial(&self) -> bool {
        self.npc_dialog
            .as_ref()
            .and_then(CNRDNewNPCDialogWindow::module)
            .is_some()
    }

    /// A0F11A 保留发言窗，在其上方独立创建 129 号确认窗。
    pub(super) fn ask_tutorial_skip(&mut self) -> Result<()> {
        OpenPopupWindow(&mut self.manager, 129, [0, 0])?;
        Ok(())
    }

    /// 9B3329..9B3359 确认时标记跳过并关闭对话，取消只收回确认层。
    pub(super) fn answer_tutorial_skip(&mut self, accept: bool) -> Result<()> {
        self.manager.close_popup_type(129)?;
        self.manager.proc();
        if accept {
            self.advance_dialog(true)?;
        }
        Ok(())
    }

    /// 9B3140..9B31C2 以正文行数加五行构造居中的公告窗口。
    pub(super) fn tutorial_question(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        w: &IRDWindow,
    ) -> Result<()> {
        scene.begin_modal();
        let message = assets.strings.getStr(0x3305)?;
        let lines = layout::lines(font, message, 144)?;
        let title = assets.strings.getStr(21080)?.to_owned();
        let rect = crate::dialog::frame(
            scene,
            assets,
            font,
            &title,
            [14, i32::try_from(lines.len())? + 5],
            "tutorial:close",
        )?;
        let [x, y, _, _] = rect;
        for (i, line) in lines.iter().enumerate() {
            layout::text(
                scene,
                assets,
                font,
                &format!("tutorial:line:{i}"),
                line,
                [x + 10, y + 18 + i as i32 * 13, 144, 13],
                [255; 4],
            )?;
        }
        super::window::bottom_pair(
            scene,
            assets,
            font,
            rect,
            [("tutorial:accept", 0x5398), ("tutorial:cancel", 0x5399)],
        )?;
        scene.register_window(
            scene.id(scene.modal_start)?,
            w.handle.generation,
            rect,
            [0; 4],
            true,
        )
    }

    /// A11545、A116BA、A1182A 根据发言者类别读取名称，特殊负编号统一使用 NPC 1001。
    pub(super) fn dialog_name(
        &self,
        assets: &Assets,
        speaker: dnf_pvf::town::tutorial::DialogSpeaker,
    ) -> Result<String> {
        use dnf_pvf::{
            monster::{MonsterDocument, ai::character::Character},
            town::tutorial::DialogSpeaker::*,
        };
        let pvf = &assets.pvf;
        let name = match speaker {
            Npc(0) | Apc(0) | Monster(0) => return Ok(self.dialog_player.clone()),
            Npc(-1) | Apc(-1) | Monster(-1 | -2) => dnf_pvf::npc::Npc::load(pvf, 1001)?.name,
            Npc(id) => dnf_pvf::npc::Npc::load(pvf, id.try_into()?)?.name,
            Monster(id) => {
                let (_, doc) =
                    MonsterDocument::load(pvf, &MonsterDocument::paths(pvf)?, id.try_into()?)?;
                Some(doc.name()?)
            }
            Apc(id) => {
                let list = "aicharacter/aicharacter.lst";
                let paths = dnf_pvf::appearance::numbered_paths(&pvf.read(list)?)?;
                let path = dnf_pvf::passive_object::relative(
                    list,
                    paths.get(&id.try_into()?).context("missing dialog APC")?,
                )?;
                Some(
                    Character::parse(&path, &pvf.read(&path)?)?
                        .profile
                        .identity
                        .name,
                )
            }
        };
        assets.script_text(name.as_ref().context("missing quest speaker")?)
    }

    /// A13380、A16120 将各段编排到同一个 107 号窗，发言者改变才创建对侧窗口。
    pub(crate) fn open_dialog_lines(
        &mut self,
        assets: &Assets,
        raw: &str,
        npc: u32,
        now: u64,
        guide: Option<(i32, i32, String)>,
    ) -> Result<bool> {
        let images =
            DialogWindowImageIndex::parse(&assets.pvf.read("etc/dialogwindowimageindex.etc")?)?;
        let job = self.data.current.as_ref().map(|c| c.job);
        let mut speaker = DialogSpeaker::Npc(npc.try_into()?);
        let mut lines = std::collections::VecDeque::new();
        let (tutorial, dock) = guide.as_ref().map_or((0, 2), |(id, dock, _)| (*id, *dock));
        for line in raw.lines().filter(|line| !line.is_empty()) {
            let text = if let Some((source, rest)) = DialogWindowImageIndex::speaker_line(line)? {
                speaker = source;
                rest
            } else {
                line
            };
            let (message, effects) = DialogEffects::parse(text);
            let title = if let Some((_, _, title)) = &guide {
                title.clone()
            } else if let Some(old) = lines
                .back()
                .filter(|d: &&CNRDNewNPCDialogWindow| d.speaker == speaker)
            {
                old.title.clone()
            } else {
                self.dialog_name(assets, speaker)?
            };
            let (path, frame) = images.face(speaker, job)?;
            lines.push_back(CNRDNewNPCDialogWindow {
                tutorial,
                title,
                message,
                effects,
                speaker,
                face: (path.into(), frame),
                opened_ms: now,
                complete: false,
                dock,
                slide: None,
            });
        }
        let Some(first) = lines.pop_front() else {
            return Ok(false);
        };
        self.manager.open(KIND, first.origin())?;
        self.dialog_queue = lines;
        self.dialog_clock = now;
        self.npc_dialog = Some(first);
        Ok(true)
    }

    /// A1045C 被动窗口先绘；任务详情只绘一次，按钮和透明推进区仅归属当前发言窗口。
    pub(super) fn build_dialog_window(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        window: &IRDWindow,
    ) -> Result<()> {
        // A76760 的画面在两个 107 号窗下层，只随最底下的窗绘制一次。
        if self.dialog_listener.as_ref().is_none_or(|(handle, _)| *handle == window.handle) {
            self.draw_quests(scene, assets, font)?;
            if let Some(video) = &self.quest.video {
                video.draw(scene, assets, font)?;
                if self.previewing_class() {
                    return Ok(());
                }
            }
        }
        if let Some((handle, other)) = &self.dialog_listener {
            if *handle == window.handle {
                other.draw_pane(scene, assets, font, window, false)?;
                if self.quest.dialog.is_some() {
                    let id = scene.find("npc-listener:body")?;
                    if let Parameters::Text(spec) = &mut scene.specs[id.index()] {
                        spec.line_limit = 4;
                    }
                }
                return Ok(());
            }
        }
        self.npc_dialog
            .as_ref()
            .context("missing NPC dialog")?
            .build(scene, assets, font, window)?;
        self.quest_dialog_layer(scene, assets, font, window.position)?;
        if let Some(video) = &self.quest.video {
            video.replay_button(scene, assets)?;
        }
        // A0E31C 在首段登记坐标，A7A391 结束模块时清除。两段共用同一组箭头动画。
        if self
            .npc_dialog
            .as_ref()
            .and_then(CNRDNewNPCDialogWindow::module)
            == Some(USE_SKILL_TUTORIAL)
        {
            // A77DB7 的 45 号分支取第 3 帧，640×480 画布已经包含快捷栏偏移。
            layout::additive_image(
                scene,
                assets,
                "tutorial:skill-bar",
                "interface/tutorial_interface_guide.img",
                3,
                [0, 0],
            )?;
            for name in ["downarrow", "downarrowdodge"] {
                scene.add_control(
                    Control::new(
                        format!("tutorial:{name}"),
                        [448, 408],
                        Parameters::Animation {
                            path: format!("ui/tutorial/{name}.ani"),
                        },
                    )?,
                    assets,
                )?;
            }
        }
        if self.dialog_queue.is_empty() {
            self.gift_buttons(scene, assets, font, window)?;
        }
        Ok(())
    }

    /// 跟随窗口实例而非控件的生命周期。取消、退回选角等提前离开不触发完成提示。
    pub fn update_dialog(&mut self, scene: &mut Scene, font: &mut Font) -> Result<()> {
        if self.previewing_class() {
            scene.audio.interface_loop(5, None);
            return Ok(());
        }
        if let Some(tag) = self.dialog_sound.take() {
            scene.audio.play(tag);
        }
        if let Some((_, listener)) = &self.dialog_listener {
            listener.move_pane(scene, false)?;
        }
        if let Some(dialog) = &mut self.npc_dialog {
            dialog.move_pane(scene, true)?;
            self.dialog_clock = scene.elapsed_ms;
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
        self.open_tutorial(assets, tutorial, now)
    }

    /// A785C0 检查当前发言和已完成模块，标题、停靠位置及对白均由 PVF 指定。
    pub(crate) fn open_tutorial(
        &mut self,
        assets: &mut Assets,
        tutorial: i32,
        now: u64,
    ) -> Result<bool> {
        if self.npc_dialog.is_some() {
            return Ok(true);
        }
        let module = u8::try_from(tutorial)?;
        if self.completed_modules.contains(&module) {
            return Ok(false);
        }
        if module == USE_SKILL_TUTORIAL {
            assets.mount("tutorial-arrow-resources.json")?;
        }
        assets.mount("town-guide-resources.json")?;
        let table = TutorialTable::parse(&assets.pvf.read("etc/tutorialinfo.etc")?)?;
        let row = table.entries.get(&tutorial).context("missing tutorial")?;
        // A17754..A177FC 只接受单条和按职业排列的六条教程。
        ensure!(
            (0..=5).contains(&row.position) && matches!(row.dialogs.len(), 1 | 6),
            "invalid tutorial layout"
        );
        let index = if row.dialogs.len() == 1 {
            0
        } else {
            usize::from(
                self.data
                    .current
                    .as_ref()
                    .context("missing tutorial job")?
                    .job,
            )
        };
        let raw = assets.script_text(row.dialogs.get(index).context("missing tutorial text")?)?;
        self.open_dialog_lines(
            assets,
            &raw,
            0,
            now,
            Some((tutorial, row.position, assets.script_text(&row.title)?)),
        )
    }
    /// 先展开当前段。读完或取消后经 951000 对应的公共回收队列释放窗口。
    pub fn advance_dialog(&mut self, cancel: bool) -> Result<()> {
        if !cancel && self.previewing_class() {
            return Ok(());
        }
        if let Some(dialog) = self.npc_dialog.as_mut() {
            if !cancel && !dialog.complete {
                dialog.complete = true;
                return Ok(());
            }
            // A13380 按换行拆分段落，段间共用同一 107 号窗及其输入捕获。
            if !cancel && let Some(mut next) = self.dialog_queue.pop_front() {
                next.opened_ms = self.dialog_clock;
                // A18232..A18417 比较编号，换人时首开另一窗，再次换人复用原窗口。
                if dialog.speaker.number() != next.speaker.number() {
                    let current = self.manager.find(KIND).context("missing active dialog")?;
                    if let Some((handle, old)) = self.dialog_listener.take() {
                        next.dock = old.dock;
                        next.slide = old.slide;
                        self.manager.raise(handle)?;
                        self.manager.focus(handle)?;
                        self.dialog_sound = Some("NEXT_PAGE_BUTTON");
                    } else {
                        next.dock = match dialog.dock {
                            0 => 5,
                            2 => 3,
                            3 => 2,
                            5 => 0,
                            _ => 0,
                        };
                        next.slide = Some(self.dialog_clock);
                        self.manager.open(KIND, next.origin())?;
                        self.dialog_sound = Some("OTHER_PAGE");
                    }
                    self.dialog_listener = Some((current, std::mem::replace(dialog, next)));
                } else {
                    next.dock = dialog.dock;
                    next.slide = dialog.slide;
                    self.dialog_sound = Some("NEXT_PAGE_BUTTON");
                    *dialog = next;
                }
                return Ok(());
            }
            // A184BD..A18536：含奖励的最后一段转入确认页，再次推进才退出。
            if !cancel
                && let Some(talk) = self.quest.dialog.as_mut()
                && !talk.reward
            {
                talk.reward = true;
                return Ok(());
            }
            // A0FEE0、A7A130、A79B80 在最后一段或确认跳过时才写入已读列表。
            if let Some(module) = dialog.module()
                && self.completed_modules.insert(module)
            {
                self.tutorial_flag = Some(ChangeTutorialFlag {
                    module,
                    request_reward: !cancel,
                });
            }
            self.quest.dialog = None;
            self.quest.video = None;
            self.dialog_queue.clear();
            self.dialog_listener = None;
            self.dialog_sound = None;
            self.manager.close_popup_type(129)?;
            self.manager.close_popup_type(107)?;
            self.manager.proc();
            self.npc_dialog = None;
            self.gift.dialog = None;
        }
        Ok(())
    }
}

/// 回放原始林纳斯、赛丽亚对白，验证同窗连续发言、换人、切回、入场和模态回收。
#[test]
fn common_skill_dialog_windows() -> Result<()> {
    let mut assets =
        Assets::open(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client"))?;
    assets.load_chinese_numbered_strings()?;
    GameUi::mount(&mut assets)?;
    let mut font = Font::new(assets.font()?)?;
    let mut ui = GameUi::default();
    let raw = assets
        .chinese_strings("Strings/npc.txt")?
        .remove("dialog_Lin_MDL_1")
        .context("missing NPC dialogue")?;
    assert!(ui.open_dialog_lines(&assets, &raw, 1, 0, None)?);
    let first = ui.manager.find(KIND).unwrap();
    let render = |ui: &mut GameUi,
                  assets: &mut Assets,
                  font: &mut Font,
                  ms: u64,
                  name: &str|
     -> Result<Scene> {
        let mut scene = Scene::from_document(
            "dialog",
            dnf_pvf::ui::Document {
                encoding: "utf-8-bom",
                controls: vec![],
            },
            assets,
        )?;
        scene.enable_wide_preview();
        scene.elapsed_ms = ms;
        for w in ui.manager.visible() {
            ui.build_dialog_window(&mut scene, assets, font, w)?;
        }
        ui.update_dialog(&mut scene, font)?;
        super::window::snapshot(&mut scene, assets, font, name)?;
        Ok(scene)
    };
    ui.advance_dialog(false)?;
    render(&mut ui, &mut assets, &mut font, 0, "speaker-one")?;
    ui.advance_dialog(false)?;
    let second = ui.manager.find(KIND).unwrap();
    assert_ne!(first, second);
    assert_eq!(ui.manager.window(first)?.position, [13, 297]);
    assert_eq!(ui.manager.window(second)?.position, [13, 40]);
    let mut last = i32::MAX;
    for ms in [0, 250, 500] {
        let mut scene = render(
            &mut ui,
            &mut assets,
            &mut font,
            ms,
            &format!("speaker-{ms}"),
        )?;
        let bg = scene.find("npc-dialog:background")?;
        let left = scene.state(bg)?.position[0];
        assert!(left < last);
        last = left;
        assert_eq!(
            scene.state(scene.find("npc-dialog:body")?)?.position,
            [left + 19, 90]
        );
        assert!(scene.find("npc-listener:body")?.index() < scene.modal_start);
        assert!(scene.find("npc-listener:advance").is_err());
        ui.update_dialog(&mut scene, &mut font)?;
        assert_eq!(scene.state(bg)?.position[0], left);
        if ms == 0 {
            crate::town::mobile::configure(1067, 480);
            ui.update_dialog(&mut scene, &mut font)?;
            assert_eq!(scene.state(bg)?.position[0], left + 214 - 107);
            crate::town::mobile::configure(16, 9);
            ui.update_dialog(&mut scene, &mut font)?;
            assert_eq!(scene.state(bg)?.position[0], left);
        }
        assert_eq!(
            scene
                .audio
                .drain()
                .iter()
                .filter(|c| matches!(c,crate::audio::Command::Play{tag,..} if tag=="OTHER_PAGE"))
                .count(),
            usize::from(ms == 0)
        );
    }
    assert_eq!(last, 13);
    let mut switched = 0;
    while let Some(next) = ui.dialog_queue.front() {
        let current = ui.npc_dialog.as_ref().unwrap();
        let different = current.speaker != next.speaker;
        if !current.complete {
            ui.advance_dialog(false)?;
        }
        let old = ui.manager.find(KIND);
        ui.advance_dialog(false)?;
        assert_eq!(ui.manager.visible().count(), 2);
        assert_eq!(ui.manager.find(KIND) != old, different);
        if switched == 0 {
            assert_eq!(ui.manager.find(KIND), Some(first));
            let mut scene = render(&mut ui, &mut assets, &mut font, 1000, "speaker-return")?;
            assert!(scene.audio.drain().iter().any(
                |c| matches!(c,crate::audio::Command::Play{tag,..} if tag=="NEXT_PAGE_BUTTON")
            ));
        }
        switched += 1;
    }
    ui.advance_dialog(true)?;
    assert!(ui.manager.find(KIND).is_none() && ui.dialog_listener.is_none());
    // 原包没有启用的三类标记组合。只在内存中构造测试输入，不向游戏词条写入文字。
    let line = "<npc::1>林纳斯林纳斯<color::RGB(255,0,0)::林纳斯><speed::640::林纳斯><sound::OTHER_PAGE::林纳斯>";
    ui.open_dialog_lines(&assets, line, 1, 0, None)?;
    let d = ui.npc_dialog.as_ref().unwrap();
    assert_eq!(d.message, "林纳斯林纳斯");
    assert_eq!(d.duration(), 730);
    assert_eq!(d.effects.sounds, [("OTHER_PAGE".into(), "林纳斯".into())]);
    assert_eq!(d.effects.colors, [("林纳斯".into(), [255, 0, 0, 255])]);
    let half = render(&mut ui, &mut assets, &mut font, 365, "inline-half")?;
    assert_eq!(
        half.state(half.find("npc-dialog:body")?)?.text.as_deref(),
        Some("林纳斯")
    );
    render(&mut ui, &mut assets, &mut font, 730, "inline-end")?;
    assert!(ui.npc_dialog.as_ref().unwrap().complete);
    Ok(())
}
