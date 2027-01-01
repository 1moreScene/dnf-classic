//! 157 保存四席奖励。ACB6A0 按行启动，ACC300 区分未发、翻面中、未中奖和有效物品。
use super::*;

// 1070260 同时决定相邻行的启动间隔和每张牌的翻面时间。
const STEP_MS: i32 = 100;

impl TowerWindow {
    /// ACC398 的时钟以 DGN 槽数为准，两塔都是同一算法。
    pub(super) fn flip_start(&self) -> i32 {
        self.slots as i32 * STEP_MS + 200
    }

    /// ACC513 每张实发的牌响一次。ACB760 等所有已发槽进入状态 4，未发槽始终为 0。
    pub(super) fn open_cards(&mut self, audio: &mut crate::audio::SceneAudio) -> bool {
        let start = self.flip_start();
        let Some(cards) = &mut self.cards else {
            return false;
        };
        let mut done = true;
        for issued in &mut cards.seats {
            for (i, card) in issued.iter_mut().take(self.slots).enumerate() {
                card.advance(self.elapsed - i as i32 * STEP_MS, start, audio);
                done &= card.state == Turn::Finished;
            }
        }
        done
    }
}

pub(super) struct Prizes {
    pub(super) experience: u32,
    seats: [Vec<Card>; 4],
}

impl Prizes {
    /// ACBF90 只在 157 解析一次物品目录和脚本，之后按席位保存，无需逐帧查找装备和文字。
    pub(super) fn new(
        assets: &mut Assets,
        packet: TowerRewards,
        participants: [bool; 4],
    ) -> Result<Self> {
        let mut seats: [Vec<Card>; 4] = Default::default();
        for (i, received) in packet.seats.into_iter().enumerate() {
            if participants[i] {
                for (id, count) in received {
                    let face = if id == u32::MAX {
                        None
                    } else {
                        Some(Prize::load(assets, id, count)?)
                    };
                    seats[i].push(Card {
                        values: (id, count),
                        face,
                        state: Turn::Back,
                        visible: Turn::Back,
                    });
                }
            }
        }
        Ok(Self {
            experience: packet.experience,
            seats,
        })
    }

    /// 回放保留 157 的原始附加值，装备显示时忽略数量不影响收包核对。
    pub(super) fn values(&self) -> [Vec<(u32, u32)>; 4] {
        self.seats
            .each_ref()
            .map(|seat| seat.iter().map(|card| card.values).collect())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Turn {
    Back,
    Flipping,
    Face,
    Finished,
}

struct Card {
    values: (u32, u32),
    face: Option<Prize>,
    state: Turn,
    visible: Turn,
}
impl Card {
    /// ACC300 在画完本帧之后推进一次。长帧跨过两个边界也不直接把牌背变为已领奖。
    fn advance(&mut self, age: i32, start: i32, audio: &mut crate::audio::SceneAudio) {
        self.visible = self.state;
        self.state = match self.state {
            Turn::Back if age >= start => {
                audio.play("R_EVILTOWER_UI_OPEN");
                Turn::Flipping
            }
            Turn::Flipping if age >= start + STEP_MS => Turn::Face,
            Turn::Face if age >= start + STEP_MS + 1000 => Turn::Finished,
            state => state,
        };
    }
}

struct Prize {
    icon: Option<(String, i32)>,
    text: String,
    rgb: [u8; 3],
}
impl Prize {
    /// 483D30、483830 把物品 0 映射为 ClearReward 的金币图与词条 868，普通物品使用目录。
    fn load(assets: &mut Assets, id: u32, count: u32) -> Result<Self> {
        let (image, name, rgb, count) = if id == 0 {
            let icon = ("interface/clearreward.img".to_string(), 10);
            (
                Some(icon),
                assets.strings.getStr(868)?.to_owned(),
                [255; 3],
                count,
            )
        } else {
            let catalog = assets.equipment()?;
            let icon = if assets.missing_item_icons.contains(&id) {
                None
            } else {
                let entry = catalog.icon(id)?;
                Some((entry.path.clone(), entry.frame))
            };
            let fields = catalog.item_info(&assets.pvf, id)?;
            let name = fields
                .field("[name]")
                .and_then(|f| f.text.as_ref())
                .context("missing tower reward name")?;
            let [r, g, b, _] = crate::game_ui::item_info::rarity(
                fields.number("[rarity]").unwrap_or_default(),
                false,
            )
            .to_le_bytes();
            // ACC01F 装备的第二个字段不作为可堆叠物品数量。
            let count = if catalog.0.contains_key(&id) {
                1
            } else {
                count
            };
            (icon, assets.script_text(name)?, [r, g, b], count)
        };
        let mut text = reward_name(&name);
        if count > 1 {
            text.push_str(&format!(" {count}"));
        }
        Ok(Self {
            icon: image,
            text,
            rgb,
        })
    }
}

/// ACC0F0 的 22 字节预算按 UTF-16 计。原调用从第十个字起查找截断字符，末尾使用 EB5A58。
pub(super) fn reward_name(name: &str) -> String {
    let mut units = name.encode_utf16().take(12).collect::<Vec<_>>();
    if units.len() <= 11 {
        return name.to_owned();
    }
    units.truncate(if units[9] == units[10] { 9 } else { 10 });
    if units.last().is_some_and(|u| (0xd800..=0xdbff).contains(u)) {
        units.pop();
    }
    String::from_utf16_lossy(&units) + ".."
}

impl Panel<'_> {
    /// ACC653…ACC7F0。未中奖牌也有牌面和标记，不等同于没有分配的灰槽。
    fn tower_item(
        &mut self,
        font: &mut Font,
        [x, y]: [i32; 2],
        face: Option<&Prize>,
    ) -> Result<()> {
        self.sprite(PRIZE_IMG, 4, [x, y])?;
        let Some(prize) = face else {
            self.sprite(PRIZE_IMG, 6, [x + 4, y + 4])?;
            return Ok(());
        };
        self.sprite(PRIZE_IMG, 5, [x + 5, y + 5])?;
        if let Some((path, frame)) = &prize.icon {
            // BCBBE0 以实际像素宽高的中点为锚，图标缩到原槽中央。
            let sprite = self.assets.sprite(path, *frame)?;
            let anchor = [sprite.width as i32 / 2, sprite.height as i32 / 2];
            let icon = self.sprite(path, *frame, [x + 1, y + 1])?;
            self.scene.set_image_scale(icon, anchor, [0.71; 2])?;
        }
        self.tower_text(font, &prize.text, [x - 20, y + 9], Some(prize.rgb))
    }

    /// 牌背的白光、纵向翻面、图标和文字共享同一槽原点；重绘不改变阶段或重播声音。
    fn tower_card(
        &mut self,
        w: &TowerWindow,
        font: &mut Font,
        pos: [i32; 2],
        row: usize,
        item: Option<&Card>,
        height: i32,
    ) -> Result<()> {
        let Some(item) = item.filter(|_| w.stage != Stage::Seats) else {
            self.sprite(PRIZE_IMG, 7, pos)?;
            return Ok(());
        };
        if w.stage == Stage::Cards {
            let age = w.elapsed - row as i32 * STEP_MS;
            let start = w.flip_start();
            if age <= 0 {
                self.sprite(PRIZE_IMG, 7, pos)?;
                return Ok(());
            }
            if item.visible == Turn::Back {
                self.sprite(PRIZE_IMG, 3, pos)?;
                if age < start / 2 {
                    let id = self.sprite(PRIZE_IMG, 3, pos)?;
                    let style = self.scene.sprite_styles.entry(id.index()).or_default();
                    style.effect = 5;
                    style.effect_rgb = Some([255; 3]);
                    style.rgba[3] = GetUniformVelocity(255., 0., age, start / 2) as u8;
                }
                return Ok(());
            }
            let t = age - start;
            if item.visible == Turn::Flipping {
                if t > STEP_MS {
                    return Ok(());
                }
                let (frame, scale) = if t <= STEP_MS / 2 {
                    (3, 1. - t as f32 / (STEP_MS / 2) as f32)
                } else {
                    // ACC598 第二段减去半程，仍以整个翻面时长插值。
                    (4, (t - STEP_MS / 2) as f32 / STEP_MS as f32)
                };
                if scale > 0. {
                    let id = self.sprite(PRIZE_IMG, frame, pos)?;
                    self.scene
                        .set_image_scale(id, [0, height / 2], [1., scale])?;
                }
                return Ok(());
            }
        }
        self.tower_item(font, pos, item.face.as_ref())
    }

    /// ACB350、ACCE19 至 ACCE44 用 NumberSet 的右对齐和负字距，先显数字再叠加闪光。
    fn tower_experience(&mut self, w: &TowerWindow, experience: u32) -> Result<()> {
        for (frame, pos) in [(10, [81, 403]), (22, [103, 414])] {
            let id = additive_image(
                self.scene,
                self.assets,
                "tower-experience-bar",
                PRIZE_IMG,
                frame,
                pos,
            )?;
            self.scene.set_alpha(id, self.opacity)?;
        }
        self.sprite(PRIZE_IMG, 11, [168, 422])?;
        let flash =
            (w.stage == Stage::Experience && w.elapsed <= 640).then_some(w.elapsed % 640 / 80);
        if matches!(w.stage, Stage::Experience | Stage::Fade) && flash.is_none_or(|f| f >= 3) {
            let id = self.scene.add_control(
                Control::new(
                    "tower-experience",
                    [454, 419],
                    Parameters::NumberSet(NumberSet {
                        path: PRIZE_IMG.into(),
                        first_frame: 11,
                        digits: 12,
                        spacing: -2,
                        alignment: 2,
                        value: experience.try_into()?,
                        zero_pad: false,
                    }),
                )?,
                self.assets,
            )?;
            self.scene.set_alpha(id, self.opacity)?;
        }
        if let Some(frame) = flash {
            additive_image(
                self.scene,
                self.assets,
                "tower-experience-flash",
                PRIZE_IMG,
                24 + frame,
                [2, 375],
            )?;
        }
        Ok(())
    }

    /// ACD015 以帧 8 的宽度和实际人数计算列原点。ACCABD 以帧 3 的高度排所有槽。
    pub(super) fn tower_rewards(
        &mut self,
        w: &TowerWindow,
        font: &mut Font,
        players: [Option<&dnf_protocol::Character>; 4],
        local: u8,
    ) -> Result<()> {
        self.opacity = if w.stage == Stage::Fade {
            GetUniformVelocity(255., 0., w.previous, 1000) as u8
        } else {
            255
        };
        if self.opacity == 0 {
            return Ok(());
        }
        self.tower_background(w, self.opacity)?;
        self.sprite(PRIZE_IMG, 0, [279, 5])?;
        if w.stage == Stage::Title {
            return Ok(());
        }
        let cards = w.cards.as_ref().context("missing tower rewards")?;
        if w.stage == Stage::Seats {
            self.opacity = GetUniformVelocity(0., 255., w.elapsed, 1000) as u8;
        }
        let stride = self.assets.sprite(PRIZE_IMG, 8)?.width as i32 + 5;
        let height = self.assets.sprite(PRIZE_IMG, 3)?.height as i32;
        let count = w.participants.iter().filter(|&&p| p).count() as i32;
        for (seat, who) in players.iter().enumerate() {
            if !w.participants[seat] {
                continue;
            }
            let x = 326 - count * stride / 2 + seat as i32 * stride;
            let y = 44;
            self.sprite(PRIZE_IMG, 8, [x - 1, y + 35])?;
            self.sprite(
                PRIZE_IMG,
                if seat == usize::from(local) { 1 } else { 2 },
                [x + 5, y + 1],
            )?;
            let name = if let Some(who) = who {
                self.tower_face(who, x + 11, y + 6)?;
                who.name.clone()
            } else {
                self.assets.strings.getStr(477)?.to_owned()
            };
            self.tower_text(font, &name, [x - 17, y + 9], Some([255; 3]))?;
            for i in 0..w.slots {
                let pos = [x + 4, y + 40 + i as i32 * (height + 2)];
                self.tower_card(w, font, pos, i, cards.seats[seat].get(i), height)?;
            }
        }
        self.tower_experience(w, cards.experience)
    }
}
