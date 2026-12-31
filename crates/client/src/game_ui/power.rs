//! 博肯和势力代表的会员操作。身份取 139，所属势力和基地存在标志取 70。
use crate::global::window::{OpenPopupWindow, SetEnableControl};
use super::{GameUi, IRDWindow, WindowKind, mail::editor, window};
use crate::{
    assets::Assets,
    characters::Modal,
    dialog,
    font::Font,
    layout,
    scene::{EventKind, Scene, UiEvent},
};
use anyhow::{Context, Result};
use dnf_protocol::guild::Command;
use dnf_pvf::{
    guild::GuildRules,
    power::PowerRules,
    ui::{
        Document,
        changeable::{ChangeableButton, ImageSource},
        parameters::{Button, Parameters},
    },
};

#[derive(Clone, Debug)]
pub(super) struct Service {
    kind: u16,
    input: String,
    selection: i32,
}

/// A703A4、A703D8 由两个 CBT 载入按钮。普通城镇没有正在参加战斗的状态。
pub(super) fn menu_button(assets: &Assets, war: bool, power: u8) -> Result<Button> {
    let path = if war {
        "ui/powerwar/joinorsecedepowerwar.cbt"
    } else {
        "ui/powerwar/joinorsecedepower.cbt"
    };
    let row = ChangeableButton::select(
        &assets.pvf.read(path)?,
        if war || power == 0 { 1 } else { 2 },
    )?;
    let ImageSource::Path(path) = row.source else {
        anyhow::bail!("expected power button path")
    };
    Ok(Button {
        path,
        frames: row.frames,
    })
}

impl GameUi {
    /// 弹窗独立持有输入状态，禁止下层快捷键触发背包操作。
    pub(crate) fn service_open(&self) -> bool {
        self.npc.service.is_some()
    }

    /// 切换删除确认时先使原代际失效，避免一次点击穿透。
    pub(super) fn close_service(&mut self) -> Result<()> {
        if let Some(w) = self.npc.service.take() {
            self.manager.close_popup_type(w.kind)?;
            self.manager.proc();
        }
        Ok(())
    }

    /// A6E63A、A6E649 选择申请和退出，A6E91A、A6E933 选择创建和删除。
    pub(super) fn open_service(
        &mut self,
        assets: &Assets,
        modal: &mut Option<Modal>,
        name: &str,
        point: [i32; 2],
    ) -> Result<()> {
        let Some(g) = self.data.guild.as_ref() else {
            return Ok(());
        };
        let kind = match name {
            "npc:power-war" => {
                // 580C05 未收到开战状态时走 19098，不能直接发往战区。
                *modal = Some(Modal::Notice {
                    message: assets.strings.getStr(19098)?.to_owned(),
                });
                return Ok(());
            }
            "npc:power" if g.master || self.data.guild_grade == Some(2) => {
                if g.power == 0 {
                    148
                } else {
                    150
                }
            }
            "npc:create-agit" if g.master && !g.agit => 165,
            "npc:delete-agit" if g.master && g.agit => 166,
            _ => return Ok(()),
        };
        self.close_npc()?;
        self.start_service(kind, point)
    }

    /// CNRDUIJoinPower 的 22×23 格居中，其余确认窗沿用点击锚点。
    fn start_service(&mut self, kind: u16, point: [i32; 2]) -> Result<()> {
        let pos = if kind == 148 {
            [(640 - 22 * 12) / 2, (480 - 23 * 13) / 2]
        } else {
            point
        };
        OpenPopupWindow(&mut self.manager, kind, pos)?;
        self.npc.service = Some(Service {
            kind,
            input: String::new(),
            selection: 0,
        });
        Ok(())
    }

    /// 9A3AAF 和 9B1B2E 只在输入原文完全一致后释放确认按钮。
    pub(crate) fn service_events(
        &mut self,
        assets: &Assets,
        events: &[UiEvent],
        modal: &mut Option<Modal>,
    ) -> Result<Option<Command>> {
        let Some(w) = &mut self.npc.service else {
            return Ok(None);
        };
        let Some(h) = self.manager.find(WindowKind::Popup(w.kind)) else {
            return Ok(None);
        };
        for e in events
            .iter()
            .filter(|e| e.window_generation == Some(h.generation))
        {
            match (&e.kind, e.name.as_str()) {
                (EventKind::Selection(n), "service:power radio") if (0..=1).contains(n) => {
                    w.selection = *n
                }
                (EventKind::TextChanged(text), "service:input") => w.input = text.clone(),
                (
                    EventKind::Clicked,
                    "service:cancel" | "service:cancel button" | "service:close",
                ) => {
                    self.close_service()?;
                    return Ok(None);
                }
                (EventKind::Clicked, "service:accept" | "service:confirm button") => {
                    let cmd = match w.kind {
                        148 => Command::JoinPower(u8::try_from(w.selection + 1)?),
                        150 if w.input == assets.strings.getStr(19047)? => Command::SecedePower,
                        165 => {
                            // 9A4262..9A4379 先检查本地资料，成功后仍由频道重算。
                            let rules = GuildRules::load(&assets.pvf)?;
                            let [_, gold, points, tickets] =
                                *rules.agit.first().context("missing agit price")?;
                            let Some(guild) = &self.data.guild else {
                                self.close_service()?;
                                return Ok(None);
                            };
                            let ticket_count = self
                                .data
                                .inventory
                                .spaces
                                .get(&0)
                                .into_iter()
                                .flat_map(|bag| bag.values())
                                .filter(|item| {
                                    item.id == GuildRules::POWER_TICKET
                                        && self.data.item_lock(0, item.slot).is_none()
                                })
                                .map(|item| u64::from(item.additional))
                                .sum::<u64>();
                            let error = if u32::from(guild.level) < rules.agit_level {
                                Some(21491)
                            } else if guild.points < points {
                                Some(21493)
                            } else if ticket_count < u64::from(tickets) {
                                Some(21494)
                            } else if self.data.inventory.currency(0).unwrap_or_default() < gold {
                                Some(21495)
                            } else {
                                None
                            };
                            if let Some(id) = error {
                                *modal = Some(Modal::Notice {
                                    message: assets
                                        .strings
                                        .getStr(id)?
                                        .replace("%d", &rules.agit_level.to_string()),
                                });
                                return Ok(None);
                            }
                            Command::CreateAgit
                        }
                        166 => {
                            let point = self.manager.window(h)?.position;
                            self.close_service()?;
                            self.start_service(167, point)?;
                            return Ok(None);
                        }
                        167 if w.input == assets.strings.getStr(7621)? => Command::DeleteAgit,
                        _ => continue,
                    };
                    self.close_service()?;
                    return Ok(Some(cmd));
                }
                _ => {}
            }
        }
        Ok(None)
    }

    /// 41FB6B、41FBD3 和 57F000、57F0C0 的错误码按命令分组。
    pub(super) fn service_result(
        &mut self,
        assets: &Assets,
        cmd: &Command,
        error: Option<u8>,
        modal: &mut Option<Modal>,
    ) -> Result<bool> {
        let id = match cmd {
            Command::CreateAgit | Command::DeleteAgit => match error {
                Some(36) => 25005,
                Some(100) => 19140,
                Some(178) => 21493,
                Some(179) => 21492,
                Some(180) => 21496,
                Some(181) => 6427,
                Some(184) => 21494,
                Some(185) => 21495,
                Some(_) => 44013,
                // 成功由通知 203、204 处理，避免本机重复显示。
                None => return Ok(true),
            },
            Command::JoinPower(_) | Command::SecedePower => match error {
                Some(100) => 19140,
                Some(86) => 19141,
                Some(35) => 19142,
                Some(34) => 19143,
                Some(125) => 19144,
                Some(127) => 19145,
                Some(129) => 19146,
                Some(128) => 19147,
                Some(1) if matches!(cmd, Command::JoinPower(_)) => 19152,
                Some(_) => 44013,
                None => {
                    // 5814B0、57F250 均调用 A5BD20，消息分类为 31。
                    let id = match cmd {
                        Command::JoinPower(1) => 19156,
                        Command::JoinPower(2) => 19157,
                        Command::SecedePower => 19201,
                        _ => anyhow::bail!("invalid power choice"),
                    };
                    self.chatting
                        .system_notice(31, assets.strings.getStr(id)?.to_owned());
                    return Ok(true);
                }
            },
            _ => return Ok(false),
        };
        *modal = Some(Modal::Notice {
            message: assets.strings.getStr(id)?.to_owned(),
        });
        Ok(true)
    }

    /// A39CCF 使用原 UI 文档，四态按钮和单选框仍走通用控件。
    pub(super) fn power_dialog(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        win: &IRDWindow,
    ) -> Result<()> {
        let w = self.npc.service.as_ref().context("missing guild action")?;
        let [px, py] = win.position;
        scene.begin_modal();
        if w.kind == 148 {
            let rules = PowerRules::load(&assets.pvf)?;
            let title = assets.strings.getStr(19037)?.to_owned();
            let frame = window::frame(
                scene,
                assets,
                font,
                win,
                window::FrameStyle {
                    name: "service",
                    cells: [22, 23],
                    accessory: 0,
                    title: &title,
                },
                true,
            )?;
            let doc = Document::parse(&assets.pvf.read("ui/powerwar/joinpower.ui")?)?;
            let caption = doc
                .controls
                .iter()
                .find(|c| c.name == "power radio text")
                .and_then(|c| c.text_style())
                .context("missing power radio caption")?;
            for mut c in doc.controls {
                c.position[0] += px;
                c.position[1] += py;
                let name = std::mem::take(&mut c.name);
                c.name = format!("service:{name}");
                // 原 UI 的 Popup.img 帧自带英文。沿用脚本位置和事件名，改用公共中文四态按钮。
                let action = match name.as_str() {
                    "confirm button" => Some(0x5398),
                    "cancel button" => Some(0x5399),
                    _ => None,
                };
                if let Some(string_id) = action {
                    layout::numbered_button(scene, assets, font, &c.name, string_id, c.position, 12)?;
                    continue;
                }
                let value = match name.as_str() {
                    "money text" => Some(rules.cost),
                    "guild level text" => Some(rules.guild_level),
                    _ => None,
                };
                let text = if let Some(v) = value {
                    let style = c.text_style().context("power label")?;
                    Some(
                        assets
                            .strings
                            .getStr(style.string_id)?
                            .replace("%d", &v.to_string()),
                    )
                } else {
                    None
                };
                // 两份本地 Popup02 的 98..103 均为 1×1 透明帧。保留 UI 声明的
                // 单选区域，用 19156/19157 对应的本地势力名显示选项及当前选择。
                if name == "power radio"
                    && let Parameters::RadioButton { path, options, .. } = c.parameters()?
                {
                    for (i, option) in options.iter().enumerate() {
                        let sprite = assets.sprite(&path, option.frames[0])?;
                        if sprite.width != 1 || sprite.height != 1 {
                            continue;
                        }
                        let mut style = caption.clone();
                        style.width = sprite.canvas[0].try_into()?;
                        let selected = w.selection == i as i32;
                        style.bold = selected;
                        style.outline = selected;
                        let label = assets.strings.getStr(21601 + i as i32)?.to_owned();
                        let text_height = font.height;
                        layout::styled_text(
                            scene,
                            assets,
                            font,
                            &format!("service:side:{i}"),
                            &label,
                            [
                                c.position[0] + option.position[0],
                                c.position[1]
                                    + option.position[1]
                                    + (sprite.canvas[1] - text_height) / 2,
                            ],
                            style,
                        )?;
                    }
                }
                let id = scene.add_control(c, assets)?;
                if let Some(s) = text {
                    scene.set_text(id, &s, font)?;
                }
                if name == "power radio" {
                    scene.set_selection(id, w.selection)?;
                }
            }
            return frame.finish(scene, win.handle.generation, true);
        }
        let s = |id| -> Result<String> { Ok(assets.strings.getStr(id)?.to_owned()) };
        let (text, word) = match w.kind {
            150 => (
                [s(19044)?, s(19045)?, s(19046)?].join("\n\n"),
                Some(s(19047)?),
            ),
            165 => {
                let rules = GuildRules::load(&assets.pvf)?;
                let [_, gold, points, tickets] =
                    *rules.agit.first().context("missing agit price")?;
                let mut text = s(21498)?;
                text.push('\n');
                for (key, value) in [
                    (21499, rules.agit_level),
                    (21480, points),
                    (21481, tickets),
                    (21482, gold),
                ] {
                    text.push('\n');
                    text.push_str(&s(key)?.replace("%d", &value.to_string()));
                }
                (text, None)
            }
            166 => (s(21497)?, None),
            167 => ([s(21500)?, s(7620)?].join("\n\n"), Some(s(7621)?)),
            _ => anyhow::bail!("invalid service popup"),
        };
        let cols = if word.is_some() { 18 } else { 14 };
        let width = cols * 12;
        let lines = layout::lines(font, &text, width - 24)?;
        let rows = i32::try_from(lines.len())? + if word.is_some() { 6 } else { 4 };
        let position = [
            (px - 55).clamp(0, 640 - width),
            (py + 15 - rows * 13).clamp(0, (480 - rows * 13).max(0)),
        ];
        let title = s(21080)?;
        let [x, y, _, height] = dialog::frame_at(
            scene,
            assets,
            font,
            &title,
            [cols, rows],
            position,
            "service:close",
        )?;
        for (i, line) in lines.iter().enumerate() {
            layout::text(
                scene,
                assets,
                font,
                &format!("service:line:{i}"),
                line,
                [x + 10, y + 18 + 13 * i as i32, width - 20, 13],
                [255; 4],
            )?;
        }
        if let Some(value) = &word {
            editor(
                scene,
                assets,
                font,
                "service:input",
                &w.input,
                [x + 11, y + height - 49, width - 22],
                value.encode_utf16().count().try_into()?,
            )?;
        }
        for (key, id, dx) in [("accept", 0x5398, -59), ("cancel", 0x5399, 2)] {
            let button = layout::numbered_button(
                scene,
                assets,
                font,
                &format!("service:{key}"),
                id,
                [x + width / 2 + dx, y + height - 23],
                12,
            )?;
            if key == "accept" && word.as_ref().is_some_and(|value| &w.input != value) {
                SetEnableControl(scene, button, false)?;
            }
        }
        scene.register_window(
            scene.id(scene.modal_start)?,
            win.handle.generation,
            [x, y, width, height],
            [0; 4],
            true,
        )
    }
}
