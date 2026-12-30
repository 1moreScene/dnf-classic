//! 42A941、42AD85、42AF24 只消费频道发来的成绩与奖品。这里没有普通翻牌的选择请求。
use super::*;
use dnf_protocol::dungeon::{TowerRanking, TowerRewards};

const RANK_IMG: &str = "interface/deathtower_rank.img";
const PRIZE_IMG: &str = "interface/deathtower_reward.img";

pub(in crate::dungeon) struct TowerWindow {
    ranking: TowerRanking,
    cards: Option<TowerRewards>,
    pub(super) actions: Actions,
    pub(super) elapsed: i32,
    last: Option<i32>,
}
impl TowerWindow {
    /// ACACB0 收到当前成绩、个人成绩和前五名才开启。
    pub(in crate::dungeon) fn new(ranking: TowerRanking) -> Self {
        Self {
            ranking,
            cards: None,
            actions: Default::default(),
            elapsed: 0,
            last: None,
        }
    }
    /// ACB580 的经验只属于本机，四席奖励在同一窗口显示。
    pub(in crate::dungeon) fn reward(&mut self, cards: TowerRewards) {
        self.cards.get_or_insert(cards);
    }
    /// 42AF24 的门票状态只影响再次进入，不阻止回城。
    pub(in crate::dungeon) fn rights(&mut self, remain: u8) {
        if self.cards.is_some() {
            self.actions.rights.get_or_insert(remain != 0);
        }
    }
    /// 用界面时钟限制悬停发送，战斗时钟已在清场时停下。
    pub(in crate::dungeon) fn update(&mut self, now: i32) {
        self.elapsed = self.elapsed.saturating_add(
            now.wrapping_sub(self.last.replace(now).unwrap_or(now))
                .max(0),
        );
    }
}
impl Panel<'_> {
    /// 名字和物品名使用原文字库，按面板所在列裁剪。
    fn tower_text(
        &mut self,
        font: &mut Font,
        value: &str,
        x: i32,
        y: i32,
        width: i32,
    ) -> Result<()> {
        if !value.is_empty() {
            crate::layout::text(
                self.scene,
                self.assets,
                font,
                "tower-record",
                value,
                [x, y, width, 13],
                [255, 255, 255, self.opacity],
            )?;
        }
        Ok(())
    }
    /// 按首帧连续取数字，原图集的每个字宽各自计算。
    fn tower_digits(
        &mut self,
        path: &str,
        first: i32,
        value: u32,
        mut x: i32,
        y: i32,
    ) -> Result<()> {
        for digit in value.to_string().bytes() {
            let frame = first + i32::from(digit - b'0');
            self.sprite(path, frame, [x, y])?;
            x += self.assets.sprite(path, frame)?.canvas[0];
        }
        Ok(())
    }
    /// AC9970、AC9A90、AC9F00 的成绩条及五行排名，ACD015 四席奖励按人数居中排列。
    pub(super) fn tower(
        &mut self,
        w: &TowerWindow,
        font: &mut Font,
        players: [Option<&dnf_protocol::Character>; 4],
        local: u8,
    ) -> Result<()> {
        if let Some(cards) = &w.cards {
            self.sprite(PRIZE_IMG, 0, [290, 5])?;
            let mut x = 326 - 75 * players.iter().flatten().count() as i32;
            for (seat, player) in players.iter().enumerate() {
                let Some(who) = player else { continue };
                self.sprite(PRIZE_IMG, 8, [x - 1, 44 + 35])?;
                self.sprite(
                    PRIZE_IMG,
                    if seat == usize::from(local) { 1 } else { 2 },
                    [x, 44],
                )?;
                self.tower_text(font, &who.name, x + 4, 50, 130)?;
                for (i, &(id, amount)) in cards.seats[seat].iter().enumerate() {
                    let y = 44 + 40 + i as i32 * 31;
                    self.sprite(PRIZE_IMG, if id == u32::MAX { 7 } else { 4 }, [x + 4, y])?;
                    if id == u32::MAX {
                        continue;
                    }
                    if id == 0 {
                        let text = self
                            .assets
                            .strings
                            .getStr(476)?
                            .replace("%d", &amount.to_string());
                        self.tower_text(font, &text, x + 8, y + 7, 128)?;
                    } else {
                        let catalog = self.assets.equipment()?;
                        let icon = catalog.icon(id)?;
                        self.sprite(&icon.path, icon.frame, [x + 6, y + 2])?;
                        let info = catalog.item_info(&self.assets.pvf, id)?;
                        if let Some(name) = info.field("[name]").and_then(|f| f.text.as_ref()) {
                            let text = self.assets.script_text(name)?;
                            self.tower_text(font, &text, x + 34, y + 7, 104)?;
                        }
                    }
                }
                x += 150;
            }
            self.sprite(PRIZE_IMG, 10, [81, 403])?;
            self.sprite(PRIZE_IMG, 11, [168, 422])?;
            self.tower_digits(PRIZE_IMG, 12, cards.experience, 230, 420)?;
            return Ok(());
        }
        let r = &w.ranking;
        self.sprite(RANK_IMG, 0, [51, 13])?;
        for (i, (floor, time, rank)) in std::iter::once((r.floor, r.milliseconds, r.rank))
            .chain(
                r.best
                    .iter()
                    .map(|b| (b.floor.into(), b.milliseconds, b.rank)),
            )
            .enumerate()
        {
            let y = 67 + 69 * i as i32;
            self.sprite(RANK_IMG, 5, [101, y])?;
            self.sprite(RANK_IMG, 1 + i as i32, [142, y + 25])?;
            self.tower_digits(RANK_IMG, 29, floor, 222, y + 11)?;
            self.sprite(RANK_IMG, 39, [383, y + 15])?;
            self.tower_text(font, &Self::tower_time(time), 426, y + 11, 128)?;
            self.tower_text(font, &rank.to_string(), 458, y + 39, 82)?;
        }
        if r.new_best {
            self.sprite(RANK_IMG, 3, [143, 117])?;
        }
        for i in 0..5 {
            self.sprite(RANK_IMG, 55, [101, 266 + i * 30])?;
        }
        self.sprite(RANK_IMG, 40, [116, 271])?;
        for (i, b) in r.top.iter().enumerate() {
            if b.floor == 0 {
                continue;
            }
            let y = 275 + i as i32 * 30;
            for (j, (name, _, _)) in b.members.iter().enumerate() {
                self.tower_text(
                    font,
                    name,
                    164 + j as i32 * 44,
                    y,
                    if j == 0 && b.members[1].0.is_empty() {
                        176
                    } else {
                        44
                    },
                )?;
            }
            self.tower_text(font, &b.floor.to_string(), 360, y, 30)?;
            self.sprite(RANK_IMG, 52, [391, y])?;
            self.tower_text(font, &Self::tower_time(b.milliseconds), 412, y, 126)?;
        }
        Ok(())
    }
    /// AC9DD6 按六十秒和一千毫秒展开原计时值。
    fn tower_time(ms: u32) -> String {
        format!("{:02}:{:02}:{:03}", ms / 60000, ms / 1000 % 60, ms % 1000)
    }
}

/// 按真实 IMG 和字体绘制五行、四席、十张牌及空牌，再核对右上角权限窗口。
#[test]
fn apc_tower_result_frames() -> Result<()> {
    use crate::{canvas::Canvas, scene::Scene};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut assets = Assets::open(&root.join("dnf-client"))?;
    for manifest in crate::dungeon::combat::COMBAT_RESOURCES {
        assets.mount(manifest)?;
    }
    assets.mount("dungeon-maps-resources.json")?;
    assets.mount("dungeon-tower.json")?;
    let mut font = Font::new(assets.font()?)?;
    let who = dnf_protocol::Character {
        slot: 0,
        name: "冒险家".into(),
        job: 0,
        growth: 0,
        level: 60,
        pvp_grade: 0,
        appearance: vec![],
    };
    let mut ranking = TowerRanking {
        floor: 45,
        milliseconds: 712345,
        rank: 1,
        new_best: true,
        ..Default::default()
    };
    for (i, r) in ranking.top.iter_mut().enumerate() {
        r.floor = 45 - i as u16;
        r.rank = i as u32 + 1;
        r.milliseconds = 712345;
        r.members[0].0 = who.name.clone();
    }
    ranking.best = Some(ranking.top[0].clone());
    let mut w = TowerWindow::new(ranking);
    w.rights(1);
    assert!(w.actions.rights.is_none());
    for stage in 0..3 {
        let mut scene = Scene::from_document(
            "tower",
            dnf_pvf::ui::Document {
                encoding: "utf-8-bom",
                controls: vec![],
            },
            &mut assets,
        )?;
        let mut panel = Panel {
            scene: &mut scene,
            assets: &mut assets,
            opacity: 255,
        };
        if stage == 1 {
            let mut rewards = TowerRewards {
                experience: 1_100_000,
                ..Default::default()
            };
            for seat in &mut rewards.seats {
                *seat = vec![(0, 12345); 10];
                seat[4] = (u32::MAX, 0);
            }
            w.reward(rewards);
        }
        if stage == 2 {
            w.rights(0);
            assert_eq!(w.actions.rights, Some(false));
            panel.eplp(&w.actions, true)?;
        } else {
            panel.tower(&w, &mut font, [Some(&who); 4], 1)?;
        }
        let mut canvas = Canvas::desktop()?;
        scene.render(&mut assets, &mut font, &mut canvas)?;
        if let Some(dir) = std::env::var_os("DNF_TOWER_FRAMES") {
            canvas.save(&std::path::PathBuf::from(dir).join(format!("tower-{stage}.png")))?;
        }
    }
    Ok(())
}
