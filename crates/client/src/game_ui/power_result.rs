//! 43647A → 581250 记录参战者的势力战成绩。172 和随后回城不撤销已打开的成绩页。
use super::GameUi;
use crate::{assets::Assets, audio::SceneAudio, layout, scene::Scene};
use anyhow::Result;
use dnf_game::global::motion::GetUniformVelocity;
use dnf_protocol::guild::power::WarResult;
use dnf_pvf::ui::{Control, Parameters, parameters::NumberSet};

const RESULT: &str = "interface/powerwar/powerwarresult.img";

#[derive(Clone, Debug)]
pub(super) struct PowerWarResult {
    side: u8,
    points: [u32; 2],
    score: WarResult,
    stage: u8,
    elapsed: i32,
    previous: Option<u64>,
}

impl GameUi {
    /// 5812BC 的 57F3C0 检查本人的参战字节。只在收到 236 时复制积分和成绩。
    pub(crate) fn open_power_result(&mut self, assets: &mut Assets) -> Result<()> {
        let war = &self.data.power_war;
        if war.joined
            && let Some(score) = &war.result
        {
            assets.mount("powerwar-result-resources.json")?;
            assets.mount("dungeon-monster-hud.json")?;
            self.power_result = Some(PowerWarResult {
                side: self.data.guild.as_ref().map_or(0, |g| g.power),
                points: war.points,
                score: score.clone(),
                stage: 2,
                elapsed: 0,
                previous: None,
            });
        }
        Ok(())
    }

    /// 5825C0、582940 每次绘制最多推进一段，使用跨地图的会话时间，回城时不会重放音效。
    pub(crate) fn tick_power_result(&mut self, now: u64, audio: &mut SceneAudio) -> bool {
        let Some(r) = &mut self.power_result else {
            return false;
        };
        let delta = now.saturating_sub(r.previous.replace(now).unwrap_or(now));
        r.elapsed = r
            .elapsed
            .saturating_add(i32::try_from(delta).unwrap_or(i32::MAX));
        let limit = match r.stage {
            2 => 800,
            3..=6 | 9 | 10 => 150,
            7 if r.score.guild_win_points > 0 => 1000,
            8 if r.score.guild_rank_points > 0 => 1000,
            11 => 3000,
            12 => 1499,
            _ => 0,
        };
        if r.elapsed >= limit {
            match r.stage {
                6 | 7 => audio.play("EVILTOWER_UI_FLASH"),
                8 | 9 => audio.play("EVILTOWER_UI_NEW"),
                12 => {
                    self.power_result = None;
                    return true;
                }
                _ => {}
            }
            r.stage += 1;
            r.elapsed = 0;
        }
        true
    }

    /// 582E65 的控件覆盖原界面，成绩页自动结束。先阻止底层命中，上层系统对话框仍可接收输入。
    pub(crate) fn draw_power_result(&self, scene: &mut Scene, assets: &mut Assets) -> Result<()> {
        if let Some(r) = &self.power_result {
            scene.begin_modal();
            r.draw(&mut Board { scene, assets })?;
        }
        Ok(())
    }
}

impl PowerWarResult {
    /// 582660 用 +20C 决定哪一边是本方，再比较 D8 和 DC。236 的首字节不参与选图。
    fn title(&self) -> i32 {
        let [a, b] = self.points.map(|n| n as i32);
        let (ours, theirs) = match self.side {
            1 => (a, b),
            2 => (b, a),
            _ => (0, 0),
        };
        if ours > theirs {
            5
        } else if ours < theirs {
            6
        } else {
            7
        }
    }

    /// 5821A0 的 Reward 33、Result 1 在此版都是零画布。只提交有像素的成绩页和 Combo 数字。
    fn draw(&self, board: &mut Board<'_>) -> Result<()> {
        let stage = self.stage;
        let tick = self.elapsed;
        let alpha = |start| match stage {
            12 => GetUniformVelocity(255., 0., tick, 1500) as u8,
            s if s == start => {
                GetUniformVelocity(0., 255., tick, if s == 2 { 800 } else { 150 }) as u8
            }
            _ => 255,
        };
        board.image("power-result-panel", 0, [0, 0], alpha(2))?;
        if stage >= 3 {
            board.image("power-result-title", self.title(), [0, 0], alpha(3))?;
        }
        if stage >= 4 {
            // 582730、582830 在本方分数下叠加第 2 帧。右侧的单位贴在数字实际宽度之后。
            let opacity = alpha(4);
            if matches!(self.side, 1 | 2) {
                let x = if self.side == 1 { 135 } else { 312 };
                let id = layout::additive_image(
                    board.scene,
                    board.assets,
                    "power-result-side",
                    RESULT,
                    2,
                    [x, 129],
                )?;
                board.scene.set_alpha(id, opacity)?;
            }
            board.number(53, self.points[0], [285, 130], opacity)?;
            board.image("power-result-left", 4, [286, 130], opacity)?;
            let width = board.number(73, self.points[1], [338, 130], opacity)?;
            board.image("power-result-right", 3, [338 + width, 130], opacity)?;
        }
        // 5812D9..581305 重排入参。582570 保存 E0 公会排名、E4 公会分、F4 个人分、F0 个人排名。
        if stage >= 5 {
            board.number(43, self.score.guild_rank, [493, 202], alpha(5))?;
        }
        if stage >= 6 {
            board.number(43, self.score.guild_points, [493, 229], alpha(6))?;
        }
        // 582400、582330 的附加分数由原行上浮，单独衰减。入账和可用余额均由频道更新。
        let bonus = match stage {
            7 => Some((self.score.guild_win_points, 9, 50.)),
            8 => Some((self.score.guild_rank_points, 1, 40.)),
            _ => None,
        };
        if let Some((value, frame, distance)) = bonus.filter(|v| v.0 > 0) {
            let y = 229 - GetUniformVelocity(0., distance, tick, 1000);
            let opacity = GetUniformVelocity(400., 0., tick, 1000).min(255) as u8;
            let width = board.number(43, value, [493, y], opacity)?;
            board.image("power-result-bonus", frame, [420 - width, y], opacity)?;
            board.image("power-result-unit", 8, [494, y], opacity)?;
        }
        if stage >= 9 {
            board.number(-1, self.score.personal_points, [493, 294], alpha(9))?;
        }
        if stage >= 10 {
            board.number(-1, self.score.personal_rank, [493, 346], alpha(10))?;
        }
        Ok(())
    }
}

struct Board<'a> {
    scene: &'a mut Scene,
    assets: &'a mut Assets,
}

impl Board<'_> {
    /// BAC6E0 直接使用 IMG 的原始偏移，位置仍以界面内容区为基准。
    fn image(&mut self, name: &str, frame: i32, pos: [i32; 2], alpha: u8) -> Result<()> {
        let id = layout::image(self.scene, self.assets, name, RESULT, frame, pos)?;
        self.scene.set_alpha(id, alpha)
    }

    /// 582ED8..582FE8 在 Combo 图集上构造四组十二位数字。BB6AC0 和 BB6D10 共用字宽。
    fn number(&mut self, first_frame: i32, value: u32, pos: [i32; 2], alpha: u8) -> Result<i32> {
        let spec = NumberSet {
            path: "common/etc/combo.img".into(),
            first_frame,
            digits: 12,
            spacing: -3,
            alignment: if first_frame == 73 { 0 } else { 2 },
            value: i32::try_from(value).unwrap_or(i32::MAX),
            zero_pad: false,
        };
        let width = Scene::number_sprites(self.assets, &spec, spec.value)?.1;
        let id = self.scene.add_control(
            Control::new("power-result-number", pos, Parameters::NumberSet(spec))?,
            self.assets,
        )?;
        self.scene.set_alpha(id, alpha)?;
        Ok(width)
    }
}

/// 真实通知、图集和公共宽屏渲染器。172 和回城换景发生在开窗后，窗口必须保留成绩快照。
#[cfg(test)]
#[test]
fn power_war_result() -> Result<()> {
    use crate::{canvas::Canvas, font::Font};
    use dnf_protocol::guild::{
        GuildInfo,
        power::{Notice, POWER_WAR_RESULT},
    };
    use std::path::Path;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    let mut font = Font::new(assets.font()?)?;
    let mut canvas = Canvas::desktop()?;
    let mut ui = GameUi::default();
    ui.data.guild = Some(GuildInfo {
        power: 2,
        points: 217,
        ..Default::default()
    });
    let mut raw = vec![0];
    for n in [765u32, 14, 8067, 57, 6, 48] {
        raw.extend(n.to_le_bytes());
    }
    let notice = Notice::parse(POWER_WAR_RESULT, &raw)?.unwrap();
    ui.power_war_notice(&assets, notice.clone())?;
    ui.open_power_result(&mut assets)?;
    assert!(ui.power_result.is_none());
    ui.data.power_war.joined = true;
    ui.power_war_notice(&assets, Notice::Points([2345, 3456]))?;
    ui.power_war_notice(&assets, notice)?;
    ui.open_power_result(&mut assets)?;
    let r = ui.power_result.as_mut().unwrap();
    assert_eq!(r.title(), 5);
    r.side = 1;
    assert_eq!(r.title(), 6);
    r.points[0] = 3456;
    assert_eq!(r.title(), 7);
    r.points[0] = 2345;
    r.side = 2;
    ui.power_war_notice(
        &assets,
        Notice::End {
            side: 2,
            actors: vec![18],
        },
    )?;
    assert!(!ui.data.power_war.joined);
    let mut audio = SceneAudio::default();
    let mut now = 0;
    for (delay, stage) in [
        (0, 2),
        (400, 2),
        (400, 3),
        (150, 4),
        (150, 5),
        (150, 6),
        (150, 7),
        (500, 7),
        (500, 8),
        (500, 8),
        (500, 9),
        (150, 10),
        (150, 11),
        (3000, 12),
        (750, 12),
    ] {
        now += delay;
        assert!(ui.tick_power_result(now, &mut audio));
        assert_eq!(ui.power_result.as_ref().unwrap().stage, stage);
        let mut scene = Scene::from_document(
            "town",
            dnf_pvf::ui::Document {
                encoding: "utf-8-bom",
                controls: vec![],
            },
            &mut assets,
        )?;
        scene.enable_wide_preview();
        ui.draw_power_result(&mut scene, &mut assets)?;
        scene.render(&mut assets, &mut font, &mut canvas)?;
        assert_eq!((canvas.width, canvas.height), (854, 480));
        let digits = scene
            .specs
            .iter()
            .enumerate()
            .filter_map(|(n, p)| match p {
                Parameters::NumberSet(spec) => {
                    Some((spec.value, scene.states[n].position, scene.states[n].alpha))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        if matches!(stage, 7 | 8) && ui.power_result.as_ref().unwrap().elapsed == 500 {
            let (amount, y) = if stage == 7 { (48, 204) } else { (57, 209) };
            assert_eq!(digits.last(), Some(&(amount, [493, y], 200)));
        }
        if stage == 11 {
            assert_eq!(
                digits,
                vec![
                    (2345, [285, 130], 255),
                    (3456, [338, 130], 255),
                    (6, [493, 202], 255),
                    (8067, [493, 229], 255),
                    (765, [493, 294], 255),
                    (14, [493, 346], 255)
                ]
            );
            let prev = canvas.pixels.clone();
            for (n, spec) in scene.specs.iter().enumerate() {
                if matches!(spec, Parameters::NumberSet(_)) {
                    scene.states[n].visible = false;
                }
            }
            if let Some(dest) = std::env::var_os("DNF_GUILD_FRAMES") {
                canvas.save(&Path::new(&dest).join("power-war-result.png"))?;
            }
            scene.render(&mut assets, &mut font, &mut canvas)?;
            for (_, [x, y], _) in &digits {
                let left = (canvas.ime_origin_x() + x - if *x == 338 { 0 } else { 100 }) as usize;
                assert!(
                    (*y as usize..*y as usize + 28).any(|j| {
                        let from = j * canvas.width + left;
                        prev[from..from + 100] != canvas.pixels[from..from + 100]
                    }),
                    "成绩数字没有产生像素 {x} {y}"
                );
            }
        }
    }
    assert!(ui.tick_power_result(now + 749, &mut audio));
    assert!(ui.power_result.is_none());
    assert!(!ui.tick_power_result(now + 750, &mut audio));
    let events = serde_json::to_string(&audio)?;
    for tag in ["EVILTOWER_UI_FLASH", "EVILTOWER_UI_NEW"] {
        assert_eq!(events.matches(tag).count(), 2);
    }
    assert_eq!(ui.data.guild.unwrap().points, 217);
    Ok(())
}
