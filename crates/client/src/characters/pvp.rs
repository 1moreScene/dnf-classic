//! 频道弹窗、决斗房间与比赛共用本次选角的连接及角色资料。
use super::*;
use dnf_protocol::pvp::*;
use dnf_pvf::pvp::Rules;
mod bars;
mod confirmation;
pub(super) mod invitation;
mod practice;
use confirmation::Confirmation;
const DEATHMATCH: &str = "interface/pvp_deathmatch.img";
const TIME: &str = "interface/pvptimecount.img";
const IMG: &str = "interface/pvp.img";
const COMMUNITY: &str = "interface/community.img";
const ROW: &str = "interface/pvp/newpvproomlist.img";
// A307B0 的目录原点与 A98156 的等待室原点。右缘在原 640 画布处裁切。
const LIST_X: i32 = 366;
const WAIT_X: i32 = 369;
const PAGE: usize = 12;
const PASSWORD: &str = "interface/inputroompassword/inputroompassword.img";
const PRESET_START: i32 = 516;
const PRESET_COUNT: usize = 16;

/// 宽屏右侧面板以快捷栏底图上沿为界，跟随桌面预览比例。移动端沿用原尺寸。
fn panel_bottom(scene: &Scene) -> i32 {
    let top = crate::game_ui::CNRDBaseInterface::BACKGROUND_TOP;
    scene.hud_point(scene.hud_layout.first, [0, top])[1]
}

/// CF8B10 初始化的标题表。协议值零才附带自定义字符串。
pub(super) fn room_title(room: &PvpRoomInfo, assets: &Assets) -> Result<String> {
    match room.title {
        0 => Ok(room.name.clone().unwrap_or_default()),
        n if usize::from(n) <= PRESET_COUNT => Ok(assets
            .strings
            .getStr(PRESET_START + i32::from(n) - 1)?
            .into()),
        _ => Ok(String::new()),
    }
}

#[derive(Default)]
pub(super) struct Lobby {
    rules: Option<std::sync::Arc<Rules>>,
    /// 突袭复用战斗房间，但从不打开决斗场的房间列表。
    pub(super) assault: bool,
    rooms: Vec<PvpRoomInfo>,
    room: Option<u16>,
    normalized: std::collections::BTreeSet<u16>,
    ready: [bool; 8],
    entry: Option<dnf_protocol::town::AreaState>,
    result: Option<PvpResult>,
    waiting_confirmed: bool,
    form: Option<Form>,
    confirmation: Option<Confirmation>,
    focus_form: bool,
    page: usize,
    picker: Option<MapPicker>,
    team_menu: bool,
    invite: Option<invitation::InviteWindow>,
    practice: Option<practice::Panel>,
    pub(super) practice_options: super::pvp_practice::Settings,
}

#[derive(Clone, Copy)]
struct MapPicker {
    choice: usize,
    page: usize,
}

impl MapPicker {
    /// A9912E…A99146 打开时按已选择的战场定位页码。
    fn new(choice: usize) -> Self {
        Self { choice, page: choice / 4 }
    }

    /// A9931E…A994E9 翻页只改 +20，点击本页的有效缩略图才写 +1E。
    fn navigate(&mut self, name: &str, count: usize) -> Result<()> {
        match name {
            "map-prev" => self.page = self.page.saturating_sub(1),
            "map-next" if self.page + 1 < count.div_ceil(4) => self.page += 1,
            _ => {
                if let Some(n) = name.strip_prefix("choice:") {
                    let n = n.parse::<usize>()?;
                    if n < count && n / 4 == self.page {
                        self.choice = n;
                    }
                }
            }
        }
        Ok(())
    }
}

#[derive(Default)]
struct Form {
    join: Option<u16>,
    position: [i32; 2],
    presets: Vec<String>,
    title: String,
    password: String,
}
impl Form {
    /// 两张原图左侧自带外文。只保留输入框，用中文编号词条中的字段名替换左栏。
    fn draw_field(
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        [x, y]: [i32; 2],
        name: &str,
        path: &str,
        frame: i32,
        label: &str,
    ) -> Result<()> {
        // Community[100] 与 InputRoomPassword[1] 的编辑框左边界均为第 35 列。
        let [w, h] = assets.sprite(path, frame)?.canvas;
        let field = layout::image(scene, assets, name, path, frame, [x, y])?;
        scene.set_clip(field, Some([34, 0, w - 34, h]))?;
        let width = font.width(label)?;
        layout::text(
            scene,
            assets,
            font,
            &format!("{name}-label"),
            label,
            [x + 31 - width, y + 4, width, h],
            YELLOW,
        )?;
        Ok(())
    }

    /// CNRDPVPRoomCreateWindow::onOpen 与 A2E710 的两张字段底图，标题与密码共享 CNEdit。
    fn draw(&self, scene: &mut Scene, assets: &mut Assets, font: &mut Font) -> Result<()> {
        use dnf_pvf::ui::parameters::{Button, ComboBox, ListBox};
        let joining = self.join.is_some();
        let title = assets
            .strings
            .getStr(if joining { 42021 } else { 21155 })?
            .to_owned();
        let [x, y, w, h] = crate::dialog::popup_frame(
            scene,
            assets,
            font,
            &title,
            [17, 6],
            if joining { [218, 201] } else { self.position },
            "pvp:form-close",
            "pvp-window",
            true,
        )?;
        if !joining {
            let subject = assets.strings.label(1134)?.to_owned();
            Self::draw_field(scene, assets, font, [x, y + 7], "pvp-subject", COMMUNITY, 100, &subject)?;
            // A2EEA6、A2EF20 每行 18 像素。窗口靠近下边缘时沿用公共组合框的滚动。
            let rows = ((480 - y - 25) / 18).clamp(1, PRESET_COUNT as i32);
            let id = scene.add_control(
                Control::new(
                    "pvp:title",
                    [x + 40, y + 11],
                    P::BasicComboBox(ComboBox {
                        list: ListBox {
                            width: 155,
                            rows,
                            alignment: 0,
                            scroll_bar: false,
                            selection: -1,
                        },
                        editable: true,
                        max_units: 19,
                    }),
                )?,
                assets,
            )?;
            scene.set_items(
                id,
                self.presets
                    .iter()
                    .enumerate()
                    .map(|(i, t)| crate::scene::Item {
                        text: t.clone(),
                        value: i as i64 + 1,
                        enabled: true,
                    })
                    .collect(),
            )?;
            scene.states[id.index()].combo_skin =
                Some(std::sync::Arc::new(crate::scene::ComboSkin {
                    edit_border: false,
                    clear_on_click: true,
                    arrow: Button {
                        path: layout::COMMON.into(),
                        frames: [59, 60, 61, 62],
                    },
                    arrow_offset: [183 - 40, 8 - 11],
                    row: Button {
                        path: COMMUNITY.into(),
                        frames: [95, 96, 96, 95],
                    },
                    list_offset: [35 - 40, 25 - 11],
                    text_offset: [4, 4],
                }));
            scene.states[id.index()]
                .editor
                .as_mut()
                .context("missing room title editor")?
                .pixel_limit = 155;
            scene.set_text(id, &self.title, font)?;
        }
        let password_label = assets.strings.label(154)?.to_owned();
        Self::draw_field(scene, assets, font, [x, y + 32], "pvp-password", PASSWORD, 1, &password_label)?;
        let password = scene.add_control(
            Control::new(
                "pvp:password",
                [x + 40, y + 36],
                P::EditBox(EditBox {
                    background: None,
                    size: [90, 14],
                    max_units: 8,
                    text_width_limit: 0,
                    string_id: 0,
                }),
            )?,
            assets,
        )?;
        scene.set_edit_mode(password, false, true)?;
        scene.set_edit_scrollable(password)?;
        scene.set_text(password, &self.password, font)?;
        layout::numbered_button(
            scene,
            assets,
            font,
            "pvp:confirm",
            21400,
            [x + (w - 56) / 2, y + h - 23],
            12,
        )?;
        Ok(())
    }
}
impl Lobby {
    /// 名单和房内面板不独占输入，只有编辑、战场选择和结算覆盖下层窗口。
    pub(super) fn blocked(&self) -> bool {
        self.team_menu || self.invite.is_some() || self.form.is_some() || self.picker.is_some() || self.confirmation.is_some() || self.result.is_some() || self.practice_expanded()
    }
    /// 点击选项以外区域只收起下拉列表，不将按下交给下方的房间和角色。
    pub(super) fn dismiss_team_menu(&mut self, scene: &mut Scene) -> bool {
        if self.team_menu && std::mem::take(&mut scene.dismiss_popup) {
            self.team_menu = false;
            return true;
        }
        false
    }
    /// 频道内未开战时显示列表或房间面板，只有本人入座后才切换场景。
    pub(super) fn showing_panel(&self) -> bool {
        self.rules.is_some() && self.entry.is_none() && !self.assault
    }
    /// 与 draw_pvp 共用房间快照，确认窗与建房框保留底下的常驻面板。
    pub(super) fn panel_width(&self) -> i32 {
        if !self.showing_panel() || self.result.is_some() {
            return 0;
        }
        let left = if self.practicing() {
            practice::LEFT
        } else if self.form.is_none() && self.current().is_some() {
            WAIT_X
        } else {
            LIST_X
        };
        crate::town::VIEW_WIDTH - left
    }
    /// 56C510 只有当前房间指针非空时切换到场景 4。
    pub(super) fn waiting(&self) -> bool {
        self.showing_panel() && self.room.is_some()
    }
    /// A2ECD2 首次打开为标题输入设置焦点，后续重绘继承玩家实际选择。
    pub(super) fn focus_new_form(&mut self, scene: &mut Scene) -> Result<()> {
        if std::mem::take(&mut self.focus_form) && self.form.is_some() {
            let id = scene.find("pvp:title")?;
            scene.set_focus(Some(id));
        }
        Ok(())
    }
    /// 结果窗和切换遮罩使用独立的时钟。
    pub(super) fn settling(&self) -> bool {
        self.result.is_some()
    }
    /// 仅口令和建房窗口需要把字符交给编辑控件。
    pub(super) fn editing(&self) -> bool {
        self.form.is_some()
    }
    /// 已收到开局且尚未恢复入场位置。
    pub(super) fn in_battle(&self) -> bool {
        self.entry.is_some()
    }
    /// 用服务器快照的编号查找本房，不依赖列表顺序。
    pub(super) fn current(&self) -> Option<&PvpRoomInfo> {
        self.rooms.iter().find(|r| Some(r.state.room) == self.room)
    }
    /// 56C590 与 56BE9F 跟随入房登记，结算后重建待机地图不会再次入房。
    pub(super) fn waiting_members(&mut self) -> Result<(&PvpRoomInfo, &mut std::collections::BTreeSet<u16>)> {
        let room = self.rooms.iter().find(|r| Some(r.state.room) == self.room)
            .context("missing PVP waiting room")?;
        Ok((room, &mut self.normalized))
    }
}

impl CharacterFlow {
    /// 4263AE 给本人的队伍刷新强化，B02322 在突袭加载后再按实际参战席位检查远端队伍。
    pub(super) fn sync_party_power_up(&mut self, assets: &Assets) -> Result<()> {
        let Some(active) = self.active.as_mut() else { return Ok(()) };
        let party = &self.party;
        let enabled = self.game_ui.data.power_war.joined;
        let mut rules = None;
        let mut sync = |actor: &mut crate::active_character::ActiveCharacter| -> Result<bool> {
            let boosted = enabled && party.has_party_title(actor.actor_id);
            if boosted && rules.is_none() {
                rules = Some(assets.power_rules()?);
            }
            actor.projection.sync_power_up(
                &mut actor.player, if boosted { rules.as_deref() } else { None },
            )
        };
        self.dirty |= sync(active)?;
        if let Some(room) = &mut self.dungeon {
            self.dirty |= room.sync_assault_power_up(sync)?;
        }
        Ok(())
    }

    /// 实体空格、待战普攻和出战提示共用输入限制，聊天与模态窗口优先。
    pub(super) fn request_fight(&mut self, scene: &Scene) -> Result<bool> {
        if self.state.pending || self.pad.editing() || self.touch_blocked(scene) {
            return Ok(false);
        }
        match &mut self.dungeon {
            Some(dungeon) => dungeon.request_fight(),
            None => Ok(false),
        }
    }

    /// 与地下城战斗命令共用有序发送队列，回执在通知分派时消费。
    pub(super) fn send_pvp(&self, cmd: Command) -> Result<()> {
        let (op, body) = cmd.body()?;
        self.network
            .as_ref()
            .context("missing PVP session")?
            .requests
            .send(Request::Battle(op, body))
            .context("PVP worker stopped")
    }
    /// 42E85D 与 B1DEB3 从两个方向等待对方。提前收到的 42 不截断本机成绩和奖励。
    pub(super) fn finish_pvp_transition(
        &mut self,
        assets: &mut Assets,
        scene: &Scene,
    ) -> Result<()> {
        if let Some(panel) = &mut self.pvp.practice {
            self.dirty |= panel.advance(scene.elapsed_ms);
        }
        if self.pvp.waiting_confirmed
            && self
                .dungeon
                .as_ref()
                .is_some_and(DungeonScene::pvp_end_sent)
        {
            let entry = self
                .pvp
                .entry
                .take()
                .context("missing PVP return location")?;
            self.pvp.waiting_confirmed = false;
            self.pvp.result = None;
            self.restore_pvp_waiting(assets, scene, entry)?;
        }
        Ok(())
    }

    /// 普通结算与练习结束都恢复入场前的城镇位置，再按仍在房的席位重建待机地图。
    pub(super) fn restore_pvp_waiting(
        &mut self,
        assets: &mut Assets,
        scene: &Scene,
        entry: dnf_protocol::town::AreaState,
    ) -> Result<()> {
        self.restore_town(assets, scene, entry)?;
        if let Some(town) = &mut self.town {
            let local = town.entry.actor_id;
            town.world.object_scene.receive_rooms(local, &self.pvp.rooms);
            town.load_waiting_map(assets, false)?;
        }
        Ok(())
    }
    /// 42E2EC、42EA40 从完整列表或增量席位确认入房和离房。浏览房间不改变城镇。
    fn sync_pvp_membership(
        &mut self,
        assets: &mut Assets,
        scene: &Scene,
        local: u16,
    ) -> Result<()> {
        let own = self.pvp.rooms.iter().find(|r| r.seat(local).is_some());
        let number = own.map(|r| r.state.room);
        let previous = self.pvp.room;
        if number != previous {
            self.pvp.practice_options = Default::default();
            self.pvp.practice = if own.is_some_and(PvpRoomInfo::practice) {
                assets.mount("pvp-practice-resources.json")?;
                Some(practice::Panel::new(&assets.pvp_rules)?)
            } else {
                None
            };
            self.pvp.normalized.clear();
            self.pvp.invite = None;
            self.pvp.confirmation = None;
            self.pvp.form = None;
            self.pvp.picker = None;
            self.pvp.team_menu = false;
            self.pvp.ready = [false; 8];
            self.pvp.room = number;
            self.game_ui.navigation.in_pvp_room = number.is_some();
            if number.is_some() {
                self.game_ui.close_auction()?;
                self.party.close_town_windows();
            }
        }
        self.party.sync_pvp_invites(&self.pvp);
        if let Some(room) = own {
            self.pvp.normalized.retain(|id| room.seat(*id).is_some());
            // 56BE62 在移除原成员时就清准备，不能等下一位入座后的通知 44。
            for seat in &room.seats.changes {
                if seat.actor == EMPTY {
                    self.pvp.ready[usize::from(seat.seat)] = false;
                }
            }
        }
        // 比赛中断没有 47。正常结算则由命令 60 和通知 42 共同恢复待机。
        let interrupted = self.pvp.result.is_none() && own.is_some_and(|r| !r.practice() && r.state.state == 1);
        if number.is_none() || interrupted {
            if let Some(entry) = self.pvp.entry.take() {
                self.pvp.waiting_confirmed = false;
                self.pvp.result = None;
                self.restore_town(assets, scene, entry)?;
            } else if number.is_none()
                && previous.is_some()
                && let Some(town) = &self.town
            {
                self.restore_town(assets, scene, town.entry.clone())?;
            }
        }
        if let Some(town) = &mut self.town {
            if previous.is_none() && number.is_some() {
                // 酒馆使用独立时钟和坐标。离房时仍回到进入前的城镇位置。
                town.entry.position = town.player.position().map(|v| v as u16);
                self.session_elapsed = self.session_elapsed.wrapping_add(scene.elapsed_ms);
            }
            town.world
                .object_scene
                .receive_rooms(local, &self.pvp.rooms);
        }
        Ok(())
    }
    /// 区分应答与同号广播。D0 仅带学校统计，实际频道从本区的 channel_info 取。
    pub(super) fn pvp_frame(
        &mut self,
        assets: &mut Assets,
        scene: &Scene,
        f: &Frame,
    ) -> Result<bool> {
        if f.kind == 1 && Command::handles(f.opcode) {
            if f.opcode == CHANNELS {
                if f.body.first() == Some(&1) {
                    PvpChannels::parse(&f.body)?;
                }
                let group = self.state.channel.as_ref().context("no channel")?.group;
                let script = dnf_pvf::channel::Script::load(&assets.pvf)?;
                let strings = assets.chinese_strings("Strings/etc.txt")?;
                self.game_ui.navigation.pvp_channels = script
                    .servers
                    .get(&group.checked_add(1).context("invalid channel group")?)
                    .context("no channel group")?
                    .values()
                    .filter(|c| c.kind == 4)
                    .map(|c| {
                        let title = dnf_pvf::channel::resolve(&c.name, &strings)?;
                        Ok((c.number, title.to_owned()))
                    })
                    .collect::<Result<_>>()?;
                self.game_ui
                    .open_navigation("contents:pvp", assets, scene.npc_job)?;
            } else if f.opcode == 54 && f.body.first() == Some(&1) {
                ensure!(
                    f.body.len() == 9 && f.body[1..].iter().all(|&b| b <= 1),
                    "invalid PVP ready flags"
                );
                for (ready, &flag) in self.pvp.ready.iter_mut().zip(&f.body[1..]) {
                    *ready = flag != 0;
                }
            } else if let [0, code] = f.body[..] {
                if f.opcode == PVP_REQUEST_FIGHT && let Some(d) = &mut self.dungeon {
                    d.request_fight_failed();
                }
                let message = match (f.opcode, code) {
                    (54, 6) => Some(154),
                    (101, 17) => Some(25024),
                    (54, 4) => Some(803),
                    // 41870A…418719 只有 56 的人数错误弹出词条 1944。22 表示队员尚未准备。
                    (56, INVALID_TEAM_SIZE) => Some(1944),
                    _ => None,
                };
                if let Some(key) = message {
                    self.state.modal = Some(Modal::Notice {
                        message: assets.strings.getStr(key)?.into(),
                    });
                }
            }
            self.dirty = true;
            return Ok(true);
        }
        if f.kind != 0
            || !matches!(
                f.opcode,
                PVP_ROOMS..=RECORD | TURN_PLAYER | REQUEST_FIGHT | REVIVE
            )
        {
            return Ok(false);
        }
        let local = self.active.as_ref().context("PVP without actor")?.actor_id;
        let previous_host = self.pvp.current().map(|r| (r.state.room, r.state.host));
        // 41 全表和 43 增量可以连续到达，按同房同席的实际变化派发一次观战提示。
        let before = matches!(f.opcode, PVP_ROOMS | PVP_SEATS)
            .then(|| self.pvp.current().map(|room| room.seats.clone()))
            .flatten();
        let mut r = dnf_protocol::Reader::new(&f.body);
        match f.opcode {
            PVP_ROOMS => {
                let rooms = PvpRoomInfo::parse_list(&f.body)?;
                if self.pvp.assault && rooms.is_empty() {
                    self.pvp.rooms.clear();
                    self.sync_pvp_membership(assets, scene, local)?;
                    self.pvp = Lobby::default();
                    self.dirty = true;
                    return Ok(true);
                }
                if self.pvp.rules.is_none() {
                    assets.mount("pvp-ui-resources.json")?;
                    assets.mount("pvp-room-resources.json")?;
                    self.pvp.rules = Some(assets.pvp_rules.clone());
                }
                self.pvp.page = self.pvp.page.min(rooms.len().saturating_sub(1) / PAGE);
                self.pvp.rooms = rooms;
                self.sync_pvp_membership(assets, scene, local)?;
            }
            PVP_ROOM_STATE => {
                let state = PvpRoomState::parse(&f.body)?;
                if self.pvp.current().is_some_and(|r| {
                    r.state.room == state.room && r.state.mode != state.mode
                }) {
                    self.pvp.team_menu = false;
                }
                if Some(state.room) == self.pvp.room && state.state == 1 && self.pvp.settling() {
                    self.pvp.waiting_confirmed = true;
                }
                if let Some(room) = self
                    .pvp
                    .rooms
                    .iter_mut()
                    .find(|v| v.state.room == state.room)
                {
                    room.state = state;
                }
                if let Some(t) = &mut self.town
                    && t.world.object_scene.room == Some(state.room)
                {
                    t.world.object_scene.pvp = Some(state);
                }
            }
            PVP_SEATS => {
                let seats = PvpSeats::parse(&f.body)?;
                if let Some(room) = self
                    .pvp
                    .rooms
                    .iter_mut()
                    .find(|v| v.state.room == seats.room)
                {
                    for change in seats.changes {
                        room.seats.changes[change.seat as usize] = change;
                    }
                    room.seats.mode = seats.mode;
                    self.sync_pvp_membership(assets, scene, local)?;
                }
            }
            READY => {
                let seat = r.u8()?;
                *self
                    .pvp
                    .ready
                    .get_mut(seat as usize)
                    .context("invalid ready seat")? = r.u8()? != 0;
                r.finish()?;
            }
            START => {
                self.pvp.invite = None;
                self.pvp.confirmation = None;
                self.pvp.picker = None;
                self.pvp.team_menu = false;
                let info = self.pvp.current().context("start without room")?.clone();
                let rules = self.pvp.rules.as_ref().context("missing PVP rules")?;
                let index = usize::from(r.u8()?);
                ensure!(
                    index != 0 && r.u8()? == info.state.mode,
                    "invalid PVP start"
                );
                let map = *rules.order.get(index).context("invalid PVP map index")?;
                r.finish()?;
                let entry = self.town.as_ref().context("missing town")?.entry.clone();
                let now = self.session_elapsed.wrapping_add(scene.elapsed_ms);
                if self.maps.is_none() {
                    self.maps = Some(MapCatalog::load(&assets.pvf)?);
                }
                let duration = rules.duration(info.state.mode);
                self.dungeon = Some(DungeonScene::load_pvp(
                    assets,
                    self.maps.as_ref().unwrap(),
                    self.active.as_mut().context("missing fighter")?,
                    &self.party.characters,
                    &self.game_ui.data,
                    info,
                    map,
                    duration,
                    now as i32,
                )?);
                self.pvp.entry = Some(entry);
                self.game_ui.reopen_dungeon_map = false;
                self.enter_dungeon(now)?;
                self.sync_party_power_up(assets)?;
                // 4DE6D9 按实际战斗上限折算。所有已入座者先装好强化，再一次性恢复双方生命。
                if self.pvp.assault && self.game_ui.data.power_war.joined {
                    self.party.assault_hp.enter(
                        self.dungeon.as_mut().context("missing assault room")?,
                        self.active.as_mut().context("missing assault fighter")?,
                        &self.game_ui.data.power_war,
                    )?;
                }
            }
            TURN_PLAYER | REQUEST_FIGHT | REVIVE => {
                let now = self.session_elapsed.wrapping_add(scene.elapsed_ms) as i32;
                if let Some(d) = &mut self.dungeon {
                    match f.opcode {
                        TURN_PLAYER => {
                            d.pvp_turn(&f.body, now)?;
                            // 换轮后即使仍是替补，也不能用上一轮尚未抬起的手指报名。
                            self.pad.layout(None);
                        }
                        REQUEST_FIGHT => {
                            let n = r.u8()?;
                            r.finish()?;
                            d.pvp_candidate(n)?;
                        }
                        _ => {
                            let seat = r.u8()?;
                            let seed = r.u8()?;
                            r.finish()?;
                            d.pvp_revive(
                                self.active.as_mut().context("missing fighter")?,
                                seat,
                                seed,
                                now,
                            )?;
                        }
                    }
                }
            }
            DEAD => {
                let seat = r.u8()?;
                let killer = r.u8()?;
                r.finish()?;
                if let Some(d) = &mut self.dungeon {
                    d.pvp_death(
                        self.active.as_mut().context("missing fighter")?,
                        seat,
                        killer,
                        self.session_elapsed.wrapping_add(scene.elapsed_ms) as i32,
                    )?;
                }
            }
            RESULT => {
                if let Some(d) = &mut self.dungeon {
                    self.pvp.result = Some(PvpResult::parse(&f.body)?);
                    d.pvp_finish(self.session_elapsed.wrapping_add(scene.elapsed_ms) as i32);
                }
            }
            RECORD => {
                // 42FEB5、42FECC 的胜负是本人累计值，A0ADB1 的 27 号窗直接读取。
                let record = PvpRecord::parse(&f.body)?;
                let grade = record.grade;
                let character = self
                    .state
                    .selected
                    .and_then(|index| self.state.characters.get_mut(index))
                    .context("selected character missing")?;
                self.game_ui.data.pvp_record = Some(record);
                self.game_ui.quest.progress_dirty |= character.pvp_grade != grade;
                character.pvp_grade = grade;
                self.game_ui.quest.pvp_grade = grade;
                if let Some(user) = self.party.characters.get_mut(&local) {
                    user.pvp_grade = grade;
                }
            }
            _ => unreachable!(),
        }
        // 42E23A、42E824 → 56C0B0。41 与 42 都写房主席号，只有本房的实际交接提示一次。
        if let Some((number, old)) = previous_host
            && let Some(room) = self.pvp.current()
            && room.state.room == number && room.state.host != old
        {
            let host = usize::from(room.state.host);
            let seat = room.seats.changes.get(host).context("invalid PVP host seat")?;
            if let Some(who) = self.party.characters.get(&seat.actor) {
                let line = assets.strings.getStr(1607)?.replacen("%s", &who.name, 1);
                self.game_ui.chatting.system_notice(23, line);
            }
            self.pvp.ready[host] = false;
            self.pvp.picker = None;
        }
        if let (Some(old), Some(room)) = (before, self.pvp.current())
            && old.room == room.state.room
        {
            // 41 之后常有相同的 43。只有本人席位或模式实际改变时才撤下已打开的列表。
            let close_menu = old.mode != room.seats.mode
                || old.changes.iter().zip(&room.seats.changes).any(|(from, to)| {
                    from.actor == local && (to.actor != local || to.team != from.team)
                });
            for (from, to) in old.changes.iter().zip(&room.seats.changes) {
                if from.actor != to.actor || from.observer() == to.observer() {
                    continue;
                }
                if let Some(who) = self.party.characters.get(&to.actor) {
                    // 4DF44C、4DF739 通过聊天类别 23 显示角色名及观战状态。
                    let key = if to.observer() { 861 } else { 862 };
                    let line = assets.strings.getStr(key)?.replace("%s", &who.name);
                    self.game_ui.chatting.system_notice(23, line);
                }
            }
            if close_menu {
                self.pvp.team_menu = false;
            }
        }
        if matches!(f.opcode, PVP_ROOMS | PVP_SEATS) {
            self.prune_pvp_candidates();
        }
        self.validate_confirmation();
        self.dirty = true;
        Ok(true)
    }
    /// 处理编辑事件和按钮，不让下层城镇或其他窗口接收同一次点击。
    pub(super) fn pvp_events(
        &mut self,
        events: &[crate::scene::UiEvent],
        scene: &Scene,
        assets: &mut Assets,
    ) -> Result<bool> {
        if self.state.pending {
            return Ok(self.pvp.blocked());
        }
        for e in events {
            if matches!(e.kind, EventKind::Clicked)
                && let Some(name) = e.name.strip_prefix("pvp:")
            {
                if self.pvp.practicing() {
                    self.practice_action(name, assets, scene)?;
                    return Ok(true);
                }
                if name == "practice" && self.pvp.showing_panel() && self.pvp.room.is_none()
                    && !self.pvp.blocked()
                {
                    // A306CA…A30759，练习房仅凭末字节进入独立流程，地图在本机选择。
                    self.send_pvp(Command::Create {
                        title: 0,
                        name: assets.strings.getStr(13052)?.into(),
                        map: 0,
                        password: String::new(),
                        practice: true,
                    })?;
                    return Ok(true);
                }
            }
            if let Some(number) = e.name.strip_prefix("game-window:pvp:channel:")
                && matches!(e.kind, EventKind::Clicked)
            {
                if self.pvp.rules.is_none() {
                    self.pvp_origin = self.state.channel.as_ref().map(|c| c.number);
                }
                self.pvp_channel = Some(number.parse()?);
                self.send(Request::Return)?;
                return Ok(true);
            }
            if e.name == "pvp:survival-info" && matches!(e.kind, EventKind::Clicked) {
                self.key_state("End", true);
                self.key_state("End", false);
                return Ok(true);
            }
            if e.name == "pvp:request-fight" && matches!(e.kind, EventKind::Clicked) {
                self.request_fight(scene)?;
                return Ok(true);
            }
            if !self.pvp.showing_panel() {
                continue;
            }
            let Some(name) = e.name.strip_prefix("pvp:") else {
                continue;
            };
            match &e.kind {
                EventKind::Clicked if name == "invite" => {
                    self.open_pvp_invites(assets)?;
                    return Ok(true);
                }
                EventKind::ValueChanged(n) if name == "invite-scroll" => {
                    if let Some(window) = &mut self.pvp.invite {
                        window.first = (*n).max(0) as usize;
                        self.dirty = true;
                    }
                    return Ok(true);
                }
                EventKind::Clicked
                    if name == "create" && self.pvp.room.is_none() && self.pvp.form.is_none() =>
                {
                    // A2EC20 相对打开时的光标放置窗口。CF8B10、A2EC92 抽取十六个预设标题之一。
                    let [x, y] = scene.pointer.unwrap_or([320, 240]);
                    let view = scene.screen_view();
                    // popup_frame 在 17×6 的正文外还绘制左右各 12 的标题、上方 25 的
                    // 标题边和下方 11 的底边。宽屏最右侧打开时也要完整保留关闭按钮。
                    let position = if scene.right_offset() == 0 {
                        [(x - 102).clamp(0, 640 - 204), (y - 39).clamp(0, 480 - 78)]
                    } else {
                        [
                            (x - 102).clamp(view.left + 12, view.left + view.width - 204 - 12),
                            (y - 39).clamp(25, panel_bottom(scene) - 78 - 11),
                        ]
                    };
                    let presets = (0..PRESET_COUNT)
                        .map(|i| Ok(assets.strings.getStr(PRESET_START + i as i32)?.to_owned()))
                        .collect::<Result<Vec<_>>>()?;
                    let title = presets[rand::random_range(0..presets.len())].clone();
                    self.pvp.form = Some(Form {
                        title,
                        presets,
                        position,
                        ..Default::default()
                    });
                    self.pvp.focus_form = true;
                    self.dirty = true;
                    return Ok(true);
                }
                EventKind::Selection(n) if name == "title" => {
                    if let Some(form) = &mut self.pvp.form
                        && let Some(text) = form.presets.get(*n as usize)
                    {
                        form.title.clone_from(text);
                    }
                }
                EventKind::TextChanged(value) | EventKind::Submitted(value)
                    if self.pvp.editing() =>
                {
                    let form = self.pvp.form.as_mut().unwrap();
                    if name == "title" {
                        form.title.clone_from(value);
                    } else if name == "password" {
                        form.password.clone_from(value);
                    }
                    if matches!(e.kind, EventKind::Submitted(_)) {
                        self.submit_pvp_form(assets)?;
                        return Ok(true);
                    }
                }
                EventKind::Clicked if name == "confirm" && self.pvp.editing() => {
                    self.submit_pvp_form(assets)?;
                    return Ok(true);
                }
                EventKind::Clicked => {
                    self.pvp_action(name)?;
                    return Ok(true);
                }
                _ => {}
            }
        }
        Ok(self.pvp.blocked())
    }
    /// A2E95C…A2EA95 编辑框提交和确认按钮共用空标题、百分号检查及预设编号。
    fn submit_pvp_form(&mut self, assets: &Assets) -> Result<()> {
        let form = self.pvp.form.as_ref().context("missing PVP form")?;
        let password = form.password.clone();
        if !password.is_empty() && dnf_protocol::name_bytes(&password).map_or(true, |b| b.len() > 8)
        {
            return Ok(());
        }
        if let Some(room) = form.join {
            return self.send_pvp(Command::Join { room, password });
        }
        let title = form
            .presets
            .iter()
            .position(|t| t == &form.title)
            .map_or(0, |i| i as u8 + 1);
        if title == 0 {
            let error = if form.title.is_empty() {
                Some(1134)
            } else if form.title.contains('%') {
                Some(1135)
            } else {
                None
            };
            if let Some(id) = error {
                self.state.modal = Some(Modal::Notice {
                    message: assets.strings.getStr(id)?.into(),
                });
                self.dirty = true;
                return Ok(());
            }
            if dnf_protocol::name_bytes(&form.title).map_or(true, |b| b.len() > 29) {
                return Ok(());
            }
        }
        self.send_pvp(Command::Create {
            title,
            name: form.title.clone(),
            map: 0,
            password,
            practice: false,
        })
    }
    /// 只发送当前席位有权请求的操作，所有变更都等服务器通知。
    pub(super) fn pvp_action(&mut self, name: &str) -> Result<()> {
        self.dirty = true;
        if self.state.pending {
            return Ok(());
        }
        if self.pvp.confirmation.is_some() {
            return self.pvp_confirm_action(name);
        }
        if self.pvp.invite.is_some() {
            return self.pvp_invite_action(name);
        }
        let menu_open = std::mem::take(&mut self.pvp.team_menu);
        if self.pvp.form.is_some() {
            if matches!(name, "close" | "form-close") {
                self.pvp.form = None;
            }
        } else if let Some(room) = self.pvp.current() {
            if self.pvp.result.is_some() {
                return Ok(());
            }
            let local = self.active.as_ref().context("missing actor")?.actor_id;
            let i = room.seat(local).context("missing PVP seat")?;
            let host = room.state.host == i as u8;
            if menu_open {
                if let Some(n) = name.strip_prefix("side:") {
                    let side = n.parse::<u8>()?;
                    let s = room.seats.changes[i];
                    if side != s.team && sides(room, s.seat).iter().any(|&(v, _)| v == side) {
                        self.send_pvp(Command::Seat(s.seat, side))?;
                    }
                }
                return Ok(());
            }
            if let Some(mut picker) = self.pvp.picker {
                let count = self.pvp.rules.as_ref().unwrap().order.len();
                match name {
                    "close" => self.pvp.picker = None,
                    "map-confirm" if host => {
                        // A99523…A9953E 练习选择只写本地房间，普通房才发送 62。
                        if let Some(panel) = &mut self.pvp.practice {
                            panel.select_map(picker.choice);
                        } else {
                            self.send_pvp(Command::Map(picker.choice as u16))?;
                        }
                        self.pvp.picker = None;
                    }
                    _ => {
                        picker.navigate(name, count)?;
                        self.pvp.picker = Some(picker);
                    }
                }
                return Ok(());
            }
            match name {
                "close" => self.send_pvp(Command::Seat(i as u8, CLOSED))?,
                "ready" if !room.seats.changes[i].observer()
                    && (!host || room.check_start(&self.pvp.ready).is_ok()) => {
                    self.send_pvp(Command::Ready(host || !self.pvp.ready[i]))?;
                }
                "sides" => self.pvp.team_menu = true,
                "map" if host => self.pvp.picker = Some(MapPicker::new(room.state.map as usize)),
                "solo" if host => self.send_pvp(Command::Mode(0))?,
                "team" if host => self.send_pvp(Command::Mode(1))?,
                "relay" if host => self.send_pvp(Command::Mode(2))?,
                "survival" if host => self.send_pvp(Command::Mode(3))?,
                "team-survival" if host => self.send_pvp(Command::Mode(4))?,
                _ => {
                    if let Some(n) = name.strip_prefix("seat:") {
                        if host && let Some(s) = room.seats.changes.get(n.parse::<usize>()?)
                            && s.actor == EMPTY
                        {
                            match s.team {
                                CLOSED => self.send_pvp(Command::Seat(s.seat, OPEN))?,
                                OPEN if occupancy(room).1 > 2 => self.send_pvp(Command::Seat(s.seat, CLOSED))?,
                                _ => {}
                            }
                        }
                    } else if let Some(n) = name.strip_prefix("kick:")
                        && host
                    {
                        if let Some(seat) = room.seats.changes.get(n.parse::<usize>()?)
                            && seat.actor != EMPTY && seat.actor != local
                            && self.party.characters.contains_key(&seat.actor)
                        {
                            self.pvp.confirmation = Some(Confirmation::Kick {
                                room: room.state.room, actor: seat.actor,
                            });
                        }
                    }
                }
            }
        } else {
            match name {
                "close" => {
                    self.pvp_channel = self.pvp_origin.take();
                    self.channels.open_after_roster = self.pvp_channel.is_none();
                    self.send(Request::Return)?;
                }
                "quick" => self.send_pvp(Command::Quick(0))?,
                "prev" => self.pvp.page = self.pvp.page.saturating_sub(1),
                "next" if (self.pvp.page + 1) * PAGE < self.pvp.rooms.len() => self.pvp.page += 1,
                _ => {
                    if let Some(id) = name.strip_prefix("join:") {
                        let room = id.parse()?;
                        if let Some(target) = self.pvp.rooms.iter().find(|v| v.state.room == room)
                            && let Some(host) = target.seats.changes.get(usize::from(target.state.host))
                        {
                            self.pvp.confirmation = Some(Confirmation::Join {
                                room, host: host.actor,
                            });
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

/// A48CED…A48E51 分、秒的前导位留空，最后两位分别是百毫秒和十毫秒。
fn time_digits(ms: u32) -> [Option<i32>; 8] {
    let ms = ms as i32;
    let minutes = ms / 60000;
    let seconds = ms / 1000 % 60;
    [
        (minutes > 10).then_some(minutes / 10),
        (minutes > 0).then_some(minutes % 10),
        (minutes > 0).then_some(10),
        (minutes > 0 || seconds >= 10).then_some(seconds / 10),
        (minutes > 0 || seconds > 0).then_some(seconds % 10),
        (minutes > 0 || seconds > 0).then_some(11),
        Some(ms / 100 % 10),
        Some(ms / 10 % 10),
    ]
}

/// 保留选中、按下与禁用帧，静态房间行也使用相同的命中入口。
fn button(
    scene: &mut Scene,
    assets: &mut Assets,
    name: &str,
    path: &str,
    n: i32,
    pos: [i32; 2],
    animated: bool,
) -> Result<()> {
    let frames = if animated {
        [n, n + 1, n + 2, n]
    } else {
        [n; 4]
    };
    frame_button(scene, assets, name, path, frames, pos)
}
/// 原图中选中帧与悬停帧未必连续，按控件构造时传入的顺序绑定。
fn frame_button(
    scene: &mut Scene,
    assets: &mut Assets,
    name: &str,
    path: &str,
    frames: [i32; 4],
    pos: [i32; 2],
) -> Result<()> {
    scene.add_control(
        Control::new(
            format!("pvp:{name}"),
            pos,
            P::Button(Button {
                path: path.into(),
                frames,
            }),
        )?,
        assets,
    )?;
    Ok(())
}
impl CharacterFlow {
    /// 同一时刻仅建立列表、建房、房内或结果中的一个模态层。
    pub(super) fn draw_pvp(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
    ) -> Result<()> {
        let Some(rules) = &self.pvp.rules else {
            return Ok(());
        };
        let Some(local) = self.active.as_ref().map(|a| a.actor_id) else {
            return Ok(());
        };
        if self.pvp.in_battle() && self.pvp.result.is_none() {
            let d = self.dungeon.as_ref().context("missing PVP battle")?;
            let room = d.pvp_room().context("missing PVP seats")?;
            if room.state.mode == 4 && d.pvp_started() {
                let [left, top] = scene.touch_pvp_counter
                    .map_or([418 + scene.right_offset(), 71], |[x, y, ..]| [x, y]);
                layout::image(scene, assets, "pvp-teams", DEATHMATCH, 0, [left, top])?;
                for group in [0, 1] {
                    let Some(seat) = room
                        .seats
                        .changes
                        .iter()
                        .find(|s| s.actor != EMPTY && s.group() == Some(group))
                    else {
                        continue;
                    };
                    let own = room.group(local) == Some(group);
                    for index in 0..i32::from(d.pvp_indicator(seat.seat).unwrap_or_default()) {
                        // A4146E 按本机组号决定余命方向，观察席的组号为 2。
                        let (frame, x) = if own {
                            (1, 509 - index * 9)
                        } else {
                            (2, 543 + index * 9)
                        };
                        layout::image(
                            scene,
                            assets,
                            &format!("pvp-team-count-{group}-{index}"),
                            DEATHMATCH,
                            frame,
                            [left + x - 418, top + (89 - 71)],
                        )?;
                    }
                }
            }
            if let Some((x, limit)) = d.survival_panel()
                && (!scene.touch_controls || scene.touch_pvp_info.is_some())
            {
                let folded = x == 614 || scene.touch_pvp_revival.is_some();
                // 保留 A414C0 的开合行程，收起时只在实际右边缘露出页签。
                let [x, top] = scene.touch_pvp_info.unwrap_or([x + scene.right_offset(), 111]);
                layout::image(scene, assets, "pvp-info", DEATHMATCH, 3, [x, top])?;
                // 仅 Info 页签接收触点，复用 End 的防连按和开合动画，不穿透模态窗口。
                if scene.touch_pvp_info.is_some() && scene.modal_start == 0 {
                    let [w, h] = crate::dungeon::pvp::SURVIVAL_TAB;
                    scene.touch_button(assets, "pvp:survival-info", [x, top, w, h])?;
                }
                if !folded {
                    let label = assets
                        .strings
                        .getStr(6540)?
                        .replace("%d", &limit.to_string());
                    layout::text(
                        scene,
                        assets,
                        font,
                        "pvp-limit",
                        &label,
                        [x + 37, top + (284 - 111), 159, 16],
                        [255; 4],
                    )?;
                    for s in room
                        .seats
                        .changes
                        .iter()
                        .filter(|s| s.actor != EMPTY && s.team <= 2)
                    {
                        let Some(who) = self.party.characters.get(&s.actor) else {
                            continue;
                        };
                        let n = s.seat;
                        let (kills, deaths) =
                            d.survival_record(n).context("invalid survival seat")?;
                        let y = top + (124 - 111) + 19 * i32::from(n);
                        party::PartyUi::face(
                            scene,
                            assets,
                            who,
                            &format!("pvp-info-face-{n}"),
                            [x + 37, y - 2, 15, 14],
                            true,
                        )?;
                        let kill = assets
                            .strings
                            .getStr(6542)?
                            .replace("%d", &kills.to_string());
                        let death = assets
                            .strings
                            .getStr(6543)?
                            .replace("%d", &deaths.to_string());
                        // 中文击败和死亡词条宽于原预留列，按字宽向左扩展，避免数字被省略。
                        let dw = font.width(&death)?;
                        let kw = font.width(&kill)?;
                        let right = assets.sprite(DEATHMATCH, 3)?.width as i32;
                        let dx_death = 160.min(right - dw);
                        let dx_kill = 130.min(dx_death - kw);
                        for (field, value, dx, width) in [
                            ("name", &who.name, 59, (dx_kill - 59).max(0)),
                            ("kills", &kill, dx_kill, kw),
                            ("deaths", &death, dx_death, dw),
                        ] {
                            layout::text(
                                scene,
                                assets,
                                font,
                                &format!("pvp-info-{field}-{n}"),
                                value,
                                [x + dx, y, width, 16],
                                [255; 4],
                            )?;
                        }
                    }
                }
            }
            if d.pvp_waiting() {
                let seat = room.seat(local).context("missing PVP reserve")? as u8;
                let registered = d.pvp_registered(seat);
                let prompt = assets.strings.getStr(if registered { 4114 } else { 4113 })?;
                // 沿用原申请和取消词条，触屏只把键名换成 6010「普通攻击」。
                let prompt = if scene.touch_controls {
                    prompt.replace("空格", assets.strings.getStr(6010)?)
                } else {
                    prompt.to_owned()
                };
                let [x, y, width, line] = [0, 355, 640, 16];
                crate::dialog::centered(
                    scene,
                    assets,
                    font,
                    "pvp-volunteer",
                    &prompt,
                    [x, y, width, line],
                )?;
                if scene.touch_controls && scene.modal_start == 0 {
                    // 申请图和说明两行共用点击区，不覆盖下面的五秒警告和快捷物品栏。
                    let w = font.width(&prompt)?;
                    scene.touch_button(assets, "pvp:request-fight",
                        [x + (width - w) / 2, y - line, w, line * 2])?;
                }
                if registered {
                    let cancel = assets.strings.getStr(4115)?.to_owned();
                    crate::dialog::centered(
                        scene,
                        assets,
                        font,
                        "pvp-cancel",
                        &cancel,
                        [0, 372, 640, 16],
                    )?;
                }
            }
            if matches!(room.state.mode, 3 | 4) {
                if let Some(digit) = d.pvp_revive_digit() {
                    layout::image(
                        scene,
                        assets,
                        "pvp-revival",
                        "interface/countdown.img",
                        digit + 2,
                        scene.touch_pvp_revival.unwrap_or([282, 116]),
                    )?;
                }
            } else if let Some(ms) = d.pvp_remaining() {
                // 时钟背景使用 640 × 480 原画布，按可见图像的裁剪偏移平移整组数字。
                let [dx, dy] = if let Some([x, y, ..]) = scene.touch_pvp_counter {
                    let [tx, ty] = assets.sprite(TIME, 12)?.trim;
                    [x - tx, y - ty]
                } else {
                    [scene.right_offset(), 0]
                };
                layout::image(scene, assets, "pvp-clock", TIME, 12, [dx, dy])?;
                for (slot, frame) in time_digits(ms).into_iter().enumerate() {
                    if let Some(frame) = frame {
                        layout::image(
                            scene,
                            assets,
                            &format!("pvp-time-{slot}"),
                            TIME,
                            frame,
                            [dx + 506 + slot as i32 * 16, dy + 366],
                        )?;
                    }
                }
            }
            if let Some(clock) = d.pvp_count() {
                let id = scene.add_control(
                    Control::new(
                        "pvp-start-count",
                        [320, 240],
                        P::Animation {
                            path: crate::dungeon::pvp::COUNT_PATH.into(),
                        },
                    )?,
                    assets,
                )?;
                scene.sync_game_animation(id, clock, false, 1.0)?;
            }
            if self.pvp.practicing() {
                self.draw_practice_panel(scene, assets, font, rules)?;
            }
            return Ok(());
        }
        if self.pvp.result.is_some() {
            scene.begin_modal();
        }
        if let Some(prompt) = self.pvp.confirmation {
            if let Some(room) = self.pvp.current() {
                self.draw_waiting_room(scene, assets, font, room, room.seat(local).context("missing PVP seat")?, rules)?;
            } else {
                self.draw_room_list(scene, assets, font)?;
            }
            scene.begin_modal();
            return self.draw_confirmation(prompt, scene, assets, font);
        }
        if let Some(form) = &self.pvp.form {
            self.draw_room_list(scene, assets, font)?;
            scene.begin_modal();
            form.draw(scene, assets, font)?;
        } else if let Some(room) = self
            .dungeon
            .as_ref()
            .and_then(DungeonScene::pvp_result_room)
            .or_else(|| self.pvp.current())
        {
            let i = room.seat(local).context("missing room seat")?;
            if let Some(result) = &self.pvp.result {
                let age = self
                    .dungeon
                    .as_ref()
                    .context("missing PVP result clock")?
                    .pvp_result_age();
                let banner = match room.seats.changes.get(usize::from(result.winner)) {
                    None => 106,
                    Some(seat) if matches!(room.state.mode, 1 | 2 | 4) => {
                        if seat.team == 1 {
                            110
                        } else {
                            112
                        }
                    }
                    Some(seat) if room.enemies(local, seat.actor) => 108,
                    _ => 104,
                };
                use crate::dungeon::pvp::result_time as time;
                let observer = room.seats.changes[i].team > 2;
                if (time::BANNER..time::DIM).contains(&age) {
                    if !observer || !matches!(room.state.mode, 0 | 3) || result.winner == OPEN {
                        draw_banner(scene, assets, banner, age - time::BANNER, room, result)?;
                    }
                }
                let end = if observer {
                    time::OBSERVER_END
                } else {
                    time::END
                };
                if (time::DIM..end).contains(&age) {
                    let dim = layout::image(scene, assets, "pvp-dim", RESULT_IMG, 35, [0, 0])?;
                    scene.set_alpha(
                        dim,
                        ((age - time::DIM).min(end - age).min(500) * 220 / 500) as u8,
                    )?;
                }
                if (time::SCORE..if observer { end } else { time::REWARD }).contains(&age) {
                    let t = if observer {
                        age - time::SCORE
                    } else {
                        (age - time::SCORE).min(time::REWARD - age)
                    };
                    self.draw_score(scene, assets, font, room, result, t, i)?;
                }
                if !observer && (time::REWARD..end).contains(&age) {
                    draw_reward(
                        scene,
                        assets,
                        font,
                        result,
                        self.game_ui.data.progress.as_ref().context("missing PVP progress")?.win_points,
                        if result.winner == OPEN {
                            106
                        } else if room
                            .seats
                            .changes
                            .get(usize::from(result.winner))
                            .is_some_and(|s| room.enemies(local, s.actor))
                        {
                            108
                        } else {
                            104
                        },
                        (age - time::REWARD).min(end - age),
                    )?;
                }
            } else if room.practice() {
                self.draw_practice_panel(scene, assets, font, rules)?;
            } else {
                self.draw_waiting_room(scene, assets, font, room, i, rules)?;
            }
        } else {
            self.draw_room_list(scene, assets, font)?;
        }
        Ok(())
    }
    /// A307B0 把三段底图铺在屏幕右侧，房间行的交互范围由 A2F970 给出。
    fn draw_room_list(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
    ) -> Result<()> {
        let dx = scene.right_offset();
        // 宽屏标题与频道条并排。保留十二个房间和原按钮，用中段可平铺区域吸收底栏高度变化。
        let top = if dx == 0 { 26 } else { 0 };
        let footer = assets.sprite(ROW, 2)?.canvas[1];
        let end = if dx == 0 { 379 + footer } else { panel_bottom(scene).min(379 - 26 + footer) };
        let body_top = top + 38;
        let body_height = end - footer - body_top;
        let shift = end - footer - 379;
        let first = layout::image(scene, assets, "pvp-header", ROW, 0, [LIST_X, top])?;
        let body = layout::image(scene, assets, "pvp-list", ROW, 1, [LIST_X, body_top])?;
        scene.set_image_tiling(body, [274, body_height])?;
        // 目录第 2 帧右下按原 MP 球挖空。宽屏时直接延续第 1 帧相同的半透明底色和左边框，
        // 不在缺口上叠第二份透明色，按钮仍按原本的四态图独立绘制。
        let tail = layout::image(scene, assets, "pvp-footer", ROW, if dx == 0 { 2 } else { 1 }, [LIST_X, end - footer])?;
        if dx != 0 {
            scene.set_image_tiling(tail, [274, footer])?;
        }
        let title = assets.strings.getStr(25028)?.to_owned();
        layout::text(
            scene,
            assets,
            font,
            "pvp-title",
            &title,
            [437, top + 17, 180, 16],
            [131, 197, 211, 255],
        )?;
        for (index, room) in self
            .pvp
            .rooms
            .iter()
            .skip(PAGE * self.pvp.page)
            .take(PAGE)
            .enumerate()
        {
            // 原中段 315 像素扣除前后 27 像素，余下的 288 像素平分为十二行。
            let dy = body_top + 9 + index as i32 * (body_height - 27) / PAGE as i32;
            let id = room.state.room;
            let waiting = room.state.state == 1;
            button(
                scene,
                assets,
                &format!("join:{id}"),
                COMMUNITY,
                21,
                [384, dy],
                false,
            )?;
            let color = if waiting {
                [180, 203, 217, 255]
            } else {
                [128, 128, 128, 255]
            };
            layout::text(
                scene,
                assets,
                font,
                &format!("pvp-id-{id}"),
                &id.to_string(),
                [389, dy + 3, 32, 16],
                [255; 4],
            )?;
            layout::text(
                scene,
                assets,
                font,
                &format!("pvp-room-{id}"),
                &room_title(room, assets)?,
                [423, dy + 4, 93, 16],
                color,
            )?;
            let mode = usize::from(room.state.mode);
            let frames = if waiting {
                [313, 314, 315, 322, 324]
            } else {
                [317, 318, 319, 323, 325]
            };
            if let Some(&icon) = frames.get(mode) {
                layout::image(
                    scene,
                    assets,
                    &format!("pvp-kind-{id}"),
                    COMMUNITY,
                    icon,
                    [600, dy],
                )?;
            }
            if room.password {
                layout::image(
                    scene,
                    assets,
                    &format!("pvp-key-{id}"),
                    COMMUNITY,
                    if waiting { 316 } else { 320 },
                    [584, dy + 2],
                )?;
            }
            let (count, cap) = occupancy(room);
            layout::text(
                scene,
                assets,
                font,
                &format!("pvp-count-{id}"),
                &format!("{count}/{cap}"),
                [516, dy + 4, 66, 16],
                [198, 198, 198, 255],
            )?;
        }
        button(scene, assets, "prev", layout::COMMON, 34, [463, 365 + shift], true)?;
        button(scene, assets, "next", layout::COMMON, 38, [524, 365 + shift], true)?;
        crate::dialog::centered(
            scene,
            assets,
            font,
            "pvp-page",
            &(self.pvp.page + 1).to_string(),
            [477, 363 + shift, 47, 16],
        )?;
        for (name, key, [x, y]) in [
            ("quick", 21150, [444, 385]),
            ("create", 21151, [501, 385]),
            ("practice", 21152, [444, 410]),
            ("close", 21153, [501, 411]),
        ] {
            layout::numbered_button(scene, assets, font, &format!("pvp:{name}"), key, [x, y + shift], 12)?;
        }
        // A2FA91..A2FAAC 的本体为 280×400。页脚图会超出本体，按钮按自己的区域命中。
        scene.align_right_from(first.index());
        let rect = if dx == 0 { [LIST_X, 26, 280, 400] } else { [LIST_X + dx, top, 274, end - top] };
        scene.register_fixed_panel(first, self.pvp.page as u64, rect)
    }
    /// A98156、A981B6 与 A9A2E7 共用固定房间底图、八席行距和模式槽。
    fn draw_waiting_room(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        room: &PvpRoomInfo,
        i: usize,
        rules: &Rules,
    ) -> Result<()> {
        let host = room.state.host as usize == i;
        let dx = scene.right_offset();
        let [width, height] = assets.sprite(IMG, 0)?.canvas;
        // PVP.img[0] 的纸页到 350 行，底部操作框到 420 行，再往下是旧快捷栏的遮罩。
        // 只缩纸页和预览底图。每个席位按行边界重新分配，保留文字、头像和按钮的原尺寸。
        let bottom = if dx == 0 { 420 } else { panel_bottom(scene).min(420) };
        let shift = bottom - 420;
        let scale = (350 + shift) as f32 / 350.;
        let row_y = |y: i32| (y * (350 + shift) + 175) / 350;
        let first = layout::image(scene, assets, "pvp-room", IMG, 0, [WAIT_X, 0])?;
        if dx != 0 {
            scene.set_image_scale(first, [0; 2], [1., scale])?;
            scene.set_image_clip(first, Some([0, 0, width, 350 + shift]))?;
            // 第 0 帧退出与准备按钮之间的 42..74 列是不透明木纹，418、419 行保留了
            // 下边框。先在原蓝球凹口后面续接同一高度的条带，再叠回按钮孔和边角。
            for x in (196..crate::town::VIEW_WIDTH - WAIT_X).step_by(32) {
                let fill = layout::image(scene, assets, &format!("pvp-room-strip-{x}"), IMG, 0,
                    [WAIT_X + x - 42, shift])?;
                scene.set_image_clip(fill, Some([42, 388, 32.min(crate::town::VIEW_WIDTH - WAIT_X - x), 32]))?;
            }
            let footer = layout::image(scene, assets, "pvp-room-footer", IMG, 0, [WAIT_X, shift])?;
            scene.set_image_clip(footer, Some([0, 350, width, 420 - 350]))?;
        }
        let (count, cap) = occupancy(room);
        let title = format!("{} ({count}/{cap})", room_title(room, assets)?);
        layout::text(
            scene,
            assets,
            font,
            "pvp-room-title",
            &title,
            [413, row_y(36) - 8, 210, 16],
            [192, 232, 240, 255],
        )?;
        let map = rules
            .order
            .get(room.state.map as usize)
            .context("invalid PVP map index")?;
        let preview = layout::image(
            scene,
            assets,
            "pvp-choice",
            IMG,
            rules.maps[map][0],
            [388, row_y(57)],
        )?;
        if shift != 0 {
            scene.set_image_scale(preview, [0; 2], [1., scale])?;
        }
        let change_map = [458, row_y(124) - 10];
        if host {
            button(scene, assets, "map", IMG, 68, change_map, true)?;
        } else {
            layout::image(scene, assets, "pvp-map", IMG, 70, change_map)?;
        }
        // A973B0…A974FF 本人、同组优先，其余席位按原席号排列，包含空席和关闭席。
        let mine = room.seats.changes[i];
        let mut order = room.seats.changes.iter().collect::<Vec<_>>();
        order.sort_by_key(|s| {
            if s.seat == mine.seat {
                0
            } else if s.actor != EMPTY && s.group() == mine.group() {
                1
            } else {
                2
            }
        });
        for (row, s) in order.into_iter().enumerate() {
            let j = s.seat;
            let start = 141 + row as i32 * 22;
            let y = row_y(start);
            // A976A0 按显示行命中，A9B77D 按实际席号操作。空位不绘制选队下拉框的暗态帧。
            if host && j != room.state.host && (s.actor != EMPTY || s.team == CLOSED || cap > 2) {
                let action = if s.actor == EMPTY { "seat" } else { "kick" };
                let id = scene.add_control(
                    Control::new(
                        format!("pvp:{action}:{j}"),
                        [386, y],
                        P::Button(Button { path: IMG.into(), frames: [-1; 4] }),
                    )?,
                    assets,
                )?;
                scene.set_size(id, [230, row_y(start + 22) - y])?;
            }
            if s.actor == EMPTY {
                if s.team == CLOSED {
                    layout::image(scene, assets, &format!("pvp-closed-seat-{j}"), IMG, 19, [386, y])?;
                }
                continue;
            }
            let icon = match s.team {
                1 => 8,
                2 => 9,
                // A98492 取 106944C 的眼睛图标。两种观察席在成员列表共用帧 11。
                _ if s.observer() => 11,
                _ => 100 + 2 * i32::from(j),
            };
            layout::image(scene, assets, &format!("pvp-icon-{j}"), IMG, icon, [544, y + 2])?;
            if let Some(who) = self.party.characters.get(&s.actor) {
                party::PartyUi::face(
                    scene,
                    assets,
                    who,
                    &format!("pvp-seat-face-{j}"),
                    [386, y, 16, 16],
                    true,
                )?;
                for (field, text, x, w) in [
                    ("level", who.level.to_string(), 437, 21),
                    ("name", who.name.clone(), 458, 84),
                ] {
                    layout::text(
                        scene,
                        assets,
                        font,
                        &format!("pvp-{field}-{j}"),
                        &text,
                        [x, y, w, 16],
                        [9, 31, 43, 255],
                    )?;
                }
            }
            let (frame, pos) = if j == room.state.host {
                (38, [587, y - 2])
            } else if !s.observer() && self.pvp.ready[j as usize] {
                (17, [584, y - 4])
            } else {
                (18, [587, y])
            };
            layout::image(scene, assets, &format!("pvp-status-{j}"), IMG, frame, pos)?;
        }
        button(scene, assets, "invite", IMG, 46, [482, row_y(331) - 10], true)?;
        // 原版普通房间只显示中间三项，保留项目已有生存战入口在两侧。
        for (mode, (key, x, off, on, over, down)) in [
            ("solo", 427, 20, 21, 22, 23),
            ("team", 481, 24, 25, 26, 27),
            ("relay", 535, 118, 119, 120, 121),
            ("survival", 373, 125, 126, 127, 128),
            ("team-survival", 589, 132, 131, 130, 129),
        ]
        .into_iter()
        .enumerate()
        {
            let pos = [x, 364 + shift];
            let selected = mode == usize::from(room.state.mode);
            if host && !selected {
                frame_button(scene, assets, key, IMG, [off, over, down, off], pos)?;
            } else {
                layout::image(
                    scene,
                    assets,
                    &format!("mode-{key}"),
                    IMG,
                    if selected { on } else { off },
                    pos,
                )?;
            }
        }
        button(scene, assets, "close", IMG, 1, [384, 389 + shift], true)?;
        // A97BD7 使用和实际开局相同的检查，只有本人行显示换队箭头。
        button(scene, assets, "sides", IMG, 4, [567, row_y(141) + 1], true)?;
        let waiting = host && room.check_start(&self.pvp.ready).is_err();
        let frames = if waiting || (!host && self.pvp.ready[i]) {
            [29, 30, 31, 28]
        } else if host {
            [35, 36, 37, 28]
        } else {
            [32, 33, 34, 28]
        };
        if room.seats.changes[i].team <= 2 && !waiting {
            frame_button(scene, assets, "ready", IMG, frames, [446, 387 + shift])?;
        } else {
            layout::image(scene, assets, "pvp-wait", IMG, 28, [446, 387 + shift])?;
        }
        scene.align_right_from(first.index());
        // 退房、换房或房主交接后，不能把上一席的按下沿交给新房间。
        let generation = (u64::from(room.state.room) << 32)
            | (u64::from(room.state.host) << 16)
            | u64::from(mine.actor);
        let rect = if dx == 0 { [WAIT_X, 0, width, height] } else {
            [WAIT_X + dx, 0, crate::town::VIEW_WIDTH - WAIT_X, bottom]
        };
        scene.register_fixed_panel(first, generation, rect)?;
        if self.pvp.team_menu {
            scene.begin_modal();
            let options = sides(room, mine.seat);
            let frame = if options.len() == 3 { 75 } else { 7 };
            let menu = [542 + dx, row_y(141) + 14];
            let bg = layout::image(scene, assets, "pvp-side-list", IMG, frame, menu)?;
            for (row, (side, frames)) in options.into_iter().enumerate() {
                frame_button(scene, assets, &format!("side:{side}"), IMG, frames, [menu[0] + 2, menu[1] + 2 + row as i32 * 13])?;
            }
            let [w, h] = assets.sprite(IMG, frame)?.canvas;
            scene.register_window(bg, u64::from(mine.actor), [menu[0], menu[1], w, h], [0; 4], true)?;
        }
        if let Some(window) = &self.pvp.invite {
            self.draw_pvp_invites(scene, assets, font, window)?;
        }
        self.draw_map_picker(scene, assets, font, rules)
    }

    /// 普通房和练习共用四格选图窗口，A98662 和 A988A8 取同一张 PVP.img 第 72 帧。
    fn draw_map_picker(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        rules: &Rules,
    ) -> Result<()> {
        if let Some(MapPicker { choice, page }) = self.pvp.picker {
            scene.begin_modal();
            let picker = layout::image(scene, assets, "pvp-map-window", IMG, 72, [382, 127])?;
            for (index, map) in rules.order.iter().enumerate().skip(page * 4).take(4) {
                let x = 389 + 116 * (index % 2) as i32;
                let y = 136 + 90 * (index % 4 / 2) as i32;
                layout::image(
                    scene,
                    assets,
                    &format!("pvp-border-{index}"),
                    IMG,
                    if index == choice { 74 } else { 73 },
                    [x - 3, y - 4],
                )?;
                button(
                    scene,
                    assets,
                    &format!("choice:{index}"),
                    IMG,
                    rules.maps[map][1],
                    [x, y],
                    false,
                )?;
            }
            button(scene, assets, "map-prev", IMG, 62, [472, 307], true)?;
            button(scene, assets, "map-next", IMG, 65, [520, 307], true)?;
            button(scene, assets, "map-confirm", IMG, 49, [561, 313], true)?;
            let label = format!("{}/{}", page + 1, rules.order.len().div_ceil(4));
            layout::text(
                scene,
                assets,
                font,
                "pvp-map-page",
                &label,
                [494, 308, 28, 16],
                [105, 255, 205, 255],
            )?;
            scene.align_right_from(picker.index());
        }
        Ok(())
    }
}
/// A9A474、A9A5AE 的帧表 1069430、1069454。个人战首项按 A9BCCD 使用本席的颜色。
fn sides(room: &PvpRoomInfo, seat: u8) -> Vec<(u8, [i32; 4])> {
    if matches!(room.state.mode, 1 | 2 | 4) {
        vec![(1, [12, 8, 8, 12]), (2, [13, 9, 9, 13]), (3, [15, 11, 11, 15])]
    } else {
        let n = 100 + 2 * i32::from(seat);
        vec![(0, [n, n + 1, n, n]), (4, [15, 11, 11, 15])]
    }
}

/// 名单和房间标题按相同的已入席人数及未封闭席位计数。
fn occupancy(room: &PvpRoomInfo) -> (usize, usize) {
    let seats = &room.seats.changes;
    (
        seats.iter().filter(|s| s.actor != EMPTY).count(),
        seats.iter().filter(|s| s.team != CLOSED).count(),
    )
}

const RESULT_IMG: &str = "interface/pvp_result.img";
/// A9C7D0 和 A9F107 先画胜负，再由阶段 3 保持、阶段 4 淡出。
fn draw_banner(
    scene: &mut Scene,
    assets: &mut Assets,
    banner: i32,
    age: i32,
    room: &PvpRoomInfo,
    result: &PvpResult,
) -> Result<()> {
    let mode = room.state.mode;
    let alpha = if age < 750 {
        age.min(420) * 255 / 420
    } else {
        (1450 - age).clamp(0, 200) * 255 / 200
    };
    let team = matches!(mode, 1 | 2);
    let survival = mode == 4;
    if !team {
        // 第 86 帧是通栏底色。只有底色随视口展开，胜负字样仍按原尺寸居中。
        let mut scale = [1.; 2];
        let [left, _] = scene.screen_view().fill(&mut scale);
        let strip = layout::image(
            scene,
            assets,
            "pvp-strip",
            RESULT_IMG,
            86,
            [left, if survival { -42 } else { 0 }],
        )?;
        if scale[0] != 1. {
            scene.set_image_scale(strip, [0; 2], scale)?;
        }
        scene.set_alpha(strip, alpha.min(90) as u8)?;
    }
    if survival && banner != 106 {
        let red = banner == 110;
        let name = if red { 80 } else { 82 };
        for (key, n, pos) in [
            ("winner", name, [-239 + 366 * age.min(700) / 700, 137]),
            ("victory", 78, [640 - 470 * age.min(700) / 700, 173]),
            ("kills", 101, [84, 260]),
        ] {
            let id = layout::image(scene, assets, &format!("pvp-{key}"), RESULT_IMG, n, pos)?;
            scene.set_alpha(id, alpha as u8)?;
        }
        for (team, x) in [(1, 262), (2, 422)] {
            let kills = result
                .players
                .iter()
                .filter(|row| {
                    room.seat(row.actor)
                        .is_some_and(|s| room.seats.changes[s].team == team)
                })
                .map(|row| u64::from(row.kills))
                .sum::<u64>();
            for (i, n) in kills.to_string().bytes().rev().enumerate() {
                let id = layout::image(
                    scene,
                    assets,
                    &format!("pvp-kills-{team}-{i}"),
                    RESULT_IMG,
                    61 + i32::from(n - b'0'),
                    [x - i as i32 * 16, 315],
                )?;
                scene.set_alpha(id, alpha as u8)?;
            }
        }
    } else if team {
        // A9CB18 以 (320,45) 投影带有原始裁剪偏移的整幅图。亮层另作加法绘制。
        let scale = 4.0 - 3.6 * age.min(400) as f32 / 400.;
        let base = layout::image(scene, assets, "pvp-banner", RESULT_IMG, banner, [0, 0])?;
        if age < 500 {
            scene.set_image_scale(base, [320, 45], [scale; 2])?;
        }
        scene.set_alpha(
            base,
            if age < 400 {
                (100 + 155 * age / 400) as u8
            } else {
                alpha as u8
            },
        )?;
        if (400..700).contains(&age) {
            let t = age - 400;
            let pulse = 0.4 + 3.6 * t as f32 / 300.;
            for (n, scale, opacity) in [
                (0, pulse, 255 - t.min(225) * 255 / 225),
                (
                    1,
                    1.,
                    if t < 50 {
                        255 * t / 50
                    } else {
                        255 * (300 - t) / 250
                    },
                ),
            ] {
                let layer = layout::additive_image(
                    scene,
                    assets,
                    &format!("pvp-flash-{n}"),
                    RESULT_IMG,
                    banner + 1,
                    [0, 0],
                )?;
                scene.set_image_scale(layer, [320, 45], [scale; 2])?;
                scene.set_alpha(layer, opacity as u8)?;
            }
        }
    } else {
        let (frame, pos) = match banner {
            104 => (78, [640 - 473 * age.min(700) / 700, 197]),
            108 => (84, [219, 193]),
            _ => (106, [0, 0]),
        };
        let id = layout::image(scene, assets, "pvp-banner", RESULT_IMG, frame, pos)?;
        scene.set_alpha(id, alpha as u8)?;
    }
    Ok(())
}

impl CharacterFlow {
    /// A9D740 从 EC0294 取首行纵坐标，首行高 70，后续行高 43，底行补齐底边。
    fn draw_score(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        room: &PvpRoomInfo,
        result: &PvpResult,
        age: i32,
        local: usize,
    ) -> Result<()> {
        let count = result.players.len();
        let mut y = *([0, 187, 165, 143, 121, 110, 99, 77, 55]
            .get(count)
            .context("invalid PVP score count")?);
        let alpha = (age.min(500) * 255 / 500) as u8;
        let winner = room.seats.changes.get(usize::from(result.winner));
        let mut rows = result.players.iter().collect::<Vec<_>>();
        if let Some(winner) = winner {
            rows.sort_by_key(|row| room.enemies(winner.actor, row.actor));
        }
        for (index, row) in rows.into_iter().enumerate() {
            let first = index == 0;
            let Some(j) = room.seat(row.actor) else {
                continue;
            };
            let backdrop = if first {
                73
            } else if index + 1 == count {
                75
            } else {
                74
            };
            let background = layout::image(
                scene,
                assets,
                &format!("pvp-result-bg-{j}"),
                RESULT_IMG,
                backdrop,
                [127, y],
            )?;
            scene.set_alpha(background, alpha.min(150))?;
            let panel = layout::image(
                scene,
                assets,
                &format!("pvp-highlight-{j}"),
                RESULT_IMG,
                match (first, j == local) {
                    (true, true) => 77,
                    (true, false) => 115,
                    (false, true) => 76,
                    (false, false) => 114,
                },
                if first {
                    [141, y + 8]
                } else if j == local {
                    [127, y]
                } else {
                    [141, y + 4]
                },
            )?;
            scene.set_alpha(panel, alpha.min(if first { 70 } else { 200 }))?;
            let rank = layout::image(
                scene,
                assets,
                &format!("pvp-rank-{j}"),
                RESULT_IMG,
                51 + index as i32,
                [156, y + if first { 22 } else { 12 }],
            )?;
            scene.set_alpha(rank, alpha)?;
            let team = room.seats.changes[j].team;
            let frame = match (first, team) {
                (true, 1) => 87,
                (true, 2) => 88,
                (true, _) => 59,
                (false, 1) => 92,
                (false, 2) => 93,
                _ => 94,
            };
            let center = y + if first { 35 } else { 21 };
            let edge = if first { 21 } else { 19 };
            let border = layout::image(
                scene,
                assets,
                &format!("pvp-score-border-{j}"),
                RESULT_IMG,
                frame,
                [227 - edge, center - edge],
            )?;
            scene.set_alpha(border, alpha)?;
            if let Some(c) = self.party.characters.get(&row.actor) {
                party::PartyUi::face(
                    scene,
                    assets,
                    c,
                    &format!("pvp-face-{j}"),
                    [216, center - 12, 24, 24],
                    true,
                )?;
                layout::text(
                    scene,
                    assets,
                    font,
                    &format!("pvp-name-{j}"),
                    &c.name,
                    [254, center - 8, 108, 16],
                    crate::global::draw::ALPHA(i32::from(alpha)).to_le_bytes(),
                )?;
            }
            for (n, (frame, x, value)) in [(99, 365, row.kills), (100, 414, row.deaths)]
                .into_iter()
                .enumerate()
            {
                let mark = layout::image(
                    scene,
                    assets,
                    &format!("pvp-stat-{j}-{n}"),
                    RESULT_IMG,
                    frame,
                    [x, center - 7],
                )?;
                scene.set_alpha(mark, alpha)?;
                layout::text(
                    scene,
                    assets,
                    font,
                    &format!("pvp-number-{j}-{n}"),
                    &value.to_string(),
                    [x + 25, center - 8, 35, 16],
                    crate::global::draw::ALPHA(i32::from(alpha)).to_le_bytes(),
                )?;
            }
            y += if first { 70 } else { 43 };
        }
        Ok(())
    }
}

/// A9E6D0 的个人结果层只显示通知数据，不能由界面发放或估计收益。
fn draw_reward(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    result: &PvpResult,
    previous_points: u32,
    banner: i32,
    age: i32,
) -> Result<()> {
    let alpha = (age.min(500) * 255 / 500) as u8;
    for (key, frame, pos) in [
        ("panel", 36, [0, 0]),
        ("point", 39, [236, 223]),
        ("point-border", 38, [235, 222]),
        ("book", 37, [235, 268]),
        ("book-border", 38, [235, 268]),
    ] {
        let id = layout::image(
            scene,
            assets,
            &format!("pvp-reward-{key}"),
            RESULT_IMG,
            frame,
            pos,
        )?;
        scene.set_alpha(id, alpha)?;
    }
    if banner != 106 {
        let id = layout::image(
            scene,
            assets,
            "pvp-reward-side",
            RESULT_IMG,
            if banner == 104 { 45 } else { 44 },
            [0, 0],
        )?;
        scene.set_alpha(id, alpha)?;
    }
    for (key, value, x, y) in [
        // A9D260 取胜点差，A9E8B6 的决斗经验已是本人有符号增量。
        (458, i64::from(result.medal) - i64::from(previous_points), 281, 232),
        (459, i64::from(result.experience_delta), 282, 280),
    ] {
        let text = assets
            .strings
            .getStr(key)?
            .replace("%d", &value.to_string());
        layout::text(
            scene,
            assets,
            font,
            &format!("pvp-reward-{key}"),
            &text,
            [x, y, 222, 16],
            crate::global::draw::ALPHA(i32::from(alpha)).to_le_bytes(),
        )?;
    }
    Ok(())
}
