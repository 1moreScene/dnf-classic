//! CNRDChatting 的发言编辑框和频道选择。草稿由公共 CNEdit 编辑，通知统一由频道回传。
use crate::global::window::SetEnableControl;
use super::{CNRDChatting, IMAGE};
use crate::{
    assets::Assets,
    font::Font,
    input::contains,
    layout,
    scene::{EventKind, Scene, UiEvent},
};
use anyhow::Result;
use dnf_protocol::chat::{Channel, ChatRate};
use dnf_pvf::ui::{Control, Parameters, parameters::EditBox};
use std::time::Instant;

const FIELD: &str = "chat:input:edit";

#[derive(Clone, Debug, Default)]
pub(super) struct ChatInput {
    pub open: bool,
    party: bool,
    menu: bool,
    hover: Option<i32>,
    draft: String,
    megaphone: Option<dnf_protocol::chat::Megaphone>,
    rate: ChatRate,
    #[cfg(all(debug_assertions, not(feature = "packaged")))]
    rescue_items: Option<bool>,
}

impl ChatInput {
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

    /// 退队时取消队内草稿，防止下一次确认意外改发附近。
    pub(super) fn leave_party(&mut self) {
        if self.party {
            self.close();
            self.party = false;
        }
    }

    /// 关闭时释放临时编辑内容，保留下次打开的频道。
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
    pub(super) fn event(&mut self, event: &UiEvent, in_party: bool) -> bool {
        if !self.open || self.megaphone.is_some() || !matches!(event.kind, EventKind::Clicked) {
            return false;
        }
        match event.name.as_str() {
            "chat:input:channel" => {
                self.menu = !self.menu;
                return true;
            }
            "chat:input:party" if in_party => self.party = true,
            "chat:input:nearby" => self.party = false,
            _ => return false,
        }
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
            None if self.party => 57,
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
        let id = scene.add_control(
            Control::new(
                FIELD,
                [left + 42, top + 6],
                Parameters::EditBox(EditBox {
                    background: None,
                    size: [475, 14],
                    max_units: 95,
                    text_width_limit: 475,
                    string_id: 0,
                }),
            )?,
            assets,
        )?;
        scene.set_text(id, &self.draft, font)?;
        scene.focus(Some(id))?;
        if self.menu {
            let menu = [left, top - (396 - 322)];
            CNRDChatting::button(scene, assets, "input:menu", menu, [16; 4])?;
            for (index, name) in [(2, "input:party"), (3, "input:nearby")] {
                let [x, y, w, h] = Self::row(index, menu);
                let hit = CNRDChatting::button(scene, assets, name, [x, y], [-1; 4])?;
                scene.set_size(hit, [w, h])?;
                SetEnableControl(scene, hit, !(index == 2 && !in_party))?;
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
    /// 58BA76、58BAAA 先进入编辑态，再切换发言类型。提交前不扣减库存。
    pub(crate) fn start_megaphone(&mut self, command: dnf_protocol::chat::Megaphone) {
        self.input.close();
        self.input.open = true;
        self.input.megaphone = Some(command);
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

    /// A5CAE0 处理 /p 和 /a 的大小写形式。无队伍时保留原输入，不能把队内正文误发到附近。
    pub(crate) fn sync_input(
        &mut self,
        scene: &mut Scene,
        font: &mut Font,
        enabled: bool,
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
            (2..=3).find(|&i| (i == 3 || self.party_enabled) && contains(ChatInput::row(i, menu), point))
        });
        let mut changed = input.hover != next;
        input.hover = next;
        if let Some(editor) = &scene.state(id)?.editor {
            input.draft.clone_from(&editor.text);
        }
        if input.megaphone.is_none() && !scene.is_composing()
            && let Some((command, text)) = input.draft.split_once(' ')
            // 粘贴多重前缀时保留原草稿，避免在后续刷新或提交时再次改换收件范围。
            && !ChatInput::has_channel_prefix(text)
        {
            let party = command.eq_ignore_ascii_case("/p");
            if (party && self.party_enabled) || command.eq_ignore_ascii_case("/a") {
                input.party = party;
                input.menu = false;
                scene.set_text(id, text, font)?;
                input.draft = text.to_owned();
                changed = true;
            }
        }
        Ok(changed)
    }

    /// A6A1C0 打开输入，A63830 取提交正文，A64416 关闭。未收到服务端回显不写历史。
    pub(crate) fn input_key(
        &mut self,
        key: &str,
        scene: &mut Scene,
        font: &mut Font,
        actor: u16,
        in_pvp: bool,
    ) -> Result<Option<Vec<u8>>> {
        if !self.input.open {
            self.input.open = true;
            return Ok(None);
        }
        self.sync_input(scene, font, true)?;
        let input = &mut self.input;
        match key {
            "Tab" if input.megaphone.is_none() => {
                if self.party_enabled {
                    input.party = !input.party;
                }
                input.menu = false;
            }
            "Escape" => input.close(),
            "Enter" => {
                let text = input.draft.replace('%', " ");
                if text.trim().is_empty() {
                    input.close();
                    return Ok(None);
                }
                if let Some(command) = input.megaphone {
                    if let Ok(body) = command.command(&text) && input.rate.permit(&text, Instant::now()) {
                        input.close();
                        return Ok(Some(body));
                    }
                    return Ok(None);
                }
                // A63B6C 在发言和计时前分派。未支持或输入错误的命令留在编辑框，不能广播。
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
                if (input.party && !self.party_enabled) || ChatInput::has_channel_prefix(&text) {
                    return Ok(None);
                }
                // A63A84…A63AF2 场景 4 的战斗与待机共用房间页，不强制转成地下城队伍。
                let channel = match (in_pvp, input.party) {
                    (true, true) => Channel::PvpTeam,
                    (true, false) => Channel::PvpRoom,
                    (false, true) => Channel::Party,
                    (false, false) if self.dungeon => Channel::Party,
                    _ => Channel::Nearby,
                };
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
