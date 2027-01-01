//! CNRDChatting 的发言编辑框和频道选择。草稿由公共 CNEdit 编辑，通知统一由频道回传。
use crate::global::window::SetEnableControl;
use super::{CNRDChatting, IMAGE};
use crate::game_ui::PlayerCommand;
use crate::{
    assets::Assets,
    font::Font,
    input::contains,
    layout,
    scene::{EventKind, Scene, UiEvent},
    strings::CStringManager,
};
use anyhow::Result;
use dnf_protocol::{
    Character, Frame,
    chat::{Channel, Chat, ChatRate, SOCIAL_CHAT, Whisper},
};
use dnf_pvf::ui::{Control, Parameters, parameters::EditBox};
use std::collections::BTreeMap;
use std::time::Instant;

const FIELD: &str = "chat:input:edit";
// A5A821 设置编辑框宽度上限。A5A91B 扣除收件人称呼，正文和称呼共用同一行。
const FIELD_WIDTH: i32 = 475;

#[derive(Clone, Debug, Default)]
pub(super) struct ChatInput {
    pub open: bool,
    channel: Option<Channel>,
    menu: bool,
    hover: Option<i32>,
    draft: String,
    // A5A6B0 的编辑目标和 A5BB92 的上次来信人分别属于 +1DC、+970。
    recipient: Option<String>,
    pub(super) last_sender: Option<String>,
    megaphone: Option<dnf_protocol::chat::Megaphone>,
    rate: ChatRate,
    player_command: Option<PlayerCommand>,
    #[cfg(all(debug_assertions, not(feature = "packaged")))]
    rescue_items: Option<bool>,
}

impl ChatInput {
    /// A5AE70..A5B484、EBC034..EBC090。缺少参数或多写名字时保留草稿，不把指令发给普通频道。
    fn player_command(&mut self, text: &str, strings: &CStringManager) -> bool {
        let mut fields = text.split_whitespace();
        let Some(verb) = fields.next().filter(|s| s.starts_with('/')) else {
            return false;
        };
        let alias = |id| strings.get(&id).is_some_and(|s| s == verb);
        let name = fields.next();
        // 40E870 → C5BBED 逐字比较。只有分别登记过大小写的写法才能执行操作。
        let action = if matches!(verb, "/out" | "/OUT") || alias(289) {
            name.is_none().then_some(PlayerCommand::Leave)
        } else {
            let make = if matches!(verb, "/j" | "/J") || (286..=288).any(alias) {
                PlayerCommand::Invite
            } else if matches!(verb, "/tr" | "/TR") || alias(291) {
                PlayerCommand::Trade
            } else if verb == "/target" || alias(293) {
                PlayerCommand::Target
            } else if verb == "/info" || alias(4710) {
                PlayerCommand::Info
            } else if verb == "/ignore" || alias(4764) {
                PlayerCommand::Ignore
            } else {
                // 明显是操作指令的草稿，不可自动改投上一次使用的私聊或公共频道。
                return ["/out", "/tr", "/target", "/info", "/ignore"]
                    .iter()
                    .any(|cmd| verb.eq_ignore_ascii_case(cmd));
            };
            name.filter(|_| fields.next().is_none()).map(|s| make(s.to_owned()))
        };
        if let Some(action) = action && self.megaphone.is_none() {
            self.player_command = Some(action);
            self.close();
        }
        true
    }

    /// A5D170、401AD0、A5C130 按空格分词并完整匹配首词。ping 是项目的本机调试命令。
    #[cfg(all(debug_assertions, not(feature = "packaged")))]
    fn run_command(&mut self, text: &str) -> bool {
        let mut words = text.split(' ').filter(|word| !word.is_empty());
        match (words.next(), words.next(), words.next()) {
            (Some("//ping"), Some(ms), None) => crate::characters::pvp_delay::set_from_text(ms),
            (Some("//itemeffecttest"), None, None) => {
                dnf_game::character::equipment_effects::toggle_item_effect_test();
                true
            }
            (Some(name @ ("//角色卡住" | "//装备卡住")), None, None) => {
                self.rescue_items = Some(name == "//装备卡住");
                true
            }
            _ => false,
        }
    }

    /// A5CB0F..A5D034 的六组频道前缀。未处理的指令不能随普通正文发到当前频道。
    fn has_channel_prefix(text: &str) -> bool {
        text.trim_start_matches('\u{feff}')
            .split_whitespace()
            .next()
            .is_some_and(|word| {
                ["/w", "/r", "/p", "/g", "/m", "/a"]
                    .iter()
                    .any(|prefix| word.eq_ignore_ascii_case(prefix))
            })
    }

    /// A5A8E0..A5A919。切换、粘贴与界面重绘共用词条及度量，避免换成更长的收件人时丢失正文。
    fn recipient_label(name: &str, strings: &CStringManager, font: &mut Font) -> Result<(String, i32)> {
        let label = strings.getStr(0x114)?.replacen("%s", name, 1);
        let width = font.width(&label)?;
        Ok((label, width))
    }

    /// 退队时取消队内草稿，防止下一次确认意外改发附近。
    pub(super) fn leave_party(&mut self) {
        if self.channel == Some(Channel::Party) {
            if self.recipient.is_none() {
                self.close();
            }
            self.channel = None;
        }
    }

    /// A58DD0、A64416 关闭时释放临时正文，保留频道和收件人。只有显式切换才改变投递范围。
    fn close(&mut self) {
        self.open = false;
        self.draft.clear();
        self.megaphone = None;
        self.hover = None;
        self.menu = false;
    }

    /// A66E00 的四行命中间隔为 17，最下两行对应队伍和附近。
    fn row(index: i32, [left, top]: [i32; 2]) -> [i32; 4] {
        [left + 2, top + 17 * index, 33, 16]
    }

    /// A671A0、A681BA 切换菜单和已接入的发言范围。
    pub(super) fn event(&mut self, event: &UiEvent, in_party: bool, in_guild: bool) -> bool {
        if !self.open || self.megaphone.is_some() || !matches!(event.kind, EventKind::Clicked) {
            return false;
        }
        match event.name.as_str() {
            "chat:input:channel" => {
                self.menu = !self.menu;
                return true;
            }
            "chat:input:mentor" => self.channel = Some(Channel::Mentor),
            "chat:input:guild" if in_guild => self.channel = Some(Channel::Guild),
            "chat:input:party" if in_party => self.channel = Some(Channel::Party),
            "chat:input:nearby" => self.channel = None,
            _ => return false,
        }
        self.recipient = None;
        self.menu = false;
        true
    }

    /// A5AAAC、A5A80F 建立编辑区，A67A46 按输入频道和悬停状态选取原图帧。
    pub(super) fn build(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        in_party: bool,
        in_guild: bool,
    ) -> Result<()> {
        if !self.open {
            return Ok(());
        }
        // 发言栏在底栏上方居中。决斗场右侧已有面板时，仅用余下的画幅居中。
        let view = scene.screen_view();
        let (mut left, mut top) = (59, 396);
        if view.width > crate::town::VIEW_WIDTH {
            let [w, h] = assets.sprite(IMAGE, 54)?.canvas;
            if scene.hud_right_reserve > 0 {
                left = view.left + (view.width - scene.hud_right_reserve - w).max(0) / 2;
            }
            let hud_top = crate::game_ui::CNRDBaseInterface::BACKGROUND_TOP;
            let y = scene.hud_layout.rect([0, hud_top, 0, 0])[1];
            top = top.min(y - h);
        }
        CNRDChatting::button(scene, assets, "input:bar", [left, top], [54; 4])?;
        // A67AAA..A67AC8 喇叭输入模式 4 和 5 分别选取 87 和 89。
        let first = match self.megaphone {
            Some(m) if m.kind == 13 => 87,
            Some(_) => 89,
            None if self.channel == Some(Channel::Party) => 57,
            None if self.channel == Some(Channel::Guild) => 59,
            None if self.channel == Some(Channel::Mentor) => 61,
            None => 55,
        };
        let button = CNRDChatting::button(
            scene,
            assets,
            "input:channel",
            [left + 3, top + 3],
            [first, first + 1, first + 1, first],
        )?;
        scene.set_size(button, [28, 16])?;
        // A5A8E0..A5A952、A67C2D。收件人独立绘制，CNEdit 的像素限制扣除实际前缀宽度。
        let prefix = if let Some(name) = &self.recipient {
            let (label, w) = Self::recipient_label(name, &assets.strings, font)?;
            layout::text(
                scene, assets, font, "chat:input:recipient", &label,
                [left + 42, top + 6, w, 14], 0xff9bc8e6_u32.to_le_bytes(),
            )?;
            w
        } else {
            0
        };
        let width = FIELD_WIDTH - prefix;
        let id = scene.add_control(
            Control::new(
                FIELD,
                [left + 42 + prefix, top + 6],
                Parameters::EditBox(EditBox {
                    background: None,
                    size: [width, 14],
                    max_units: 95,
                    text_width_limit: width.try_into()?,
                    string_id: 0,
                }),
            )?,
            assets,
        )?;
        if self.recipient.is_some() {
            scene.set_edit_color(id, 0xff9bc8e6_u32.to_le_bytes())?;
        }
        scene.set_text(id, &self.draft, font)?;
        scene.focus(Some(id))?;
        if self.menu {
            let menu = [left, top - (396 - 322)];
            CNRDChatting::button(scene, assets, "input:menu", menu, [16; 4])?;
            for (index, name) in [(0, "input:mentor"), (1, "input:guild"), (2, "input:party"), (3, "input:nearby")] {
                let [x, y, w, h] = Self::row(index, menu);
                let hit = CNRDChatting::button(scene, assets, name, [x, y], [-1; 4])?;
                scene.set_size(hit, [w, h])?;
                SetEnableControl(scene, hit, (index != 2 || in_party) && (index != 1 || in_guild))?;
                if self.hover == Some(index) {
                    let mark = layout::image(
                        scene,
                        assets,
                        "chat:input:highlight",
                        IMAGE,
                        17,
                        [x, y + 2],
                    )?;
                    scene.set_alpha(mark, 0x80)?;
                }
            }
        }
        Ok(())
    }
}

impl CNRDChatting {
    /// A6DE62、A6F398 先复位输入频道，再通过 A5A6B0 设定独立于正文的收件人。
    pub(crate) fn start_whisper(&mut self, name: &str) {
        self.input.close();
        self.input.open = true;
        self.input.channel = None;
        self.input.recipient = Some(name.to_owned());
    }

    /// A68221..A68250 仅在编辑区已空、输入法没有预编辑时允许删除收件人。
    pub(crate) fn clear_whisper_on_backspace(&self, scene: &Scene) -> bool {
        self.input.recipient.is_some()
            && !scene.is_composing()
            && scene.focus.is_some_and(|id| {
                scene.document().controls[id.index()].name == FIELD
                    && scene.states[id.index()].editor.as_ref().is_some_and(|e| e.text.is_empty())
            })
    }

    /// 427656..4276C8 将所有非零错误交给类别 27，只有 90 单独使用 GM 词条。
    pub(crate) fn receive_whisper(
        &mut self,
        frame: &Frame,
        assets: &Assets,
        audio: &mut crate::audio::SceneAudio,
    ) -> Result<bool> {
        if frame.kind != 0 || frame.opcode != SOCIAL_CHAT || !matches!(frame.body.first(), Some(1 | 7)) {
            return Ok(false);
        }
        let Ok((error, name, chat)) = Chat::whisper(&frame.body) else {
            return Ok(false);
        };
        if error == 0 {
            self.receive_player(chat, Some(name), audio);
        } else {
            let id = if error == 90 { 0x1918 } else { 0x148 };
            self.system_notice(0x1b, assets.strings.getStr(id)?.replacen("%s", &name, 1));
        }
        Ok(true)
    }

    /// A59446 检查公会身份。离会时清空仅限公会的草稿，防止误发给附近玩家。
    pub(crate) fn set_guild(&mut self, enabled: bool) -> bool {
        if self.guild_enabled == enabled {
            return false;
        }
        self.guild_enabled = enabled;
        if !enabled && self.input.channel == Some(Channel::Guild) {
            if self.input.recipient.is_none() {
                self.input.close();
            }
            self.input.channel = None;
        }
        true
    }

    /// 58BA76、58BAAA 先进入编辑态。A594AC 只改 +1D8，不清 +1DC 的悄悄话对象。
    pub(crate) fn start_megaphone(&mut self, command: dnf_protocol::chat::Megaphone) {
        self.input.close();
        self.input.channel = None;
        self.input.open = true;
        self.input.megaphone = Some(command);
    }

    /// 已识别的角色命令交回场景处理，不能当作附近发言广播。
    pub(crate) fn take_player_command(&mut self) -> Option<PlayerCommand> {
        self.input.player_command.take()
    }

    /// 交回当前角色所在场景立即执行，不能把脱困请求带入下一张地图。
    #[cfg(all(debug_assertions, not(feature = "packaged")))]
    pub(crate) fn take_rescue(&mut self) -> Option<bool> {
        self.input.rescue_items.take()
    }

    /// 让场景按键分派在收到按下时就能屏蔽移动、攻击和窗口快捷键。
    pub(crate) fn editing(&self) -> bool {
        self.input.open
    }

    /// A5CAE0 在输入法提交后切换频道。未完成的 /w 与找不到来信人的 /r 始终保留收件范围。
    pub(crate) fn sync_input(
        &mut self,
        scene: &mut Scene,
        font: &mut Font,
        enabled: bool,
        strings: &CStringManager,
    ) -> Result<bool> {
        let input = &mut self.input;
        if !input.open {
            return Ok(false);
        }
        if !enabled {
            input.close();
            return Ok(true);
        }
        let Ok(id) = scene.find(FIELD) else {
            return Ok(false);
        };
        if !scene.focus.is_some_and(|focus| {
            scene.document().controls[focus.index()]
                .name
                .starts_with("chat:input:")
        }) {
            input.close();
            return Ok(true);
        }
        let next = scene.pointer.filter(|_| input.menu).and_then(|point| {
            let menu = scene.state(scene.find("chat:input:menu").ok()?).ok()?.position;
            (0..=3).find(|&i| (i == 0 || i == 3 || i == 2 && self.party_enabled || i == 1 && self.guild_enabled) && contains(ChatInput::row(i, menu), point))
        });
        let mut changed = input.hover != next;
        input.hover = next;
        if let Some(editor) = &scene.state(id)?.editor {
            input.draft.clone_from(&editor.text);
        }
        if !scene.is_composing()
            && let Some((command, text)) = input.draft.split_once(' ')
            // 粘贴多重前缀时保留原草稿，避免在后续刷新或提交时再次改换收件范围。
            && !ChatInput::has_channel_prefix(text)
        {
            let party = command.eq_ignore_ascii_case("/p");
            let guild = command.eq_ignore_ascii_case("/g");
            let mentor = command.eq_ignore_ascii_case("/m") || command == strings.getStr(1521)?.trim_end();
            let whisper = if command.eq_ignore_ascii_case("/w") || command == strings.getStr(0x141)?.trim_end() {
                text.split_once(' ').filter(|(name, message)| {
                    !name.chars().any(char::is_whitespace)
                        && dnf_protocol::name_bytes(name).is_ok()
                        && !ChatInput::has_channel_prefix(message)
                })
            } else if command.eq_ignore_ascii_case("/r") || command == strings.getStr(0x142)?.trim_end() {
                input.last_sender.as_deref().map(|name| (name, text))
            } else {
                None
            };
            if let Some((name, message)) = whisper {
                let (_, width) = ChatInput::recipient_label(name, strings, font)?;
                if font.width(message)? + width > FIELD_WIDTH {
                    return Ok(changed);
                }
                input.recipient = Some(name.to_owned());
                input.menu = false;
                scene.set_text(id, message, font)?;
                input.draft = message.to_owned();
                changed = true;
            } else if input.megaphone.is_none()
                && ((party && self.party_enabled) || (guild && self.guild_enabled) || mentor || command.eq_ignore_ascii_case("/a"))
            {
                input.recipient = None;
                input.channel = if mentor {
                    Some(Channel::Mentor)
                } else if guild {
                    Some(Channel::Guild)
                } else {
                    party.then_some(Channel::Party)
                };
                input.menu = false;
                scene.set_text(id, text, font)?;
                input.draft = text.to_owned();
                changed = true;
            }
        }
        Ok(changed)
    }

    /// A6A1C0 打开输入，A63830 提交。公开发言等通知回显，悄悄话按 A634CA 在本地回显。
    pub(crate) fn input_key(
        &mut self,
        key: &str,
        scene: &mut Scene,
        font: &mut Font,
        actor: u16,
        in_pvp: bool,
        pet: Option<(&mut crate::creature::Pet, u8)>,
        strings: &CStringManager,
        actors: &BTreeMap<u16, Character>,
    ) -> Result<Option<Vec<u8>>> {
        if !self.input.open {
            self.input.open = true;
            return Ok(None);
        }
        self.sync_input(scene, font, true, strings)?;
        let input = &mut self.input;
        match key {
            "Backspace" if input.draft.is_empty() => input.recipient = None,
            // A680E9 取消悄悄话后保留正文，下一次 Tab 才轮换公开频道。
            "Tab" if input.recipient.is_some() => input.recipient = None,
            "Tab" if input.megaphone.is_none() => {
                input.channel = match input.channel {
                    None if self.party_enabled => Some(Channel::Party),
                    None | Some(Channel::Party) if self.guild_enabled => Some(Channel::Guild),
                    // A68186、A681AC、A681B0。公会后的师徒频道不要求本地已经收齐名单。
                    None | Some(Channel::Party | Channel::Guild) => Some(Channel::Mentor),
                    _ => None,
                };
                input.menu = false;
            }
            "Escape" => input.close(),
            "Enter" => {
                let text = input.draft.replace('%', " ");
                if text.trim().is_empty() {
                    input.close();
                    return Ok(None);
                }
                // A63B6C、A63D1E 在发言和计时前分派。缺少目标时不把指令作为正文发送。
                if input.player_command(&text, strings) {
                    return Ok(None);
                }
                // A5CCF5。到回车时才清掉无法投递的指令，避免分次输入时将后续文字当作公开发言。
                if input.last_sender.is_none()
                    && let Some((verb, _)) = text.split_once(' ')
                    && (verb.eq_ignore_ascii_case("/r") || verb == strings.getStr(0x142)?.trim_end())
                {
                    input.close();
                    self.system_notice(0x1b, strings.getStr(0x143)?.to_owned());
                    return Ok(None);
                }
                if ChatInput::has_channel_prefix(&text) || text.starts_with(strings.getStr(0x141)?) {
                    return Ok(None);
                }
                // A63990..A63A04 先处理收件人。未明确取消时，喇叭模式也不能广播私聊。
                if input.recipient.is_none() && let Some(command) = input.megaphone {
                    if let Ok(body) = command.command(&text) && input.rate.permit(&text, Instant::now()) {
                        input.close();
                        return Ok(Some(body));
                    }
                    return Ok(None);
                }
                if dnf_protocol::chat::is_command(&text) {
                    #[cfg(all(debug_assertions, not(feature = "packaged")))]
                    {
                        if input.run_command(&text) {
                            input.close();
                        } else if dnf_protocol::chat::gm::parse(&text).is_some()
                            && let Ok(body) = Channel::Nearby.command(actor, &text)
                        {
                            input.close();
                            return Ok(Some(body));
                        }
                    }
                    return Ok(None);
                }
                if let Some(name) = &input.recipient {
                    let uid = actors.iter().find_map(|(&id, c)| (c.name == *name).then_some(id))
                        .unwrap_or(u16::MAX);
                    let Ok(body) = Whisper::command(uid, name, &text) else {
                        return Ok(None);
                    };
                    let line = strings.getStr(0x11c)?.replacen("%s", name, 1).replacen("%s", &text, 1);
                    input.close();
                    if input.rate.permit(&text, Instant::now()) {
                        self.system_notice(1, line);
                        return Ok(Some(body));
                    }
                    return Ok(None);
                }
                if (input.channel == Some(Channel::Party) && !self.party_enabled)
                    || (input.channel == Some(Channel::Guild) && !self.guild_enabled)
                {
                    return Ok(None);
                }
                // A63A84…A63AF2 场景 4 的战斗与待机共用房间页，不强制转成地下城队伍。
                let channel = match (in_pvp, input.channel) {
                    (_, Some(channel @ (Channel::Guild | Channel::Mentor))) => channel,
                    (true, Some(Channel::Party)) => Channel::PvpTeam,
                    (true, _) => Channel::PvpRoom,
                    (false, Some(Channel::Party)) => Channel::Party,
                    (false, _) if self.dungeon => Channel::Party,
                    _ => Channel::Nearby,
                };
                if !matches!(channel, Channel::Guild | Channel::Mentor) && let Some((pet, level)) = pet
                    && pet.submit_shout(channel, &text, level, self.now_ms)
                {
                    input.close();
                    return Ok(None);
                }
                if let Ok(body) = channel.command(actor, &text) {
                    input.close();
                    return Ok(input.rate.permit(&text, Instant::now()).then_some(body));
                }
            }
            _ => {}
        }
        Ok(None)
    }

    /// 回放使用和普通发送相同的单调时钟等待短间隔结束。
    pub(crate) fn input_ready(&self) -> bool {
        self.input.rate.ready(Instant::now())
    }

    /// 回放按最后一行实际正文等待回显，不依赖历史行数与网络轮询时刻。
    pub(crate) fn last_line(&self) -> Option<&str> {
        self.lines.back().map(|line| line.text.as_str())
    }
}
