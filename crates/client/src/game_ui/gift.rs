//! A14545、A14618 的赠送礼物和 9A93A0 的 CNRDItemPresentConfirmWindow。
use super::{
    GameUi, IRDWindow, WindowKind, item_info::ItemAddress,
    stack_number::CNRDStackNumberSet,
};
use crate::{
    assets::Assets,
    characters::Modal,
    font::Font,
    layout,
    scene::{EventKind, Scene, UiEvent},
};
use anyhow::{Context, Result};
use dnf_protocol::npc::{Gift, GiftReply};
use dnf_pvf::npc::Npc;
#[derive(Default, Debug, Clone)]
pub(super) struct GiftWindow {
    pub(super) dialog: Option<u16>,
    target: Option<u16>,
    pub(super) pending: Option<Gift>,
}
impl GameUi {
    /// 只有已进入选择礼物状态的物品栏才接管拾取。
    pub(super) fn gift_active(&self) -> bool {
        self.gift.target.is_some()
    }
    /// 对话命中区先注册，后加入的两个按钮拥有更高优先级。
    pub(super) fn gift_buttons(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        window: &IRDWindow,
    ) -> Result<()> {
        if let Some(id) = self.gift.dialog {
            let [x, y] = window.position;
            if let Some(&favor) = self.data.npc_favor.get(&id) {
                // A16F18 计算当前段的比例，A0E4CB 在第四帧底图上裁剪第三帧。
                let settings = dnf_pvf::npc::favor::FavorSettings::load(&assets.pvf)?;
                let level = usize::from(settings.level(favor)) - 1;
                let lower = level.checked_sub(1).map_or(0, |i| settings.thresholds[i]);
                let width =
                    55 * i32::from(favor - lower) / i32::from(settings.thresholds[level] - lower);
                let path = "interface/npc_favor_gauge.img";
                let label = assets.strings.getStr(0xb3b6 + level as i32)?.to_owned();
                let color = [0xffedd568u32, 0xff1eff96, 0xff0092ff, 0xff00f2ff][level];
                layout::text(
                    scene,
                    assets,
                    font,
                    "npc-dialog:favor-level",
                    &label,
                    [x + 0x15a, y + 19, 55, 13],
                    color.to_le_bytes(),
                )?;
                let point = [x + 0x16c, y + 21];
                layout::image(scene, assets, "npc-dialog:gauge", path, 4, point)?;
                if width > 0 {
                    let fill = layout::image(scene, assets, "npc-dialog:progress", path, 3, point)?;
                    scene.set_image_clip(fill, Some([0, 0, width.min(55), 7]))?;
                }
            }
            for (name, text, dx) in [("gift", 44004, 0x1ef), ("close", 44005, 0x226)] {
                layout::numbered_button(
                    scene,
                    assets,
                    font,
                    &format!("npc-dialog:{name}"),
                    text,
                    [x + dx, y + 0x82],
                    12,
                )?;
            }
        }
        Ok(())
    }
    /// 对话框关闭后才打开背包，不向下层窗口重发同一次点击。
    pub(super) fn dialog_gift_events(&mut self, events: &[UiEvent]) -> Result<bool> {
        let Some(npc) = self.gift.dialog else {
            return Ok(false);
        };
        for e in events
            .iter()
            .filter(|e| matches!(e.kind, EventKind::Clicked))
        {
            if matches!(e.name.as_str(), "npc-dialog:gift" | "npc-dialog:close") {
                self.advance_dialog(true)?;
                if e.name == "npc-dialog:gift" {
                    self.close_storage()?;
                    self.close_emblem()?;
                    self.close_npc()?;
                    self.manager.open(WindowKind::Resident(0), [334, 40])?;
                    self.gift.target = Some(npc);
                }
                return Ok(true);
            }
        }
        Ok(false)
    }
    /// 切图和关闭背包时丢弃所有未经提交的赠送状态。
    pub(super) fn cancel_gift(&mut self) -> Result<()> {
        if self.gift_active() {
            self.cancel_stack_number();
            self.gift.target = None;
            self.close_gift_confirm()?;
        }
        Ok(())
    }
    /// 只关闭本次确认，保留可以继续选礼物的物品栏。
    fn close_gift_confirm(&mut self) -> Result<()> {
        self.gift.pending = None;
        self.manager.close_popup_type(41)?;
        self.manager.proc();
        Ok(())
    }
    /// 数量框由公共逻辑优先处理，其次确认框，最后选择状态。
    pub(super) fn gift_key(&mut self, key: &str) -> Result<bool> {
        if self.gift.pending.is_some() {
            if key == "Escape" {
                self.close_gift_confirm()?;
            }
            return Ok(true);
        }
        if self.gift_active() && matches!(key, "Escape" | "I") {
            self.cancel_gift()?;
            if let Some(h) = self.manager.find(self.inventory_kind()) {
                self.manager.close(h)?;
                self.manager.proc();
            }
            return Ok(true);
        }
        Ok(self.gift_active())
    }
    /// 核对选择时与确认时的物品实例，防止合堆或移动后错误使用原槽。
    pub(super) fn select_gift(
        &mut self,
        a: ItemAddress,
        point: [i32; 2],
        count: u32,
    ) -> Result<()> {
        let Some(npc) = self.gift.target else {
            return Ok(());
        };
        if self
            .data
            .inventory
            .item(a.space, a.slot)
            .is_some_and(|i| i.id == a.id && count > 0 && count <= i.additional)
            && self.data.item_lock(a.space, a.slot).is_none()
        {
            self.manager.open(WindowKind::Popup(41), point)?;
            self.gift.pending = Some(Gift {
                npc,
                space: a.space,
                slot: a.slot,
                item: a.id,
                count,
            });
        }
        Ok(())
    }
    /// 9A9278 的单件和多件文案。
    pub(super) fn gift_message(&self, assets: &Assets) -> Result<String> {
        let g = self.gift.pending.context("missing gift")?;
        let f = assets.equipped_catalog()?.item_info(&assets.pvf, g.item)?;
        let name = assets.script_text(
            f.field("[name]")
                .and_then(|v| v.text.as_ref())
                .context("missing gift name")?,
        )?;
        Ok(assets
            .strings
            .getStr(if g.count > 1 { 44009 } else { 44008 })?
            .replacen("%s", &name, 1)
            .replacen("%d", &g.count.to_string(), 1))
    }
    /// 读取真实点击的背包格，材料数量超过一时复用公共数量窗。
    pub(crate) fn gift_events(
        &mut self,
        assets: &Assets,
        scene: &Scene,
        events: &[UiEvent],
        modal: &mut Option<Modal>,
    ) -> Result<(bool, Option<Gift>)> {
        if !self.gift_active() {
            return Ok((false, None));
        }
        if let Some(h) = self.manager.find(WindowKind::Popup(41)) {
            for e in events.iter().filter(|e| {
                e.window_generation == Some(h.generation) && matches!(e.kind, EventKind::Clicked)
            }) {
                if matches!(
                    e.name.as_str(),
                    "gift:cancel" | "gift:close" | "gift:accept"
                ) {
                    let order = self.gift.pending;
                    self.close_gift_confirm()?;
                    return Ok((true, order.filter(|_| e.name == "gift:accept")));
                }
            }
            return Ok((true, None));
        }
        for e in events {
            let (EventKind::ItemPicked(a) | EventKind::ItemRightClicked(a)) = e.kind else {
                continue;
            };
            let pointer = scene.pointer.unwrap_or_default();
            let route =
                dnf_game::inventory::destination(assets.equipped_catalog()?, &assets.pvf, a.id);
            if a.space != 0
                || self.data.item_lock(0, a.slot).is_some()
                || !route.is_ok_and(|r| r.stackable && r.space == 0 && r.slots.start != 105)
            {
                *modal = Some(Modal::Notice {
                    message: assets.strings.getStr(44014)?.into(),
                });
            } else if let Some(item) = self.data.inventory.item(0, a.slot).filter(|i| i.id == a.id)
            {
                let maximum = item.additional;
                if maximum > 1 {
                    self.inventory.stack_number = Some(CNRDStackNumberSet {
                        source: a,
                        destination: None,
                        pointer,
                        maximum,
                        text: maximum.to_string(),
                        discard: None,
                    });
                } else {
                    self.select_gift(a, pointer, 1)?;
                }
            }
            return Ok((true, None));
        }
        Ok((false, None))
    }
    /// 414268 设置不足量和当日上限分支，A12D7C 按等级、心情和变化匹配反馈台词。
    pub(crate) fn gift_result(
        &mut self,
        assets: &Assets,
        scene: &Scene,
        g: Gift,
        result: Result<GiftReply, u8>,
        modal: &mut Option<Modal>,
    ) -> Result<()> {
        if self.gift.target != Some(g.npc) {
            return Ok(());
        }
        let reply = match result {
            Err(code) => {
                let key = match code {
                    7 => 44015,
                    22 => 44012,
                    19 => 44014,
                    _ => 44013,
                };
                *modal = Some(Modal::Notice {
                    message: assets.strings.getStr(key)?.into(),
                });
                return Ok(());
            }
            Ok(r) => r,
        };
        self.data.npc_favor.insert(g.npc, reply.favor);
        self.data.npc_mood.insert(g.npc, reply.mood);
        self.cancel_gift()?;
        let npc = Npc::load(&assets.pvf, g.npc.into())?;
        let line = if reply.limit > 0 {
            npc.favor_exceptions
                .iter()
                .find(|(v, _)| *v == i32::from(reply.limit) - 1)
                .map(|v| &v.1)
        } else {
            let level = dnf_pvf::npc::favor::FavorSettings::load(&assets.pvf)?.level(reply.favor);
            let keys = [
                i32::from(level) - 1,
                2 - i32::from(reply.mood),
                match reply.change {
                    1 => 0,
                    2 => 2,
                    _ => 1,
                },
            ];
            npc.favor_dialogs.iter().find(|v| v.0 == keys).map(|v| &v.1)
        };
        if let Some(line) = line
            && let Some(raw) = assets.optional_script_text(line)?
            && self.open_dialog_lines(assets,&raw,g.npc.into(),scene.elapsed_ms,None)?
        {
            self.gift.dialog = Some(g.npc);
        }
        Ok(())
    }
}
