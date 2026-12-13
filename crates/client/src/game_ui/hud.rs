//! CNRDBaseInterface 的 MainHUD 消费者；比例、裁剪和按钮均走公共控件接口。
use super::PlayerStatus;
use crate::{assets::Assets, font::Font, layout, scene::Scene};
use anyhow::{Result, ensure};
use dnf_protocol::player::PlayerData;
use dnf_pvf::ui::{Control, Parameters, parameters::Button};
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
#[derive(Clone, Debug, Default, Serialize)]
pub struct CNRDBaseInterface {
    pub experience: Option<GaugeValue>,
    pub extended_skill_slots: bool,
}
impl CNRDBaseInterface {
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
        layout::image(scene, assets, "hud:background", IMAGE, 0, [0, 392])?;
        let hp = status
            .map(|status| {
                status
                    .attributes
                    .integer("[hp max]")
                    .map(|maximum| GaugeValue {
                        current: status.hp.value,
                        maximum,
                    })
            })
            .transpose()?;
        let mp = status
            .map(|status| {
                status
                    .attributes
                    .integer("[mp max]")
                    .map(|maximum| GaugeValue {
                        current: status.mp.value,
                        maximum,
                    })
            })
            .transpose()?;
        for (name, frame, x, value) in [("hp", 1, 12, hp), ("mp", 2, 572, mp)] {
            if let Some(value) = value {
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
            }
        }
        if let Some(value) = self.experience {
            let id = layout::image(scene, assets, "hud:experience", IMAGE, 4, [72, 474])?;
            scene.set_image_clip(id, Some([0, 0, value.extent(497), 3]))?;
        }
        if self.extended_skill_slots {
            layout::image(
                scene,
                assets,
                "hud:extended-skills",
                "interface/exskillquickslot.img",
                0,
                [378, 405],
            )?;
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
            scene.set_disabled(id, true)?;
        }
        // 快捷物品仍使用空间零的三至八号槽位，不把穿戴或整个背包数组当作快捷栏。
        for slot in 0..6 {
            if let Some(item) = data.inventory.item(0, slot + 3) {
                super::item_inventory::item_icon(
                    scene,
                    assets,
                    &format!("hud:item:{slot}"),
                    item.id,
                    [84 + i32::from(slot) * 30, 441],
                )?;
            }
        }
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
