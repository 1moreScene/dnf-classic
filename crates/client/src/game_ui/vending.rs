//! CNRDCoinVendingMachineWindow 常驻窗口 19 和 CNRDCokeCoinUseConfirmWindow 100。
use crate::global::window::SetEnableControl;
use super::{GameUi, IRDWindow, WindowKind, item_inventory::item_icon, window};
use crate::{
    assets::Assets,
    characters::Modal,
    font::Font,
    layout,
    scene::{EventKind, Scene, UiEvent},
};
use anyhow::{Context, Result};
use dnf_protocol::npc::Vending;
use dnf_pvf::npc::vending::VendingGroup;

const MACHINE: WindowKind = WindowKind::Resident(19);
const CONFIRM: WindowKind = WindowKind::Popup(100);
#[derive(Clone, Debug)]
pub(super) struct CNRDCoinVendingMachineWindow {
    group: VendingGroup,
    reward: Option<[u32; 2]>,
    spin: Option<u64>,
    frame: usize,
}

impl GameUi {
    /// 机器存在期间拦截场景移动和普通物品命令。
    pub(crate) fn vending_open(&self) -> bool {
        self.vending.is_some()
    }
    /// 96D07E 将 NPC 参数转成机器号，96D094 取第一组。
    pub(super) fn open_vending(&mut self, assets: &Assets, machine: u32) -> Result<()> {
        let group = VendingGroup::load(&assets.pvf, machine, 1)?;
        self.close_storage()?;
        self.close_npc()?;
        self.manager.open(MACHINE, [78, 153])?;
        self.vending = Some(CNRDCoinVendingMachineWindow {
            group,
            reward: None,
            spin: None,
            frame: 0,
        });
        Ok(())
    }
    /// 取消投币只回收确认框。
    fn cancel_vending(&mut self) -> Result<()> {
        self.manager.close_popup_type(100)?;
        self.manager.proc();
        Ok(())
    }
    /// 离开场地后不保留滚动计时或旧的奖励实例。
    pub(super) fn close_vending(&mut self) -> Result<()> {
        if self.vending.take().is_some() {
            self.cancel_vending()?;
            if let Some(h) = self.manager.find(MACHINE) {
                self.manager.close(h)?;
                self.manager.proc();
            }
        }
        Ok(())
    }
    /// Escape 优先取消确认，再关闭常驻窗口。
    pub(super) fn vending_key(&mut self, key: &str) -> Result<bool> {
        if !self.vending_open() {
            return Ok(false);
        }
        if key == "Escape" {
            if self.manager.find(CONFIRM).is_some() {
                self.cancel_vending()?;
            } else {
                self.close_vending()?;
            }
        }
        Ok(true)
    }
    /// 96DD94 确认框采用当前材料名称与真实消耗量。
    pub(super) fn vending_message(&self, assets: &Assets) -> Result<String> {
        let g = &self
            .vending
            .as_ref()
            .context("missing vending machine")?
            .group;
        let fields = assets
            .equipped_catalog()?
            .item_info(&assets.pvf, g.material)?;
        let name = assets.script_text(
            fields
                .field("[name]")
                .and_then(|v| v.text.as_ref())
                .context("missing coin name")?,
        )?;
        Ok(assets
            .strings
            .getStr(21389)?
            .replacen("%s", &name, 1)
            .replacen("%d", &g.cost.to_string(), 1))
    }
    /// 开始和确认时各自核对来源。停止只揭示频道已发放的奖品。
    pub(crate) fn vending_events(
        &mut self,
        assets: &Assets,
        scene: &Scene,
        events: &[UiEvent],
        modal: &mut Option<Modal>,
    ) -> Result<Option<Vending>> {
        let Some(handle) = self
            .manager
            .find(CONFIRM)
            .or_else(|| self.manager.find(MACHINE))
        else {
            return Ok(None);
        };
        for event in events.iter().filter(|e| {
            e.window_generation == Some(handle.generation) && matches!(e.kind, EventKind::Clicked)
        }) {
            let confirm = self.manager.find(CONFIRM).is_some();
            if confirm {
                match event.name.as_str() {
                    "vending:cancel" | "vending:close" => {
                        self.cancel_vending()?;
                        return Ok(None);
                    }
                    "vending:accept" => self.cancel_vending()?,
                    _ => continue,
                }
            } else {
                match event.name.as_str() {
                    "game-window:vending:close" => {
                        self.close_vending()?;
                        return Ok(None);
                    }
                    "vending:stop" => {
                        if let Some(v) = &mut self.vending {
                            v.spin = None;
                        }
                        return Ok(None);
                    }
                    "vending:start" => {}
                    _ => continue,
                }
            }
            let v = self.vending.as_ref().context("missing vending machine")?;
            if v.spin.is_some() {
                return Ok(None);
            }
            let bag = self
                .data
                .inventory
                .spaces
                .get(&0)
                .context("missing inventory")?;
            let group = &v.group;
            let source = bag.values().find(|i| {
                i.id == group.material
                    && i.additional >= group.cost
                    && self.data.item_lock(0, i.slot).is_none()
            });
            // 96B416..96B475 每个普通分栏保留两个空格。
            let full = [9..41, 41..73, 73..105, 169..232]
                .into_iter()
                .any(|r| r.clone().count() < bag.range(r).count() + 2);
            if source.is_none() || full {
                *modal = Some(Modal::Notice {
                    message: assets
                        .strings
                        .getStr(if full { 21392 } else { 21385 })?
                        .into(),
                });
            } else if confirm {
                return Ok(source.map(|i| Vending {
                    machine: group.machine,
                    group: group.id,
                    slot: i.slot,
                }));
            } else {
                self.manager
                    .open(CONFIRM, scene.pointer.unwrap_or_default())?;
            }
            break;
        }
        Ok(None)
    }
    /// 已提交的结果保存在窗口中，滚动动画不重新抽奖。
    pub(crate) fn vending_result(
        &mut self,
        assets: &Assets,
        scene: &Scene,
        result: Result<[u32; 2], u8>,
        modal: &mut Option<Modal>,
    ) -> Result<()> {
        if let Some(v) = &mut self.vending {
            match result {
                Ok(reward) => {
                    v.reward = Some(reward);
                    v.spin = Some(scene.elapsed_ms);
                    v.frame = 0;
                }
                Err(code) => {
                    *modal = Some(Modal::Notice {
                        message: assets
                            .strings
                            .getStr(if code == 4 { 21392 } else { 21385 })?
                            .into(),
                    })
                }
            }
        }
        Ok(())
    }
    /// 只在转盘跨过一个图标时重建控件。
    pub(crate) fn tick_vending(&mut self, now: u64) -> bool {
        let Some(v) = &mut self.vending else {
            return false;
        };
        let Some(start) = v.spin else { return false };
        let next = (now.saturating_sub(start) / 100) as usize % v.group.choices.len();
        if next == v.frame {
            return false;
        }
        v.frame = next;
        true
    }
    /// 96B71C、96C05A、96B8C4 和 96BCCF 的外框、底板、奖品区域及指针。
    pub(super) fn vending_window(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        window: &IRDWindow,
    ) -> Result<()> {
        let v = self.vending.as_ref().context("missing vending group")?;
        let [x, y] = window.position;
        let focused = self.manager.focused(window.handle);
        let title = assets.strings.getStr(21380)?.to_owned();
        let frame = window::frame(
            scene,
            assets,
            font,
            window,
            window::FrameStyle {
                name: "game-window:vending",
                cells: [19, 20],
                accessory: 0,
                title: &title,
            },
            focused,
        )?;
        let path = "interface/vendingmachine.img";
        layout::image(
            scene,
            assets,
            "vending:background",
            path,
            0,
            [x - 1, y + 17],
        )?;
        let spinning = v.spin.is_some();
        let msg = assets
            .strings
            .getStr(if spinning {
                21390
            } else if v.reward.is_some() {
                21391
            } else {
                21384
            })?
            .to_owned();
        for (i, line) in layout::lines(font, &msg, 181)?.iter().enumerate() {
            layout::text(
                scene,
                assets,
                font,
                &format!("vending:hint:{i}"),
                line,
                [x + 24, y + 71 + i as i32 * 13, 181, 13],
                [255; 4],
            )?;
        }
        let rows = &v.group.choices;
        let center = if spinning {
            v.frame
        } else {
            v.reward
                .and_then(|r| rows.iter().position(|t| [t[0], t[2]] == r))
                .unwrap_or(0)
        };
        for i in 0..5 {
            let row = rows[(center + rows.len() + i - 2) % rows.len()];
            let dx = x + 91 + (i as i32 - 2) * 46;
            // 96B8DF 给出屏幕矩形，Scene 的裁剪以每个图像的原点为基准。
            let clip = [x + 18 - dx, -4, 193, 68];
            let base = layout::image(
                scene,
                assets,
                &format!("vending:panel:{i}"),
                path,
                1,
                [dx, y + 121],
            )?;
            scene.set_clip(base, Some(clip))?;
            let name = format!("vending:item:{i}");
            if assets.equipment()?.icon(row[0]).is_ok()
                && !assets.missing_item_icons.contains(&row[0])
            {
                item_icon(scene, assets, &name, row[0], [dx + 9, y + 132])?;
                scene.set_clip(scene.find(&name)?, Some([clip[0] - 9, -15, 193, 68]))?;
            }
            layout::text(
                scene,
                assets,
                font,
                &format!("vending:count:{i}"),
                &row[2].to_string(),
                [dx + 19, y + 165, 24, 13],
                [255; 4],
            )?;
        }
        layout::image(
            scene,
            assets,
            "vending:selector",
            path,
            3,
            [x + 86, y + 117],
        )?;
        if let Some([item, count]) = v.reward
            && !spinning
        {
            // 96C187 的 %s X %d 使用实际发放数量。
            let fields = assets.equipped_catalog()?.item_info(&assets.pvf, item)?;
            if let Some(text) = fields.field("[name]").and_then(|f| f.text.as_ref())
                && let Some(name) = assets.optional_script_text(text)?
            {
                layout::text(
                    scene,
                    assets,
                    font,
                    "vending:reward",
                    &format!("{name} X {count}"),
                    [x + 24, y + 206, 181, 13],
                    [255; 4],
                )?;
            }
            layout::additive_image(scene, assets, "vending:light", path, 4, [x + 93, y + 126])?;
        }
        for (name, id, dx, disabled) in [
            ("vending:start", 21382, 57, spinning),
            ("vending:stop", 21383, 114, !spinning),
        ] {
            let handle =
                layout::numbered_button(scene, assets, font, name, id, [x + dx, y + 237], 12)?;
            SetEnableControl(scene, handle, !(disabled))?;
        }
        frame.finish(scene, window.handle.generation, focused)
    }
}
