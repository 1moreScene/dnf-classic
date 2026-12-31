//! 42C27F 启动通关评分。时间推进、绘制和 74 的席位确认彼此独立，场景重建不会重领。
use crate::global::window::SetEnableControl;
use dnf_game::global::object::GetDuegonIndex;
use super::*;
use crate::{
    font::Font,
    layout::{additive_image, image},
    scene::ControlId,
};
use dnf_protocol::dungeon::{ClearReward, SELECT_CARD};
use dnf_pvf::ui::{
    Control, Parameters,
    parameters::{Button, NumberSet},
};

const RESULT: &str = "interface/newresult/result.img";
const REWARD: &str = "interface/newresult/reward.img";
// AA10F9、AA1A01…AA21A6、AA22B9 和 AA2403 的阶段时间。
const OPEN: i32 = 3000;
const STEP: i32 = 800;
const RANK: i32 = OPEN + 4 * STEP + 1200;
const EXPERIENCE: i32 = RANK + 800 + 1000;
// AA81AD、AA8318、AA8355 分别对应宝箱登场、发光和分牌。AA83E1 后牌面淡出。
const CHEST: i32 = 800;
const GLITTER: i32 = 1800;
const DIVIDE: i32 = 1700;
const DEAL: i32 = CHEST + GLITTER + DIVIDE;
const CARD_WAIT: i32 = 4000;
const CARD_SHOW: i32 = 5000;
const CARD_FADE: i32 = 1000;
// AA8446 在淡出开始 1500 毫秒后才进入第九阶段。
const EPLP_DELAY: i32 = 1500;
const EPLP: &str = "interface/eplp.img";
const EPLP_Y: [i32; 3] = [76, 106, 136];
const FLIP: i32 = 250;
const CARD_STEP: i32 = 158;

/// AA7A50 的 EC06E4 按发牌数设置第一张牌的横坐标，通知 35 的 42C033 固定发四张。
fn card_position(index: usize) -> [i32; 2] {
    [4 + index as i32 * CARD_STEP, 103]
}

/// 按 43F720 的起止点和时间求有限区间内的透明度。
fn alpha(ms: i32, duration: i32) -> u8 {
    (ms.clamp(0, duration) * 255 / duration) as u8
}

mod tower;
pub(super) use tower::TowerWindow;

/// 75 的授权和悬停状态由普通通关和塔共用，授权时间分别由 73、158 确定。
#[derive(Default)]
struct Actions {
    rights: Option<bool>,
    hovered: Option<u8>,
    hover_ms: i32,
    submitted: Option<u8>,
}

pub(crate) struct ResultWindow {
    pub(super) reward: ClearReward,
    layout: dnf_pvf::sd::Document,
    seat: u8,
    last_wall: Option<i32>,
    dealing: bool,
    pub(super) elapsed: i32,
    pub(super) owners: [u8; 4],
    pending: Option<u8>,
    automatic_rejected: bool,
    revealed: [Option<i32>; 4],
    pub(super) paid: [u8; 4],
    paid_items: [Vec<(u32, u32)>; 4],
    paid_pending: Option<u8>,
    paid_at: [Option<i32>; 4],
    actions: Actions,
    closed: Option<i32>,
    cards_at: i32,
}

impl ResultWindow {
    /// 图标来自当前版本的金币 STK，经验坐标和分项顺序来自 AA2C3C 的 SD。
    pub(super) fn new(assets: &Assets, reward: ClearReward, seat: u8) -> Result<Self> {
        let layout = dnf_pvf::sd::Document::parse(&assets.pvf.read("data/ui/newresult.sd")?)?;

        let mut window = Self {
            reward,
            layout,
            seat,
            last_wall: None,
            dealing: false,
            elapsed: 0,
            owners: [u8::MAX; 4],
            pending: None,
            automatic_rejected: false,
            revealed: [None; 4],
            paid: [255; 4],
            paid_items: Default::default(),
            paid_pending: None,
            paid_at: [None; 4],
            actions: Default::default(),
            closed: None,
            cards_at: 0,
        };
        // AA0FE6 跳过没有奖励的项目，AA153E 各项计时一秒，AA24FC 在淡出阶段末请求选牌。
        let count = window.bonuses().iter().filter(|(_, n)| *n > 0).count() as i32;
        window.cards_at = EXPERIENCE + (1 + count) * 1000 + 3000 + DEAL;
        Ok(window)
    }

    /// 通知 35 的组队部分包含于基础值，评级、装扮和对应频道另计。
    fn bonuses(&self) -> [(&'static str, u32); 8] {
        [
            ("rank", self.reward.rank),
            ("party", self.reward.party),
            ("mem", 0),
            ("ava", self.reward.avatar),
            ("cre", 0),
            ("evt", self.reward.item),
            ("pcr", 0),
            ("mat", self.reward.channel),
        ]
    }

    /// 从 35 里按领取者席位取牌面，牌号不参与金币索引。
    pub(super) fn gold(&self, seat: u8) -> Option<u32> {
        self.reward
            .free
            .get(usize::from(seat))?
            .iter()
            .find_map(|&(id, n)| (id == 0).then_some(n))
    }

    /// 74 的所有权表是唯一的翻牌依据，竞争同一张时允许未获得者重新选择。
    pub(super) fn confirm(&mut self, owners: [u8; 4]) {
        for (i, &seat) in owners.iter().enumerate() {
            if seat != u8::MAX && self.owners[i] != seat {
                self.revealed[i] = Some(self.elapsed.max(self.cards_at));
            }
        }
        if let Some(card) = self.pending {
            if owners[usize::from(card)] != u8::MAX {
                self.pending = None;
            } else if owners == self.owners {
                // SettlementHandler.claimClearCard 入账失败时原样回送归属表。
                // 仍在选牌期可手动重试，超时自动领取失败后不能逐帧重发。
                self.pending = None;
                self.automatic_rejected = self.elapsed >= self.cards_at + CARD_WAIT;
            }
        }
        self.owners = owners;
    }

    /// 通知 74 按两排各自的牌号确认，付费牌的正文只在成功后可见。
    pub(super) fn confirm_paid(&mut self, owners: [u8; 4], items: [Vec<(u32, u32)>; 4]) {
        for (i, &seat) in owners.iter().enumerate() {
            if seat != 255 && seat != self.paid[i] {
                self.paid_at[i] = Some(self.elapsed.max(self.cards_at));
            }
        }
        if self
            .paid_pending
            .is_some_and(|i| owners[i as usize] != 255 || owners == self.paid)
        {
            self.paid_pending = None;
        }
        self.paid = owners;
        self.paid_items = items;
        // AA3680 在所有参战席位的两排都选完时提前结束倒计时。
        let members = self
            .reward
            .free
            .iter()
            .filter(|slot| !slot.is_empty())
            .count();
        if members > 0
            && [self.owners, self.paid]
                .iter()
                .all(|row| row.iter().filter(|&&s| s != 255).count() == members)
        {
            let at = self.elapsed.min(self.cards_at + CARD_WAIT);
            self.closed.get_or_insert(at);
        }
    }

    /// AA3730 使用类型 1，免费牌和黄金牌独立选择，超时仅自动选免费牌。
    fn choose_paid(&mut self, card: u8) -> Option<(u16, Vec<u8>)> {
        if self.actions.rights.is_none()
            || !(self.cards_at..self.cards_at + CARD_WAIT).contains(&self.elapsed)
            || self.reward.cost == 0
            || self.paid_pending.is_some()
            || self.paid.contains(&self.seat)
            || self.paid.get(card as usize) != Some(&255)
        {
            return None;
        }
        self.paid_pending = Some(card);
        Some((SELECT_CARD, vec![1, card]))
    }

    /// 只读已由 74 揭开的本人黄金牌，用于回放对照实际扣款。
    pub(super) fn paid_gold(&self) -> Option<u32> {
        let index = self.paid.iter().position(|&s| s == self.seat)?;
        self.paid_items[index]
            .iter()
            .find(|v| v.0 == 0)
            .map(|v| v.1)
    }

    /// 419F8A…419FAA 收到 72 才切换到发牌阶段，丢弃等队友期间的时间。
    pub(super) fn score_scrolled(&mut self) {
        if !self.dealing && self.elapsed == self.cards_at - DEAL {
            self.dealing = true;
            self.last_wall = None;
        }
    }

    /// 419FB4 → AA7A20 收到 73 才进入阶段六。疲劳出现零则禁用前两项，空席为 FFFF。
    pub(super) fn rights(&mut self, values: [u16; 4]) {
        if self.dealing && self.elapsed == self.cards_at && self.actions.rights.is_none() {
            self.actions.rights = Some(!values.contains(&0));
            self.last_wall = None;
        }
    }

    /// AA24FC 和 AA3790 各发送一次，计时停在对应门槛时不会重发。
    pub(super) fn commands(&self, previous: i32, out: &mut Vec<(u16, Vec<u8>)>) {
        use dnf_protocol::dungeon::*;
        for (at, op) in [
            (self.cards_at - DEAL, SCORE_SCROLL_STATE),
            (self.cards_at, CARD_SELECT_RIGHT_STATE),
        ] {
            if previous < at && self.elapsed >= at {
                out.push((op, vec![]));
            }
        }
    }

    /// AA5F71 已有免费牌、等待自己应答或该牌已被占用时不再提交。
    fn choose(&mut self, card: u8) -> Option<(u16, Vec<u8>)> {
        if self.actions.rights.is_none()
            || self.pending.is_some()
            || self.owners.contains(&self.seat)
            || self.owners.get(usize::from(card)) != Some(&u8::MAX)
        {
            return None;
        }
        self.pending = Some(card);
        Some((SELECT_CARD, vec![0, card]))
    }

    /// AA8398 到 AA83C8 的四秒选择期结束后，沿用项目的免费牌领取策略，优先本人席位。
    pub(super) fn update(&mut self, wall: i32) -> Option<(u16, Vec<u8>)> {
        let delta = wall.wrapping_sub(self.last_wall.replace(wall).unwrap_or(wall)).max(0);
        self.elapsed = self.elapsed.saturating_add(delta);
        if self.actions.rights.is_none() {
            let limit = if self.dealing { self.cards_at } else { self.cards_at - DEAL };
            self.elapsed = self.elapsed.min(limit);
            return None;
        }
        if self.elapsed < self.cards_at + CARD_WAIT || self.automatic_rejected {
            return None;
        }
        (0..4).find_map(|i| self.choose((self.seat + i) % 4))
    }

    /// 4498C0 与 449910 只在跨越阶段时触发，角色或鼠标重绘不重复播放。
    pub(super) fn audio(&self, previous: i32, grade: u16, audio: &mut crate::audio::SceneAudio) {
        for (at, tag) in [
            (OPEN + STEP, "RESULT_CHARACTER"),
            (OPEN + 2 * STEP, "RESULT_CHARACTER"),
            (OPEN + 3 * STEP, "RESULT_CHARACTER"),
            (
                RANK,
                if grade >= 55 {
                    "RESULT_RANK1"
                } else {
                    "RESULT_RANK2"
                },
            ),
            (self.cards_at - DIVIDE - GLITTER, "REWARD_BOX_GLITTER"),
            (self.cards_at - DIVIDE, "REWARD_DIVIDE"),
        ] {
            if previous < at && at <= self.elapsed {
                audio.play(tag);
            }
        }
    }

    /// 0x821F 循环组在分数滚动结束或离开地下城时停止。
    pub(super) fn rolling(&self) -> bool {
        (OPEN + 2 * STEP..RANK).contains(&self.elapsed)
    }

    /// AA83B5 等待四秒或全员选完，随后保持五秒再淡出。
    pub(super) fn fade_at(&self) -> i32 {
        self.closed.unwrap_or(self.cards_at + CARD_WAIT) + CARD_SHOW
    }

    /// 离屏脚本使用和鼠标一致的窗口阶段，时间取自系统时钟组。
    pub(crate) fn stage(&self) -> &'static str {
        match self.elapsed {
            t if t < OPEN => "waiting",
            t if t < RANK => "score",
            t if t < EXPERIENCE => "rank",
            _ if !self.dealing => "experience",
            _ => crate::global::stage::GetRewardState(self),
        }
    }

    /// 发牌后分别由服务器资格、翻牌归属和窗口关闭时钟决定领奖阶段。
    pub(crate) fn reward_stage(&self) -> &'static str {
        match self.elapsed {
            _ if self.actions.rights.is_none() => "deal",
            t if t >= self.fade_at() + EPLP_DELAY => "finished",
            _ if self.owners.contains(&self.seat) => "revealed",
            _ => "cards",
        }
    }
}

impl DungeonScene {
    /// AA2A99、AA7B9E 的评分和翻牌占满画面。AA79B1 的第九阶段只占右上角。
    pub(crate) fn fullscreen_result(&self) -> bool {
        self.combat.tower_window.as_ref().is_some_and(|w|w.actions.rights.is_none()) || self.combat.window.as_ref().is_some_and(|w| {
            (OPEN..w.fade_at() + CARD_FADE).contains(&w.elapsed)
        })
    }

    /// 组队成员只消费频道同步的动作，避免向频道回发同一命令。
    pub(crate) fn eplp_received(&mut self, action: u8) {
        if let Some((w,_)) = self.result_actions() {
            w.hovered = Some(action);
        }
    }

    /// 控件坐标来自 EC0708，鼠标移入只更新候选动作，点击才确认。
    pub(crate) fn eplp_pointer(&mut self, pointer: Option<[i32; 2]>) {
        let action = pointer.and_then(|[x, y]| {
            EPLP_Y
                .iter()
                .position(|&top| (360..610).contains(&x) && (top..top + 23).contains(&y))
        });
        self.eplp(action.map(|i| i as u8), false);
    }

    /// 普通翻牌淡出或塔收到 158 后，才允许本机提交选择。
    fn result_actions(&mut self)->Option<(&mut Actions,i32)> {
        if let Some(w)=&mut self.combat.tower_window {
            w.actions.rights?;
            return Some((&mut w.actions,w.elapsed));
        }
        let w=self.combat.window.as_mut()?;
        if crate::global::stage::GetResultState(w)!="finished" {return None;}
        Some((&mut w.actions,w.elapsed))
    }

    /// AA4560 的悬停和点击共用 75，悬停消息间隔至少 500 毫秒。
    pub(crate) fn eplp(&mut self, action: Option<u8>, click: bool) {
        let Some((w,elapsed)) = self.result_actions() else {
            return;
        };
        if w.submitted.is_some() {
            return;
        }
        let Some(i) = action.filter(|&i| i == 2 || (i < 2 && w.rights == Some(true))) else {
            return;
        };
        if click {
            w.submitted = Some(i);
        } else if w.hovered == Some(i) || elapsed - w.hover_ms < 500 {
            return;
        }
        w.hovered = Some(i);
        w.hover_ms = elapsed;
        self.commands.push((
            dnf_protocol::dungeon::EPLP_COMMAND,
            vec![if click { 1 } else { 2 }, i],
        ));
    }

    /// 保存普通重试的地下城和难度，回城重开选图后再次通过入场检查。
    pub(crate) fn retry_request(&self) -> Option<dnf_protocol::dungeon::SelectDungeon> {
        Some(dnf_protocol::dungeon::SelectDungeon {
            dungeon_index: GetDuegonIndex(&self.entry)?,
            dungeon_difficulty: self.entry.difficulty(),
            mode: 0,
        })
    }

    /// AA3730 已经揭开的黄金牌不可再次购买。
    pub(crate) fn select_paid_card(&mut self, card: u8) {
        if let Some(cmd) = self
            .combat
            .window
            .as_mut()
            .and_then(|w| w.choose_paid(card))
        {
            self.commands.push(cmd);
        }
    }

    /// AA36D0 免费牌走命令 74 的类型零。
    pub(crate) fn select_card(&mut self, card: u8) {
        if let Some(w) = &mut self.combat.window
            && let Some(cmd) = w.choose(card)
        {
            self.commands.push(cmd);
        }
    }

    /// 评分和翻牌使用同一全屏命中范围，EPLP 保留面板以外的交互。
    pub(crate) fn draw_reward(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        character: &dnf_protocol::Character,
        members: &std::collections::BTreeMap<u16, dnf_protocol::Character>,
        gold: u32,
        leader: bool,
    ) -> Result<()> {
        if let Some(w)=&self.combat.tower_window {
            if self.fullscreen_result() {scene.begin_modal();}
            let mut panel=Panel {scene, assets, opacity:255};
            if w.actions.rights.is_some() {return panel.eplp(&w.actions,leader);}
            let mut players=[None;4];
            players[usize::from(self.local_seat.unwrap_or(0))]=Some(character);
            for member in &self.others {
                players[usize::from(member.seat)]=members.get(&member.active.actor_id);
            }
            return panel.tower(w,font,players,self.local_seat.unwrap_or(0));
        }
        let Some(w) = &self.combat.window else {
            return Ok(());
        };
        if w.elapsed < OPEN {
            return Ok(());
        }
        if self.fullscreen_result() {
            scene.begin_modal();
        }
        let mut panel = Panel {
            scene,
            assets,
            opacity: 255,
        };
        if !w.dealing {
            panel.score(w, &self.report, self.combat.battle.score.hit_count())?;
        } else if w.actions.rights.is_none() {
            panel.deal(w.elapsed - w.cards_at + DEAL)?;
        } else if w.elapsed < w.fade_at() + CARD_FADE {
            let mut players = [None; 4];
            players[usize::from(w.seat)] = Some(character);
            for member in &self.others {
                players[usize::from(member.seat)] = members.get(&member.active.actor_id);
            }
            panel.cards(w, font, players, gold)?;
        } else if crate::global::stage::GetResultState(w) == "finished" {
            panel.eplp(&w.actions, leader)?;
        }
        Ok(())
    }
}

struct Panel<'a> {
    scene: &'a mut Scene,
    assets: &'a mut Assets,
    opacity: u8,
}
impl Panel<'_> {
    /// 保留 IMG 的裁剪原点。部分 Reward 帧用整个 640×480 画布定位。
    fn sprite(&mut self, path: &str, frame: i32, pos: [i32; 2]) -> Result<ControlId> {
        let id = image(self.scene, self.assets, "dungeon-result", path, frame, pos)?;
        self.scene.set_alpha(id, self.opacity)?;
        Ok(id)
    }

    /// AA2AEB…AA2BFE 各数字组的负号索引、字距与对齐方式，交由公共 NumberSet 排版。
    fn number(&mut self, first: i32, value: i32, pos: [i32; 2]) -> Result<()> {
        let (spacing, alignment) = match first {
            46 => (-3, 2),
            150 => (-4, 2),
            161 => (-4, 1),
            _ => (-5, 2),
        };
        self.digits(first, value, pos, spacing, alignment)
    }

    /// 同一组数字可左右对齐，分母按 AA2B88 从写入点起向右排列。
    fn digits(
        &mut self,
        first: i32,
        value: i32,
        pos: [i32; 2],
        spacing: i32,
        alignment: i32,
    ) -> Result<()> {
        let id = self.scene.add_control(
            Control::new(
                "dungeon-result-value",
                pos,
                Parameters::NumberSet(NumberSet {
                    path: RESULT.into(),
                    first_frame: first,
                    digits: 7,
                    spacing,
                    alignment,
                    value,
                    zero_pad: false,
                }),
            )?,
            self.assets,
        )?;
        self.scene.set_alpha(id, self.opacity)
    }

    /// AA18C0 的总分、操作、技巧、被击数及 AA07D0 的九档印章。
    fn score(
        &mut self,
        w: &ResultWindow,
        report: &dnf_protocol::dungeon::PlayResult,
        hits: i32,
    ) -> Result<()> {
        let t = w.elapsed;
        let opacity = alpha(t - OPEN, STEP).min(alpha(w.cards_at - DEAL - t, STEP));
        self.opacity = opacity.min(220);
        // AA1945 访问的 Reward 第 33 帧在本包画布为 0×0。
        let owner = self.sprite(RESULT, 0, [94, 63])?;
        // AA2556…AA2725 给总分、操作、技巧、被击数、评分和经验设置各自的原文帮助。
        for (row, [x, y, right, bottom]) in [
            [105, 77, 528, 121],
            [105, 134, 528, 165],
            [105, 167, 528, 198],
            [105, 200, 528, 231],
            [73, 236, 294, 458],
            [319, 423, 521, 450],
        ]
        .into_iter()
        .enumerate()
        {
            if (row == 4 && t < RANK) || (row == 5 && t < EXPERIENCE) {
                continue;
            }
            let help = self.assets.strings.getStr(0x1d1 + row as i32)?;
            self.scene.register_help_at(
                owner,
                [x - 94, y - 63, right - x, bottom - y],
                crate::help::HelpAnchor::AbovePointer([0, 0]),
                help.to_owned(),
            )?;
        }
        self.opacity = opacity;
        self.sprite(RESULT, 12, [264, 13])?;
        if t >= OPEN + STEP {
            let score =
                (i32::from(report.style) + i32::from(report.technic) + report.hit_adjustment)
                    .max(0);
            self.number(26, score, [351, 86])?;
            self.sprite(RESULT, 24, [351, 84])?;
            // 52D23C 写入总上限 140，52D252 与 52D268 写入两行各自的上限 70。
            self.digits(26, 140, [381, 86], -5, 0)?;
        }
        for (i, (value, y)) in [(report.style, 141), (report.technic, 175)]
            .into_iter()
            .enumerate()
        {
            let ms = t - OPEN - (i as i32 + 2) * STEP;
            if ms < 0 {
                continue;
            }
            // AA0740 的滚动时间至少 400 毫秒，实际行的起点仍由阶段计时决定。
            let value = i32::from(value);
            let duration = value.clamp(400, 1000);
            let value = value * ms.min(duration) / duration;
            self.sprite(RESULT, 14 + i as i32, [172, y])?;
            self.number(46, value, [312, y + 1])?;
            let gauge_y = if i == 0 { 139 } else { 172 };
            self.sprite(RESULT, 78, [364, gauge_y])?;
            let gauge = self.sprite(RESULT, 23, [366, gauge_y + 2])?;
            let width = (value * 161 / 70).min(161);
            if width > 0 {
                self.scene.set_image_clip(gauge, Some([0, 0, width, 480]))?;
            } else {
                self.scene.set_alpha(gauge, 0)?;
            }
            let percentage = width * 100 / 161;
            self.number(67, percentage, [451, gauge_y + 4])?;
            self.sprite(RESULT, 26, [451, gauge_y + 4])?;
        }
        if t >= OPEN + 4 * STEP {
            self.sprite(RESULT, 16, [172, 207])?;
            let duration = hits.clamp(400, 1000);
            self.number(
                57,
                hits * (t - OPEN - 4 * STEP).min(duration) / duration,
                [312, 209],
            )?;
        }
        if t >= RANK {
            self.opacity = alpha(t - RANK, STEP).min(opacity);
            let id = additive_image(
                self.scene,
                self.assets,
                "result-rank-circle",
                RESULT,
                2,
                [71, 245],
            )?;
            self.scene.set_alpha(id, self.opacity)?;
            let frame = 11 - dnf_game::dungeon::score::Score::grade_index(report.grade);
            self.sprite(RESULT, frame, [116, 289])?;
            self.sprite(RESULT, 13, [232, 324])?;
        }
        if t >= EXPERIENCE {
            self.experience(w, opacity)?;
        }
        Ok(())
    }

    /// AA1570 的经验分项表，未生效的分项使用图集内对应的暗色标题。
    fn experience(&mut self, w: &ResultWindow, opacity: u8) -> Result<()> {
        let position = |name: &str| -> Result<[i32; 2]> {
            Ok([
                w.layout.int(&format!("{name}x"))?,
                w.layout.int(&format!("{name}y"))?,
            ])
        };
        self.opacity = opacity.min(200);
        self.sprite(RESULT, 178, [297, 269])?;
        self.opacity = opacity;
        let mut ms = w.elapsed - EXPERIENCE;
        let base = w.reward.base.saturating_sub(w.reward.party);
        let mut total = u64::from(base) * ms.min(1000) as u64 / 1000;
        for (i, (key, value)) in w.bonuses().into_iter().enumerate() {
            let [x, y] = position(key)?;
            let active = value > 0 && ms >= 1000;
            self.sprite(RESULT, 179, [x, y + 2])?;
            let frame = 181 + 2 * i as i32 + i32::from(!active);
            let width = self.assets.sprite(RESULT, frame)?.canvas[0];
            self.sprite(RESULT, frame, [x + (116 - width) / 2, y + 3])?;
            if value > 0 {
                ms -= 1000;
                if active {
                    let shown = (u64::from(value) * ms.min(1000) as u64 / 1000) as u32;
                    total += u64::from(shown);
                    // AA135F 仅当前加成项向上浮动，下一项开始后保留已激活的标题。
                    if ms < 1000 {
                        self.opacity = opacity.min(alpha(1000 - ms, 350));
                        self.number(
                            161,
                            value.min(9_999_999) as i32,
                            [x + 58, y - 10 - 40 * ms / 1000],
                        )?;
                        self.opacity = opacity;
                    }
                }
            }
        }
        self.sprite(RESULT, 139, position("totbg")?)?;
        self.sprite(RESULT, 173, position("expstr")?)?;
        self.number(150, total.min(9_999_999) as i32, position("expnum")?)
    }

    /// AA2F70、AA3070、AA3950 先让箱体和魔法阵出现，再从中央分向四个席位。
    fn deal(&mut self, ms: i32) -> Result<()> {
        self.opacity = alpha(ms, CHEST);
        self.sprite(REWARD, 84, [0, -62])?;
        self.sprite(REWARD, 35, [0, 0])?;
        let time = ms - CHEST;
        if time < GLITTER {
            self.sprite(REWARD, 53, [0, 0])?;
            if time >= 0 {
                self.opacity = alpha(time, GLITTER);
                let glow =
                    additive_image(self.scene, self.assets, "reward-chest", REWARD, 54, [0, 0])?;
                self.scene.set_alpha(glow, self.opacity)?;
            }
        } else {
            let time = time - GLITTER;
            for i in 0..4 {
                let [x, y] = card_position(i);
                let from = (640 - CARD_STEP) / 2;
                let x = from + (x - from) * time.min(1200) / 1200;
                self.sprite(REWARD, 36 + (time % 800) / 200, [x, y])?;
            }
        }
        Ok(())
    }
    /// AA4560、EC0708 和 EC0720。面板、发光叠层和按钮分别按各自的原点定位。
    fn eplp(&mut self, w: &Actions, leader: bool) -> Result<()> {
        self.sprite(EPLP, 0, [352, 22])?;
        for (i, y) in EPLP_Y.into_iter().enumerate() {
            if w.hovered == Some(i as u8) {
                additive_image(
                    self.scene,
                    self.assets,
                    "eplp-highlight",
                    EPLP,
                    13 + i as i32,
                    [355, y - 36],
                )?;
            }
            let first = 1 + i as i32 * 4;
            let id = self.scene.add_control(
                Control::new(
                    format!("eplp-action-{i}"),
                    [360, y],
                    Parameters::Button(Button {
                        path: EPLP.into(),
                        frames: [first, first + 1, first + 2, first + 3],
                    }),
                )?,
                self.assets,
            )?;
            SetEnableControl(
                self.scene,
                id,
                !(!leader || w.submitted.is_some() || (i < 2 && w.rights != Some(true))),
            )?;
        }
        Ok(())
    }

    /// AA5827、AA5D77 按归属席位绘制 Waiting 头像。姓名只占头像右侧的区域。
    fn owner(
        &mut self,
        font: &mut Font,
        who: &dnf_protocol::Character,
        seat: u8,
        local: u8,
        x: i32,
        paid: bool,
    ) -> Result<()> {
        let y = if paid { 313 } else { 60 };
        self.sprite(REWARD, if seat == local { 60 } else { 61 }, [x + 3, y])?;
        let mut character = who.clone();
        crate::town::presence::town_appearance(&mut character)?;
        let first = self.scene.document().controls.len();
        crate::appearance::AppearanceMotion::add_preview_rect(
            self.scene,
            self.assets,
            &character,
            &format!("card-face-{paid}-{seat}"),
            [x + 10, y + 5, 24, 24],
        )?;
        for index in first..self.scene.document().controls.len() {
            self.scene.set_alpha(ControlId(index), self.opacity)?;
        }
        let width = font.width(&who.name)?.min(108);
        crate::layout::text(
            self.scene,
            self.assets,
            font,
            "card-owner",
            &who.name,
            [x + 91 - width / 2, y + 13, width, 13],
            [255, 255, 255, self.opacity],
        )?;
        Ok(())
    }

    /// AA5240、AA5A10 的金币和装备图标。按牌行使用不同的奖励文字和位置。
    fn contents(
        &mut self,
        font: &mut Font,
        items: &[(u32, u32)],
        x: i32,
        paid: bool,
    ) -> Result<()> {
        let gold = items.iter().find(|v| v.0 == 0).map_or(0, |v| v.1);
        if let Some(&(id, _)) = items.iter().find(|v| v.0 != 0) {
            let catalog = self.assets.equipment()?;
            let icon = catalog.icon(id)?;
            self.sprite(
                &icon.path,
                icon.frame,
                [x + 64, if paid { 373 } else { 120 }],
            )?;
            let fields = catalog.item_info(&self.assets.pvf, id)?;
            if let Some(name) = fields.field("[name]").and_then(|f| f.text.as_ref()) {
                let name = self.assets.script_text(name)?;
                let [r, g, b, _] = crate::game_ui::item_info::rarity(
                    fields.number("[rarity]").unwrap_or_default(),
                    false,
                )
                .to_le_bytes();
                let width = font.width(&name)?.min(144);
                crate::layout::text(
                    self.scene,
                    self.assets,
                    font,
                    "reward-item",
                    &name,
                    [x + 78 - width / 2, if paid { 410 } else { 157 }, width, 13],
                    [r, g, b, self.opacity],
                )?;
            }
        }
        let text = self
            .assets
            .strings
            .getStr(476)?
            .replace("%d", &gold.to_string());
        let width = font.width(&text)?;
        crate::layout::text(
            self.scene,
            self.assets,
            font,
            "reward-gold",
            &text,
            [x + 78 - width / 2, if paid { 432 } else { 179 }, width, 13],
            [255, 255, 255, self.opacity],
        )?;
        Ok(())
    }

    /// AA7A50 的两排分别从 103、356 开始，各自只开放未选的四个席位。
    fn cards(
        &mut self,
        w: &ResultWindow,
        font: &mut Font,
        players: [Option<&dnf_protocol::Character>; 4],
        balance: u32,
    ) -> Result<()> {
        let elapsed = w.elapsed - w.cards_at;
        self.opacity = alpha(w.fade_at() + CARD_FADE - w.elapsed, CARD_FADE);
        self.sprite(REWARD, 84, [0, -62])?;
        let free = !w.owners.contains(&w.seat) && elapsed < CARD_WAIT;
        let paid = w.reward.cost > 0 && !w.paid.contains(&w.seat) && elapsed < CARD_WAIT;
        if free {
            self.sprite(REWARD, 82, [-3, -226])?;
        }
        if paid {
            self.sprite(REWARD, 101, [0, 1])?;
        }
        if (free || paid) && elapsed >= 1000 {
            self.sprite(REWARD, 62 + 4 - elapsed / 1000, [561, -8])?;
        }
        for row in 0..=usize::from(w.reward.cost > 0) {
            let is_paid = row == 1;
            let owners = if is_paid { w.paid } else { w.owners };
            for (i, seat) in owners.into_iter().enumerate() {
                let [x, top] = card_position(i);
                let y = if is_paid { 356 } else { top };
                if seat == 255 {
                    let affordable = balance >= w.reward.cost;
                    let frame = if is_paid {
                        if affordable { 124 } else { 135 }
                    } else {
                        36 + (elapsed % 800) / 200
                    };
                    let enabled = if is_paid {
                        paid && affordable && w.paid_pending.is_none()
                    } else {
                        free && w.pending.is_none()
                    };
                    if enabled {
                        let name = if is_paid { "paid" } else { "card" };
                        let frames = if is_paid {
                            [124, 124, 124, 135]
                        } else {
                            [frame, 46, 85, 45]
                        };
                        let id = self.scene.add_control(
                            Control::new(
                                format!("result-{name}-{i}"),
                                [x, y],
                                Parameters::Button(Button {
                                    path: REWARD.into(),
                                    frames,
                                }),
                            )?,
                            self.assets,
                        )?;
                        self.scene.set_size(id, [CARD_STEP, 103])?;
                    } else {
                        self.sprite(
                            REWARD,
                            if elapsed >= CARD_WAIT { 45 } else { frame },
                            [x, y],
                        )?;
                    }
                    if is_paid && affordable && elapsed < CARD_WAIT {
                        self.number(46, w.reward.cost as i32, [x + 110, y + 56])?;
                    }
                    continue;
                }
                let at = if is_paid { w.paid_at[i] } else { w.revealed[i] };
                let age = w.elapsed - at.unwrap_or(w.cards_at);
                // AA6889、AA6B23 分两次调用 BC7400，围绕 x=76 收起卡背再展开正面。
                if age < 2 * FLIP {
                    let scale = (age - FLIP).abs() as f32 / FLIP as f32;
                    if scale > 0. {
                        for &frame in if age < FLIP { &[85][..] } else { &[41, 42][..] } {
                            let id = self.sprite(REWARD, frame, [x, y])?;
                            self.scene.set_image_scale(id, [76, 0], [scale, 1.])?;
                        }
                    }
                    continue;
                }
                self.sprite(REWARD, 41, [x, y])?;
                // AA6A19、AA6CB1 根据金钱之外有无装备，分别显示物品框或空牌图案。
                let items = if is_paid {
                    &w.paid_items[i]
                } else {
                    &w.reward.free[usize::from(seat)]
                };
                self.sprite(REWARD, if items.len() > 1 { 43 } else { 44 }, [x, y])?;
                if let Some(who) = players[usize::from(seat)] {
                    self.owner(font, who, seat, w.seat, x, is_paid)?;
                }
                self.contents(font, items, x, is_paid)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 大帧不能跳过 72、73，应答到达才重启各阶段计时，等待时不能选牌。
    fn open_cards(w: &mut ResultWindow, start: i32) -> i32 {
        let mut commands = Vec::new();
        let deal = start.wrapping_add(w.cards_at);
        w.update(deal);
        w.commands(0, &mut commands);
        assert_eq!(w.stage(), "experience");
        assert_eq!(w.choose(0), None);
        w.score_scrolled();
        w.update(deal);
        let previous = w.elapsed;
        let ready = deal.wrapping_add(DEAL);
        w.update(ready);
        w.commands(previous, &mut commands);
        assert_eq!(w.stage(), "deal");
        assert_eq!(w.choose(0), None);
        assert_eq!(w.choose_paid(0), None);
        assert_eq!(commands, [(72, vec![]), (73, vec![])]);
        w.rights([1; 4]);
        w.update(ready);
        ready
    }

    /// 无变化的私有应答释放选中状态，其他玩家抢到无关卡位的广播则继续等待。
    #[test]
    fn review_rejected_card() -> Result<()> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
        let assets = Assets::open(&root)?;
        let mut w = ResultWindow::new(&assets, ClearReward::default(), 0)?;
        w.update(0);
        let ready = open_cards(&mut w, 0);
        assert!(w.choose(0).is_some());
        let owners = [255, 1, 255, 255];
        w.confirm(owners);
        assert!(w.choose(2).is_none());
        w.confirm(owners);
        assert!(w.choose(2).is_some());
        w.confirm(owners);
        let end = ready + CARD_WAIT;
        assert!(w.update(end).is_some());
        w.confirm(owners);
        assert!(w.update(end + 1).is_none());
        assert!(!w.owners.contains(&w.seat));
        Ok(())
    }

    /// 真实 35 收到后，抢同一张、重复点击、落选与超时都依赖频道返回的牌号，不推测奖励归属。
    #[test]
    fn competing_cards() -> Result<()> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
        let assets = Assets::open(&root)?;
        let mut reward = ClearReward {
            base: 100,
            party: 25,
            rank: 5,
            channel: 10,
            ..Default::default()
        };
        reward.free[0].push((0, 11));
        reward.free[1].push((0, 22));
        let mut w = ResultWindow::new(&assets, ClearReward::parse(&reward.body()?)?, 1)?;
        let start = i32::MAX - 10;
        assert_eq!(w.update(start), None);
        assert_eq!(w.choose(1), None);
        let ready = open_cards(&mut w, start);
        assert_eq!(w.update(ready), None);
        assert_eq!(w.choose(4), None);
        assert_eq!(w.choose(1), Some((SELECT_CARD, vec![0, 1])));
        assert_eq!(w.choose(0), None);
        w.confirm([255, 0, 255, 255]);
        assert_eq!(w.choose(1), None);
        let end = ready.wrapping_add(CARD_WAIT);
        assert_eq!(w.update(end.wrapping_sub(1)), None);
        assert_eq!(w.update(end), Some((SELECT_CARD, vec![0, 2])));
        assert_eq!(w.update(end.wrapping_add(1)), None);
        w.confirm([255, 0, 1, 255]);
        assert_eq!(w.gold(w.owners[2]), Some(22));
        assert_eq!(w.update(end.wrapping_add(2)), None);
        assert_eq!(w.choose(3), None);
        assert_eq!(w.stage(), "revealed");
        assert_eq!(w.update(end.wrapping_add(CARD_SHOW + EPLP_DELAY)), None);
        assert_eq!(w.stage(), "finished");
        Ok(())
    }
}
