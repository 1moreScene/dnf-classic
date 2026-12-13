//! CNRDItemInventoryWindow：原物品槽布局、公共页签和会话物品数据。
use super::catalog::{INVENTORY_EQUIPMENT_X, INVENTORY_EQUIPMENT_Y};
use super::{IRDWindow, window};
use crate::{assets::Assets, font::Font, layout, scene::Scene, tabs::Tab};
use anyhow::{Context, Result, ensure};
use dnf_protocol::player::PlayerData;
use dnf_pvf::{appearance::tokens, script::TokenKind};
use serde::Serialize;

#[derive(Clone, Debug, Default, Serialize)]
pub struct CNRDItemInventoryWindow {
    pub page: usize,
}
impl CNRDItemInventoryWindow {
    /// 原五种物品页保留各自真实槽起点；页签顺序不能按物品编号或资源文件名排序。
    pub fn select(&mut self, page: usize) -> Result<()> {
        ensure!(page < 5, "inventory page outside fixed version");
        self.page = page;
        Ok(())
    }
    /// 原 977040 的八列、三十像素步距、三十二格以及穿戴槽表共用物品图标消费者。
    pub fn build(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        window: &IRDWindow,
        focused: bool,
        data: &PlayerData,
    ) -> Result<()> {
        let [x, y] = window.position;
        let frame = window::frame(
            scene,
            assets,
            font,
            window,
            window::FrameStyle {
                name: "game-window:inventory",
                cells: [20, 28],
                accessory: 0,
                title: &window::title(assets, 0x526d, "I")?,
            },
            focused,
        )?;
        const IMAGE: &str = "interface/newiteminventory.img";
        for (index, position) in [
            (0, [x - 3, y + 39]),
            (14, [x - 4, y + 35]),
            (13, [x - 3, y + 315]),
        ] {
            layout::image(
                scene,
                assets,
                &format!("inventory:decoration:{index}"),
                IMAGE,
                index,
                position,
            )?;
        }
        let mut kinds = Vec::new();
        for (index, string) in [0x525d, 0x525e, 0x525f].iter().enumerate() {
            let id = layout::numbered_button(
                scene,
                assets,
                font,
                &format!("inventory:kind:{index}"),
                *string,
                [x - 1 + index as i32 * 70, y + 17],
                86,
            )?;
            if index > 0 {
                scene.set_disabled(id, true)?;
            }
            kinds.push(Tab {
                button: id,
                controls: Vec::new(),
            });
        }
        scene.add_tab_group(kinds)?;
        let mut tabs = Vec::new();
        for page in 0..5 {
            let id = layout::numbered_button(
                scene,
                assets,
                font,
                &format!("inventory:page:{page}"),
                0x5406 + page,
                [x - 1 + page * 48, y + 140],
                110,
            )?;
            tabs.push(Tab {
                button: id,
                controls: Vec::new(),
            });
        }
        let group = scene.add_tab_group(tabs)?;
        scene.select_tab(group, self.page)?;
        let first = [9, 41, 73, 137, 105][self.page];
        for index in 0..32 {
            let position = [x + (index % 8) * 30, y + 166 + (index / 8) * 30];
            layout::image(
                scene,
                assets,
                &format!("inventory:slot:{index}"),
                layout::COMMON,
                57,
                [position[0] - 1, position[1] - 1],
            )?;
            if let Some(item) = data.inventory.item(0, (first + index) as u16) {
                item_icon(
                    scene,
                    assets,
                    &format!("inventory:item:{index}"),
                    item.id,
                    position,
                )?;
            }
        }
        if let Some(details) = data.local_details() {
            for item in details
                .equipment
                .iter()
                .filter(|item| (9..19).contains(&item.slot))
            {
                let slot = usize::from(item.slot - 9);
                item_icon(
                    scene,
                    assets,
                    &format!("inventory:equipment:{slot}"),
                    item.id,
                    [
                        x + INVENTORY_EQUIPMENT_X[slot],
                        y + INVENTORY_EQUIPMENT_Y[slot],
                    ],
                )?;
            }
        }
        let weight_label = assets
            .strings
            .get(&0x5265)
            .context("weight label missing")?
            .clone();
        layout::text(
            scene,
            assets,
            font,
            "inventory:weight-label",
            &weight_label,
            [x + 4, y + 295, 100, 13],
            [249, 233, 190, 255],
        )?;
        // 977040 的四个位置分别是复活币、账号点券、胜点和金币，不能按槽位数字顺序排版。
        for (name, value, position, label, width) in [
            (
                "1",
                data.inventory.currency(1).map(currency_number),
                [x + 28, y + 321],
                0x5266,
                71,
            ),
            (
                "cera",
                data.cera.map(|value| (value as i32).to_string()),
                [x + 28, y + 346],
                0x5268,
                71,
            ),
            (
                "2",
                data.inventory.currency(2).map(currency_number),
                [x + 138, y + 321],
                0x5267,
                102,
            ),
            (
                "0",
                data.inventory.currency(0).map(currency_number),
                [x + 138, y + 346],
                0x5269,
                102,
            ),
        ] {
            if let Some(value) = value {
                let unit = assets
                    .strings
                    .get(&label)
                    .context("currency label missing")?;
                layout::text(
                    scene,
                    assets,
                    font,
                    &format!("inventory:currency:{name}"),
                    &format!("{value} {unit}"),
                    [position[0], position[1], width, 13],
                    [249, 233, 190, 255],
                )?;
            }
        }
        frame.finish(scene, window.handle.generation, focused)?;
        Ok(())
    }
}

/// 图标字段投影独立于装备外观层；直接读取当前 PVF，不导出脚本或把图标写入道具实例。
pub fn item_icon(
    scene: &mut Scene,
    assets: &mut Assets,
    name: &str,
    item: u32,
    position: [i32; 2],
) -> Result<()> {
    let path = assets.equipment_path(item)?;
    let values = tokens(&assets.pvf.read(&path)?)?;
    let at = values
        .iter()
        .position(|token| token.kind == TokenKind::Tag && token.value == "[icon]")
        .context("item icon declaration missing")?;
    let image = values.get(at + 1).context("icon path missing")?;
    ensure!(image.kind == TokenKind::Quoted, "icon path is not quoted");
    let path = image
        .value
        .strip_prefix('`')
        .and_then(|value| value.strip_suffix('`'))
        .context("invalid icon path")?;
    let frame = values
        .get(at + 2)
        .context("icon frame missing")?
        .value
        .parse()?;
    layout::image(scene, assets, name, path, frame, position)?;
    Ok(())
}

/// 原 976DE0 为正数金额每三位插入逗号，所有物品栏货币显示共用此消费者。
fn currency_number(value: u32) -> String {
    let digits = value.to_string();
    let mut output = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            output.push(',');
        }
        output.push(digit);
    }
    output
}
