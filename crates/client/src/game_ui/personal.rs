//! 当前 M 键窗口 CNRDNewMyInfoPopUpWindow；保留旧 StatusWindow 与当前入口的区别。
use super::catalog::{
    PERSONAL_ATTRIBUTE_STRINGS, PERSONAL_ATTRIBUTE_X, PERSONAL_ATTRIBUTE_Y, PERSONAL_EQUIPMENT_X,
    PERSONAL_EQUIPMENT_Y,
};
use super::{IRDWindow, PlayerView, item_info, item_inventory, window};
use crate::{
    appearance::AppearanceMotion,
    assets::Assets,
    font::Font,
    layout,
    scene::{ControlId, Scene},
    tabs::Tab,
};
use anyhow::{Result, ensure};
use dnf_protocol::player::PlayerData;
use serde::Serialize;

/// A05B60 的命中与两页绘制共用部位坐标。A07275 以 19 打开 42 号说明窗，不登记背包拖放。
fn worn_slots(
    scene: &mut Scene,
    assets: &mut Assets,
    owner: ControlId,
    [x, y]: [i32; 2],
    data: &PlayerData,
    group: &str,
    slots: std::ops::Range<u8>,
) -> Result<()> {
    for slot in slots {
        let index = usize::from(slot);
        let position = [
            x + PERSONAL_EQUIPMENT_X[index],
            y + PERSONAL_EQUIPMENT_Y[index],
        ];
        let item = item_info::worn(data, slot);
        if let Some(item) = &item {
            item_inventory::item_icon(
                scene,
                assets,
                &format!("personal:{group}:{slot}"),
                item.id,
                position,
            )?;
        }
        scene.item_slot(
            owner,
            position,
            item_info::PERSONAL_INFO,
            3,
            slot.into(),
            item.as_ref(),
        );
    }
    Ok(())
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct CNRDNewMyInfoPopUpWindow {
    pub page: usize,
    pub attribute_scroll: usize,
}
impl CNRDNewMyInfoPopUpWindow {
    /// 原个人信息四个页面保留各自选择，不用页签名判断玩家职业或背包类型。
    pub fn select(&mut self, page: usize) -> Result<()> {
        ensure!(page < 4, "personal page outside fixed version");
        self.page = page;
        Ok(())
    }
    /// 原 A0B380 的二十二乘二十六窗口单元、CNRadioButton 头部和 Profile 图片。
    pub fn build(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        window: &IRDWindow,
        focused: bool,
        player: PlayerView<'_>,
    ) -> Result<()> {
        let PlayerView {
            character,
            data,
            status,
        } = player;
        let [x, y] = window.position;
        const IMAGE: &str = "interface/newwindowui/profile.img";
        let frame = window::frame(
            scene,
            assets,
            font,
            window,
            window::FrameStyle {
                name: "game-window:personal",
                cells: [22, 26],
                accessory: 9,
                title: &window::title(assets, 42000, assets.key_name(9)?)?,
            },
            focused,
        )?;
        let mut tabs = Vec::new();
        for (page, offset, width, string, first) in [
            (0, 0, 60, 0xa412, 29),
            (1, 60, 70, 0xb3b5, 86),
            (2, 130, 60, 0xb3b4, 29),
            (3, 190, 60, 0x5438, 29),
        ] {
            let id = layout::numbered_button(
                scene,
                assets,
                font,
                &format!("personal:page:{page}"),
                string,
                [x + offset, y + 17],
                first,
            )?;
            let _ = width;
            tabs.push(Tab {
                button: id,
                controls: Vec::new(),
            });
        }
        let group = scene.add_tab_group(tabs)?;
        scene.select_tab(group, self.page)?;
        if self.page == 0 {
            layout::image(
                scene,
                assets,
                "personal:character-background",
                IMAGE,
                0,
                [x - 1, y + 41],
            )?;
            AppearanceMotion::add_preview_rect(
                scene,
                assets,
                character,
                "personal:appearance",
                [x + 87, y + 41, 100, 81],
            )?;
            layout::image(
                scene,
                assets,
                "personal:character-foreground",
                IMAGE,
                14,
                [x + 1, y + 43],
            )?;
            // A0A964 在头像前景之后、属性底图之前绘制十个穿戴部位。
            worn_slots(scene, assets, frame.first, [x, y], data, "equipment", 9..19)?;
            layout::image(
                scene,
                assets,
                "personal:attributes",
                IMAGE,
                1,
                [x + 1, y + 105],
            )?;
            layout::text(
                scene,
                assets,
                font,
                "personal:name",
                &format!("Lv.{:2} {}", character.level, character.name),
                [x + 6, y + 109, 244, 13],
                [255; 4],
            )?;
            let name = assets.job_title(character)?;
            layout::styled_text(
                scene,
                assets,
                font,
                "personal:job",
                &format!("[{name}]"),
                [x + 173, y + 109],
                dnf_pvf::ui::TextStyle {
                    string_id: 0,
                    width: 89,
                    alignment: 2,
                    bold: false,
                    outline: false,
                    line_limit: 1,
                    rgba: [255; 4],
                },
            )?;
            for (row, &row_y) in PERSONAL_ATTRIBUTE_Y.iter().enumerate() {
                for (column, &column_x) in PERSONAL_ATTRIBUTE_X.iter().enumerate() {
                    let index = (row + self.attribute_scroll) * 2 + column;
                    if index >= 30 {
                        continue;
                    }
                    let icon = layout::image(
                        scene,
                        assets,
                        &format!("personal:attribute-icon:{index}"),
                        "interface/newwindowui/profile_icon.img",
                        index as i32,
                        [x + 3 + column_x, y + row_y - 2],
                    )?;
                    if let Some(status) = status {
                        scene.register_help_text(
                            icon,
                            [-3, 2, 114, 16],
                            [57, 2],
                            status.personal_description(index, assets)?,
                        )?;
                    }
                    let label = assets
                        .strings
                        .getStr(PERSONAL_ATTRIBUTE_STRINGS[index])?
                        .to_owned();
                    layout::text(
                        scene,
                        assets,
                        font,
                        &format!("personal:attribute-label:{index}"),
                        &label,
                        [x + 21 + column_x, y + row_y, 96, 13],
                        [255; 4],
                    )?;
                    // A07430 消费角色最终 getter；原始网络属性段不能直接冒充最终属性或当前 HP/MP。
                    if let Some(status) = status
                        && let Some(value) = status.personal_value(index)?
                    {
                        layout::styled_text(
                            scene,
                            assets,
                            font,
                            &format!("personal:attribute-value:{index}"),
                            &value,
                            [x + 47 + column_x, y + row_y],
                            dnf_pvf::ui::TextStyle {
                                string_id: 0,
                                width: 78,
                                alignment: 2,
                                bold: false,
                                outline: false,
                                line_limit: 1,
                                rgba: [255; 4],
                            },
                        )?;
                    }
                }
            }
            let scroll = scene.add_control(
                dnf_pvf::ui::Control::new(
                    "personal:attribute-scroll",
                    [x + 254, y + 129],
                    dnf_pvf::ui::Parameters::VScroll(dnf_pvf::ui::parameters::Scroll {
                        up: dnf_pvf::ui::parameters::Button {
                            path: layout::COMMON.into(),
                            frames: [16, 17, 18, 19],
                        },
                        down: dnf_pvf::ui::parameters::Button {
                            path: layout::COMMON.into(),
                            frames: [22, 23, 24, 25],
                        },
                        track: dnf_pvf::ui::parameters::SpriteRef {
                            path: layout::COMMON.into(),
                            frame: 28,
                        },
                        thumb_frame: 20,
                        range_max: 7,
                    }),
                )?,
                assets,
            )?;
            scene.set_size(scroll, [9, 144])?;
            scene.set_value(scroll, self.attribute_scroll.try_into()?)?;
            scene.set_scroll_thumb_hover(scroll, 21, assets)?;
            scene.register_scroll_region(scroll, [-254, 0, 263, 144])?;
        } else if self.page == 1 {
            layout::image(
                scene,
                assets,
                "personal:avatar-background",
                IMAGE,
                5,
                [x - 1, y + 41],
            )?;
            // A0C1D7..A0C237 以加法混合绘制脚下光环，再从 +1A0 取休息动作。
            layout::additive_image(scene, assets, "personal:circle", IMAGE, 12, [x, y + 149])?;
            AppearanceMotion::add_rest_preview(
                scene,
                assets,
                character,
                "personal:preview",
                [x + 60, y + 180],
            )?;
            worn_slots(scene, assets, frame.first, [x, y], data, "avatar", 0..9)?;
            // A0C280 先取宠物本体，存在时才由 A0AE80 绘制本体和三件宠物装备。
            if item_info::worn(data, 19).is_some() {
                worn_slots(scene, assets, frame.first, [x, y], data, "creature", 19..23)?;
            }
        }
        frame.finish(scene, window.handle.generation, focused)?;
        Ok(())
    }
}
