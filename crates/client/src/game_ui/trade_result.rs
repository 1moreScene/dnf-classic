//! 41DA68 以 -3 打开 CNRDItemTradeResultWindow。行只持有结果，不引用已被合堆或替换的物品。
use crate::global::window::OpenPopupWindow;
use super::{GameUi, IRDWindow, WindowKind, item_info, item_inventory::item_icon};
use crate::{
    assets::Assets,
    dialog,
    font::Font,
    layout,
    scene::{ControlId, Scene},
};
use anyhow::Result;
use dnf_protocol::booster::PackageReward;

#[derive(Clone, Debug, Default)]
pub(super) struct CNRDItemTradeResultWindow {
    pub(super) rows: Vec<PackageReward>,
    pub(super) scroll: usize,
}

impl GameUi {
    /// 9D1850 每次打开都清空旧结果，按 19×15 个窗口单元居中。
    pub(crate) fn open_trade_result(&mut self, rows: Vec<PackageReward>) -> Result<()> {
        self.exchange.received_from = None;
        OpenPopupWindow(
            &mut self.manager,
            48,
            [(640 - 19 * 12) / 2, (480 - 15 * 13) / 2],
        )?;
        self.inventory.trade_result = CNRDItemTradeResultWindow { rows, scroll: 0 };
        Ok(())
    }

    /// 关闭只清理结果，服务器已经发放的物品不会再次入库。
    pub(super) fn close_trade_result(&mut self) -> Result<()> {
        self.exchange.received_from = None;
        self.manager.close_popup_type(48)?;
        self.manager.proc();
        self.inventory.trade_result = Default::default();
        Ok(())
    }

    /// 9D1450、9D1610 使用 Popup 第 90 帧、39 像素行距及最多三个可见项。
    pub(super) fn trade_result_window(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        window: &IRDWindow,
    ) -> Result<()> {
        self.item_result_window(scene, assets, font, window, &self.inventory.trade_result)
    }

    /// 9D1450 和 9BE790 的物品格、三行滚动及按钮共用布局，结果标题由窗口类型决定。
    pub(super) fn item_result_window(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        window: &IRDWindow,
        result: &CNRDItemTradeResultWindow,
    ) -> Result<()> {
        let (prefix, title, left) = match window.kind {
            WindowKind::Popup(39) => ("disjoint-result", 963, 44),
            WindowKind::Popup(48) => ("trade-result", 0x5209, 14),
            _ => anyhow::bail!("invalid item result window"),
        };
        let focused = self.manager.focused(window.handle);
        let first = ControlId(scene.document().controls.len());
        let [x, y, width, height] = dialog::popup_frame(
            scene,
            assets,
            font,
            "",
            [19, 15],
            window.position,
            &format!("{prefix}:close"),
            &format!("{prefix}:window"),
            focused,
        )?;
        if window.kind == WindowKind::Popup(48)
            && let Some(from) = &self.exchange.received_from
        {
            // 9D18AD 分支 0 只属于玩家交割。9D1480..9D14D3 先画底图，再裁切 24 像素头像。
            layout::image(scene, assets, "trade-result:portrait", "interface/popup.img", 89,
                [x + 15, y + 11])?;
            crate::characters::user_face(scene, assets, from, "trade-result:face",
                [x + 16, y + 12, 24, 24])?;
            // 9D1648..9D1684 的标题框宽 198，白字黑边，BC207B 的模式 1 居中。
            let heading = assets.strings.getStr(1115)?.replace("%s", &from.name);
            layout::styled_text(scene, assets, font, "trade-result:heading", &heading,
                [x + left, y + 20], dnf_pvf::ui::TextStyle {
                    string_id: 0,
                    width: 198,
                    alignment: 1,
                    bold: false,
                    outline: true,
                    line_limit: 1,
                    rgba: [255; 4],
                })?;
        } else {
            let heading = assets.strings.getStr(title)?.to_owned();
            layout::text(
                scene,
                assets,
                font,
                &format!("{prefix}:heading"),
                &heading,
                [x + left, y + 20, width - left - 16, 13],
                [255; 4],
            )?;
        }
        let max = result.rows.len().saturating_sub(3);
        let start = result.scroll.min(max);
        for (i, row) in result.rows.iter().skip(start).take(3).enumerate() {
            let top = y + 49 + 39 * i as i32;
            let bg = layout::image(
                scene,
                assets,
                &format!("{prefix}:slot:{i}"),
                "interface/popup.img",
                90,
                [x + 11, top],
            )?;
            scene.set_alpha(bg, 0x33)?;
            if row.item == 0 {
                // 9D1A52 在预装表 25 取 ClearReward 第 10 帧，单独绘制金币数。
                layout::image(scene, assets, &format!("{prefix}:icon:{i}"),
                    "interface/clearreward.img", 10, [x + 12, top + 1])?;
                let money = assets.strings.getStr(1116)?.replace("%d", &row.count.to_string());
                layout::text(scene, assets, font, &format!("{prefix}:name:{i}"), &money,
                    [x + 45, top + 10, 173, 13], [255; 4])?;
                continue;
            }
            // 9D1A21 保存原图指针，9D158C 直接画图，不像临时交易格那样再绘制 483750。
            item_icon(
                scene,
                assets,
                &format!("{prefix}:icon:{i}"),
                row.item,
                [x + 12, top + 1],
            )?;
            let catalog = assets.equipped_catalog()?;
            let fields = catalog.item_info(&assets.pvf, row.item)?;
            let part = catalog.0.get(&row.item).map(|e| e.slot);
            let color = item_info::name_color(&fields, part).to_le_bytes();
            // 9D1ABA → 484990 只读实例 +14 的基础名，不经过 460B61 的强化前缀。
            let mut name = item_info::instance_name(assets, &fields, part, 0)?;
            if row.count > 1 {
                name.push_str(&format!(" x{}", row.count));
            }
            layout::text(
                scene,
                assets,
                font,
                &format!("{prefix}:name:{i}"),
                &name,
                [x + 45, top + 10, 173, 13],
                color,
            )?;
        }
        layout::vertical_scroll(
            scene,
            assets,
            &format!("{prefix}:scroll"),
            [x + 11, y + 49, 216, 118],
            max.try_into()?,
            start,
        )?;
        layout::numbered_button(
            scene,
            assets,
            font,
            &format!("{prefix}:accept"),
            0x5398,
            [x + (width - 57 + 1) / 2, y + height - 23],
            12,
        )?;
        scene.register_window(
            first,
            window.handle.generation,
            [x, y, width, height],
            [x, y - 25, width, 25],
            focused,
        )
    }
}
