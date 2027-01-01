//! 通知 156 的排名窗口。ACB070 走完退场才将控制交给奖励窗口。
use super::*;
use crate::appearance::AppearanceMotion;
use dnf_game::random::interpolate_curve;
use dnf_protocol::Character;
use dnf_pvf::ui::TextStyle;

// ACB090、ACB104、ACB1AF、ACB20D、ACB25E，各阶段从自己的计时器起点算起。
const BACKGROUND: i32 = 500;
const PANEL: i32 = BACKGROUND + 800;
pub(super) const RANK_SOUND: i32 = PANEL + 1200;
const FADE: i32 = RANK_SOUND + 3000;
pub(super) const RANK_END: i32 = FADE + 1499;

/// 按 ACAD50 建立的五个独立数字对象区分排版，共用图像的对象仍有各自的字距和对齐方式。
#[derive(Clone, Copy)]
enum Column {
    Floor,
    Rank,
    Time,
    TopFloor,
    TopTime,
}

/// ACB09E…ACB282 每次切换状态都会重启当前阶段计时，长帧不能一次跳过多个阶段。
pub(super) fn advance(elapsed: i32, delta: i32) -> i32 {
    let end = [BACKGROUND, PANEL, RANK_SOUND, FADE, RANK_END]
        .into_iter()
        .find(|&end| end > elapsed)
        .unwrap_or(RANK_END);
    elapsed.saturating_add(delta.max(0)).min(end)
}

impl Panel<'_> {
    /// ACAFA0…ACB03F 的两套字体分别用于底部说明和角色名。后一套带描边并在宽度内居中。
    pub(super) fn tower_text(
        &mut self,
        font: &mut Font,
        text: &str,
        pos: [i32; 2],
        caption: Option<[u8; 3]>,
    ) -> Result<()> {
        let (width, rgba) = if let Some([r, g, b]) = caption {
            (200, [r, g, b, self.opacity])
        } else {
            (250, [0x90, 0xb2, 0xc3, self.opacity])
        };
        crate::layout::styled_text(
            self.scene,
            self.assets,
            font,
            "tower-record",
            text,
            pos,
            TextStyle {
                string_id: 0,
                width,
                alignment: u8::from(caption.is_some()),
                bold: false,
                outline: caption.is_some(),
                line_limit: 1,
                rgba,
            },
        )?;
        Ok(())
    }

    /// ACA1CA → 4B4860 对所有穿戴层按同一个矩形裁剪并以相同透明度画待机首帧。
    fn rank_face(&mut self, who: &Character, rect: [i32; 4]) -> Result<()> {
        let start = self.scene.document().controls.len();
        AppearanceMotion::add_preview_rect(self.scene, self.assets, who, "tower-party", rect)?;
        self.rank_layers_alpha(start)
    }

    /// 奖励栏与排名使用同一个角色头像绘制入口，各自提供窗口宽高。
    pub(super) fn tower_face(&mut self, who: &Character, x: i32, y: i32) -> Result<()> {
        self.rank_face(who, [x, y, 16, 16])
    }

    /// 只调制刚添加的一组角色动画，保留各层 ANI 自己的透明度。
    fn rank_layers_alpha(&mut self, start: usize) -> Result<()> {
        for i in start..self.scene.document().controls.len() {
            self.scene.set_alpha(ControlId(i), self.opacity)?;
        }
        Ok(())
    }

    /// ACA590、AC9C4B 的历史成绩只有职业号，窗口在默认头像上从 (6,6) 裁取 14×14。
    fn rank_job(&mut self, job: u8, x: i32, y: i32) -> Result<()> {
        let id = self.sprite("character/defaultfaces.img", job.into(), [x - 6, y - 6])?;
        self.scene.set_image_clip(id, Some([6, 6, 14, 14]))
    }

    /// ACAE32…ACAF9C 初始化五组数字，BB6AC0 的测量结果决定下一段和单位图的位置。
    fn rank_number(&mut self, column: Column, value: u32, pos: [i32; 2]) -> Result<i32> {
        let (first_frame, digits, spacing, alignment, zero_pad) = match column {
            Column::Floor => (28, 2, -7, 2, false),
            Column::Rank => (6, 6, -2, 0, false),
            Column::Time => (6, 2, -2, 2, true),
            Column::TopFloor => (40, 2, -2, 2, false),
            Column::TopTime => (40, 2, -4, 2, true),
        };
        let numbers = NumberSet {
            path: RANK_IMG.into(),
            first_frame,
            digits,
            spacing,
            alignment,
            value: value as i32,
            zero_pad,
        };
        let (_, width) = Scene::number_sprites(self.assets, &numbers, numbers.value)?;
        let id = self.scene.add_control(
            Control::new("tower-rank-number", pos, Parameters::NumberSet(numbers))?,
            self.assets,
        )?;
        self.scene.set_alpha(id, self.opacity)?;
        Ok(width)
    }

    /// AC9DB3、ACA36D、ACA6F9 依次显示两位分、秒、百分秒，冒号取实际像素宽度。
    fn rank_time(&mut self, ms: u32, y: i32, small: bool) -> Result<()> {
        let (column, mut x, separator, offset) = if small {
            (Column::TopTime, 441, 51, 29)
        } else {
            (Column::Time, 458, 17, 39)
        };
        let width = self.assets.sprite(RANK_IMG, separator)?.width as i32;
        for value in [ms / 60000, ms / 1000 % 60] {
            x += self.rank_number(column, value, [x, y])?;
            self.sprite(RANK_IMG, separator, [x - offset, y + i32::from(!small)])?;
            x += width;
        }
        self.rank_number(column, ms / 10 % 100, [x, y])?;
        Ok(())
    }

    /// ACA240、ACA638 共用两条成绩的位置差。负名次只有本次成绩绘制 56、57 两张图。
    fn rank_score(&mut self, floor: u32, rank: u32, milliseconds: u32, best: bool) -> Result<()> {
        let dy = if best { 69 } else { 0 };
        self.rank_number(Column::Floor, floor, [383, 82 + dy])?;
        self.sprite(RANK_IMG, 39, [383, 82 + dy])?;
        if (rank as i32) >= 0 {
            let width = self.rank_number(Column::Rank, rank, [426, 78 + dy])?;
            self.sprite(RANK_IMG, 18, [431 + width, 78 + dy])?;
        } else if !best {
            self.sprite(RANK_IMG, 56, [429, 60])?;
            self.rank_glow(57, [429, 60])?;
        }
        self.rank_time(milliseconds, 106 + dy, false)
    }

    /// BA9E40(2,0) 到 BA9EB0(2) 之间使用加法混合。
    fn rank_glow(&mut self, frame: i32, pos: [i32; 2]) -> Result<ControlId> {
        let id = additive_image(
            self.scene,
            self.assets,
            "tower-rank-glow",
            RANK_IMG,
            frame,
            pos,
        )?;
        self.scene.set_alpha(id, self.opacity)?;
        Ok(id)
    }

    /// ACA82B…ACA9B8 只在第四阶段开始放大印章，150 毫秒后叠印一张扩散淡出的同帧。
    fn rank_stamp(&mut self, elapsed: i32) -> Result<()> {
        if elapsed < RANK_SOUND {
            return Ok(());
        }
        let t = elapsed - RANK_SOUND;
        let stamp = self.assets.sprite(RANK_IMG, 3)?;
        let center = [stamp.width as i32 / 2, stamp.height as i32 / 2];
        if (150..300).contains(&t) {
            let size = interpolate_curve(0.9, 1.5, t - 150, 150, true) as f32;
            let opacity = GetAccel(300., 0., t - 150, 150, true) as u8;
            let echo = self.rank_glow(3, [163, 178])?;
            self.scene.set_alpha(echo, opacity)?;
            self.scene.set_image_scale(echo, center, [size; 2])?;
        }
        let id = self.rank_glow(3, [163, 178])?;
        if t < 150 {
            let size = interpolate_curve(3., 0.9, t, 150, true) as f32;
            self.scene.set_image_scale(id, center, [size; 2])?;
        }
        Ok(())
    }

    /// AC9F00 的本机休息动作、当前队员和个人纪录。空席保留头像框，本机在队员栏中不占位。
    fn rank_player(
        &mut self,
        w: &TowerWindow,
        font: &mut Font,
        players: [Option<&Character>; 4],
        local: u8,
    ) -> Result<()> {
        let Some(who) = players[usize::from(local)] else {
            return Ok(());
        };
        let r = &w.ranking;
        for y in [67, 136] {
            self.rank_glow(5, [101, y])?;
        }
        if w.rest.get().is_none() {
            self.assets.mount("party-resources.json")?;
            let rest = AppearanceMotion::load(self.assets, who, "[rest motion]")?;
            let _ = w.rest.set(rest);
        }
        let start = self.scene.document().controls.len();
        w.rest.get().expect("tower rest installed").add_named(
            self.scene,
            self.assets,
            "tower-rest",
            [111, 209],
            true,
            false,
        )?;
        self.rank_layers_alpha(start)?;
        self.rank_glow(4, [55, 152])?;
        // ACA0E3 从本机战斗角色取身高，与 actor_view 中的待机首帧测量相同。
        let waiting = self.assets.portrait_motion(who)?;
        let body = self.assets.animation(&waiting.layers[waiting.body_layer])?;
        let height = body.frames[0].bounds(self.assets, 1.)?.top;
        self.tower_text(font, &who.name, [13, 176 - height], Some([255; 3]))?;
        self.sprite(RANK_IMG, 1, [142, 92])?;
        let mut y = 76;
        for (seat, member) in players.into_iter().enumerate() {
            if seat == usize::from(local) {
                continue;
            }
            self.sprite(RANK_IMG, 6, [222, y - 4])?;
            if let Some(player) = member {
                self.rank_face(player, [224, y - 2, 15, 14])?;
                self.tower_text(font, &player.name, [177, y], Some([255; 3]))?;
            }
            y += 20;
        }
        self.rank_score(r.floor, r.rank, r.milliseconds, false)?;
        self.sprite(RANK_IMG, 2, [154, 158])?;
        if let Some(best) = &r.best {
            let mut y = 143;
            for (name, job, _) in &best.members {
                if name == &who.name {
                    continue;
                }
                self.sprite(RANK_IMG, 6, [222, y - 2])?;
                if !name.is_empty() && *job != u8::MAX {
                    self.rank_job(*job, 224, y)?;
                    self.tower_text(font, name, [177, y + 2], Some([255; 3]))?;
                }
                y += 20;
            }
            self.rank_score(best.floor.into(), best.rank, best.milliseconds, true)?;
        }
        if r.new_best {
            self.rank_stamp(w.elapsed)?;
        }
        Ok(())
    }

    /// AC9A90 的五行排行。42AC83 只在第一行累计人数，42AD39 用任一行的层数决定整榜是否待更新。
    fn rank_table(&mut self, r: &TowerRanking, font: &mut Font) -> Result<()> {
        for i in 0..5 {
            self.rank_glow(55, [101, 266 + i * 30])?;
        }
        if r.top.iter().any(|record| record.floor >= 100) {
            let text = self.assets.strings.getStr(7514)?.to_owned();
            for i in 0..5 {
                self.tower_text(font, &text, [226, 275 + i * 30], Some([255; 3]))?;
            }
            return Ok(());
        }
        self.sprite(RANK_IMG, 40, [116, 271])?;
        let count = r.top[0].members.iter().filter(|m| !m.0.is_empty()).count();
        for (i, record) in r.top.iter().enumerate() {
            let y = 271 + i as i32 * 30;
            let mut first = None;
            for (j, (name, job, _)) in record.members.iter().enumerate() {
                if name.is_empty() || *job == u8::MAX {
                    continue;
                }
                first.get_or_insert(name);
                let x = 164 + j as i32 * 20;
                self.sprite(RANK_IMG, 6, [x - 2, y])?;
                self.rank_job(*job, x, y + 2)?;
            }
            let Some(name) = first else { continue };
            if count > 0 {
                let text = self
                    .assets
                    .strings
                    .getStr(7510)?
                    .replace("%d", &count.to_string())
                    .replace("%s", name);
                self.tower_text(font, &text, [196, y + 4], Some([255; 3]))?;
            } else {
                self.tower_text(font, name, [196, y + 4], Some([255; 3]))?;
            }
            self.rank_number(Column::TopFloor, record.floor.into(), [390, y])?;
            self.sprite(RANK_IMG, 52, [391, y])?;
            self.rank_time(record.milliseconds, y, true)?;
        }
        Ok(())
    }

    /// ACB070 的底图保持至最后一帧，只有记录与排行在第五阶段淡出。
    pub(super) fn tower_ranking(
        &mut self,
        w: &TowerWindow,
        font: &mut Font,
        players: [Option<&Character>; 4],
        local: u8,
    ) -> Result<()> {
        let t = w.elapsed;
        if !(BACKGROUND..RANK_END).contains(&t) {
            return Ok(());
        }
        self.tower_background(w, GetUniformVelocity(0., 255., t - BACKGROUND, 800) as u8)?;
        if t < PANEL {
            return Ok(());
        }
        self.opacity = if t < FADE {
            GetUniformVelocity(0., 255., t - PANEL, 800)
        } else {
            // ACB0B1 读取上一帧写在 +A8 的值，ACB251 在本帧绘制以后才写入下一次的透明度。
            GetUniformVelocity(255., 0., w.previous - FADE, 1500)
        } as u8;
        self.sprite(RANK_IMG, 0, [51, 13])?;
        for (id, y) in [(7511, 435), (7512, 450)] {
            let text = self.assets.strings.getStr(id)?.to_owned();
            self.tower_text(font, &text, [195, y], None)?;
        }
        self.rank_player(w, font, players, local)?;
        self.rank_table(&w.ranking, font)
    }
}
