//! 通知 38 累计本次挑战的领主和精英。通知 35 的翻牌内容不参与宝箱动画。
use super::*;
use dnf_game::{
    combat::{is_boss, is_champion},
    dungeon::battle::Monster,
    random::interpolate_curve,
};

const FLASH: i32 = 25;
const TRANSFER: i32 = 100;
const PER_ROW: i32 = FLASH + TRANSFER;
const SEALS: i32 = 11;

enum Portrait {
    Monster(Option<(String, i32)>),
    Apc(Box<crate::appearance::AppearanceMotion>, u16, [i32; 2]),
}

struct Entry {
    name: String,
    face: Portrait,
}

#[derive(Default)]
pub(in crate::dungeon) struct Defeated {
    boss: Option<Entry>,
    champions: Vec<Entry>,
    marks: u8,
}

impl Defeated {
    /// 430421 更新全队印记基数。APC 和假领主也可改变总数，通知 50 自身不追加头像。
    pub(in crate::dungeon) fn sync_marks(&mut self, marks: u8) {
        self.marks = marks;
    }

    /// 42D332..42D3C6 只在标记增加时登记精英。领主独立登记，AA4B60 只取最后一位。
    pub(in crate::dungeon) fn monster(
        &mut self,
        assets: &Assets,
        m: &Monster,
        marks: u8,
    ) -> Result<()> {
        if !m.hostile {
            return Ok(());
        }
        let kind = m.info.monster_type;
        let advance = marks <= i8::MAX as u8 && marks > self.marks;
        if advance {
            self.marks = marks;
        }
        if !is_boss(kind) && !(advance && is_champion(kind)) {
            return Ok(());
        }
        let entry = Entry {
            name: monster_name::display_name(assets, m)?,
            face: Portrait::Monster(m.display().face.clone()),
        };
        if is_boss(kind) {
            self.boss = Some(entry);
        } else {
            self.champions.push(entry);
        }
        Ok(())
    }

    /// 42CEA5、52DA40 的 APC 领主用 4950ED 生成的头像，换房后无需保存整个战斗对象。
    pub(in crate::dungeon) fn apc(&mut self, actor: &ActorView) -> Result<()> {
        let (motion, offset) = actor.apc_face()?;
        self.boss = Some(Entry {
            name: actor.character.name.clone(),
            face: Portrait::Apc(Box::new(motion.clone()), actor.character.slot, offset),
        });
        Ok(())
    }

    /// AA7425 每次只移走队首。十一枚印记是图集上限，队列仍要播放完。
    pub(super) fn duration(&self) -> i32 {
        self.champions.len() as i32 * PER_ROW
    }
}

impl ResultWindow {
    /// AA729F 和 AA745F 逐项触发。等待 72、73 时既不推进也不重播。
    pub(super) fn chest_audio(&self, previous: i32, audio: &mut crate::audio::SceneAudio) {
        let crossed = |at: i32| previous < at && at <= self.elapsed;
        let start = self.deal_at + wall_ms(CHEST);
        let glitter = start + wall_ms(self.defeated.duration());
        if previous < glitter && self.elapsed >= start {
            for i in 0..self.defeated.champions.len() as i32 {
                let at = start + wall_ms(PER_ROW * i);
                if i < SEALS && crossed(at + wall_ms(FLASH)) {
                    audio.play("REWARD_BOX_SET");
                }
                if crossed(at + wall_ms(PER_ROW)) {
                    audio.play("REWARD_ICON_OFF");
                }
            }
        }
        if crossed(glitter) {
            audio.play("REWARD_BOX_GLITTER");
        }
        if crossed(glitter + wall_ms(GLITTER)) {
            audio.play("REWARD_DIVIDE");
        }
    }

    /// 供离屏回放检查跨房间的实际名单和宝箱阶段时间。
    pub(in crate::dungeon) fn chest_state(&self) -> serde_json::Value {
        serde_json::json!({
            "boss": self.defeated.boss.as_ref().map(|entry| &entry.name),
            "champions": self.defeated.champions.iter().map(|entry| &entry.name).collect::<Vec<_>>(),
            "start": self.deal_at, "ready": self.cards_at, "complete": self.closed,
        })
    }
}

impl Panel<'_> {
    /// 统一使用 IMG 原点和公共加算绘制，保留调用处独立的透明度。
    fn shine(&mut self, frame: i32, pos: [i32; 2], opacity: u8) -> Result<ControlId> {
        let id = additive_image(self.scene, self.assets, "reward-chest", REWARD, frame, pos)?;
        self.scene.set_alpha(id, opacity)?;
        Ok(id)
    }

    /// AA4B00、AA4C40 和 AA71A0 共用名称、头像及其颜色，首行移动时文字随头像同步。
    fn entry(&mut self, font: &mut Font, entry: &Entry, x: i32, y: i32) -> Result<()> {
        match &entry.face {
            Portrait::Monster(Some((path, frame))) => {
                self.sprite(path, *frame, [x, y])?;
            }
            Portrait::Monster(None) => {}
            Portrait::Apc(rest, slot, offset) => {
                let start = self.scene.document().controls.len();
                rest.draw_preview_rect(
                    self.scene,
                    self.assets,
                    *slot,
                    "reward-apc",
                    [x, y, 24, 24],
                    *offset,
                )?;
                for i in start..self.scene.document().controls.len() {
                    self.scene.set_alpha(ControlId(i), self.opacity)?;
                }
            }
        }
        crate::layout::text(
            self.scene,
            self.assets,
            font,
            "reward-name",
            &entry.name,
            [x + 28, y + 7, 180, 13],
            [255, 255, 255, self.opacity],
        )?;
        Ok(())
    }

    /// AA71A0 队首先闪光再飞入宝箱，下面三行减速上移。AA2FC0 按启动次序点亮印记。
    fn transfer(&mut self, font: &mut Font, rows: &[Entry], t: i32) -> Result<()> {
        let n = t.max(0) / PER_ROW;
        let age = t.max(0) % PER_ROW - FLASH;
        for (i, entry) in rows.iter().skip(n as usize).take(4).enumerate() {
            let mut x = 105;
            let mut y = 177 + 31 * i as i32;
            if t >= 0 {
                self.opacity = 255;
                if i == 0 {
                    x += GetUniformVelocity(0., 150., age, TRANSFER);
                    self.opacity = GetUniformVelocity(255., 30., age, TRANSFER) as u8;
                } else {
                    y -= GetAccel(0., 30., age, TRANSFER, true);
                }
            }
            self.entry(font, entry, x, y)?;
            if i == 0 && t >= 0 && age < 0 {
                self.shine(
                    GetUniformVelocity(50., 53., age + FLASH, FLASH),
                    [0, 0],
                    220,
                )?;
            }
        }
        for i in 0..(n + i32::from(age >= 0)).min(SEALS) {
            self.opacity = alpha(t - i * PER_ROW - FLASH, TRANSFER);
            self.sprite(REWARD, i * 3, [0, 0])?;
        }
        Ok(())
    }

    /// AA3280、AA3070 的每组都由本体和两张加算附图组成。
    fn glitter(&mut self, first: i32, t: i32) -> Result<()> {
        self.opacity = GetUniformVelocity(255., 0., t, GLITTER) as u8;
        self.sprite(REWARD, first, [0, 0])?;
        self.shine(first + 1, [0, 0], alpha(t, GLITTER))?;
        self.shine(
            first + 2,
            [0, 0],
            GetUniformVelocity(0., 200., t, GLITTER) as u8,
        )?;
        Ok(())
    }

    /// AA3950 先铺两排底图，再从同一横坐标发向各列，黄金牌晚五百毫秒。
    fn divide(&mut self, t: i32, paid: bool) -> Result<()> {
        let duration = 1200;
        self.opacity = GetUniformVelocity(0., 200., t, duration) as u8;
        self.sprite(REWARD, 34, [0, -62])?;
        if paid {
            self.sprite(REWARD, 103, [0, 0])?;
        }
        for i in 0..4 {
            let [end, top] = card_position(i);
            for (age, y, back) in [(t, top, 45), (t - 500, 356, 124)] {
                if age <= 0 || (back == 124 && !paid) {
                    continue;
                }
                let pos = [GetUniformVelocity(238., end as f32, age, duration), y];
                self.opacity = alpha(age, duration);
                self.sprite(REWARD, back, pos)?;
                self.shine(40, pos, GetUniformVelocity(0., 220., age, duration) as u8)?;
            }
        }
        Ok(())
    }

    /// AA4020、AA4070 三层光效跨越发光与发牌阶段，透明度两段都从各自的起点取时间。
    pub(super) fn rings(&mut self, w: &ResultWindow) -> Result<()> {
        let start = w.cards_at - wall_ms(GLITTER + DIVIDE);
        let t = animation_ms((w.elapsed - start).saturating_add(w.wait_73));
        for start in [1000, 1400, 1800] {
            let age = t - start;
            if !(1..2000).contains(&age) {
                continue;
            }
            let opacity = if age < 800 {
                GetAccel(0., 255., age, 800, true)
            } else {
                GetAccel(255., 0., age, 2000, true)
            } as u8;
            let scale = interpolate_curve(0.5, 1.3, age, 2000, true) as f32;
            let id = self.shine(58, [175, 20], opacity)?;
            self.scene.set_image_scale(id, [202, 202], [scale; 2])?;
            let style = self.scene.sprite_styles.entry(id.index()).or_default();
            style.scale = [scale; 2];
            style.rotation = age as f32 * 0.02;
            style.effect = 2;
            style.rgba = [255, 255, 255, opacity];
        }
        Ok(())
    }

    /// AA80D0 按阶段绘制，不在重绘中移除记录、播放声音或发包。
    pub(super) fn deal(&mut self, w: &ResultWindow, font: &mut Font) -> Result<()> {
        let ms = animation_ms(w.elapsed - w.deal_at);
        let t = ms - CHEST - w.defeated.duration();
        self.opacity = alpha(ms, CHEST);
        self.sprite(REWARD, 84, [0, -62])?;
        if t < GLITTER {
            let opacity = self
                .opacity
                .min(GetUniformVelocity(255., 0., t, GLITTER) as u8);
            self.opacity = opacity.min(220);
            self.sprite(REWARD, 35, [0, 0])?;
            self.opacity = opacity;
            if let Some(boss) = &w.defeated.boss {
                self.entry(font, boss, 105, 133)?;
            }
            if t < 0 {
                self.transfer(font, &w.defeated.champions, ms - CHEST)?;
                self.opacity = opacity;
                self.sprite(REWARD, 53, [0, 0])?;
                return Ok(());
            }
            for (frame, peak) in [(56, 200.), (57, 150.)] {
                self.shine(frame, [0, 0], GetUniformVelocity(0., peak, t, 2300) as u8)?;
            }
            for i in 0..(w.defeated.champions.len() as i32).min(SEALS) {
                self.glitter(i * 3, t)?;
            }
            self.glitter(53, t)?;
        } else {
            self.divide(t - GLITTER, w.reward.cost > 0)?;
        }
        self.rings(w)
    }
}
