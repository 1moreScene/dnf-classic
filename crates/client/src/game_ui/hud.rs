//! CNRDBaseInterface 的 MainHUD 消费者；比例、裁剪和按钮均走公共控件接口。
use super::PlayerStatus;
use crate::{
    assets::Assets,
    font::Font,
    help::{HelpAnchor, format_numbers},
    layout,
    scene::Scene,
};
use anyhow::{Result, ensure};
use dnf_protocol::player::PlayerData;
use dnf_pvf::ui::{
    Control, Parameters,
    parameters::{Button, NumberSet},
};
use serde::Serialize;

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
    /// 原 56AF40 在前一条换位未确认时不再提交。该等待不暂停副本时钟。
    pub pending_skill_change: Option<[u8; 2]>,
    #[serde(skip)]
    sp_flash_start: Option<u64>,
    #[serde(skip)]
    sp_bright: bool,
}
impl CNRDBaseInterface {
    /// 42C98F → 40FD00 只在通知 37 的余额增加时重新启动一秒计时。
    pub(crate) fn gained_sp(&mut self, now: u64) {
        self.sp_flash_start = Some(now);
    }

    /// A4C16B、A4C1CC 两个数字组的起始帧，0 到 9 的图片从下一帧开始。
    fn sp_first_frame(&self) -> i32 {
        if self.sp_bright { 72 } else { 25 }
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
        {
            let id = scene.find("hud:sp")?;
            if let Parameters::NumberSet(numbers) = &mut scene.specs[id.index()] {
                numbers.first_frame = self.sp_first_frame();
            }
        }
        Ok(())
    }

    /// 4DF050 写入本级进度及跨度，A53B34 和 A53B4B 以同一组数值裁剪经验条。
    pub(crate) fn experience(assets: &Assets, data: &PlayerData) -> Option<GaugeValue> {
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

    /// 原 A53AE6 先绘制 MainHUD 零帧，再由公共裁剪消费者绘制两个球形数值。
    pub fn build(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        data: &PlayerData,
        status: Option<&PlayerStatus>,
    ) -> Result<()> {
        const IMAGE: &str = "interface/mainhud.img";
        let background = layout::image(scene, assets, "hud:background", IMAGE, 0, [0, 392])?;
        if let Some(value) = Self::experience(assets, data) {
            let id = layout::image(scene, assets, "hud:experience", IMAGE, 4, [72, 474])?;
            scene.set_image_clip(id, Some([0, 0, value.extent(497), 3]))?;
            // A55328..A5548D 命中整条而非填充部分。先写回单精度分子，按两次格式化还原百分号。
            let percent = f64::from(value.current as f32) / f64::from(value.maximum) * 100.;
            let text = format_numbers(
                assets.strings.getStr(0xbe)?,
                &[f64::from(value.current), f64::from(value.maximum), percent],
            )?;
            scene.register_help_at(
                id,
                [0, -5, 498, 14],
                HelpAnchor::AbovePointer([0, -20]),
                format_numbers(&text, &[])?,
            )?;
        }
        if let Some(sp) = data
            .skill_info
            .as_ref()
            .map(|info| info.sp)
            .or_else(|| data.progress.as_ref().map(|progress| progress.skill_points))
        {
            // A4C129、A5420B 在 x=588 起的 30 像素内居中，Base.img 两套数字共用同一余额。
            let id = scene.add_control(
                Control::new(
                    "hud:sp",
                    [603, 467],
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
            // 沿用 194 的原始格式和括号，按本项目升级结算规则调整获取条件。
            let template =
                assets
                    .strings
                    .getStr(0xc2)?
                    .replacen("获得经验值时获得", "升级时获得", 1);
            scene.register_help_at(
                id,
                [-13, -2, 26, 16],
                HelpAnchor::AbovePointer([-20, -20]),
                format_numbers(&template, &[f64::from(sp)])?,
            )?;
        }
        // A5517C..A552FA 先检查 HP、MP，公共提示逆序命中，故两个球最后登记。
        if let Some(status) = status {
            let [hp, mp] = status.gauges()?;
            // A41B46 只在本机角色中毒时切换血球，裁剪和帮助仍使用原 HP。
            let hp_frame = if status.poisoned { 20 } else { 1 };
            for (name, frame, x, value) in [("hp", hp_frame, 12, hp), ("mp", 2, 572, mp)] {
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
        }
        if data.skill_info.is_some() {
            scene.build_skill_slots(assets, self.extended_skill_slots)?;
        }
        // A4BD90 的五个按钮原四态；其余窗口消费者尚未接入时保持原禁用帧。
        for index in 0..5 {
            let first = 5 + index * 3;
            let id = scene.add_control(
                Control::new(
                    format!("hud:navigation:{index}"),
                    [280 + index * 17, 449],
                    Parameters::Button(Button {
                        path: IMAGE.into(),
                        frames: [first, first + 1, first + 2, first],
                    }),
                )?,
                assets,
            )?;
            // A53650 从 +58 遍历，词条 21140..21144。系统菜单在 +68。
            scene.set_disabled(id, index != 4)?;
            if index == 4 {
                scene.register_help_text(
                    id,
                    [0, 0, 17, 17],
                    [-20, -30],
                    assets.strings.getStr(21144)?.to_owned(),
                )?;
            }
        }
        // 快捷物品仍使用空间零的三至八号槽位，不把穿戴或整个背包数组当作快捷栏。
        for slot in 0..6 {
            let position = [84 + i32::from(slot) * 30, 441];
            let item = data.inventory.item(0, slot + 3);
            if let Some(item) = item {
                super::item_inventory::item_icon(
                    scene,
                    assets,
                    &format!("hud:item:{slot}"),
                    item.id,
                    position,
                )?;
            }
            scene.item_slot(background, position, 0, 0, slot + 3, item);
        }
        scene.item_route(background, 0, None, assets.equipped_catalog()?);
        if let Some(level) = status
            .map(|player| player.attributes.level as u8)
            .or_else(|| data.progress.as_ref().map(|progress| progress.level))
        {
            ensure!(level > 0, "invalid level in HUD data");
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
