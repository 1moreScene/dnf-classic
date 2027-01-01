//! 42A941、42AD85、42AF24 依次接收记录、牌面、再战资格。各窗口的计时由客户端独立推进。
use super::*;
use dnf_protocol::dungeon::{TowerRanking, TowerRewards};

mod ranking;
mod reward;

const RANK_IMG: &str = "interface/deathtower_rank.img";
const PRIZE_IMG: &str = "interface/deathtower_reward.img";

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Stage {
    Ranking,
    Title,
    Seats,
    Cards,
    Experience,
    Fade,
    Menu,
}

pub(in crate::dungeon) struct TowerWindow {
    ranking: TowerRanking,
    rest: std::cell::OnceCell<crate::appearance::AppearanceMotion>,
    cards: Option<reward::Prizes>,
    participants: [bool; 4],
    slots: usize,
    stage: Stage,
    elapsed: i32,
    previous: i32,
    last: Option<i32>,
    pub(super) actions: Actions,
}
impl TowerWindow {
    /// ACACB0 收到当前成绩、个人成绩和前五名才开启。ACC840 为每席预留十个槽。
    pub(in crate::dungeon) fn new(
        ranking: TowerRanking,
        script: &dnf_pvf::town::dungeon::DungeonScript,
    ) -> Result<Self> {
        let slots = script
            .tower_max_clear_item_num()
            .context("missing tower card limit")?
            .min(10);
        Ok(Self {
            ranking,
            rest: Default::default(),
            cards: None,
            participants: [false; 4],
            slots,
            stage: Stage::Ranking,
            elapsed: 0,
            previous: 0,
            last: None,
            actions: Default::default(),
        })
    }

    /// 42ADF6、42AEF1 以发牌时的队伍保存各席。玩家随后退队也保留姓名栏和已发牌面。
    pub(in crate::dungeon) fn reward(
        &mut self,
        assets: &mut Assets,
        cards: TowerRewards,
        participants: [bool; 4],
    ) -> Result<()> {
        if self.cards.is_none() {
            self.cards = Some(reward::Prizes::new(assets, cards, participants)?);
            self.participants = participants;
        }
        Ok(())
    }

    /// 4230F0 只登记权限，不会关闭排名或翻牌。
    pub(in crate::dungeon) fn rights(&mut self, remain: u8) {
        if self.cards.is_some() {
            self.actions.rights.get_or_insert(remain != 0);
        }
    }

    /// ACCBD0 进入 7 后才切换模态、绘制按钮和接收 75 的本地输入。
    pub(super) fn menu(&self) -> bool {
        self.stage == Stage::Menu
    }

    /// ACB590 的悬停节流从按钮启用时起算。
    pub(super) fn menu_actions(&mut self) -> Option<(&mut Actions, i32)> {
        self.menu().then_some((&mut self.actions, self.elapsed))
    }

    /// 离屏回放分别等待三条通知，避免用机器运行速度推算频道发包时刻。
    pub(in crate::dungeon) fn notification(&self) -> u16 {
        use dnf_protocol::dungeon::{DEATHTOWER_EPLP, DEATHTOWER_RANKING, DEATHTOWER_REWARD};
        if self.actions.rights.is_some() {
            DEATHTOWER_EPLP
        } else if self.cards.is_some() {
            DEATHTOWER_REWARD
        } else {
            DEATHTOWER_RANKING
        }
    }

    /// 记录当前窗口和阶段时间，供宽屏回放检查，绘制和输入均不读此快照。
    pub(in crate::dungeon) fn inspect(&self) -> serde_json::Value {
        serde_json::json!({"stage":format!("{:?}",self.stage), "ms":self.elapsed,
            "floor":self.ranking.floor, "slots":self.slots, "notification":self.notification(),
            "rewards":self.cards.as_ref().map(reward::Prizes::values),
            "experience":self.cards.as_ref().map(|cards|cards.experience)})
    }

    /// ACB070、ACCEE0 每次最多换一个阶段。场景重绘、迟到的通知和重复通知均不重启时钟。
    pub(in crate::dungeon) fn update(
        &mut self,
        now: i32,
        audio: &mut crate::audio::SceneAudio,
    ) -> bool {
        let Some(last) = self.last.replace(now) else {
            audio.play("M_RESULT");
            return false;
        };
        let delta = now.wrapping_sub(last).max(0);
        let previous = self.elapsed;
        self.previous = previous;
        self.elapsed = if self.stage == Stage::Ranking {
            ranking::advance(previous, delta)
        } else {
            previous.saturating_add(delta)
        };
        let next = match self.stage {
            Stage::Ranking => {
                if previous < ranking::RANK_SOUND && self.elapsed >= ranking::RANK_SOUND {
                    audio.play("EVILTOWER_UI_NEW");
                }
                if self.elapsed < ranking::RANK_END {
                    return false;
                }
                Stage::Title
            }
            Stage::Title if self.elapsed >= 800 && self.cards.is_some() => Stage::Seats,
            Stage::Seats if self.elapsed >= 1000 => Stage::Cards,
            Stage::Cards => {
                if !self.open_cards(audio) {
                    return false;
                }
                audio.play("EVILTOWER_UI_FLASH");
                Stage::Experience
            }
            Stage::Experience if self.elapsed >= 2000 => Stage::Fade,
            Stage::Fade if self.elapsed >= 1200 && self.actions.rights.is_some() => Stage::Menu,
            _ => return false,
        };
        self.stage = next;
        self.elapsed = 0;
        self.previous = 0;
        self.menu() && self.actions.rights == Some(false)
    }
}
impl Panel<'_> {
    /// AC9880、ACB440 在本版调用的两帧均为零画布。保留原图集引用和空帧判定。
    fn tower_background(&mut self, w: &TowerWindow, opacity: u8) -> Result<()> {
        if self.assets.sprite(REWARD, 33)?.canvas != [0, 0] {
            let id = crate::layout::page_background(
                self.scene,
                self.assets,
                "tower-background",
                REWARD,
                33,
                [0, 0],
            )?;
            self.scene.set_alpha(id, opacity.min(220))?;
        }
        let light = self.assets.sprite(RESULT, 1)?;
        if light.canvas != [0, 0] {
            let id = additive_image(self.scene, self.assets, "tower-light", RESULT, 1, [111, 31])?;
            self.scene.set_image_scale(
                id,
                [light.width as i32 / 2, light.height as i32 / 2],
                [1.; 2],
            )?;
            let style = self.scene.sprite_styles.entry(id.index()).or_default();
            style.effect = 2;
            style.rotation = w.last.unwrap_or_default() as u32 as f32 / 30000.;
            style.rgba = [255, 255, 255, opacity.min(120)];
        }
        Ok(())
    }

    /// 窗口只读当前阶段，不能因为 157、158 已入队就跳过排行或领奖。
    pub(super) fn tower(
        &mut self,
        w: &TowerWindow,
        font: &mut Font,
        players: [Option<&dnf_protocol::Character>; 4],
        local: u8,
    ) -> Result<()> {
        match w.stage {
            Stage::Ranking => self.tower_ranking(w, font, players, local),
            Stage::Menu => Ok(()),
            _ => self.tower_rewards(w, font, players, local),
        }
    }
}

#[cfg(test)]
include!("tower_test.rs");
