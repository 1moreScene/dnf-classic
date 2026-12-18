//! A50BA6 的主界面状态按钮和 63 号 CNRDStaminaRecoverConfirmWindow。
use super::{GameUi, IRDWindow, WindowKind};
use crate::{
    assets::Assets,
    characters::Modal,
    dialog,
    font::Font,
    help::{HelpAnchor, format_numbers},
    layout,
    scene::{ControlId, EventKind, Scene, UiEvent},
};
use anyhow::{Context, Result};
use dnf_protocol::player::PlayerData;
use dnf_pvf::{
    stamina::{StaminaRecoveryCost, recover_dialog},
    ui::{Control, Parameters, parameters::Button},
};

const RECOVERY: WindowKind = WindowKind::Popup(63);
const WAIT_MS: u64 = 3000;

#[derive(Clone, Debug)]
pub(super) struct CNRDStaminaRecoverConfirmWindow {
    costs: StaminaRecoveryCost,
    speech: String,
    started: Option<u64>,
}

/// 4257B1 与 42BA89 都更新当前角色的紧凑记录。面板不另行推算恢复进度。
pub(super) fn current(data: &PlayerData) -> Option<u8> {
    data.local_details()?
        .stats
        .raw
        .get(82)
        .copied()
        .filter(|&s| s < 100)
}

/// A4D076 的第六项取 MainHUD 第 49、50 帧。A4F520 按实际登记顺序排列状态。
pub(super) fn draw_stamina(
    scene: &mut Scene,
    assets: &mut Assets,
    data: &PlayerData,
) -> Result<()> {
    let Some(value) = current(data) else {
        return Ok(());
    };
    let path = "interface/mainhud.img";
    let icon = assets.sprite(path, 49)?;
    let rect = [
        0,
        0,
        i32::try_from(icon.width)?,
        i32::try_from(icon.height)?,
    ];
    let id = scene.add_control(
        Control::new(
            "hud:stamina",
            [271, 411],
            Parameters::Button(Button {
                path: path.into(),
                frames: [49, 49, 50, 49],
            }),
        )?,
        assets,
    )?;
    let text = format_numbers(assets.strings.getStr(21126)?, &[f64::from(value)])?;
    scene.register_help_at(
        id,
        rect,
        HelpAnchor::AboveLeft([-20, -10]),
        format_numbers(&text, &[])?,
    )
}

impl GameUi {
    /// 城镇 NPC 与 HUD 共用同一份虚弱状态、对白和恢复费用。
    pub(super) fn open_recovery(&mut self, assets: &Assets) -> Result<()> {
        if current(&self.data).is_none() || self.stamina.is_some() {
            return Ok(());
        }
        let lines = recover_dialog(&assets.pvf)?;
        let speech = assets.script_text(lines.first().context("missing recovery dialog")?)?;
        let costs = StaminaRecoveryCost::load(&assets.pvf)?;
        self.manager
            .open(RECOVERY, [(640 - 18 * 12) / 2, (480 - 20 * 13) / 2])?;
        self.stamina = Some(CNRDStaminaRecoverConfirmWindow {
            costs,
            speech,
            started: None,
        });
        Ok(())
    }

    /// 关闭时释放计时器和对话。自然恢复至满值也走此路径。
    fn close_stamina(&mut self) -> Result<()> {
        self.stamina = None;
        self.manager.close_popup_type(63)?;
        self.manager.proc();
        Ok(())
    }

    /// 公共模态窗口先消费按键。提交期间不允许二次确认或取消。
    pub(super) fn stamina_key(&mut self, key: &str) -> Result<bool> {
        let Some(window) = &self.stamina else {
            return Ok(false);
        };
        if key == "Escape" && window.started.is_none() {
            self.close_stamina()?;
        }
        Ok(true)
    }

    /// A50488 只在城镇开启。9B2660 的等级与余额预检不替代服务端事务。
    pub(crate) fn stamina_events(
        &mut self,
        assets: &Assets,
        events: &[UiEvent],
        now: u64,
        modal: &mut Option<Modal>,
    ) -> Result<bool> {
        let Some(value) = current(&self.data) else {
            return Ok(false);
        };
        for event in events
            .iter()
            .filter(|e| matches!(e.kind, EventKind::Clicked))
        {
            if event.name == "hud:stamina" && self.stamina.is_none() {
                self.open_recovery(assets)?;
                return Ok(true);
            }
            let Some(win) = &mut self.stamina else {
                continue;
            };
            if win.started.is_some()
                || !self
                    .manager
                    .find(RECOVERY)
                    .is_some_and(|h| Some(h.generation) == event.window_generation)
            {
                continue;
            }
            match event.name.as_str() {
                "stamina:no" | "stamina:close" => self.close_stamina()?,
                "stamina:yes" => {
                    let level = self.data.progress.as_ref().context("missing level")?.level;
                    let gold = self.data.inventory.currency(0).context("missing gold")?;
                    if !(6..=60).contains(&level) || gold < win.costs.cost(level, value)? {
                        *modal = Some(Modal::Notice {
                            message: assets.strings.getStr(697)?.to_owned(),
                        });
                        self.close_stamina()?;
                    } else {
                        win.started = Some(now);
                    }
                }
                _ => continue,
            }
            return Ok(true);
        }
        Ok(self.stamina.is_some())
    }

    /// 9B26E0 在满体力或离场时撤销窗口。9B2844 只有经过时间大于期限才发送命令。
    pub(crate) fn tick_stamina(
        &mut self,
        now: u64,
        town: bool,
        ready: bool,
        dirty: &mut bool,
    ) -> Result<bool> {
        let Some(win) = &self.stamina else {
            return Ok(false);
        };
        let submit = town && current(&self.data).is_some() && self.manager.find(RECOVERY).is_some();
        if submit && (!ready || !win.started.is_some_and(|t| now.saturating_sub(t) > WAIT_MS)) {
            return Ok(false);
        }
        self.close_stamina()?;
        *dirty = true;
        Ok(submit)
    }

    /// 9B280B 将白色覆盖层的透明度从 128 线性减到 0。
    pub(crate) fn stamina_fade(&self, scene: &mut Scene) {
        if let Some(t) = self.stamina.as_ref().and_then(|w| w.started) {
            let elapsed = scene.elapsed_ms.saturating_sub(t).min(WAIT_MS);
            scene.screen_fade = (128 * (WAIT_MS - elapsed) / WAIT_MS) as u8;
        }
    }

    /// 9B2490 在普通面板上分层绘制索西雅、对话、恢复说明与实时费用。
    pub(super) fn stamina_window(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        window: &IRDWindow,
    ) -> Result<()> {
        let Some(win) = &self.stamina else {
            return Ok(());
        };
        let Some(value) = current(&self.data) else {
            return Ok(());
        };
        let level = self.data.progress.as_ref().context("missing level")?.level;
        let first = ControlId(scene.document().controls.len());
        scene.begin_modal();
        let title = assets.strings.getStr(6253)?.to_owned();
        let [x, y, w, h] = dialog::popup_frame(
            scene,
            assets,
            font,
            &title,
            [18, 20],
            window.position,
            "stamina:close",
            "stamina:window",
            self.manager.focused(window.handle),
        )?;
        for (frame, dx, dy) in [
            (172, 8, 13),
            (171, 36, 19),
            (173, 11, 47),
            (174, 21, 158),
            (175, 11, 199),
        ] {
            layout::image(
                scene,
                assets,
                &format!("stamina:image:{frame}"),
                "interface/popup.img",
                frame,
                [x + dx, y + dy],
            )?;
        }
        let prompt = assets.strings.getStr(1158)?.to_owned();
        for (part, text, dx, dy, width) in [
            ("speech", &win.speech, 88, 63, 116),
            ("prompt", &prompt, 67, 154, 150),
        ] {
            for (i, line) in layout::lines(font, text, width)?.iter().enumerate() {
                layout::text(
                    scene,
                    assets,
                    font,
                    &format!("stamina:{part}:{i}"),
                    line,
                    [x + dx, y + dy + 13 * i as i32, width, 13],
                    [255; 4],
                )?;
            }
        }
        let cost = format_numbers(
            assets.strings.getStr(1159)?,
            &[f64::from(win.costs.cost(level, value)?)],
        )?;
        layout::styled_text(
            scene,
            assets,
            font,
            "stamina:cost",
            &cost,
            [x, y + 205],
            dnf_pvf::ui::TextStyle {
                string_id: 0,
                width: 207,
                alignment: 2,
                bold: false,
                outline: false,
                line_limit: 1,
                rgba: [255; 4],
            },
        )?;
        for (name, id, dx) in [("stamina:yes", 21403, 57), ("stamina:no", 21404, 118)] {
            let button =
                layout::numbered_button(scene, assets, font, name, id, [x + dx, y + 232], 12)?;
            scene.set_disabled(button, win.started.is_some())?;
        }
        if win.started.is_some() {
            scene.set_disabled(scene.find("stamina:close")?, true)?;
        }
        scene.register_window(
            first,
            window.handle.generation,
            [x, y, w, h],
            [x - 12, y - 25, w + 24, 25],
            self.manager.focused(window.handle),
        )
    }
}
