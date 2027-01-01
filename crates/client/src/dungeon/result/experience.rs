//! AA1570 从通知 35 的八项金额决定亮起顺序，原图与悬停说明共用 newresult.sd 的位置。
use super::*;

const ROWS: [(&str, i32); 8] = [
    ("rank", 471),
    ("party", 472),
    ("mem", 1608),
    ("ava", 473),
    ("cre", 4700),
    ("evt", 4701),
    ("pcr", 1206),
    ("mat", 1246),
];

impl ResultWindow {
    /// AA106A 在最后一个加成动画结束五百毫秒后，以 AA0B57 切换至通关总经验。
    pub(super) fn total_at(&self) -> i32 {
        self.deal_at - wall_ms(3000 - 500)
    }

    /// AA0F10 选择上浮数字左侧的原图。42BDEF 将单独出现的道具归为类型三。
    fn extra_image(&self, key: &str) -> Option<i32> {
        match key {
            "evt" if self.reward.event == 0 => Some(197),
            "evt" => match self.reward.event_type {
                1 | 2 => Some(177),
                3 => Some(197),
                4 => Some(199),
                _ => None,
            },
            "pcr" if self.reward.pc_room > 0 => Some(198),
            _ => None,
        }
    }
}

impl Panel<'_> {
    /// AA1398..AA1520 按同一数字组的实际宽度居中，左接加号与可选的活动图。
    fn floating_bonus(
        &mut self,
        value: u32,
        extra: Option<i32>,
        x: i32,
        y: i32,
        ms: i32,
    ) -> Result<()> {
        let y = y - 10 - GetAccel(0., 40., ms, 1000, false);
        let number = NumberSet {
            path: RESULT.into(),
            first_frame: 161,
            digits: 7,
            spacing: -4,
            alignment: 1,
            value: value.min(9_999_999) as i32,
            zero_pad: false,
        };
        let (_, width) = Scene::number_sprites(self.assets, &number, number.value)?;
        let id = self.scene.add_control(
            Control::new("result-bonus", [x, y], Parameters::NumberSet(number))?,
            self.assets,
        )?;
        self.scene.set_alpha(id, self.opacity)?;
        let left = x - width / 2 - self.assets.sprite(RESULT, 172)?.canvas[0];
        self.sprite(RESULT, 172, [left, y])?;
        if let Some(frame) = extra {
            let width = self.assets.sprite(RESULT, frame)?.canvas[0];
            self.sprite(RESULT, frame, [left - width, y])?;
        }
        Ok(())
    }

    /// AA1110 暗槽和已激活的标题一直保留，当前分项先闪光再浮出数值。
    pub(super) fn experience(&mut self, w: &ResultWindow, opacity: u8) -> Result<()> {
        let position = |name: &str| -> Result<[i32; 2]> {
            Ok([
                w.layout.int(&format!("{name}x"))?,
                w.layout.int(&format!("{name}y"))?,
            ])
        };
        self.opacity = opacity.min(200);
        let owner = self.sprite(RESULT, 178, [297, 269])?;
        let half = self.assets.sprite(RESULT, 179)?.canvas[0] / 2;
        let elapsed = animation_ms(w.elapsed) - EXPERIENCE;
        let mut start = 1000;
        for (i, (key, help)) in ROWS.into_iter().enumerate() {
            let [x, y] = position(key)?;
            self.scene.register_help_at(
                owner,
                [x - 297, y - 269, 100, 30],
                crate::help::HelpAnchor::AbovePointer([0, 0]),
                self.assets.strings.getStr(help)?.to_owned(),
            )?;
            let value = w.bonuses[i];
            let age = elapsed - start;
            if value > 0 {
                start += 1000;
            }
            let active = value > 0 && age >= 0;
            let center = x + half;
            let frame = 181 + 2 * i as i32 + i32::from(!active);
            let left = center - self.assets.sprite(RESULT, frame)?.canvas[0] / 2;
            // AA17CB：活动和秘药同时存在时共享本次计时，分上下两行展示。
            let split = key == "evt" && w.reward.event != 0 && w.reward.item != 0;
            for dy in if split { &[-15, 15][..] } else { &[0][..] } {
                let y = y + dy;
                if active && age < 250 {
                    let a = if age < 150 {
                        alpha(age, 150)
                    } else {
                        GetUniformVelocity(255., 0., age, 250) as u8
                    };
                    let x = center - self.assets.sprite(RESULT, 140)?.canvas[0] / 2;
                    let flash = additive_image(
                        self.scene,
                        self.assets,
                        "result-flash",
                        RESULT,
                        140,
                        [x, y - 16],
                    )?;
                    self.scene.set_alpha(flash, a.min(opacity))?;
                }
                let slot = additive_image(
                    self.scene,
                    self.assets,
                    "result-slot",
                    RESULT,
                    179,
                    [x, y + 2],
                )?;
                self.scene
                    .set_alpha(slot, if active { opacity } else { opacity.min(120) })?;
                self.opacity = opacity;
                self.sprite(RESULT, frame, [left, y + 3])?;
                if active && (250..1000).contains(&age) {
                    self.opacity =
                        opacity.min(GetUniformVelocity(637., 0., age, 1300).min(255) as u8);
                    let (amount, extra) = match dy {
                        -15 => (w.reward.event, w.extra_image(key)),
                        15 => (w.reward.item, Some(197)),
                        _ => (value, w.extra_image(key)),
                    };
                    self.floating_bonus(amount, extra, center, y, age)?;
                }
            }
        }
        self.opacity = opacity;
        let bg = additive_image(
            self.scene,
            self.assets,
            "result-total",
            RESULT,
            139,
            position("totbg")?,
        )?;
        self.scene.set_alpha(
            bg,
            if w.elapsed < w.total_at() || w.total == 0 {
                opacity.min(120)
            } else {
                opacity
            },
        )?;
        self.sprite(RESULT, 173, position("expstr")?)?;
        let base = w.reward.base - w.reward.party;
        let flash = animation_ms(w.elapsed - w.total_at());
        let total = if flash >= 0 {
            w.total
        } else {
            (u64::from(base) * elapsed.min(1000) as u64 / 1000) as u32
        };
        self.number(150, total.min(9_999_999) as i32, position("expnum")?)?;
        if (0..560).contains(&flash) && w.bonuses.iter().any(|&n| n > 0) {
            additive_image(
                self.scene,
                self.assets,
                "result-total-flash",
                RESULT,
                79 + flash / 80,
                [2, 395],
            )?;
        }
        Ok(())
    }
}
