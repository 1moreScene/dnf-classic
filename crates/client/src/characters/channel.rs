//! CNEntranceChannel 共用的频道名、推荐等级、在线状态及连接选择。
use crate::global::window::SetEnableControl;
use super::*;
use dnf_protocol::channel::{ChannelInfo, Directory};
use dnf_pvf::{
    channel::{RECOMMEND, Script, resolve},
    ui::TextStyle,
};

const BASE: &str = "interface/newwindowui/channelbase.img";
const SLOT: &str = "interface/newwindowui/channelslot.img";
const BACKGROUND: &str = "interface/newwindowui/channelbackground.img";
const LABEL: [u8; 4] = [169, 195, 200, 255];
const PER_PAGE: usize = 15;
const SLOT_SIZE: [i32; 2] = [186, 40];

/// 440240 只比较频道脚本的类型，推荐地区和频道编号都不决定新手限制。
fn is_beginner(row: &dnf_pvf::channel::Channel) -> bool {
    row.kind == 2
}

pub(super) struct Selection {
    script: Script,
    strings: BTreeMap<String, String>,
    pub(super) open_after_roster: bool,
    pub(super) from_login: bool,
    last_click: Option<(u8, u64)>,
}
impl Selection {
    /// 9825DB 在处理开店区域错误时查询已经连接的频道。
    pub(super) fn beginner(&self, info: Option<&ChannelInfo>) -> bool {
        info.is_some_and(|c| self.script.channel(c.group, c.number).is_ok_and(is_beginner))
    }

    /// 决斗场频道选择与输入限制使用同一份 channel_info 类型，含房间列表到达前的时间。
    pub(super) fn duel(&self, info: Option<&ChannelInfo>) -> bool {
        info.is_some_and(|c| self.script.channel(c.group, c.number).is_ok_and(|row| row.kind == 4))
    }

    /// 440150 比较已连接频道的类型，频道编号和大区编号均不能代替它。
    pub(super) fn on_air(&self, info: Option<&ChannelInfo>) -> bool {
        info.is_some_and(|c| self.script.channel(c.group, c.number).is_ok_and(|row| row.kind == 7))
    }

    /// 账号直连先采用本机 PVF，交互入口只在完整下载并解析后替换。
    pub(super) fn new(assets: &Assets) -> Result<Self> {
        Ok(Self {
            script: Script::load(&assets.pvf)?,
            strings: assets.chinese_strings("Strings/etc.txt")?,
            open_after_roster: false,
            from_login: false,
            last_click: None,
        })
    }
    /// 登录和退出时清除未完成的双击与返回请求。
    pub(super) fn reset(&mut self) {
        self.last_click = None;
        self.from_login = false;
        self.open_after_roster = false;
    }
}

/// B0CCE0 在相邻像素先画黑色阴影再画正文。
fn label(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    name: &str,
    text: &str,
    pos: [i32; 2],
    rgba: [u8; 4],
) -> Result<()> {
    let [x, y] = pos;
    let width = font.width(text)?;
    layout::text(
        scene,
        assets,
        font,
        &format!("{name}-shadow"),
        text,
        [x + 1, y + 1, width, 14],
        [0, 0, 0, 255],
    )?;
    layout::text(scene, assets, font, name, text, [x, y, width, 14], rgba)?;
    Ok(())
}

impl CharacterFlow {
    /// 服务端表与推荐等级分别取自入口和当前客户端，不用推荐等级推导通关适用范围。
    pub(super) fn apply_directory(&mut self, assets: &Assets, directory: Directory) -> Result<()> {
        let info = self.state.channel.as_ref().context("missing channel")?;
        let script = Script::parse(&directory.script, &assets.pvf.read(RECOMMEND)?)?;
        for e in &directory.entries {
            let row = script.channel(info.group, e.number)?;
            resolve(&row.name, &self.channels.strings)?;
        }
        let restored = if self.channels.from_login && self.state.channels.is_empty() {
            CNRDConfigFile::for_account(&assets.root, &self.account)
                .load_channel(info.group, PER_PAGE)
                .ok()
                .flatten()
                .and_then(|i| {
                    if i < 0 {
                        directory.entries.iter().find(|e| {
                            script
                                .channel(info.group, e.number)
                                .is_ok_and(|c| -i32::from(c.kind) == i)
                        })
                    } else {
                        directory.entries.get(i as usize)
                    }
                })
                .map(|e| e.number)
        } else {
            None
        };
        self.state.selected_channel = restored
            .or(self.state.selected_channel)
            .or(Some(info.number))
            .filter(|&n| directory.entries.iter().any(|e| e.number == n))
            .or_else(|| directory.entries.first().map(|e| e.number));
        self.channels.script = script;
        self.state.channels = directory.entries;
        self.channels.last_click = None;
        self.state.page = Page::Channel;
        if self.state.channels.is_empty() {
            self.error = Some(7001);
        }
        Ok(())
    }

    /// B0B9E0 只在实际进入后写回本账号的页号与按钮位置。
    pub(super) fn save_channel(&mut self, assets: &Assets, number: u8) {
        if let Some(group) = self.state.channel.as_ref().map(|c| c.group)
            && let Ok(row) = self.channels.script.channel(group, number)
            && let Some(index) = self.state.channels.iter().position(|e| e.number == number)
            && let Err(e) = CNRDConfigFile::for_account(&assets.root, &self.account)
                .save_channel(group, row.kind, index, PER_PAGE)
        {
            eprintln!("DNF.cfg: {e:#}");
        }
        self.channels.reset();
        self.state.channels.clear();
        self.state.selected_channel = None;
    }

    /// 选角提示的模板来自 CStringManager，地名取自 [dungeon] 的本地化引用。
    pub(super) fn channel_tip(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
    ) -> Result<()> {
        let Some(info) = &self.state.channel else {
            return Ok(());
        };
        let script = &self.channels.script;
        let row = script.channel(info.group, info.number)?;
        let Some(dungeon) = script.dungeons.get(&row.tag) else {
            return Ok(());
        };
        let place = resolve(&dungeon.name, &self.channels.strings)?;
        let message = assets.strings.getStr(1244)?.replace("%s", place);
        for (name, pos, rgba) in [
            ("channel-text-shadow", [404, 11], [0, 0, 0, 255]),
            ("channel-text", [403, 10], YELLOW),
        ] {
            layout::styled_text(
                scene,
                assets,
                font,
                name,
                &message,
                pos,
                TextStyle {
                    string_id: 0,
                    width: 181,
                    alignment: 1,
                    bold: false,
                    outline: false,
                    line_limit: 2,
                    rgba,
                },
            )?;
        }
        Ok(())
    }

    /// 城镇 CNRDCommunityMenu 和地下城小地图占用同一处标题，不把房间名当作地下城名。
    pub(super) fn location_title(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
    ) -> Result<()> {
        let mut first = scene.states.len();
        let (name, title, x, width, alignment, outline, rgba) =
            if let Some(room) = self.dungeon.as_ref() {
                // A4AFC0 先绘制房间与完整外框，再压上标题。
                if let Some(active) = &self.active {
                    room.draw_minimap(scene, assets, active, self.game_ui.minimap_value)?;
                    first = scene.states.len();
                }
                (
                    "current-dungeon",
                    room.title(assets)?,
                    // A4C69A..A4C6AA 的 +2 宽度 200、+6 居中和 +1 描边，共用 BC76D0 的排版规则。
                    480,
                    200,
                    1,
                    true,
                    [204, 193, 167, 255],
                )
            } else if let Some(channel) = self.state.channel.as_ref() {
                // A6B82A、A6B8BB、A6B41A。文字右边界 599，MainHUD[77] 在 (600,0)。
                layout::image(
                    scene,
                    assets,
                    "channel-panel",
                    "interface/community.img",
                    206,
                    [456, 0],
                )?;
                layout::image(
                    scene,
                    assets,
                    "channel-orb",
                    "interface/mainhud.img",
                    77,
                    [600, 0],
                )?;
                (
                    "current-channel",
                    channel.title(),
                    474,
                    125,
                    2,
                    false,
                    [230, 200, 155, 255],
                )
            } else {
                return Ok(());
            };
        layout::styled_text(
            scene,
            assets,
            font,
            name,
            &title,
            [x, 6],
            TextStyle {
                string_id: 0,
                width,
                alignment,
                bold: false,
                outline,
                line_limit: 1,
                rgba,
            },
        )?;
        scene.align_hud_right_from(first);
        scene.hud_title_height = scene.hud_title_height.max(if self.dungeon.is_some() { 24 } else { 39 });
        Ok(())
    }

    /// 频道格按 B0F4A2 的三列五行定位，B0CCE0 分别绘制标题、等级和状态。
    pub(super) fn channel_list(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
    ) -> Result<()> {
        assets.mount("account-resources.json")?;
        assets.mount("channel-resources.json")?;
        scene.path = "character/channel".into();
        let group = self
            .state
            .channel
            .as_ref()
            .context("missing channel")?
            .group;
        layout::page_background(scene, assets, "channel-background", SELECT_IMAGE, 0, [0, 0])?;
        let first = i32::from(group) * 2 + 2;
        layout::image(scene, assets, "channel-region", BACKGROUND, first, [0, 0])?;
        layout::image(scene, assets, "channel-time", BASE, 9, [402, 0])?;
        let time = assets.strings.getStr(19199)?.to_owned();
        layout::text(
            scene,
            assets,
            font,
            "channel-schedule",
            &time,
            [454, 56, 186, 14],
            LABEL,
        )?;
        layout::image(scene, assets, "channel-title", BASE, 0, [0, 0])?;
        layout::additive_image(
            scene,
            assets,
            "channel-server",
            BACKGROUND,
            first + 1,
            [0, 0],
        )?;
        layout::image(scene, assets, "channel-line", BASE, 1, [28, 109])?;
        layout::image(scene, assets, "channel-separator", BASE, 8, [37, 342])?;
        let peak = self
            .state
            .channels
            .iter()
            .map(|e| e.online)
            .max()
            .unwrap_or_default();
        let page = self.channel_index().unwrap_or_default() / PER_PAGE;
        for (i, e) in self
            .state
            .channels
            .iter()
            .skip(page * PER_PAGE)
            .take(PER_PAGE)
            .enumerate()
        {
            let row = self.channels.script.channel(group, e.number)?;
            let title = ChannelInfo {
                group,
                number: e.number,
                name: resolve(&row.name, &self.channels.strings)?.to_owned(),
            }
            .title();
            let [x, y] = [37 + i as i32 % 3 * 190, 121 + i as i32 / 3 * 44];
            let frame = match row.kind {
                2 => 4,
                3 => 5,
                _ => match row.tag.as_str() {
                    "[elven_guard]" => 0,
                    "[granfloris]" => 1,
                    "[sky_catle]" => 2,
                    "[behemoth]" => 3,
                    "[Alfhlyra]" => 6,
                    "[stormpass]" => 7,
                    "[deathtower]" => 8,
                    "[ancient]" => 9,
                    "[Antwer]" => 10,
                    "[Hall]" => 11,
                    "[Fortress]" => 12,
                    "[impossible]" => 13,
                    _ => 0,
                },
            };
            layout::image(
                scene,
                assets,
                &format!("channel-icon-{}", e.number),
                SLOT,
                frame,
                [x, y],
            )?;
            let glow = layout::additive_image(
                scene,
                assets,
                &format!("channel-glow-{}", e.number),
                BASE,
                2,
                [x, y],
            )?;
            scene.set_alpha(glow, 0)?;
            let id = scene.add_control(
                Control::new(
                    format!("channel-slot-{}", e.number),
                    [x, y],
                    P::Button(Button {
                        path: BASE.into(),
                        frames: [-1; 4],
                    }),
                )?,
                assets,
            )?;
            scene.set_button_audio(id, "BUTTON_04", None)?;
            scene.set_size(id, SLOT_SIZE)?;
            SetEnableControl(scene, id, !(self.state.pending))?;
            label(
                scene,
                assets,
                font,
                &format!("channel-name-{}", e.number),
                &title,
                [x + 43, y + 8],
                LABEL,
            )?;
            let subtitle = if is_beginner(row) || row.tag == "[granfloris]" {
                assets.strings.getStr(21346)?.to_owned()
            } else if let Some(r) = self.channels.script.recommendations.get(&row.tag) {
                format!("(Lv.{:02}~{:02})", r.levels.start(), r.levels.end())
            } else {
                String::new()
            };
            if !subtitle.is_empty() {
                label(
                    scene,
                    assets,
                    font,
                    &format!("channel-level-{}", e.number),
                    &subtitle,
                    [x + 43, y + 22],
                    LABEL,
                )?;
            }
            if let Some(d) = self.channels.script.dungeons.get(&row.tag) {
                let tip = assets
                    .strings
                    .getStr(21347)?
                    .replace("%s", resolve(&d.name, &self.channels.strings)?);
                // B0CCE0 在频道按钮上沿的中点调用 A52420 模式 2，坐标相对所属按钮。
                let [width, height] = SLOT_SIZE;
                scene.register_help_text(id, [0, 0, width, height], [width / 2, 0], tip)?;
            }
            let (number, color) = e.status(peak);
            let status = assets.strings.getStr(number)?.to_owned();
            label(
                scene,
                assets,
                font,
                &format!("channel-status-{}", e.number),
                &status,
                [x + 157, y + 15],
                color,
            )?;
        }
        let change =
            layout::numbered_button(scene, assets, font, "change-server", 21342, [57, 438], 90)?;
        SetEnableControl(scene, change, false)?;
        for (name, path, start, pos) in [
            ("channel-refresh", BASE, 3, [540, 391]),
            ("channel-connect", SELECT_IMAGE, 7, [263, 428]),
        ] {
            let id = scene.add_control(
                Control::new(
                    name,
                    pos,
                    P::Button(Button {
                        path: path.into(),
                        frames: [start, start + 1, start + 2, start + 3],
                    }),
                )?,
                assets,
            )?;
            scene.set_button_audio(
                id,
                if name == "channel-connect" {
                    ""
                } else {
                    "CLICK_BUTTON1"
                },
                None,
            )?;
            SetEnableControl(
                scene,
                id,
                !(self.state.pending
                    || (name == "channel-connect" && self.state.selected_channel.is_none())),
            )?;
        }
        let quit = layout::numbered_button(scene, assets, font, "quit", 21288, [507, 438], 90)?;
        scene.set_button_audio(quit, "CLICK_BUTTON3", None)?;
        Ok(())
    }

    /// B0FAE0 以加法混合画悬停和选中框。原 IMG 的黑色部分不得盖掉图标和底板。
    pub(super) fn channel_highlights(&self, scene: &mut Scene) -> Result<()> {
        let hover = scene.hit().map(|(id, _)| id);
        let page = self.channel_index().unwrap_or_default() / PER_PAGE;
        for e in self
            .state
            .channels
            .iter()
            .skip(page * PER_PAGE)
            .take(PER_PAGE)
        {
            let slot = scene.find(&format!("channel-slot-{}", e.number))?;
            let glow = scene.find(&format!("channel-glow-{}", e.number))?;
            let alpha = if self.state.selected_channel == Some(e.number) {
                255
            } else if hover == Some(slot.index()) {
                128
            } else {
                0
            };
            scene.set_alpha(glow, alpha)?;
        }
        Ok(())
    }

    /// 选中编号始终在最近一次服务器快照中查找。
    fn channel_index(&self) -> Option<usize> {
        self.state
            .channels
            .iter()
            .position(|e| Some(e.number) == self.state.selected_channel)
    }

    /// 单击选择，第二次点击同一按钮的时间差必须小于 B0EFC0 设置的 500 毫秒。
    pub(super) fn choose_channel(&mut self, scene: &mut Scene, number: u8) -> Result<()> {
        if self.state.page != Page::Channel
            || !self.state.channels.iter().any(|e| e.number == number)
        {
            return Ok(());
        }
        let now = scene.elapsed_ms;
        let double = self
            .channels
            .last_click
            .is_some_and(|(n, at)| number == n && now.saturating_sub(at) < 500);
        self.channels.last_click = Some((number, now));
        self.state.selected_channel = Some(number);
        self.dirty = true;
        if double {
            self.connect_channel(scene)?;
        }
        Ok(())
    }

    /// 确认后等服务端返回实际频道、名册和设置再进入选角。
    pub(super) fn connect_channel(&mut self, scene: &mut Scene) -> Result<()> {
        self.channels.last_click = None;
        if let Some(index) = self.channel_index() {
            let number = self.state.channels[index].number;
            scene.audio.play("BUTTON_02");
            self.send(Request::ChangeChannel(number))?;
        }
        Ok(())
    }

    /// Esc 从切换页返回原名册，首次登录未选频道时则注销。
    pub(super) fn channel_key(&mut self, key: &str, scene: &mut Scene) -> Result<bool> {
        let step = match key {
            "Escape" => {
                if self.channels.from_login {
                    self.logout();
                } else {
                    self.state.page = Page::Select;
                    self.state.channels.clear();
                    self.state.selected_channel = None;
                    self.channels.reset();
                    self.dirty = true;
                }
                return Ok(true);
            }
            "Enter" => {
                self.connect_channel(scene)?;
                return Ok(true);
            }
            "ArrowLeft" => -1,
            "ArrowRight" => 1,
            "ArrowUp" => -3,
            "ArrowDown" => 3,
            _ => return Ok(false),
        };
        if let Some(index) = self.channel_index() {
            let index = (index as i32 + step).clamp(0, self.state.channels.len() as i32 - 1);
            self.state.selected_channel = Some(self.state.channels[index as usize].number);
            self.channels.last_click = None;
            self.dirty = true;
        }
        Ok(true)
    }
}

impl Selection {
    /// 58B7EA..58B87B 查当前频道脚本的类型，提示和普通喊话共用原版编号表。
    pub(super) fn megaphone_restriction(&self, info: Option<&ChannelInfo>) -> Option<i32> {
        let info = info?;
        let row = self.script.channel(info.group, info.number).ok()?;
        match row.kind {
            8..=10 => Some(23025),
            _ if is_beginner(row) => Some(23026),
            _ => None,
        }
    }
}
