//! CNRDItemRoutingConfirmWindow 的原始词条、物品图标、名称和三个按钮。
use super::*;
use crate::{dialog, layout};

impl GameUi {
    /// 9D0B70、9D0CA0、9D11E0 以 19×9 的 0 型窗口居中排列。
    pub(crate) fn draw_loot_choice(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        room: &crate::dungeon::DungeonScene,
    ) -> Result<()> {
        let Some(index) = room.loot_choice() else {
            return Ok(());
        };
        scene.begin_modal();
        let position = [(640 - 19 * 12) / 2, (480 - 9 * 13) / 2];
        let title = assets.strings.getStr(0x5258)?.to_owned();
        let [x, y, _, _] = dialog::popup_frame(
            scene,
            assets,
            font,
            &title,
            [19, 9],
            position,
            "loot:close",
            "loot:window",
            true,
        )?;
        let prompt = assets.strings.getStr(0x1554)?.to_owned();
        for (i, line) in layout::lines(font, &prompt, 160)?.iter().enumerate() {
            layout::text(
                scene,
                assets,
                font,
                &format!("loot:prompt:{i}"),
                line,
                [x + 21, y + 20 + i as i32 * 13, 160, 13],
                [255; 4],
            )?;
        }
        let slot = layout::image(
            scene,
            assets,
            "loot:slot",
            "interface/popup.img",
            90,
            [x + 18, y + 49],
        )?;
        scene.set_alpha(slot, 0x33)?;
        item_inventory::item_icon(scene, assets, "loot:icon", index, [x + 19, y + 50])?;
        let catalog = assets.equipped_catalog()?;
        let fields = catalog.item_info(&assets.pvf, index)?;
        let part = catalog.0.get(&index).map(|e| e.slot);
        let name = item_info::instance_name(assets, &fields, part, 0)?;
        let color = item_info::name_color(&fields, part).to_le_bytes();
        layout::text(
            scene,
            assets,
            font,
            "loot:name",
            &name,
            [x + 54, y + 59, 160, 13],
            color,
        )?;
        for (name, id, dx) in [
            ("accept", 0x5398, 104),
            ("cancel", 0x5399, 164),
            ("roll", 0x539d, 12),
        ] {
            layout::numbered_button(
                scene,
                assets,
                font,
                &format!("loot:{name}"),
                id,
                [x + dx, y + 91],
                12,
            )?;
        }
        Ok(())
    }
}
