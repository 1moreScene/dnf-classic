//! CNRDWarRoomDifficultListWindow、CNRDSelectWarRoomArea 和战场房间共用本频道的通知快照。
use super::View;
use crate::{
    assets::Assets,
    characters::{party::PartyUi, pvp::invitation::draw_invites},
    dialog,
    font::{
        Font,
        picture::{Erase, Label, picture_state, picture_text},
    },
    game_ui::{FrameStyle, IRDWindow, WindowHandle, WindowKind, popup_window_frame},
    global::window::SetEnableControl,
    layout,
    scene::{ControlId, Scene},
};
use anyhow::{Context, Result};
use dnf_protocol::warroom::{self as wire, WarRoomInfo};
use dnf_pvf::{
    town::dungeon::{WarArea, WarRoomEqualize, WarRoomLevel},
    ui::{
        Control, Parameters, TextStyle,
        parameters::{Button, Image, NumberSet, SpriteRef},
    },
};
use std::collections::BTreeSet;

mod result;
mod talk;
const WAR: &str = "interface/battledungeon/battledungeon.img";
const PVP: &str = "interface/pvp.img";
const COMMUNITY: &str = "interface/community.img";
const ROWS: usize = 6;
/// A7F290 的等待面板以横坐标 365 为起点，导航和面板按同一宽度避让。
pub(super) const WAIT_WIDTH: i32 = crate::town::VIEW_WIDTH - 365;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Action {
    Enter(u16),
    Quick,
    Invite(u16),
    NoInvite,
    Team(u8),
    Leave,
    Close,
}

#[derive(Default, Copy, Clone, PartialEq, Eq)]
enum Page {
    #[default]
    Closed,
    Difficulty,
    Area(u8),
    Rooms(u8),
}

struct Rules {
    equalize: WarRoomEqualize,
    area: WarArea,
}

#[derive(Default)]
struct Invitation {
    actors: Vec<u16>,
    sent: BTreeSet<u16>,
    first: usize,
}

#[derive(Default)]
pub(super) struct Windows {
    page: Page,
    rules: Option<Rules>,
    talk: talk::Talk,
    offset: usize,
    info: Option<u16>,
    invite: Option<Invitation>,
    teams: bool,
    score_folded: bool,
    slide_start: Option<u32>,
    slide_pending: bool,
}

/// 57AC60 和 57B4B0 先按等级分组，再以原房号为键，隐藏未开放的房间。
fn rooms<'a>(view: &'a View<'_>, index: u8) -> impl Iterator<Item = &'a WarRoomInfo> {
    view.rooms
        .iter()
        .filter(move |r| r.level_separation == index && r.state != wire::OPEN)
}

/// 57AAB0、57AAF0 分别检查角色编号和关闭席位，不能用同一哨兵。
fn occupancy(room: &WarRoomInfo) -> (usize, usize) {
    (
        room.seats.iter().filter(|s| s.actor != u16::MAX).count(),
        room.seats
            .iter()
            .filter(|s| s.state != wire::CLOSED)
            .count(),
    )
}

/// 9B56B7…9B56EC，房态 2 已不接收新成员。席位通知更新后点击时再次核对。
fn joinable(room: &WarRoomInfo) -> bool {
    room.state <= wire::READY
        && occupancy(room).0 < room.seats.len()
        && room.seats.iter().any(|s| s.state == wire::OPEN)
}

/// 9B4FD8…9B507A 的提示优先级，门票由 WarArea 按原偏移取值。
fn restriction(view: &View<'_>, index: u8, level: &WarRoomLevel, fee: u32) -> Option<i32> {
    if rooms(view, index).next().is_none() {
        Some(1801)
    } else if !level.accepts(view.level) {
        Some(1800)
    } else if view.gold < fee {
        Some(1802)
    } else {
        None
    }
}

impl Windows {
    /// 触屏首波收起明细，只在进房时初始化。休战、换波和重建画面均保留玩家选择。
    pub(super) fn begin_room(&mut self, touch: bool) {
        self.score_folded = touch;
    }

    /// 触屏窗口接管输入时同时撤下展开的成绩，关闭窗口后不把旧面板盖回战斗区。
    pub(super) fn fold_scores(&mut self) {
        self.score_folded = true;
        self.slide_pending = false;
        self.slide_start = None;
    }

    /// 9B5340 打开 86 时重置上次选择，不沿用旧房间索引。
    pub(super) fn open(&mut self) {
        self.close();
        self.page = Page::Difficulty;
    }

    /// A7EBA3、B291FA 关闭本次房间的下拉、邀请和附属窗。
    pub(super) fn close(&mut self) {
        *self = Self {
            rules: self.rules.take(),
            ..Default::default()
        };
    }

    /// 普通等待面板不抢占全局输入，只有正在选择时独占鼠标。
    pub(super) fn visible(&self) -> bool {
        self.page != Page::Closed || self.teams || self.invite.is_some()
    }

    /// A6B2F0 只检查窗口 86，区域图和房间详情各自处理返回。
    pub(super) fn selecting_difficulty(&self) -> bool {
        self.page == Page::Difficulty
    }

    /// 编号词条 1910 的 END 操作只切换当前战斗的排名覆盖层。
    pub(super) fn toggle_ranking(&mut self) {
        self.score_folded = !self.score_folded;
        self.slide_pending = true;
    }

    /// 窗口 59 的滚动偏移只在候选人窗口打开期间有效。
    pub(super) fn scroll(&mut self, name: &str, first: usize) {
        if name == "invite-scroll"
            && let Some(invite) = &mut self.invite
        {
            invite.first = first;
        }
    }

    /// 逐层关闭详情、房间目录和区域，离场等待服务器移除席位。
    pub(super) fn escape(&mut self, view: &View<'_>) -> Option<Action> {
        if view.result.is_some() {
            return None;
        }
        if self.invite.take().is_some()
            || std::mem::take(&mut self.teams)
            || self.info.take().is_some()
        {
            return None;
        }
        if let Some(room) = view.current {
            return (room.state <= wire::READY).then_some(Action::Leave);
        }
        if let Page::Rooms(index) = self.page {
            self.page = Page::Area(index);
            return None;
        }
        self.close();
        Some(Action::Close)
    }

    /// 9B4A20 → B297F0，登记档号后还要在区域图上选择格林赛罗斯。
    pub(super) fn click(&mut self, name: &str, view: &View<'_>) -> Option<Action> {
        if view.result.is_some() {
            return None;
        }
        if let Some(room) = view.current {
            if name == "score-toggle"
                && matches!(room.state, wire::BATTLE_SPAWN | wire::BATTLE_PAUSE)
            {
                self.toggle_ranking();
                return None;
            }
            if room.state > wire::READY {
                return None;
            }
            if let Some(invite) = &mut self.invite {
                if name == "close" {
                    self.invite = None;
                    return None;
                }
                let id = name.strip_prefix("invite-player:")?.parse().ok()?;
                let band = self
                    .rules
                    .as_ref()?
                    .equalize
                    .levels
                    .get(usize::from(room.level_separation))?;
                return (joinable(room)
                    && invite.actors.contains(&id)
                    && view
                        .characters
                        .get(&id)
                        .is_some_and(|who| band.accepts(who.level))
                    && !view.busy.contains(&id)
                    && !seated(view, id)
                    && invite.sent.insert(id))
                .then_some(Action::Invite(id));
            }
            if self.teams {
                self.teams = false;
                let team = name.strip_prefix("team:")?.parse::<u8>().ok()?;
                let mine = room.seats.iter().find(|s| s.actor == view.local)?;
                return (team <= 2 && team != mine.state).then_some(Action::Team(team));
            }
            match name {
                "leave" => return Some(Action::Leave),
                "teams" => self.teams = true,
                "invite" if joinable(room) => {
                    let band = self
                        .rules
                        .as_ref()?
                        .equalize
                        .levels
                        .get(usize::from(room.level_separation))?;
                    let mut actors: Vec<_> = view
                        .characters
                        .iter()
                        .filter_map(|(&id, who)| {
                            (id != view.local
                                && band.accepts(who.level)
                                && !view.busy.contains(&id)
                                && !seated(view, id))
                            .then_some(id)
                        })
                        .collect();
                    if actors.is_empty() {
                        return Some(Action::NoInvite);
                    }
                    if let Some(me) = view.characters.get(&view.local) {
                        // A7FBD3 按等级差插入，A2E31B 再按段位差插入；相同差值插在原记录之前。
                        actors.sort_by_key(|id| {
                            let who = &view.characters[id];
                            (
                                who.pvp_grade.abs_diff(me.pvp_grade),
                                std::cmp::Reverse(who.level.abs_diff(me.level)),
                            )
                        });
                    }
                    self.invite = Some(Invitation {
                        actors,
                        ..Default::default()
                    });
                }
                _ => {}
            }
            return None;
        }
        if let Some(id) = self.info {
            if name == "info:close" {
                self.info = None;
            } else if name == "enter"
                && let Page::Rooms(index) = self.page
                && rooms(view, index).any(|r| r.room == id && joinable(r))
            {
                self.info = None;
                return Some(Action::Enter(id));
            }
            return None;
        }
        match self.page {
            Page::Closed => {}
            Page::Difficulty => {
                if name == "level:close" {
                    return self.escape(view);
                }
                let index = name.strip_prefix("level:")?.parse::<u8>().ok()?;
                let rules = self.rules.as_ref()?;
                let level = rules.equalize.levels.get(usize::from(index))?;
                if restriction(view, index, level, rules.area.fee(index).ok()?).is_none() {
                    self.page = Page::Area(index);
                }
            }
            Page::Area(index) => match name {
                "area" => {
                    self.offset = 0;
                    self.page = Page::Rooms(index);
                }
                "area:close" => return self.escape(view),
                _ => {}
            },
            Page::Rooms(index) => match name {
                "list:close" => return self.escape(view),
                "quick" if rooms(view, index).any(joinable) => return Some(Action::Quick),
                "prev" => self.offset = self.offset.saturating_sub(1),
                "next" if (self.offset + 1) * ROWS < rooms(view, index).count() => self.offset += 1,
                _ => {
                    let id = name.strip_prefix("room:")?.parse().ok()?;
                    if rooms(view, index).any(|r| r.room == id) {
                        self.info = Some(id);
                    }
                }
            },
        }
        None
    }

    /// 只挂载缺失的清单，反复更新当前帧时保留原 TBL、ETC 和控件归属。
    pub(super) fn build(
        &mut self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        view: &View<'_>,
    ) -> Result<()> {
        if view.current.is_none() && self.page == Page::Closed {
            return Ok(());
        }
        if self.rules.is_none() {
            for name in assets.missing_manifests(&[&[
                "town-area-resources.json",
                "pvp-ui-resources.json",
                "minimap-resources.json",
                "warroom-resources.json",
            ]]) {
                assets.mount(name)?;
            }
            self.rules = Some(Rules {
                equalize: WarRoomEqualize::load(&assets.pvf)?,
                area: WarArea::load(&assets.pvf)?,
            });
        }
        let rules = self.rules.as_ref().context("missing WarRoom tables")?;
        if let Some(room) = view.current {
            self.page = Page::Closed;
            self.info = None;
            if room.state > wire::READY || view.result.is_some() {
                self.teams = false;
            }
            if !joinable(room) || view.result.is_some() {
                self.invite = None;
            }
            self.talk.draw(scene, assets, view, room)?;
            if let Some(reward) = view.result {
                return result::build(scene, assets, font, view, room, reward);
            }
            // 88 和 92 分帧到达时，已进入结算阶段，先关闭底层命中，收到个人成绩后再计时。
            if room.state == wire::RESULT {
                scene.begin_modal();
                return Ok(());
            }
            if room.state <= wire::READY_LOCK {
                self.score_folded = scene.touch_controls;
                self.slide_start = None;
                self.slide_pending = false;
                waiting(scene, assets, font, view, room, rules, self.teams)?;
                if let Some(invite) = &mut self.invite {
                    invite.actors.retain(|id| {
                        view.characters.contains_key(id)
                            && !view.busy.contains(id)
                            && !seated(view, *id)
                    });
                    assets.mount_rank_images()?;
                    draw_invites(
                        scene,
                        assets,
                        font,
                        view.characters,
                        &invite.actors,
                        &invite.sent,
                        invite.first,
                        "war",
                    )?;
                    if scene.touch_controls {
                        let close = scene.find("war:close")?;
                        // 窗口 59 的整块名单可滑动，扩展关闭键时只使用它下方的空白。
                        let top = scene.state(close)?.position[1];
                        touch_target(scene, assets, close, top..crate::town::mobile::HEIGHT)?;
                    }
                }
            } else if matches!(room.state, wire::BATTLE_SPAWN | wire::BATTLE_PAUSE) {
                if scene.touch_controls {
                    // TLK 立绘会滑过左下角。摇杆在立绘之后、成绩按钮与上层窗口之前绘制。
                    scene.hud_layout.end = scene.states.len();
                    if scene.touch_pvp_revival.is_some() {
                        self.fold_scores();
                        return result::kill_notice(scene, assets, view);
                    }
                    self.slide_pending = false;
                    self.slide_start = None;
                    return result::touch_scores(
                        scene,
                        assets,
                        font,
                        view,
                        room,
                        rules,
                        self.score_folded,
                    );
                }
                if std::mem::take(&mut self.slide_pending) {
                    self.slide_start = Some(view.elapsed_ms);
                }
                let slide = self
                    .slide_start
                    .map(|t| view.elapsed_ms.saturating_sub(t))
                    .unwrap_or(120)
                    .min(120);
                let offset = if self.score_folded {
                    slide
                } else {
                    120 - slide
                };
                result::scores(
                    scene,
                    assets,
                    font,
                    view,
                    room,
                    rules,
                    (172 * offset / 120) as i32,
                )?;
            }
            return Ok(());
        }
        match self.page {
            Page::Closed => Ok(()),
            Page::Difficulty => difficulty(scene, assets, font, view, rules),
            Page::Area(_) => area(scene, assets, true),
            Page::Rooms(index) => {
                area(scene, assets, false)?;
                let mut rows: Vec<_> = rooms(view, index).collect();
                rows.sort_by_key(|r| r.room);
                self.offset = self.offset.min(rows.len().saturating_sub(1) / ROWS);
                let selected = rows.iter().find(|r| Some(r.room) == self.info).copied();
                self.info = selected.map(|r| r.room);
                directory(
                    scene,
                    assets,
                    font,
                    rules,
                    index,
                    &rows,
                    self.offset,
                    self.info,
                )?;
                if let Some(room) = selected {
                    detail(scene, assets, font, view, room)?;
                }
                Ok(())
            }
        }
    }
}

/// 邀请者与目标都按角色编号查询当前通知，旁观席同样视为已在房间。
fn seated(view: &View<'_>, actor: u16) -> bool {
    view.rooms
        .iter()
        .any(|r| r.seats.iter().any(|s| s.actor == actor))
}

/// 触屏沿用导航菜单的 36 像素行高。按原按钮中心向两边扩展，纵向以相邻行边界为限。
fn touch_target(
    scene: &mut Scene,
    assets: &mut Assets,
    id: ControlId,
    band: std::ops::Range<i32>,
) -> Result<()> {
    if !scene.touch_controls {
        return Ok(());
    }
    let (Parameters::Button(button) | Parameters::TextButton { button, .. }) =
        scene.parameters(id)?
    else {
        anyhow::bail!("战场触区缺少原始按钮");
    };
    let [w, h] = assets.sprite(&button.path, button.frames[0])?.canvas;
    let [x, y] = scene.state(id)?.position;
    const TOUCH_EDGE: i32 = 36;
    let width = w.max(TOUCH_EDGE);
    let height = h.max(TOUCH_EDGE.min(band.end - band.start));
    let left = x - (width - w) / 2;
    let top = (y - (height - h) / 2).clamp(band.start.min(y), band.end.max(y + h) - height);
    scene
        .activation_rects
        .insert(id.index(), [left, top, width, height]);
    Ok(())
}

/// 只扩展最上层战场邀请的两个答复键和关闭键，避免误改底层同名的弹窗控件。
pub(in crate::characters) fn invitation_targets(
    scene: &mut Scene,
    assets: &mut Assets,
) -> Result<()> {
    for index in scene.modal_start..scene.document().controls.len() {
        let name = scene.document().controls[index].name.as_str();
        if matches!(name, "party-yes" | "party-no" | "dialog-close") {
            let id = scene.id(index)?;
            touch_target(scene, assets, id, 0..crate::town::mobile::HEIGHT)?;
        }
    }
    Ok(())
}

/// 5847C0 构造顺序为正常、悬停、按下、禁用，关闭按钮在对应窗口内独立命中。
fn button(
    scene: &mut Scene,
    assets: &mut Assets,
    name: &str,
    path: &str,
    frames: [i32; 4],
    position: [i32; 2],
) -> Result<ControlId> {
    scene.add_control(
        Control::new(
            format!("war:{name}"),
            position,
            Parameters::Button(Button {
                path: path.into(),
                frames,
            }),
        )?,
        assets,
    )
}

/// 已有中文编号直接交给 CStringManager，原图独有的短语从按帧命名的 UTF-8 STR 读取。
pub(crate) fn war_text(assets: &mut Assets, group: &str, frame: i32) -> Result<String> {
    let numbered = match (group, frame) {
        ("result", 6) => Some(21086),
        ("result", 9) => Some(21240),
        ("result", 10) => Some(6513),
        _ => None,
    };
    if let Some(id) = numbered {
        return Ok(assets.strings.getStr(id)?.to_owned());
    }
    if assets.war_strings.is_none() {
        let path = assets.root.join("native/warroom-zh.str");
        let raw = std::fs::read_to_string(&path)
            .with_context(|| format!("读取战场词条 {}", path.display()))?;
        assets.war_strings = Some(crate::strings::CStringManager::picture_entries(&raw)?);
    }
    let key = format!("{group}.{frame}");
    assets
        .war_strings
        .as_ref()
        .and_then(|t| t.get(&key))
        .cloned()
        .with_context(|| format!("缺少战场词条 {key}"))
}

enum WarButton {
    Area,
    Leave,
}

/// 两组原图的字框随按压右下移一像素。TextButton 保留原始状态、命中与编号。
fn caption_button(
    scene: &mut Scene,
    assets: &mut Assets,
    kind: WarButton,
    position: [i32; 2],
) -> Result<ControlId> {
    let (name, frames, string_id) = match kind {
        WarButton::Area => ("area", [43, 43, 44, 43], 1900),
        WarButton::Leave => ("leave", [46, 47, 48, 46], 21153),
    };
    let id = scene.add_control(
        Control::new(
            format!("war:{name}"),
            position,
            Parameters::TextButton {
                button: Button {
                    path: WAR.into(),
                    frames,
                },
                string_id,
            },
        )?,
        assets,
    )?;
    match kind {
        WarButton::Area => {
            let text = assets.strings.getStr(string_id)?.to_owned();
            for state in 0..frames.len() {
                let d = i32::from(state == 2);
                let label = Label::new(&text, [28 + d, 2 + d, 92, 21], [255, 221, 102])
                    .highlight([255, 255, 204])
                    .gradient([187, 102, 51])
                    .outline(2)
                    .shadow([0, 2]);
                picture_state(
                    scene,
                    assets,
                    id,
                    state,
                    Erase::Rows([28 + d, d, 92, 25]),
                    &[label],
                )?;
            }
        }
        WarButton::Leave => {
            // 按用户指定保留文字按钮的宋体。仅去掉原来的韩文和阴影，21153 在实际绘制时读取。
            for state in 0..frames.len() {
                let d = i32::from(state == 2);
                picture_state(
                    scene,
                    assets,
                    id,
                    state,
                    Erase::Rows([16 + d, 8 + d, 70, 11]),
                    &[],
                )?;
            }
        }
    }
    Ok(id)
}

/// 房间目录和等待栏共用第 41 帧，场景名沿用 57B0F0 组装房名时的编号。
fn banner(scene: &mut Scene, assets: &mut Assets, name: &str, position: [i32; 2]) -> Result<()> {
    let id = layout::image(scene, assets, name, WAR, 41, position)?;
    let text = assets.strings.getStr(1900)?.to_owned();
    picture_text(
        scene,
        assets,
        id,
        Erase::Columns([5, 6, 131, 17]),
        &[Label::new(&text, [6, 6, 128, 18], [255; 3])
            .outline(2)
            .fill_width()],
    )
}

/// 98FEC0 类型五沿用公共窗口标题与焦点、关闭和面板外框。
fn frame(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    id: u16,
    name: &str,
    pos: [i32; 2],
    cells: [i32; 2],
    title: &str,
    focused: bool,
) -> Result<impl FnOnce(&mut Scene) -> Result<()> + use<>> {
    let window = IRDWindow {
        handle: WindowHandle {
            slot: usize::from(id),
            generation: u64::from(id),
        },
        kind: WindowKind::Popup(id),
        position: pos,
        visible: true,
    };
    let body = popup_window_frame(
        scene,
        assets,
        font,
        &window,
        FrameStyle {
            name,
            cells,
            accessory: 2,
            title,
        },
        focused,
    )?;
    if scene.touch_controls {
        let close = scene.find(&format!("{name}:close"))?;
        touch_target(scene, assets, close, 0..crate::town::mobile::HEIGHT)?;
    }
    Ok(move |scene: &mut Scene| body.finish(scene, u64::from(id), focused))
}

#[derive(Clone, Copy)]
enum Digits {
    Level,
    Room,
    Kc,
    Kp,
    Remaining,
    RankFp,
    RankKc,
    Sp,
    Bonus,
    Total,
}

impl Digits {
    /// 9B526C、9B5DF0、A4CAD4、A80DBA 各数字组构造参数。9B5E13 单独打开房间号的前导零。
    fn draw(
        self,
        scene: &mut Scene,
        assets: &mut Assets,
        name: &str,
        value: u32,
        pos: [i32; 2],
        alpha: u8,
    ) -> Result<i32> {
        let (path, first_frame, digits, spacing, alignment) = match self {
            Self::Level => (WAR, 30, 2, 0, 0),
            Self::Room => (COMMUNITY, 51, 3, 0, 0),
            Self::Kc => (result::LANKING, 6, 4, -3, 2),
            Self::Kp => (result::RESULT, 42, 4, -3, 2),
            Self::Remaining => (result::RESULT, 77, 4, -2, 2),
            Self::RankFp => (result::LANKING, 6, 9, -3, 2),
            Self::RankKc => (result::LANKING, 16, 9, -3, 2),
            Self::Sp => (result::RESULT, 32, 9, -5, 2),
            Self::Bonus => (result::NEW_RESULT, 36, 9, -5, 0),
            Self::Total => (result::RESULT, 22, 9, -5, 0),
        };
        let spec = NumberSet {
            path: path.into(),
            first_frame,
            digits,
            spacing,
            alignment,
            value: i32::try_from(value).unwrap_or(i32::MAX),
            zero_pad: matches!(self, Self::Room),
        };
        // 9B4CFB 与 9B4D71 以 BB6AC0 的实际占宽排版，房号也用同一组数字宽度避让中文标题。
        let width = if matches!(self, Self::Level | Self::Room) {
            Scene::number_sprites(assets, &spec, spec.value)?.1
        } else {
            0
        };
        let id = scene.add_control(
            Control::new(name, pos, Parameters::NumberSet(spec))?,
            assets,
        )?;
        scene.set_alpha(id, alpha)?;
        Ok(width)
    }
}

/// 9B523C、9B5880、9B5EA5、A7FAA0 的单行样式。+2 为排版宽度，+6 为对齐方式，+1 开关描边。
fn caption(width: u16, alignment: u8, outline: bool, rgba: [u8; 4]) -> TextStyle {
    TextStyle {
        string_id: 0,
        width,
        alignment,
        outline,
        bold: false,
        line_limit: 1,
        rgba,
    }
}

/// 9B50B0 和 9B5340 按等级表行数设置窗体，9B4B40 在按钮上绘制等级和总人数。
fn difficulty(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    view: &View<'_>,
    rules: &Rules,
) -> Result<()> {
    scene.begin_modal();
    let source = assets.strings.getStr(21290)?;
    // 原词条以括号包住动作 57。触屏只取标题，避免显示桌面键名或空括号。
    let title = if scene.touch_controls {
        source.replace("(%s)", "").replace("%s", "")
    } else {
        source.replacen("%s", assets.key_name(57)?, 1)
    };
    let levels = &rules.equalize.levels;
    let rows = [7, 7, 10, 14, 18].get(levels.len()).copied().unwrap_or(22);
    let [left, top] = [334, 160];
    let finish = frame(
        scene,
        assets,
        font,
        86,
        "war:level",
        [left, top],
        [19, rows],
        &title,
        true,
    )?;
    for (i, level) in levels.iter().enumerate() {
        let index = u8::try_from(i)?;
        let fee = rules.area.fee(index)?;
        let x = left - 1;
        let y = top + 24 + i as i32 * 52;
        let base = 16 + i as i32 * 3;
        let id = button(
            scene,
            assets,
            &format!("level:{i}"),
            WAR,
            [base + 1, base + 2, base + 2, base],
            [x, y],
        )?;
        let block = restriction(view, index, level, fee);
        SetEnableControl(scene, id, block.is_none())?;
        let badge = layout::image(
            scene,
            assets,
            &format!("war-level-mark-{i}"),
            WAR,
            6,
            [x + 6, y + 15],
        )?;
        // 9B4C5D 的独立档名图只提供原锚点与字框，中文取 57B0F0 同一档的 STR 引用。
        let [w, h] = assets.sprite(WAR, 7 + i as i32)?.canvas;
        let name = assets.script_text(&level.name)?;
        let label = layout::image(
            scene,
            assets,
            &format!("war-level-name-{i}"),
            WAR,
            7 + i as i32,
            [x + 28, y + 15],
        )?;
        picture_text(
            scene,
            assets,
            label,
            Erase::All,
            &[Label::new(&name, [0, 0, w, h], [255; 3]).outline(2)],
        )?;
        let mut dx = x + 99;
        for (frame, number, dy) in [(28, level.minimum, 17), (29, level.basis, 20)] {
            layout::image(
                scene,
                assets,
                &format!("war-level-sep-{i}-{frame}"),
                WAR,
                frame,
                [dx, y + dy],
            )?;
            dx += assets.sprite(WAR, frame)?.canvas[0];
            dx += Digits::Level.draw(
                scene,
                assets,
                &format!("war-level-number-{i}-{frame}"),
                u32::from(number),
                [dx, y + 17],
                255,
            )?;
        }
        layout::image(
            scene,
            assets,
            &format!("war-level-end-{i}"),
            WAR,
            30,
            [dx, y + 17],
        )?;
        let (players, capacity) = rooms(view, index)
            .map(occupancy)
            .fold((0, 0), |(a, b), (c, d)| (a + c, b + d));
        layout::styled_text(
            scene,
            assets,
            font,
            &format!("war-level-count-{i}"),
            &format!("({players}/{capacity})"),
            [x + 188, y + 18],
            caption(200, 0, true, [255; 4]),
        )?;
        if let Some(reason) = block {
            // 原按钮禁用后仍允许 9B4E29 的说明，绑定同窗图标而不恢复点击。
            let [w, h] = assets.sprite(WAR, base)?.canvas;
            scene.register_help_text(
                badge,
                [-6, -15, w, h],
                [w / 2 - 6, h / 2 - 5],
                assets.strings.getStr(reason)?.to_owned(),
            )?;
        }
    }
    finish(scene)
}

/// A7E820、A7EA20、A7EBD0。原版当前仅有一个区域按钮，关闭按钮退出地图选择。
fn area(scene: &mut Scene, assets: &mut Assets, enabled: bool) -> Result<()> {
    scene.begin_modal();
    layout::page_background(
        scene,
        assets,
        "war-area-map",
        "worldmap/arad.img",
        0,
        [0, 0],
    )?;
    let [x, y] = [52, 231];
    // 43 的文字占 [28,120)，与两侧交叉剑之间各有两列透明像素，44 按下时右下移一像素。
    let id = caption_button(scene, assets, WarButton::Area, [x, y])?;
    layout::image(scene, assets, "war-area-banner", WAR, 42, [x + 37, y - 28])?;
    let back = button(
        scene,
        assets,
        "area:close",
        "interface/selectdungeon.img",
        [20, 21, 21, 20],
        [463, 400],
    )?;
    SetEnableControl(scene, id, enabled)?;
    SetEnableControl(scene, back, enabled)?;
    touch_target(scene, assets, id, 0..crate::town::mobile::HEIGHT)?;
    touch_target(scene, assets, back, 0..crate::town::mobile::HEIGHT)?;
    Ok(())
}

/// 57B0F0 依次拼接编号 1900、天平表档名与房号。
fn room_title(assets: &Assets, rules: &Rules, room: &WarRoomInfo) -> Result<String> {
    let band = rules
        .equalize
        .levels
        .get(usize::from(room.level_separation))
        .context("missing WarRoom level")?;
    invitation_title(assets, band, room)
}

/// 邀请框与房间目录都由 57B0F0 使用服务器下发的房号生成标题。
pub(super) fn invitation_title(
    assets: &Assets,
    band: &WarRoomLevel,
    room: &WarRoomInfo,
) -> Result<String> {
    Ok(format!(
        "{} {} #{}",
        assets.strings.getStr(1900)?,
        assets.script_text(&band.name)?,
        room.room
    ))
}

/// 9B6220、9B6290。目录按房号排序，每页 6 行，窗口 88 按房号随通知刷新。
fn directory(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    rules: &Rules,
    index: u8,
    rows: &[&WarRoomInfo],
    page: usize,
    info: Option<u16>,
) -> Result<()> {
    scene.begin_modal();
    let [x, y] = [191, 92];
    let title = assets.strings.getStr(21291)?.to_owned();
    let finish = frame(
        scene,
        assets,
        font,
        87,
        "war:list",
        [x, y],
        [20, 22],
        &title,
        info.is_none(),
    )?;
    banner(scene, assets, "war-list-banner", [x - 1, y + 18])?;
    let fee = assets
        .strings
        .getStr(1904)?
        .replacen("%d", &rules.area.fee(index)?.to_string(), 1);
    let row_top = y + 91;
    let row_step = 24;
    let row_height = 20;
    let row_margin = (row_step - row_height) / 2;
    for i in 0..ROWS {
        let [left, top] = [x - 1, row_top + row_step * i as i32];
        let gray = layout::image(
            scene,
            assets,
            &format!("war-list-line-{i}"),
            COMMUNITY,
            21,
            [left, top],
        )?;
        scene.set_alpha(gray, 140)?;
        let Some(room) = rows.get(page * ROWS + i) else {
            continue;
        };
        let id = room.room;
        let rect = [left, top, 242, row_height];
        let hit = layout::text(
            scene,
            assets,
            font,
            &format!("war:room:{id}"),
            "",
            rect,
            [255; 4],
        )?;
        // 原来每行之间有四像素空白，触屏上下各分一半。悬停加色帧仍对准原行。
        let target = if scene.touch_controls {
            [left, top - row_margin, rect[2], row_step]
        } else {
            rect
        };
        scene.activation_rects.insert(hit.index(), target);
        scene.register_help_text(hit, [0, 0, rect[2], rect[3]], [129, 12], fee.clone())?;
        if info.is_none() {
            scene.activation_hover.insert(
                hit.index(),
                Image {
                    sprite: SpriteRef {
                        path: COMMUNITY.into(),
                        frame: 46,
                    },
                    effect: 2,
                },
            );
        } else if info == Some(id) {
            layout::additive_image(
                scene,
                assets,
                &format!("war-list-selected-{id}"),
                COMMUNITY,
                46,
                [left, top],
            )?;
        }
        let number_width = Digits::Room.draw(
            scene,
            assets,
            &format!("war-list-id-{id}"),
            id.into(),
            [left + 5, top + 3],
            255,
        )?;
        layout::image(
            scene,
            assets,
            &format!("war-list-state-{id}"),
            COMMUNITY,
            if matches!(room.state, wire::BATTLE_SPAWN..=wire::RESULT) {
                75
            } else {
                74
            },
            [left + 223, top],
        )?;
        let text = format!(
            "{} {}/{}",
            room_title(assets, rules, room)?,
            occupancy(room).0,
            room.seats.len()
        );
        // 9B63F5、9B6421、9B6497 分别在 +5、+223、+32 绘制。房号和状态图不参与字距调整。
        layout::fitted_text(
            scene,
            assets,
            font,
            &format!("war-list-title-{id}"),
            &text,
            [left + 32, top + 4],
            caption(200, 1, false, [180, 203, 217, 255]),
            [left + 32.max(5 + number_width), left + 223],
        )?;
    }
    // 974270 → AD3BE0 的公共翻页器，左右键相对父窗口有独立的焦点。
    let [px, py] = [x + 78, y + 237];
    let quick_y = y + 263;
    let last_row_end = row_top + ROWS as i32 * row_step - row_margin;
    // 只分配箭头和快速入场之间的空白，不能吞掉末行或让两类操作重叠。
    let pager_end = if scene.touch_controls {
        (py + 3 + assets.sprite(layout::COMMON, 34)?.canvas[1] + quick_y) / 2
    } else {
        quick_y
    };
    for (name, frame, dx, active) in [
        ("prev", 34, 5, page > 0),
        ("next", 38, 66, (page + 1) * ROWS < rows.len()),
    ] {
        let id = button(
            scene,
            assets,
            name,
            layout::COMMON,
            [frame, frame + 1, frame + 2, frame + 3],
            [px + dx, py + 3],
        )?;
        SetEnableControl(scene, id, active)?;
        touch_target(scene, assets, id, last_row_end..pager_end)?;
    }
    dialog::centered(
        scene,
        assets,
        font,
        "war-page",
        &(page + 1).to_string(),
        [px + 19, py + 1, 47, 16],
    )?;
    let quick = layout::numbered_button(
        scene,
        assets,
        font,
        "war:quick",
        21150,
        [x + 82, quick_y],
        90,
    )?;
    SetEnableControl(scene, quick, rows.iter().any(|r| joinable(r)))?;
    touch_target(scene, assets, quick, pager_end..crate::town::mobile::HEIGHT)?;
    finish(scene)
}

/// 9B53C0、9B5410、9B57B0。关闭席不绘制角色，未知身份留空，禁止误用另一席姓名。
fn detail(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    view: &View<'_>,
    room: &WarRoomInfo,
) -> Result<()> {
    scene.begin_modal();
    let [x, y] = [(640 - 12 * 12) / 2, (480 - 14 * 13) / 2];
    let title = assets.strings.getStr(21292)?.to_owned();
    let rect = dialog::popup_frame(
        scene,
        assets,
        font,
        &title,
        [12, 14],
        [x, y],
        "war:info:close",
        "war-info",
        true,
    )?;
    if scene.touch_controls {
        let close = scene.find("war:info:close")?;
        touch_target(scene, assets, close, 0..crate::town::mobile::HEIGHT)?;
    }
    for (i, s) in room.seats.iter().enumerate() {
        let [left, top] = [x + 5, y + 15 + i as i32 * 17];
        layout::image(
            scene,
            assets,
            &format!("war-info-row-{i}"),
            COMMUNITY,
            45,
            [left, top],
        )?;
        if s.actor == u16::MAX {
            continue;
        }
        let Some(who) = view.characters.get(&s.actor) else {
            continue;
        };
        PartyUi::face(
            scene,
            assets,
            who,
            &format!("war-info-face-{i}"),
            [left + 1, top + 1, 14, 14],
            true,
        )?;
        if matches!(s.state, 1 | 2) {
            for (dx, base) in [(0, 88), (18, 96)] {
                layout::additive_image(
                    scene,
                    assets,
                    &format!("war-info-team-{i}-{dx}"),
                    COMMUNITY,
                    base + i32::from(s.state),
                    [left + dx, top],
                )?;
            }
        }
        dialog::centered(
            scene,
            assets,
            font,
            &format!("war-info-name-{i}"),
            &who.name,
            [left + 3, top + 3, 144, 13],
        )?;
    }
    let [_, _, w, h] = rect;
    let join = layout::numbered_button(
        scene,
        assets,
        font,
        "war:enter",
        21293,
        [x + (w - 56) / 2, y + h - 23],
        12,
    )?;
    SetEnableControl(scene, join, joinable(room))?;
    touch_target(scene, assets, join, 0..crate::town::mobile::HEIGHT)?;
    scene.register_window(
        scene.id(scene.modal_start)?,
        u64::from(room.room),
        rect,
        [0; 4],
        true,
    )
}

/// A7EDC0 从当前局面计时器减去经过时间。秒字段省略前导零，百分秒始终两位。
fn countdown(
    scene: &mut Scene,
    assets: &mut Assets,
    room: &WarRoomInfo,
    elapsed: u32,
) -> Result<()> {
    let duration: u32 = match room.state {
        wire::READY => 30_000,
        wire::READY_LOCK => 3_000,
        _ => return Ok(()),
    };
    let left = duration.saturating_sub(elapsed);
    let dx = scene.right_offset();
    layout::image(scene, assets, "war-wait-clock", WAR, 53, [424 + dx, 111])?;
    let seconds = (left / 1000) % 60;
    let fractions = (left / 10) % 100;
    for (x, number, show) in [
        (504, seconds / 10, seconds >= 10),
        (518, seconds % 10, seconds > 0),
        (544, fractions / 10, true),
        (558, fractions % 10, true),
    ] {
        if show {
            layout::image(
                scene,
                assets,
                &format!("war-wait-clock-{x}"),
                result::RESULT,
                43 + number as i32,
                [x + dx, 118],
            )?;
        }
    }
    Ok(())
}

/// A7F290、A7F710、A7F7C0。队伍图标按服务器确认后的座位重绘。
fn waiting(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    view: &View<'_>,
    room: &WarRoomInfo,
    rules: &Rules,
    teams: bool,
) -> Result<()> {
    let x = crate::town::VIEW_WIDTH - WAIT_WIDTH + scene.right_offset();
    let first = layout::image(scene, assets, "war-wait", WAR, 45, [x, 0])?;
    banner(scene, assets, "war-wait-area", [x + 18, 57])?;
    // 原图 54 另叠数字 35（4）。中文沿用原字框，人数从本房间的 MAP 读取。
    let minimum = view.minimum.context("missing WarRoom MAP player limits")?;
    let template = war_text(assets, "battledungeon", 54)?;
    let (prefix, suffix) = template
        .split_once("%d")
        .context("missing WarRoom player placeholder")?;
    let count = format!("{prefix}{minimum}{suffix}");
    let badge = layout::image(scene, assets, "war-wait-badge", WAR, 54, [x + 22, 83])?;
    picture_text(
        scene,
        assets,
        badge,
        Erase::All,
        &[Label::new(&count, [0, 0, 58, 14], [255; 3])
            .outline(2)
            .fill_width()],
    )?;
    let title = room_title(assets, rules, room)?;
    // 第 45 帧两侧的交叉剑在标题高度占至横坐标 41 和 233，描边也应留在两剑之间。
    layout::fitted_text(
        scene,
        assets,
        font,
        "war-wait-title",
        &title,
        [x + 59, 27],
        caption(156, 1, true, [255; 4]),
        [x + 42, x + 232],
    )?;
    countdown(scene, assets, room, view.phase_ms)?;
    let mut own = None;
    for (i, s) in room.seats.iter().enumerate() {
        if s.actor == u16::MAX {
            continue;
        }
        let [left, top] = [x + 30, 149 + i as i32 * 22];
        if s.actor == view.local {
            own = Some(i);
        }
        if let Some(who) = view.characters.get(&s.actor) {
            PartyUi::face(
                scene,
                assets,
                who,
                &format!("war-wait-face-{i}"),
                [left, top, 16, 16],
                true,
            )?;
            for (dy, color) in [(4, [106, 137, 176, 255]), (3, [9, 31, 43, 255])] {
                layout::styled_text(
                    scene,
                    assets,
                    font,
                    &format!("war-wait-name-{i}-{dy}"),
                    &who.name,
                    [left + 55, top + dy],
                    caption(72, 1, false, color),
                )?;
            }
        }
        let team = matches!(s.state, 1 | 2);
        if team {
            layout::image(
                scene,
                assets,
                &format!("war-wait-side-{i}"),
                result::RESULT,
                73 + i32::from(s.state),
                [left, top],
            )?;
        }
        layout::image(
            scene,
            assets,
            &format!("war-wait-party-{i}"),
            PVP,
            if team { 99 + i32::from(s.state) } else { 112 },
            [left + 180, top + 2],
        )?;
    }
    // 46、47 原字和阴影占 [16,86) × [8,19)，48 整体右下移一像素。沿用决斗房间的返回城镇词条。
    let leave = caption_button(scene, assets, WarButton::Leave, [x + 86, 388])?;
    let invite = button(
        scene,
        assets,
        "invite",
        PVP,
        [46, 47, 48, 46],
        [x + 110, 332],
    )?;
    let [w, h] = assets.sprite(WAR, 45)?.canvas;
    SetEnableControl(scene, leave, room.state <= wire::READY)?;
    SetEnableControl(scene, invite, joinable(room))?;
    touch_target(scene, assets, leave, 0..h)?;
    touch_target(scene, assets, invite, 0..h)?;
    // A7F62B 直接复用词条 449，原档内仍称决斗场频道。
    scene.register_help_text(
        invite,
        [0, 0, 56, 20],
        [35, -11],
        assets.strings.getStr(449)?.to_owned(),
    )?;
    let select = own.filter(|_| room.state <= wire::READY);
    if let Some(i) = select {
        let id = button(
            scene,
            assets,
            "teams",
            PVP,
            [4, 5, 6, 4],
            [x + 238, 150 + i as i32 * 22],
        )?;
        // A7F73C 初次显示，A7F78D 定位后隐藏。A7F797 只打开父控件，551620 不传播给子控件。
        scene.set_visible(id, false)?;
        // A7F66B → 57AC10 对第一格非开放席取组别，0 为个人模式。
        let team = room
            .seats
            .iter()
            .find(|s| s.state != wire::OPEN)
            .is_some_and(|s| s.state != 0);
        let text = assets
            .strings
            .getStr(if team { 452 } else { 453 })?
            .to_owned();
        scene.register_help_text(id, [0, 0, 13, 13], [-10, 0], text)?;
    }
    scene.register_fixed_panel(first, u64::from(room.room), [x, 0, w, h])?;
    if teams && let Some(i) = select {
        scene.begin_modal();
        let [left, top] = [x + 212, 164 + i as i32 * 22];
        let bg = layout::image(scene, assets, "war-team-list", PVP, 75, [left, top])?;
        for (team, normal, hover) in [(0, 12, 8), (1, 13, 9), (2, 15, 11)] {
            button(
                scene,
                assets,
                &format!("team:{team}"),
                PVP,
                [normal, hover, hover, normal],
                [left + 2, top + 2 + team * 13],
            )?;
        }
        let [w, h] = assets.sprite(PVP, 75)?.canvas;
        scene.register_window(bg, u64::from(view.local), [left, top, w, h], [0; 4], true)?;
    }
    Ok(())
}

#[cfg(all(test, not(mobile_platform)))]
mod tests;
