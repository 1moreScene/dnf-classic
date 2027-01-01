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
    stage: u8,
    donation: Option<(u32, u32)>,
}

/// 9A4262、9A46D1 依次校验战点、可扣的势力战券及金币。频道仍按提交时的余额结算。
fn funds(data: &dnf_protocol::player::PlayerData, gold: u32, points: u32, tickets: u32) -> Option<i32> {
    let available = data.inventory.spaces.get(&0).into_iter().flat_map(|bag| bag.values())
        .filter(|item| item.id == GuildRules::POWER_TICKET && data.item_lock(0, item.slot).is_none())
        .map(|item| u64::from(item.additional))
        .sum::<u64>();
    if data.guild.as_ref()?.points < points {
        Some(21493)
    } else if available < u64::from(tickets) {
        Some(21494)
    } else if data.inventory.currency(0).unwrap_or_default() < gold {
        Some(21495)
    } else {
        None
    }
}

/// A703A4、A703D8 由两个 CBT 按势力归属或个人参战状态选择进入和退出。
pub(super) fn menu_button(assets: &Assets, war: bool, power: u8) -> Result<Button> {
    let path = if war {
        "ui/powerwar/joinorsecedepowerwar.cbt"
    } else {
        "ui/powerwar/joinorsecedepower.cbt"
    };
    let row = ChangeableButton::select(
        &assets.pvf.read(path)?,
        if power == 0 { 1 } else { 2 },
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
    /// 5809A0、580A40、57FD60..5805BB 通过 A5BD20 投递势力战消息，使用原词条及分类 31。
    pub(crate) fn power_war_notice(
        &mut self, assets: &Assets, notice: dnf_protocol::guild::power::Notice,
    ) -> Result<()> {
        use dnf_protocol::guild::power::Notice;
        let text = |n| assets.strings.getStr(n);
        let mut lines = Vec::new();
        match &notice {
            Notice::Events(buff) => {
                // 444F5D、444FA6 比较新旧活动，4349D0 取 21625 + 类型，再格式化实际等级。
                let color = Some(0xff3232ffu32.to_le_bytes());
                if self.data.power_war.random_buff.is_some() != buff.is_some() {
                    let id = if buff.is_some() { 21620 } else { 21621 };
                    self.chatting.system_notice_color(31, text(id)?.to_owned(), color);
                }
                if let Some(buff) = buff {
                    let line = text(21633)?.replacen("%s", text(21625 + i32::from(buff.kind))?, 1)
                        .replacen("%d", &buff.grade.to_string(), 1);
                    self.chatting.system_notice_color(31, line, color);
                }
            }
            // 60216 是原行动限制词条，判罚映射由本项目指定。
            Notice::Banned => lines.push(text(60216)?.to_owned()),
            Notice::Start => lines.push(text(19150)?.to_owned()),
            Notice::End { side, .. } => {
                lines.push(text(19151)?.to_owned());
                if let Some(id) = match side {
                    1 => Some(19153), 2 => Some(19154), 0 => Some(19155), _ => None,
                } {
                    lines.push(text(id)?.to_owned());
                }
            }
            Notice::StartTime(parts) if *parts != [0;4] => {
                let mut line = text(19102)?.to_owned();
                for part in parts { line = line.replacen("%d", &part.to_string(), 1); }
                lines.push(line);
            }
            Notice::EndTime { minutes, .. } => lines.push(format!("{minutes}{}", text(19083)?)),
            Notice::AssaultPoints(points) => lines.push(format!("{points}{}", text(19178)?)),
            Notice::PowerUpTime(seconds) if *seconds >= 60 =>
                lines.push(format!("{}{}", seconds / 60, text(19184)?)),
            Notice::PowerUpTime(seconds) => lines.push(format!("{seconds}{}", text(19185)?)),
            Notice::PowerUp(counts) => {
                for (id, n) in [19181, 19182].into_iter().zip(counts) {
                    lines.push(format!("{}{n}{}", text(id)?, text(19183)?));
                }
            }
            Notice::Participants([a, b]) => {
                lines.push(format!("{}{}{}", text(19196)?, a.wrapping_add(*b), text(19197)?));
            }
            Notice::Victories { names, count, side } if !names.is_empty() => {
                // 58046B..5805BB 用两方各自颜色，D34B94 分隔姓名，D180D0 分隔连胜次数。
                let color = if *side == 1 { 0xff7878fau32 } else { 0xffedd568 };
                let line = format!("{}{} {count}{}", names.join(", "), text(19186)?, text(19187)?);
                self.chatting.system_notice_color(31, line, Some(color.to_le_bytes()));
            }
            _ => {}
        }
        self.data.power_war.apply(notice);
        for line in lines { self.chatting.system_notice(31, line); }
        Ok(())
    }

    /// 弹窗独立持有输入状态，禁止下层快捷键触发背包操作。
    pub(crate) fn service_open(&self) -> bool {
        self.npc.service.is_some()
    }

    /// 通知与确认可能交错。基地阶段、仓库扩容行或会长身份变化时不能把旧报价留在窗口上。
    pub(super) fn refresh_facility_service(&mut self) -> Result<bool> {
        let Some(w) = &self.npc.service else { return Ok(false) };
        if w.kind == 164 {
            let valid = self.data.guild.as_ref().is_some_and(|g|
                g.master && w.donation == Some((self.data.guild_id, g.points)));
            if !valid { self.close_service()?; }
            return Ok(!valid);
        }
        if !matches!(w.kind, 165..=168 | 170) { return Ok(false); }
        let current = self.data.guild.as_ref().is_some_and(|g| g.master && g.agit == (w.kind != 165))
            && if w.kind == 170 {
                self.guild_storage_open() && self.data.guild_storage.as_ref().is_some_and(|s| s.stage == w.stage)
            } else {
                self.data.guild_agit_stage.unwrap_or_default() == w.stage
            };
        if !current {
            self.close_service()?;
        }
        Ok(!current)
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
                let war = &self.data.power_war;
                let minimum = assets.power_rules()?.level;
                let reason = if g.power == 0 {
                    Some(19099)
                } else if !war.active {
                    Some(19098)
                } else if !war.joined && self.data.current.as_ref().is_some_and(|c|
                    u16::from(c.level) < minimum) {
                    Some(19194)
                } else { None };
                if let Some(id) = reason {
                    *modal = Some(Modal::Notice { message: assets.strings.getStr(id)?.to_owned() });
                    return Ok(());
                }
                142
            }
            "npc:power" if g.master || self.data.guild_grade == Some(2) => {
                if g.power == 0 {
                    148
                } else {
                    150
                }
            }
            "npc:donate-power" if g.master => {
                if assets.guild_rules()?.donation_experience(g.level, g.experience, g.points).is_none() {
                    let id = if g.points == 0 { 21476 } else { 44013 };
                    *modal = Some(Modal::Notice { message: assets.strings.getStr(id)?.to_owned() });
                    return Ok(());
                }
                164
            }
            "npc:create-agit" if g.master && !g.agit => 165,
            "npc:delete-agit" if g.master && g.agit => 166,
            "npc:upgrade-agit" if g.master && g.agit => {
                let Some(current) = self.data.guild_agit_stage.filter(|&stage| stage > 0) else {
                    return Ok(());
                };
                if assets.guild_rules()?.agit_upgrade(current).is_none() {
                    *modal = Some(Modal::Notice { message: assets.strings.getStr(21507)?.to_owned() });
                    return Ok(());
                }
                168
            }
            "storage:upgrade" if g.master && g.agit && self.guild_storage_open() => {
                let Some(s) = &self.data.guild_storage else { return Ok(()) };
                if assets.guild_rules()?.storage_upgrade(s.stage).is_none() {
                    return Ok(());
                }
                170
            }
            _ => return Ok(()),
        };
        self.close_npc()?;
        self.start_service(kind, point)?;
        // 弹窗打开后战局可能已经结束，提交前必须复核最初选择。
        if kind == 142 && let Some(w) = &mut self.npc.service {
            w.selection = i32::from(!self.data.power_war.joined);
        }
        Ok(())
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
            donation: self.data.guild.as_ref().filter(|_| kind == 164).map(|g| (self.data.guild_id, g.points)),
            stage: if kind == 170 {
                self.data.guild_storage.as_ref().context("missing guild storage")?.stage
            } else {
                self.data.guild_agit_stage.unwrap_or_default()
            },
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
                        142 => {
                            let join = w.selection != 0;
                            let war = &self.data.power_war;
                            if !war.active || join == war.joined {
                                self.close_service()?;
                                return Ok(None);
                            }
                            Command::JoinPowerWar(join)
                        }
                        148 => Command::JoinPower(u8::try_from(w.selection + 1)?),
                        150 if w.input == assets.strings.getStr(19047)? => Command::SecedePower,
                        164 => {
                            // 9A5140 指向全额捐赠，不把确认时已经变化的新余额代入旧报价。
                            let Some(g) = self.data.guild.as_ref().filter(|g|
                                g.master && w.donation == Some((self.data.guild_id, g.points))) else {
                                self.close_service()?;
                                return Ok(None);
                            };
                            if assets.guild_rules()?.donation_experience(g.level, g.experience, g.points).is_none() {
                                self.close_service()?;
                                *modal = Some(Modal::Notice { message: assets.strings.getStr(44013)?.to_owned() });
                                return Ok(None);
                            }
                            Command::DonatePower(g.points)
                        }
                        165 | 168 => {
                            // 9A44F6 按当前阶段索引下一行。项目要求确认与频道都使用同一行。
                            let rules = assets.guild_rules()?;
                            let upgrade = w.kind == 168;
                            let Some(guild) = self.data.guild.as_ref().filter(|g|
                                g.master && g.agit == upgrade &&
                                self.data.guild_agit_stage.unwrap_or_default() == w.stage
                            ) else {
                                self.close_service()?;
                                return Ok(None);
                            };
                            let [target, gold, points, tickets] =
                                rules.agit_upgrade(w.stage).context("missing agit price")?;
                            let error = if u32::from(guild.level) < rules.agit_level {
                                Some(if upgrade { 21479 } else { 21491 })
                            } else {
                                funds(&self.data, gold, points, tickets)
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
                            if upgrade { Command::UpgradeAgit(target.try_into()?) } else { Command::CreateAgit }
                        }
                        166 => {
                            let point = self.manager.window(h)?.position;
                            self.close_service()?;
                            self.start_service(167, point)?;
                            return Ok(None);
                        }
                        167 if w.input == assets.strings.getStr(7621)? => Command::DeleteAgit,
                        170 => {
                            if !self.data.guild.as_ref().is_some_and(|g| g.master && g.agit)
                                || !self.data.guild_storage.as_ref().is_some_and(|s| s.stage == w.stage) {
                                self.close_service()?;
                                return Ok(None);
                            }
                            let [target, gold, points, tickets, _] = assets.guild_rules()?
                                .storage_upgrade(w.stage).context("missing storage price")?;
                            if funds(&self.data, gold, points, tickets).is_some() {
                                *modal = Some(Modal::Notice { message: assets.strings.getStr(21594)?.to_owned() });
                                return Ok(None);
                            }
                            Command::Storage(dnf_protocol::guild::storage::Action::Upgrade(target.try_into()?))
                        }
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
            Command::DonatePower(points) => match error {
                Some(183) => 21476,
                Some(36) => 25005,
                Some(_) => 44013,
                None => {
                    self.chatting.system_notice(31, assets.strings.getStr(21478)?.replace("%d", &points.to_string()));
                    return Ok(true);
                }
            },
            Command::UpgradeAgit(_) => match error {
                Some(36) => 25005,
                Some(100) => 19140,
                Some(178) => 21493,
                Some(180) => 21496,
                Some(184) => 21494,
                Some(185) => 1660,
                Some(186) => 21508,
                Some(_) => 44013,
                // 41FC55 成功直接返回，437A4B 的 205 独立更新阶段。
                None => return Ok(true),
            },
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
            Command::JoinPowerWar(join) => match error {
                Some(100) => 19140,
                Some(125) => 19148,
                Some(128) => 19149,
                Some(130) => 19179,
                Some(19) => 60216,
                Some(126) => 19193,
                Some(14) => 19194,
                Some(95) => 19195,
                Some(_) => 44013,
                None => {
                    self.data.power_war.joined = *join;
                    let id = if *join { 19158 } else { 19159 };
                    self.chatting.system_notice(31, assets.strings.getStr(id)?.to_owned());
                    return Ok(true);
                }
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
            let rules = assets.power_rules()?;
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
            142 => (s(if w.selection != 0 { 19171 } else { 19172 })?, None),
            164 => (s(21477)?.replace("%d", &w.donation.context("missing donation quote")?.1.to_string()), None),
            150 => (
                [s(19044)?, s(19045)?, s(19046)?].join("\n\n"),
                Some(s(19047)?),
            ),
            165 | 168 => {
                let rules = assets.guild_rules()?;
                let [target, gold, points, tickets] = rules.agit_upgrade(w.stage).context("missing agit price")?;
                let mut text = if w.kind == 168 {
                    [s(21502)?.replace("%d", &w.stage.to_string()),
                     s(21503)?.replace("%d", &target.to_string()), String::new(), s(21504)?].join("\n")
                } else {
                    [s(21498)?, String::new(), s(21499)?.replace("%d", &rules.agit_level.to_string())].join("\n")
                };
                for (key, value) in [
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
            170 => (super::guild_storage::quote(assets, w.stage)?, None),
            _ => anyhow::bail!("invalid service popup"),
        };
        let cols = if word.is_some() { 18 } else { 14 };
        let width = cols * 12;
        let lines = layout::lines(font, &text, width - 24)?;
        // 9A519E 对 164 的正文行数再加五行，宽度 14 列。
        let rows = i32::try_from(lines.len())? + if word.is_some() { 6 } else if w.kind == 164 { 5 } else { 4 };
        let position = [
            (px - 55).clamp(0, 640 - width),
            (py + 15 - rows * 13).clamp(0, (480 - rows * 13).max(0)),
        ];
        let title = s(if w.kind == 170 { 21591 } else { 21080 })?;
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

/// 原词条复用。处罚只清个人参战标记，不能把本场活动或主动退场的五分钟提示一起替换。
#[cfg(test)]
#[test]
fn power_penalty_notice() -> Result<()> {
    use dnf_protocol::guild::power::Notice;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    let mut ui = GameUi::default();
    ui.data.power_war.active = true;
    ui.data.power_war.joined = true;
    ui.power_war_notice(&assets, Notice::Banned)?;
    assert!(ui.data.power_war.active);
    assert!(!ui.data.power_war.joined);
    for (code, token) in [(19, 60216), (130, 19179)] {
        let mut modal = None;
        assert!(ui.service_result(&assets, &Command::JoinPowerWar(true), Some(code), &mut modal)?);
        let Some(Modal::Notice { message }) = modal else {
            anyhow::bail!("未显示入场限制");
        };
        assert_eq!(message, assets.strings.getStr(token)?);
    }
    Ok(())
}
