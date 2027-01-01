//! CNRDBaseInterface 队伍条和决斗场血条共用的底图、头像、数值槽与昵称。
use super::*;
use crate::scene::ControlId;
use dnf_pvf::ui::TextStyle;

pub(in crate::characters) const BASE: &str = "interface/base.img";

pub(in crate::characters) struct PlayerBar {
    pub(in crate::characters) key: String,
    position: [i32; 2],
    width: i32,
}

impl PlayerBar {
    /// 使用真实席号作为控件身份，个人战和组队战的压紧排列只影响坐标。
    pub(in crate::characters) fn new(seat: usize, position: [i32; 2], width: i32) -> Self {
        Self {
            key: format!("party-bar-{seat}"),
            position,
            width,
        }
    }

    /// A46F99、A52F9C 的底图截止于槽末端，然后续接第 174 帧。
    pub(in crate::characters) fn background(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
    ) -> Result<()> {
        let [x, y] = self.position;
        let end = 29 + self.width;
        let bg = layout::image(
            scene,
            assets,
            &format!("{}-background", self.key),
            BASE,
            173,
            [x, y],
        )?;
        scene.set_image_clip(bg, Some([0, 0, end, 29]))?;
        layout::image(
            scene,
            assets,
            &format!("{}-end", self.key),
            BASE,
            174,
            [x + end, y + 13],
        )?;
        Ok(())
    }

    /// A41F20 委托 CNUser 绘制 24 × 24 头像，保留职业偏移和当前穿戴。
    pub(in crate::characters) fn face(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        who: &Character,
        actor: u16,
        visible: bool,
    ) -> Result<()> {
        let [x, y] = self.position;
        PartyUi::face(
            scene,
            assets,
            who,
            &format!("{}-face", self.key),
            [x + 2, y + 2, 24, 24],
            visible,
        )?;
        if assets.title_overrides.party_bonus(actor) {
            // A43D42、A47086、A53075 共用头像左上角偏移和普通帧，第二帧按 600 毫秒半周期叠加。
            assets.mount("powerwar-party-bar-resources.json")?;
            let path = "Interface/PowerWar/PowerUpPartyMark.img";
            let at = [x + 4, y + 19];
            layout::image(scene, assets, &format!("{}-power", self.key), path, 0, at)?;
            let glow = layout::additive_image(scene, assets, &format!("{}-power-glow", self.key), path, 1, at)?;
            scene.pulsing_images.push((glow, 600, 255));
        }
        Ok(())
    }

    /// A4718A、A53268 用 BC7400 对两个实时数值分别插值，再截断到整数像素。
    pub(in crate::characters) fn gauges(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        [hp, mp]: [GaugeValue; 2],
    ) -> Result<()> {
        let [x, y] = self.position;
        for (name, frame, offset, height, value) in [("hp", 176, 15, 5, hp), ("mp", 177, 23, 3, mp)]
        {
            let image = layout::image(
                scene,
                assets,
                &format!("{}-{name}", self.key),
                BASE,
                frame,
                [x + 29, y + offset],
            )?;
            scene.set_image_clip(image, Some([0, 0, value.extent(self.width), height]))?;
        }
        Ok(())
    }

    /// A4C25E、A4C55B 均开启白色描边文字，决斗场另用宽 88 的居中样式。
    #[allow(clippy::too_many_arguments)]
    pub(in crate::characters) fn name(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        text: &str,
        id: u16,
        dx: i32,
        width: u16,
        alignment: u8,
    ) -> Result<ControlId> {
        let [x, y] = self.position;
        layout::styled_text(
            scene,
            assets,
            font,
            &format!("{}-name-{id}", self.key),
            text,
            [x + dx, y],
            TextStyle {
                string_id: 0,
                width,
                alignment,
                bold: false,
                outline: true,
                line_limit: 1,
                rgba: [255; 4],
            },
        )
    }
}
