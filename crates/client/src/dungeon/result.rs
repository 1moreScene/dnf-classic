//! 42C27F 启动通关评分。时间推进、绘制和 74 的席位确认彼此独立，场景重建不会重领。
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

pub(super) struct ResultWindow {
    pub(super) reward: ClearReward,
    layout: dnf_pvf::sd::Document,
    seat: u8,
    started: Option<i32>,
    pub(super) elapsed: i32,
    pub(super) owners: [u8; 4],
    pending: Option<u8>,
    automatic_rejected: bool,
    revealed: [Option<i32>; 4],
    gold_icon: (String, i32),
    cards_at: i32,
}

impl ResultWindow {
    /// 图标来自当前版本的金币 STK，经验坐标和分项顺序来自 AA2C3C 的 SD。
    pub(super) fn new(assets: &Assets, reward: ClearReward, seat: u8) -> Result<Self> {
        let layout = dnf_pvf::sd::Document::parse(&assets.pvf.read("data/ui/newresult.sd")?)?;
        let gold_icon = combat::item_image(&assets.pvf, 0, false)?;
        let mut window = Self {
            reward,
            layout,
            seat,
            started: None,
            elapsed: 0,
            owners: [u8::MAX; 4],
            pending: None,
            automatic_rejected: false,
            revealed: [None; 4],
            gold_icon,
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
            ("evt", 0),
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

    /// AA5F71 已有免费牌、等待自己应答或该牌已被占用时不再提交。
    fn choose(&mut self, card: u8) -> Option<(u16, Vec<u8>)> {
        if self.elapsed < self.cards_at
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
        self.elapsed = wall.wrapping_sub(*self.started.get_or_insert(wall)).max(0);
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

    /// 离屏脚本使用和鼠标一致的窗口阶段，时间取自系统时钟组。
    pub(super) fn stage(&self) -> &'static str {
        match self.elapsed {
            t if t < OPEN => "waiting",
            t if t < RANK => "score",
            t if t < EXPERIENCE => "rank",
            t if t < self.cards_at - DEAL => "experience",
            t if t < self.cards_at => "deal",
            t if t >= self.cards_at + CARD_WAIT + CARD_SHOW + CARD_FADE => "finished",
            _ if self.owners.contains(&self.seat) => "revealed",
            _ => "cards",
        }
    }
}

impl DungeonScene {
    /// 只有四张免费牌的原生按钮能进入命令 74。
    pub(crate) fn select_card(&mut self, card: u8) {
        if let Some(w) = &mut self.combat.window
            && let Some(cmd) = w.choose(card)
        {
            self.commands.push(cmd);
        }
    }

    /// 通关覆盖层放在 HUD 之后，仍使用原来的输入、图集及数字控件。
    pub(crate) fn draw_reward(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        name: &str,
    ) -> Result<()> {
        let Some(w) = &self.combat.window else {
            return Ok(());
        };
        if w.elapsed < OPEN {
            return Ok(());
        }
        let mut panel = Panel {
            scene,
            assets,
            opacity: 255,
        };
        if w.elapsed < w.cards_at - DEAL {
            panel.score(w, &self.report, self.combat.battle.score.hit_count())?;
        } else if w.elapsed < w.cards_at {
            panel.deal(w.elapsed - w.cards_at + DEAL)?;
        } else if w.elapsed < w.cards_at + CARD_WAIT + CARD_SHOW + CARD_FADE {
            let mut names = [None; 4];
            names[usize::from(w.seat)] = Some(name);
            for member in &self.others {
                names[usize::from(member.seat)] = Some(member.name.as_str());
            }
            panel.cards(w, font, names)?;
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
            let value = i32::from(value) * ms.min(STEP) / STEP;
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
            self.number(57, hits, [312, 209])?;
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
            let frame = match report.grade {
                105 => 3,
                95 => 4,
                85 => 5,
                70 => 6,
                55 => 7,
                45 => 8,
                40 => 9,
                35 => 10,
                _ => 11,
            };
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
    /// AA3CC0、AA5F50 以独立命中矩形承接原始大画布卡背，确认后沿 AA6889 的两段翻面时间播放。
    fn cards(&mut self, w: &ResultWindow, font: &mut Font, names: [Option<&str>; 4]) -> Result<()> {
        let elapsed = w.elapsed - w.cards_at;
        self.opacity = alpha(CARD_WAIT + CARD_SHOW + CARD_FADE - elapsed, CARD_FADE);
        self.sprite(REWARD, 84, [0, -62])?;
        let choosing = !w.owners.contains(&w.seat) && elapsed < CARD_WAIT;
        if choosing {
            self.sprite(REWARD, 82, [-3, -226])?;
            if elapsed >= 1000 {
                self.sprite(REWARD, 62 + 4 - elapsed / 1000, [561, -8])?;
            }
        }
        for (i, &seat) in w.owners.iter().enumerate() {
            let [x, y] = card_position(i);
            if seat == u8::MAX {
                let frame = 36 + (elapsed % 800) / 200;
                if choosing && w.pending.is_none() {
                    let id = self.scene.add_control(
                        Control::new(
                            format!("result-card-{i}"),
                            [x, y],
                            Parameters::Button(Button {
                                path: REWARD.into(),
                                frames: [frame, 46, 85, 45],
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
                continue;
            }
            let age = w.elapsed - w.revealed[i].unwrap_or(w.cards_at);
            if age < FLIP {
                self.sprite(REWARD, 85, [x, y])?;
                continue;
            }
            self.sprite(REWARD, 41, [x, y])?;
            if age < 2 * FLIP {
                self.sprite(REWARD, 42, [x, y])?;
                continue;
            }
            if let Some(Some(name)) = names.get(usize::from(seat)) {
                self.sprite(REWARD, if seat == w.seat { 60 } else { 61 }, [x + 3, 60])?;
                let width = font.width(name)?;
                crate::layout::text(
                    self.scene,
                    self.assets,
                    font,
                    "card-owner",
                    name,
                    [x + (CARD_STEP - width) / 2, 73, width, 13],
                    [255, 255, 255, self.opacity],
                )?;
            }
            if let Some(gold) = w.gold(seat) {
                let (path, frame) = &w.gold_icon;
                let [width, height] = self.assets.sprite(path, *frame)?.canvas;
                self.sprite(
                    path,
                    *frame,
                    [x + (CARD_STEP - width) / 2, y + (103 - height) / 2],
                )?;
                self.number(46, gold as i32, [x + 127, y + 78])?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 无变化的私有应答释放选中状态，其他玩家抢到无关卡位的广播则继续等待。
    #[test]
    fn review_rejected_card() -> Result<()> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
        let assets = Assets::open(&root)?;
        let mut w = ResultWindow::new(&assets, ClearReward::default(), 0)?;
        w.update(0);
        w.update(w.cards_at);
        assert!(w.choose(0).is_some());
        let owners = [255, 1, 255, 255];
        w.confirm(owners);
        assert!(w.choose(2).is_none());
        w.confirm(owners);
        assert!(w.choose(2).is_some());
        w.confirm(owners);
        let end = w.cards_at + CARD_WAIT;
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
        let ready = start.wrapping_add(w.cards_at);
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
        assert_eq!(w.update(end.wrapping_add(CARD_SHOW + CARD_FADE)), None);
        assert_eq!(w.stage(), "finished");
        Ok(())
    }
}
