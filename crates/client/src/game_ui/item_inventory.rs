//! CNRDItemInventoryWindow：原物品槽布局、公共页签和会话物品数据。
use super::catalog::{INVENTORY_EQUIPMENT_X, INVENTORY_EQUIPMENT_Y};
use super::{IRDWindow, window};
use crate::{assets::Assets, font::Font, layout, scene::Scene, tabs::Tab};
use anyhow::{Context, Result, ensure};
use dnf_protocol::player::PlayerData;
use serde::Serialize;

#[derive(Clone, Debug, Default, Serialize)]
pub struct CNRDItemInventoryWindow {
    #[serde(skip)]
    pub(super) touch_selection: Option<(u64, super::item_info::ItemAddress)>,
    #[serde(skip)]
    pub(super) detail_scroll: usize,
    #[serde(skip)]
    pub(super) trade_result: super::trade_result::CNRDItemTradeResultWindow,
    pub page: usize,
    pub storage_scroll: usize,
    #[serde(skip)]
    pub(super) storage_contents: super::guild_storage::Contents,
    #[serde(skip)]
    pub(super) storage_action: Option<crate::cursor::CursorAction>,
    #[serde(skip)]
    pub(super) stack_number: Option<super::stack_number::CNRDStackNumberSet>,
    pub creature_page: usize,
    pub creature_scroll: [usize; 3],
    #[serde(skip)]
    pub(super) creature_action: Option<super::creature_inventory::Pending>,
    pub avatar_page: usize,
    pub avatar_scroll: [usize; 2],
    #[serde(skip)]
    pub(crate) shift: [bool; 2],
    #[serde(skip)]
    pub(crate) alt: [bool; 2],
    #[serde(skip)]
    pub(super) lock: Option<super::item_attr::LockConfirm>,
    #[serde(skip)]
    pub(super) item_box: Option<super::item_attr::CNRDItemBoxWindow>,
    #[serde(skip)]
    pub(super) enchant: Option<super::enchant::PersonalEnchant>,
    #[serde(skip)]
    pub(super) inlay: Option<super::emblem::CNRDUseEmblemWindow>,
    #[serde(skip)]
    pub(super) discard: Option<dnf_protocol::inventory::Material>,
    #[serde(skip)]
    pub(super) discard_kind: Option<dnf_game::inventory::DiscardKind>,
    #[serde(skip)]
    pub seal_remove: Option<dnf_protocol::avatar::Cell>,
    #[serde(skip)]
    pub(super) item_keys: [bool; 6],
    #[serde(skip)]
    pub(crate) quick_use: Option<u16>,
    #[serde(skip)]
    pub(super) after_move: Option<dnf_protocol::avatar::Command>,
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
        status: Option<&super::PlayerStatus<'_>>,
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
                title: &window::title(assets, 0x526d, assets.key_name(11)?)?,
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
        kinds(scene, assets, font, [x, y], 0)?;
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
            slot_background(
                scene,
                assets,
                &format!("inventory:slot:{index}"),
                [position[0] - 1, position[1] - 1],
            )?;
            let slot = (first + index) as u16;
            let visible = scene.items.visible_item(data, 0, slot);
            let item = visible.as_deref();
            if let Some(item) = item {
                item_icon(
                    scene,
                    assets,
                    &format!("inventory:item:{slot}"),
                    item.id,
                    position,
                )?;
            }
            scene.item_slot(frame.first, position, 1, 0, slot, item);
            scene.draw_disjoint_selection(assets, 0, slot, item, position)?;
        }
        for slot in 0..10 {
            let number = slot as u8 + 9;
            let position = [
                x + INVENTORY_EQUIPMENT_X[slot],
                y + INVENTORY_EQUIPMENT_Y[slot],
            ];
            let item = super::item_info::worn(data, number);
            if let Some(i) = &item {
                item_icon(
                    scene,
                    assets,
                    &format!("inventory:equipment:{slot}"),
                    i.id,
                    position,
                )?;
            }
            let [dx, dy] =
                scene.item_slot(frame.first, position, 1, 3, number.into(), item.as_ref());
            if item.is_none() {
                let name = assets.strings.getStr(0x3e2 + slot as i32)?;
                let text = assets.strings.getStr(0xdf)?.replacen("%s", name, 1);
                scene.register_help_text(frame.first, [dx, dy, 28, 28], [dx + 14, dy], text)?;
            }
        }
        scene.item_route(
            frame.first,
            0,
            Some((3, [0; 4])),
            assets.equipped_catalog()?,
        );
        layout::numbered_button(scene, assets, font, "inventory:sort", 0x5264, [x + 184, y + 288], 12)?;
        currencies(scene, assets, font, [x, y], data, status)?;
        frame.finish(scene, window.handle.generation, focused)?;
        Ok(())
    }
}

/// 物品栏与装扮穿戴区共用 WindowCommon 的 30×30 格底，位置为外框左上角。
pub(super) fn slot_background(
    scene: &mut Scene,
    assets: &mut Assets,
    name: &str,
    position: [i32; 2],
) -> Result<()> {
    layout::image(scene, assets, name, layout::COMMON, 57, position)?;
    Ok(())
}

/// 977040、971F1C 的负重与货币区相对位置一致，传入各自原点。
pub(super) fn currencies(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    [x, y]: [i32; 2],
    data: &PlayerData,
    status: Option<&super::PlayerStatus<'_>>,
) -> Result<()> {
    if let Some(status) = status && data.local_details().is_some() {
        // 977653、975D7C 共用整条命中区域，即使当前重量为零也能查看上限。
        let weight = dnf_game::inventory::InventoryWeight::calculate(
            assets.equipped_catalog()?, data, status.attributes,
        )?;
        let image = "interface/newiteminventory.img";
        let pos = [x + 29, y + 295];
        let height = assets.sprite(image, 1)?.height.try_into()?;
        let bar = layout::image(scene, assets, "inventory:weight-track", image, 2, pos)?;
        let fill = layout::image(scene, assets, "inventory:weight", image, 1, pos)?;
        let gauge = super::hud::GaugeValue { current: weight.current, maximum: weight.maximum };
        scene.set_image_clip(fill, Some([0, 0, gauge.extent(151), height]))?;
        let values = [weight.current, weight.maximum].map(|g| f64::from(g) * f64::from(0.001_f32));
        scene.register_help_text(bar, [0, 0, 151, height], [61, 0],
            crate::help::format_numbers(assets.strings.getStr(0xd4)?, &values)?)?;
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
            data.inventory.currency(0).map(|value| currency_number(value.saturating_sub(scene.items.reserved_gold))),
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
    Ok(())
}

/// 图标字段投影独立于装备外观层；直接读取当前 PVF，不导出脚本或把图标写入道具实例。
pub fn item_icon(
    scene: &mut Scene,
    assets: &mut Assets,
    name: &str,
    item: u32,
    position: [i32; 2],
) -> Result<()> {
    let catalog = assets.equipment()?;
    let icon = catalog.icon(item)?;
    if assets.missing_item_icons.contains(&item) {
        if let Some((path, frame)) = assets.missing_icon_frame(&icon.path, icon.frame)? {
            layout::image(scene, assets, name, &path, frame, position)?;
        }
        return Ok(());
    }
    layout::image(scene, assets, name, &icon.path, icon.frame, position)?;
    Ok(())
}

/// 986914..986971 的任务选中光和打勾前景。A0FE8D 的对白只在图标原点画前景。
pub(super) fn selection_mark(
    scene: &mut Scene, assets: &mut Assets, prefix: &str, [x, y]: [i32; 2], dialog: bool,
) -> Result<()> {
    let path = "interface/itemselect.img";
    let pos = if dialog { [x, y] } else { [x - 3, y - 3] };
    if !dialog {
        layout::additive_image(scene, assets, &format!("{prefix}:selected-light"), path, 0, pos)?;
    }
    layout::image(scene, assets, &format!("{prefix}:selected"), path, 1, pos)?;
    Ok(())
}

/// 原 976DE0 为正数金额每三位插入逗号，所有物品栏货币显示共用此消费者。
pub(super) fn currency_number(value: u32) -> String {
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

/// 物品、装扮和宠物窗口共用常驻窗口页签。
pub(super) fn kinds(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    [x, y]: [i32; 2],
    selected: usize,
) -> Result<()> {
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
        kinds.push(Tab {
            button: id,
            controls: Vec::new(),
        });
    }
    let group = scene.add_tab_group(kinds)?;
    scene.select_tab(group, selected)
}
