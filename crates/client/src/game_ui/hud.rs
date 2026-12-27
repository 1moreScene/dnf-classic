//! CNRDBaseInterface 的 MainHUD 消费者；比例、裁剪和按钮均走公共控件接口。
use super::{
    PlayerStatus,
    mobile_hud::{BAR_HEIGHT, BAR_WIDTH, Emblem, GOLD, ITEM_STRIP, Skin},
};
use crate::{
    assets::Assets,
    font::Font,
    help::{HelpAnchor, format_numbers},
    layout,
    scene::Scene,
};
use anyhow::{Result, ensure};
use dnf_protocol::player::PlayerData;
use dnf_pvf::ui::{Control, Parameters, parameters::NumberSet};
use serde::Serialize;
use std::collections::VecDeque;

const IMAGE: &str = "interface/mainhud.img";

#[derive(Clone, Copy, Debug, Serialize)]
pub struct GaugeValue {
    pub current: i32,
    pub maximum: i32,
}
impl GaugeValue {
    /// 原 A4EF00 通过 BC7400 以单精度端点、双精度运算和 CRT 截断求裁剪高度。
    pub fn extent(self, pixels: i32) -> i32 {
        if self.current >= self.maximum {
            return pixels;
        }
        if self.current <= 0 {
            return 0;
        }
        (f64::from(pixels as f32) * f64::from(self.current) / f64::from(self.maximum))
            .trunc()
            .clamp(0.0, f64::from(pixels)) as i32
    }
}
/// 原版先转换成完整逻辑长度，裁剪只作用于绘制阶段。
pub(crate) fn interpolate(last: i32, index: i32, count: i32) -> i32 {
    GaugeValue {
        current: index,
        maximum: count,
    }
    .extent(last)
}

/// A4EF00 同一份区间算法分别维护 HP、MP 和当前命中目标的历史。
#[derive(Clone, Debug, Default)]
pub(crate) struct GaugeHistory {
    pub(crate) current: i32,
    damage: VecDeque<(i32, i32)>,
    /// 从当前填充向旧值依次排列的起点、终点和闪光透明度。
    pub(crate) trails: Vec<(i32, i32, u8)>,
}

impl GaugeHistory {
    /// 首次命中怪物时从受击前的长度开始；本机两个球由 A4A765 清零后首次上升。
    pub(crate) fn new(current: i32) -> Self {
        Self {
            current,
            ..Default::default()
        }
    }

    /// A4F0BA..A4F2B1 仅下降时入队。恢复直接覆盖，超时区间合并到最旧端点回退。
    pub(crate) fn advance(&mut self, next: i32, now: i32, pixels: i32, duration: i32) {
        if next < self.current {
            self.damage.push_front((self.current, now));
        }
        while self.damage.front().is_some_and(|&(end, _)| end <= next) {
            self.damage.pop_front();
        }
        self.current = next;
        self.trails.clear();
        let mut left = next;
        for &(end, time) in &self.damage {
            let elapsed = now.wrapping_sub(time);
            if elapsed >= 500 {
                break;
            }
            self.trails
                .push((left, end, interpolate(255, 500 - elapsed, 500) as u8));
            left = end;
        }
        if self.damage.len() > self.trails.len()
            && let Some(&(end, time)) = self.damage.back()
        {
            let elapsed = now.wrapping_sub(time) - 500;
            let right = end - interpolate(pixels, elapsed, duration);
            if right > left {
                self.trails.push((left, right, 0));
            } else {
                self.damage.truncate(self.trails.len());
            }
        }
    }
}

impl PlayerStatus<'_> {
    /// 本机球形槽和副本队伍条共用最终上限及各自角色的实时数值。
    pub(crate) fn gauges(&self) -> Result<[GaugeValue; 2]> {
        Ok([
            GaugeValue {
                current: self.hp.value,
                maximum: self.attributes.integer("[hp max]")?,
            },
            GaugeValue {
                current: self.mp.value,
                maximum: self.attributes.integer("[mp max]")?,
            },
        ])
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct CNRDBaseInterface {
    pub extended_skill_slots: bool,
    /// 展开状态只属于此角色当前的触屏 HUD。
    #[serde(skip)]
    pub(super) statuses_open: bool,
    /// 以图标帧号追踪点击对象，其他状态过期时不串到相邻图标。
    #[serde(skip)]
    pub(super) status_detail: Option<i32>,
    /// 物品期限和原有血槽共用的会话毫秒。
    #[serde(skip)]
    pub(super) status_now: i32,
    /// CNRDBaseInterface +6F4 只属于当前场景的底栏。
    pub(crate) duel_level: bool,
    /// 56B080 的两次交换属于同一次拖动，等待确认时不接受下一次拖动。
    pub pending_skill_change: Option<Vec<[u8; 2]>>,
    #[serde(skip)]
    sp_flash_start: Option<u64>,
    #[serde(skip)]
    sp_bright: bool,
    #[serde(skip)]
    gauges: [GaugeHistory; 2],
    #[serde(skip)]
    gauge_values: [(i32, i32); 2],
    #[serde(skip)]
    notices: std::cell::RefCell<Vec<Notice>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Notice {
    Quest = 0,
    Stamina = 6,
    Mail = 7,
}

impl CNRDBaseInterface {
    /// A50B26、A50BA6、A50D77 依次检查邮件、虚弱和任务。A4F520 按入列顺序每五格向上换行。
    pub(super) fn draw_notices(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        mail: bool,
        stamina: Option<u8>,
        quest: bool,
    ) -> Result<()> {
        use Notice::*;
        let mut notices = self.notices.borrow_mut();
        for (kind, show) in [(Mail, mail), (Stamina, stamina.is_some()), (Quest, quest)] {
            if !show {
                notices.retain(|&entry| entry != kind);
            } else if !notices.contains(&kind) {
                notices.push(kind);
            }
        }
        // 原 A4F520 的五列中，桌面为同排增益占用的部分空出整格，按钮和提示同源。
        let first = (scene.hud_layout.status_right - 271).max(0);
        let first = (first + 20 - 1) / 20;
        for (i, &kind) in notices.iter().enumerate() {
            // A4D083、A4D484、A53A47 按同一序号取四态图和提示词条。
            let index = kind as i32;
            let frame = 37 + 2 * index;
            let name = match kind {
                Quest => "hud:quest-complete",
                Stamina => "hud:stamina",
                Mail => "hud:mail",
            };
            let i = first + i as i32;
            let icon = if scene.touch_controls {
                let emblem = match kind {
                    Mail => Emblem::Mail,
                    Stamina => Emblem::Shield,
                    Quest => Emblem::Quest,
                };
                // 顶部已由血条占用时，通知放在计时器左侧，与右侧菜单对称排列。
                let left = scene.screen_view().left;
                let center = if let Some(y) = scene.touch_pvp_toolbar_y {
                    [left + 132 + i * 46, y]
                } else {
                    [left + 266 + i * 39, 35]
                };
                scene.touch_emblem(assets, name, center, emblem)?
            } else {
                scene.add_control(
                    Control::new(
                        name,
                        [271 + 20 * (i % 5), 411 - 20 * (i / 5)],
                        Parameters::Button(dnf_pvf::ui::parameters::Button {
                            path: IMAGE.into(),
                            frames: [frame, frame, frame + 1, frame],
                        }),
                    )?,
                    assets,
                )?
            };
            let template = assets.strings.getStr(21120 + index)?;
            // A536D0 将当前体力代入 21126，体力变化时无需重新入列。
            let text = if let (Stamina, Some(value)) = (kind, stamina) {
                format_numbers(&format_numbers(template, &[f64::from(value)])?, &[])?
            } else {
                template.to_owned()
            };
            // 三种图标均占完整画布，裁掉透明边缘后的像素宽度不代表按钮宽度。
            let [width, height] = scene.states[icon.index()]
                .size
                .unwrap_or(assets.sprite(IMAGE, frame)?.canvas);
            let anchor = if scene.touch_controls {
                HelpAnchor::Above([width / 2, height + 60])
            } else {
                HelpAnchor::AboveLeft([-20, -10])
            };
            scene.register_help_at(icon, [0, 0, width, height], anchor, text)?;
        }
        Ok(())
    }

    /// A53B1B、A53B24 共用会话时钟。只有填充变化才需重建数值与帮助，缓动帧原地改裁剪。
    pub(crate) fn update_gauges(
        &mut self,
        now: i32,
        values: [GaugeValue; 2],
        mut scene: Option<&mut Scene>,
    ) -> Result<bool> {
        let previous = std::mem::replace(&mut self.status_now, now);
        let mut changed = self.status_detail.is_some()
            && previous / 1000 != now / 1000
            && scene.as_ref().is_some_and(|scene| scene.touch_controls);
        for (index, (history, value)) in self.gauges.iter_mut().zip(values).enumerate() {
            // 横槽显示精确余额。即使 56 像素旧槽的投影未变，文字也必须跟随资源变动。
            let raw = (value.current, value.maximum);
            let last = std::mem::replace(&mut self.gauge_values[index], raw);
            changed |= last != raw && scene.as_ref().is_some_and(|scene| scene.touch_controls);
            let height = value.extent(56);
            if height == history.current && history.trails.is_empty() {
                continue;
            }
            changed |= height != history.current;
            history.advance(height, now, 65, 1000);
            if !changed && let Some(scene) = scene.as_deref_mut() {
                Self::paint_trails(scene, index, history)?;
            }
        }
        Ok(changed)
    }

    /// A41B13 的裁剪下沿在 463，原点为 407。回退合并后的多余层隐藏至下次建场。
    fn paint_trails(scene: &mut Scene, index: usize, history: &GaugeHistory) -> Result<()> {
        for i in 0..scene.gauge_trails[index].len() {
            let [base, flash] = scene.gauge_trails[index][i];
            if let Some(&(from, to, alpha)) = history.trails.get(i) {
                let clip = Some(if scene.touch_controls {
                    let left = from * BAR_WIDTH / 56;
                    [left, 0, to * BAR_WIDTH / 56 - left, BAR_HEIGHT]
                } else {
                    [0, 56 - to, 56, to - from]
                });
                scene.set_image_clip(base, clip)?;
                scene.set_image_clip(flash, clip)?;
                scene.set_alpha(flash, alpha)?;
            } else {
                scene.set_alpha(base, 0)?;
                scene.set_alpha(flash, 0)?;
            }
        }
        Ok(())
    }

    /// 移动端用同一组上限、当前值和受击历史横向绘制 HP、MP，文字放在闪光层前面。
    fn touch_gauges(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        status: &PlayerStatus,
    ) -> Result<()> {
        let left = scene.screen_view().left;
        let health = if status.poisoned {
            Skin::Poison
        } else {
            Skin::Health
        };
        for (index, value) in status.gauges()?.into_iter().enumerate() {
            let (name, skin) = [("hp", health), ("mp", Skin::Mana)][index];
            let (x, y) = (left + 70, 18 + 18 * index as i32);
            let rect = [x, y, BAR_WIDTH, BAR_HEIGHT];
            scene.touch_tile(
                assets,
                &format!("hud:{name}:track"),
                [x - 6, y - 3, BAR_WIDTH + 9, BAR_HEIGHT + 6],
                false,
            )?;
            let id = scene.touch_image(assets, &format!("hud:{name}"), rect, skin)?;
            scene.set_image_clip(id, Some([0, 0, value.extent(BAR_WIDTH), BAR_HEIGHT]))?;
            let history = &self.gauges[index];
            for i in 0..history.trails.len() {
                let base =
                    scene.touch_image(assets, &format!("hud:{name}:loss:{i}"), rect, skin)?;
                scene.states[base.index()].image_rgb = [150; 3];
                let flash = scene.touch_image(
                    assets,
                    &format!("hud:{name}:flash:{i}"),
                    rect,
                    Skin::Flash,
                )?;
                scene.gauge_trails[index].push([base, flash]);
            }
            Self::paint_trails(scene, index, history)?;
            let numbers = format!("{} / {}", value.current, value.maximum);
            scene.touch_label(
                assets,
                font,
                &format!("hud:{name}:value"),
                &numbers,
                [x, y, BAR_WIDTH],
                [255; 4],
            )?;
            let tag = if index == 0 { "HP" } else { "MP" };
            scene.register_help_at(
                id,
                [0, 0, BAR_WIDTH, BAR_HEIGHT],
                HelpAnchor::Above([BAR_WIDTH / 2, 64]),
                format!("{tag}:{numbers}"),
            )?;
        }
        Ok(())
    }

    /// A417D0 同一裁剪坐标绘制实际值与损失区间，帮助始终读取实时资源。
    fn build_gauges(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        [hp, mp]: [GaugeValue; 2],
        poisoned: bool,
    ) -> Result<()> {
        // A41B46 只在本机角色中毒时切换血球，裁剪和帮助仍使用原 HP。
        let hp_frame = if poisoned { 20 } else { 1 };
        for (index, (name, frame, x, value)) in [("hp", hp_frame, 12, hp), ("mp", 2, 572, mp)]
            .into_iter()
            .enumerate()
        {
            let extent = value.extent(56);
            let id = layout::image(
                scene,
                assets,
                &format!("hud:{name}"),
                IMAGE,
                frame,
                [x, 407],
            )?;
            scene.set_image_clip(id, Some([0, 56 - extent, 56, extent]))?;
            // A41BAA..A41C37 损失段沿用球体当前帧（包括中毒），再叠 MainHUD 第 36 帧。
            let history = &self.gauges[index];
            for i in 0..history.trails.len() {
                let base = layout::image(
                    scene,
                    assets,
                    &format!("hud:{name}:loss:{i}"),
                    IMAGE,
                    frame,
                    [x, 407],
                )?;
                scene.states[base.index()].image_rgb = [150; 3];
                let flash = layout::image(
                    scene,
                    assets,
                    &format!("hud:{name}:flash:{i}"),
                    IMAGE,
                    36,
                    [x, 407],
                )?;
                scene.gauge_trails[index].push([base, flash]);
            }
            Self::paint_trails(scene, index, history)?;
            let (anchor, template) = if name == "hp" {
                (HelpAnchor::AboveLeft([-12, -5]), "HP:%d/%d")
            } else {
                (HelpAnchor::AboveRight([68, -5]), "MP:%d/%d")
            };
            scene.register_help_at(
                id,
                [0, 0, 69, 69],
                anchor,
                format_numbers(
                    template,
                    &[f64::from(value.current), f64::from(value.maximum)],
                )?,
            )?;
        }
        Ok(())
    }

    /// 42C98F → 40FD00 只在通知 37 的余额增加时重新启动一秒计时。
    pub(crate) fn gained_sp(&mut self, now: u64) {
        self.sp_flash_start = Some(now);
    }

    /// A4C16B、A4C1CC 两个数字组的起始帧，0 到 9 的图片从下一帧开始。
    fn sp_first_frame(&self) -> i32 {
        if self.sp_bright { 72 } else { 25 }
    }

    /// 触屏决斗已由参战席位显示角色状态。房间目录、等待室及普通副本仍使用个人面板。
    fn show_personal_status(scene: &Scene) -> bool {
        !scene.touch_controls || scene.touch_pvp_bottom == 0
    }

    /// A54076..A5412C 每 200 毫秒切换一次数字组，结束后回到普通帧。切换本身不重建整张图。
    pub(crate) fn update_sp(&mut self, now: u64, scene: Option<&mut Scene>) -> Result<()> {
        let Some(start) = self.sp_flash_start else {
            return Ok(());
        };
        let elapsed = now.saturating_sub(start);
        if elapsed >= 1000 {
            self.sp_flash_start = None;
        }
        let bright = elapsed < 1000 && (elapsed / 200).is_multiple_of(2);
        if std::mem::replace(&mut self.sp_bright, bright) != bright
            && let Some(scene) = scene
            && Self::show_personal_status(scene)
        {
            let id = scene.find("hud:sp")?;
            if let Parameters::NumberSet(numbers) = &mut scene.specs[id.index()] {
                numbers.first_frame = self.sp_first_frame();
            }
        }
        Ok(())
    }

    /// 4DF050 写入本级进度及跨度，A53B34 和 A53B4B 以同一组数值裁剪经验条。
    pub(crate) fn experience(&self, assets: &Assets, data: &PlayerData) -> Option<GaugeValue> {
        if self.duel_level {
            // A53C03 读取累计值、上限和下限。未参赛的普通频道角色不随入场下发 48。
            let (xp, lower, upper) = match data.pvp_record {
                Some(r) => (r.experience, r.lower, r.upper),
                None => {
                    let (lower, upper) = assets.pvp_rules.bounds(0)?;
                    (lower, lower, upper)
                }
            };
            return Some(GaugeValue {
                current: xp.saturating_sub(lower).try_into().ok()?,
                maximum: upper.checked_sub(lower)?.try_into().ok()?,
            });
        }
        let progress = data.progress.as_ref()?;
        let (current, maximum) = assets
            .experience_levels
            .interval(progress.level, progress.experience)?;
        Some(GaugeValue {
            current: current.min(maximum).try_into().ok()?,
            maximum: maximum.try_into().ok()?,
        })
    }

    /// A4BEC1..A4BEDF 的 HUD 父控件覆盖底部 64 像素，背景图的绘制原点在它上方。
    pub(crate) const CONTROL_RECT: [i32; 4] = [0, 416, 640, 64];
    /// A53AE6 的主界面底图上缘，桌面下门附近的透明显示也采用此底栏高度。
    pub(crate) const BACKGROUND_TOP: i32 = 392;

    /// 原 A53AE6 先绘制 MainHUD 零帧，再由公共裁剪消费者绘制两个球形数值。
    pub fn build(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        data: &PlayerData,
        status: Option<&PlayerStatus>,
        configure_skills: bool,
    ) -> Result<()> {
        let touch = scene.touch_controls;
        let personal = Self::show_personal_status(scene);
        let view = scene.screen_view();
        let left = view.left;
        let background = if touch {
            if personal {
                scene.touch_panel(assets, "hud:status-panel", [left + 44, 13, 193, 61])?;
            }
            let rect = if configure_skills && self.extended_skill_slots {
                [ITEM_STRIP[0], 370, ITEM_STRIP[2], 91]
            } else {
                ITEM_STRIP
            };
            let base = scene.touch_panel(assets, "hud:background", rect)?;
            for (i, x) in [rect[0], rect[0] + rect[2]].into_iter().enumerate() {
                scene.touch_image(
                    assets,
                    &format!("hud:tip:{i}"),
                    [x - 7, rect[1] + rect[3] / 2 - 7, 15, 15],
                    Skin::Diamond,
                )?;
            }
            base
        } else {
            layout::image(
                scene,
                assets,
                "hud:background",
                IMAGE,
                0,
                [0, Self::BACKGROUND_TOP],
            )?
        };
        if let Some(value) = self.experience(assets, data) {
            let grade = data.pvp_record.map_or(0, |r| i32::from(r.grade));
            let [loss_grade, daily_loss] = assets.pvp_rules.loss;
            let capped = self.duel_level && grade >= loss_grade;
            let frame = if self.duel_level { 28 } else { 4 };
            let width = if touch { view.width } else { 497 };
            let id = if touch {
                let rect = [left, 474, width, 6];
                scene.touch_panel(assets, "hud:experience-track", rect)?;
                let color = if self.duel_level {
                    Skin::Duel
                } else {
                    Skin::Experience
                };
                let bar = scene.touch_image(assets, "hud:experience", rect, color)?;
                scene.touch_image(assets, "hud:experience-ticks", rect, Skin::Ticks)?;
                bar
            } else {
                layout::image(scene, assets, "hud:experience", IMAGE, frame, [72, 474])?
            };
            let fill = if capped { width } else { value.extent(width) };
            scene.set_image_clip(id, Some([0, 0, fill, if touch { 6 } else { 3 }]))?;
            if capped && !touch {
                layout::image(scene, assets, "hud:experience-max", IMAGE, 29, [72, 474])?;
            }
            // A5549C..A5563E 决斗提示固定于 (185,417)。56E390 比较的是经验损失起始级。
            let text = if capped {
                let template = assets.strings.getStr(6425)?.replacen(
                    "%s",
                    assets.strings.getStr(1207 + grade)?,
                    1,
                );
                format_numbers(
                    &template,
                    &[f64::from(value.current), f64::from(daily_loss)],
                )?
            } else {
                // A553E9、A554C8、A555F9 依次取普通经验、初始决斗等级和其余决斗等级。
                let key = match (self.duel_level, grade) {
                    (false, _) => 190,
                    (true, 0) => 191,
                    (true, _) => 192,
                };
                let template = assets.strings.getStr(key)?;
                // 原始 191 是整句。删除对应覆盖行后仍可直接使用不带数值的原文。
                if template.contains('%') {
                    let percent = f64::from(value.current as f32) / f64::from(value.maximum) * 100.;
                    let text = format_numbers(
                        template,
                        &[f64::from(value.current), f64::from(value.maximum), percent],
                    )?;
                    format_numbers(&text, &[])?
                } else {
                    template.to_owned()
                }
            };
            let anchor = if self.duel_level && !touch {
                HelpAnchor::Above([185 - 72, 417 - 474])
            } else {
                HelpAnchor::AbovePointer([0, -20])
            };
            scene.register_help_at(
                id,
                [0, -5, if touch { width } else { 498 }, 14],
                anchor,
                text,
            )?;
        }
        if personal
            && let Some(fatigue) = &data.fatigue
            && fatigue.maximum > 0
        {
            // A47E3C、A489A0：普通帧与低疲劳帧共用 81 像素，剩余 15 点也用低值帧。
            let remaining = fatigue.maximum.saturating_sub(fatigue.used);
            let value = GaugeValue {
                current: i32::from(remaining),
                maximum: i32::from(fatigue.maximum),
            };
            let frame = if remaining <= 15 && fatigue.used != 0 {
                25
            } else {
                3
            };
            let id = if touch {
                let color = if frame == 25 {
                    Skin::Exhausted
                } else {
                    Skin::Fatigue
                };
                scene.touch_tile(assets, "hud:fatigue-track", [left + 122, 57, 53, 10], false)?;
                let id =
                    scene.touch_image(assets, "hud:fatigue", [left + 125, 60, 47, 4], color)?;
                scene.set_image_clip(id, Some([0, 0, value.extent(47), 4]))?;
                scene.touch_label(
                    assets,
                    font,
                    "hud:fatigue-value",
                    &format!("{remaining}/{}", fatigue.maximum),
                    [left + 175, 55, 57],
                    GOLD,
                )?;
                id
            } else {
                let id = layout::image(scene, assets, "hud:fatigue", IMAGE, frame, [280, 441])?;
                scene.set_image_clip(id, Some([0, 0, value.extent(81), 2]))?;
                id
            };
            // A55691..A55853：命中整个槽位，空条仍显示，提示底边固定在 (320,409)。
            scene.register_help_text(
                id,
                if touch {
                    [-2, -6, 111, 18]
                } else {
                    [0, -4, 82, 7]
                },
                if touch { [56, 58] } else { [40, -32] },
                format_numbers(
                    assets.strings.getStr(193)?,
                    &[f64::from(remaining), f64::from(fatigue.maximum)],
                )?,
            )?;
        }
        if personal
            && let Some(sp) = data
                .skill_info
                .as_ref()
                .map(|info| info.sp)
                .or_else(|| data.progress.as_ref().map(|progress| progress.skill_points))
        {
            // A4C129、A5420B 在 x=588 起的 30 像素内居中，Base.img 两套数字共用同一余额。
            if touch {
                scene.touch_label(
                    assets,
                    font,
                    "hud:sp-label",
                    "SP",
                    [left + 73, 55, 17],
                    GOLD,
                )?;
            }
            let id = scene.add_control(
                Control::new(
                    "hud:sp",
                    if touch { [left + 106, 57] } else { [603, 467] },
                    Parameters::NumberSet(NumberSet {
                        path: "interface/base.img".into(),
                        first_frame: self.sp_first_frame(),
                        digits: 4,
                        spacing: 0,
                        alignment: 1,
                        value: i32::from(sp),
                        zero_pad: false,
                    }),
                )?,
                assets,
            )?;
            let template = assets.strings.getStr(194)?;
            scene.register_help_at(
                id,
                if touch {
                    [-32, -3, 47, 18]
                } else {
                    [-13, -2, 26, 16]
                },
                if touch {
                    HelpAnchor::Above([0, 62])
                } else {
                    HelpAnchor::AbovePointer([-20, -20])
                },
                format_numbers(template, &[f64::from(sp)])?,
            )?;
        }
        // A5517C..A552FA 先检查 HP、MP，公共提示逆序命中，故两个球最后登记。
        if personal && let Some(status) = status {
            if touch {
                self.touch_gauges(scene, assets, font, status)?;
            } else {
                self.build_gauges(scene, assets, status.gauges()?, status.poisoned)?;
            }
        }
        if data.skill_info.is_some() && (!touch || configure_skills) {
            scene.build_skill_slots(assets, self.extended_skill_slots)?;
        }
        // 快捷物品仍使用空间零的三至八号槽位，不把穿戴或整个背包数组当作快捷栏。
        for (slot, number) in dnf_protocol::inventory::QUICK_ITEM_SLOTS.enumerate() {
            if touch && configure_skills {
                break;
            }
            let position = if touch {
                let x = 196 + slot as i32 * 42;
                scene.touch_tile(
                    assets,
                    &format!("hud:item-slot:{slot}"),
                    [x, 416, 38, 38],
                    false,
                )?;
                [x + 5, 421]
            } else {
                [84 + slot as i32 * 30, 441]
            };
            let visible = scene.items.visible_item(data, 0, number);
            let item = visible.as_deref();
            if let Some(item) = item {
                super::item_inventory::item_icon(
                    scene,
                    assets,
                    &format!("hud:item:{slot}"),
                    item.id,
                    position,
                )?;
            }
            scene.item_slot(background, position, 0, 0, number, item);
            if touch {
                continue;
            }
            // A54067 最后叠加键帽，物品命中、拾起隐藏和冷却遮罩仍归原图标。
            scene.shortcut_key(
                assets,
                &format!("hud:item-key:{slot}"),
                super::inventory_move::ITEM_ACTIONS.start + slot,
                position,
            )?;
        }
        if !touch || !configure_skills {
            scene.item_route(background, 0, None, assets.equipped_catalog()?);
        }
        // 等级按钮和数字属于左上面板；不建立按钮就不会在原位置留下透明的切换热区。
        if !personal {
            return Ok(());
        }
        // A4C7DE..A4C82B 建立 7×11 按钮，A42450 依模式重设普通、悬停和按下帧。
        let first = if self.duel_level { 33 } else { 30 };
        if touch {
            scene.touch_emblem(assets, "hud:level-toggle", [left + 44, 39], Emblem::Medal)?;
        } else {
            scene.add_control(
                Control::new(
                    "hud:level-toggle",
                    [60, 468],
                    Parameters::Button(dnf_pvf::ui::parameters::Button {
                        path: IMAGE.into(),
                        frames: [first, first + 1, first + 2, first],
                    }),
                )?,
                assets,
            )?;
        }
        if self.duel_level {
            // A54815..A548B8 对等级和光效各按本帧宽度居中。56D680、56D6D0 共用排名图号。
            let grade = data.pvp_record.map_or(0, |r| r.sprite_index());
            for (name, path) in [
                ("hud:rank", "interface/pvp_ranksmall.img"),
                ("hud:rank-glow", "interface/pvp_ranksmallglow.img"),
            ] {
                let width = assets.sprite(path, grade)?.width as i32;
                let pos = if touch {
                    [left + 44 - width / 2, 34]
                } else {
                    [20 + (37 - width) / 2, 465]
                };
                layout::image(scene, assets, name, path, grade, pos)?;
            }
        } else if let Some(level) = status
            .map(|player| player.attributes.level as u8)
            .or_else(|| data.progress.as_ref().map(|progress| progress.level))
        {
            ensure!(level > 0, "invalid level in HUD data");
            if touch {
                // 金色等级数字沿用 561CBD 的主动技能数字组。逐位用原画布宽度排版，再放大两倍。
                let center = left + 44;
                scene.touch_label(
                    assets,
                    font,
                    "hud:level",
                    "Lv.",
                    [center - 22, 23, 44],
                    GOLD,
                )?;
                let numbers = super::skill_level::level_numbers(
                    dnf_game::skill::SkillType::Active,
                    i32::from(level),
                );
                let mut digits = Vec::new();
                let mut width = 0;
                for digit in level.to_string().bytes() {
                    let frame = numbers.first_frame + 1 + i32::from(digit - b'0');
                    let advance = 2 * assets.sprite(&numbers.path, frame)?.canvas[0];
                    digits.push((frame, advance));
                    width += advance;
                }
                let mut x = center - width / 2;
                for (i, (frame, advance)) in digits.into_iter().enumerate() {
                    let id = layout::image(
                        scene,
                        assets,
                        &format!("hud:level:{i}"),
                        &numbers.path,
                        frame,
                        [x, 38],
                    )?;
                    scene.states[id.index()].image_transform = Some(([0; 2], [2.; 2]));
                    x += advance;
                }
                return Ok(());
            }
            // A547CE..A54805：等级在 x=20 起的三十七像素区域居中，文字原点 y=467。
            layout::styled_text(
                scene,
                assets,
                font,
                "hud:level",
                &format!("Lv.{level}"),
                [20, 467],
                dnf_pvf::ui::TextStyle {
                    string_id: 0,
                    width: 37,
                    alignment: 1,
                    bold: false,
                    outline: true,
                    line_limit: 1,
                    rgba: [255; 4],
                },
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dnf_pvf::ui::Document;
    use serde_json::{Value, json};
    use std::path::Path;

    /// 使用真实 MainHUD 和公共渲染器，比较原 EXE 的坐标、帧、裁剪与 ARGB。
    #[test]
    fn native_gauge_frames() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
        let mut assets = Assets::open(&root)?;
        assets.mount("game-ui-resources.json")?;
        let mut font = Font::new(assets.font()?)?;
        let mut canvas = crate::canvas::Canvas::mobile()?;
        let mut hud = CNRDBaseInterface::default();
        let mut scene = None;
        let mut last_poison = false;
        let frames: Vec<((i32, i32, i32, bool), Value)> = serde_json::from_str(include_str!(
            "../../../../docs/resources/evidence/hud-gauges.json"
        ))?;
        for ((now, hp, mp, poisoned), expected) in frames {
            let values = [hp, mp].map(|current| GaugeValue {
                current,
                maximum: 100,
            });
            let changed = hud.update_gauges(now, values, scene.as_mut())?;
            if changed || poisoned != last_poison || scene.is_none() {
                let mut next = Scene::from_document(
                    "hud",
                    Document {
                        encoding: "utf-8-bom",
                        controls: vec![],
                    },
                    &mut assets,
                )?;
                hud.build_gauges(&mut next, &mut assets, values, poisoned)?;
                scene = Some(next);
                last_poison = poisoned;
            }
            let scene = scene.as_mut().unwrap();
            scene.render(&mut assets, &mut font, &mut canvas)?;
            let mut calls = Vec::new();
            for (i, state) in scene.states.iter().enumerate() {
                let Parameters::Image(image) = &scene.specs[i] else {
                    continue;
                };
                if state.alpha == 0 {
                    continue;
                }
                let [x, y] = state.position;
                let [left, top, width, height] = scene.visual_clips[&i];
                assert_eq!([left, width], [0, 56]);
                let [r, g, b] = state.image_rgb;
                let color = u32::from_be_bytes([state.alpha, r, g, b]);
                calls.push(json!([
                    x,
                    y,
                    image.sprite.frame,
                    y + top,
                    y + top + height,
                    format!("{color:08x}")
                ]));
            }
            assert_eq!(json!(calls), expected, "time={now}");
        }
        Ok(())
    }
}
