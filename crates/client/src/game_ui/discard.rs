//! 953540 拖出普通物品栏。数量窗与销毁确认只保存槽位快照。
use crate::global::window::{IsPopupWindowOpened, OpenPopupWindow};
use super::{
    GameUi, InventoryCommand, WindowKind, item_info::ItemAddress, stack_number::CNRDStackNumberSet,
};
use crate::{
    assets::Assets,
    scene::{EventKind, Scene, UiEvent},
};
use anyhow::Result;
use dnf_game::inventory::{DiscardKind, discard_kind};
use dnf_protocol::inventory::Material;

impl GameUi {
    /// 9A89E0 对应的窗口 36 独占输入。
    pub(crate) fn confirming_discard(&self) -> bool {
        IsPopupWindowOpened(&self.manager, 36)
    }

    /// 关闭或取消都不提交丢弃指令。
    pub(crate) fn cancel_discard(&mut self) -> Result<()> {
        self.inventory.discard = None;
        self.inventory.discard_kind = None;
        self.manager.close_popup_type(36)?;
        self.manager.proc();
        Ok(())
    }

    /// 9A8A94 提交前重新核对槽位、模板、数量和锁。
    fn discard_available(&self, assets: &Assets, row: &Material) -> Result<bool> {
        let Some(item) = self.data.inventory.item(0, row.slot) else {
            return Ok(false);
        };
        let stack = assets
            .equipped_catalog()?
            .1
            .stackables
            .contains_key(&row.id);
        let count = if stack { item.additional } else { 1 };
        Ok(row.id == item.id
            && self.data.item_lock(0, row.slot).is_none()
            && (1..=count).contains(&row.amount))
    }

    /// A754CE 销毁继续询问，A7581C 落地不经过销毁窗口。
    pub(super) fn select_discard(
        &mut self,
        assets: &Assets,
        source: ItemAddress,
        pointer: [i32; 2],
        kind: DiscardKind,
        amount: u32,
    ) -> Result<Option<InventoryCommand>> {
        let row = Material {
            slot: source.slot,
            id: source.id,
            amount,
        };
        if !self.discard_available(assets, &row)? {
            return Ok(None);
        }
        if kind == DiscardKind::Drop && !assets.touch_controls {
            return Ok(Some(InventoryCommand::Discard(row, kind)));
        }
        self.inventory.discard = Some(row);
        // 触屏独立按钮无论丢在地面还是销毁均需确认。居中放置，防止连续轻点命中确定。
        self.inventory.discard_kind = Some(kind);
        let pointer = if assets.touch_controls { [346, 248] } else { pointer };
        OpenPopupWindow(&mut self.manager, 36, pointer)?;
        self.manager.proc();
        Ok(None)
    }

    /// 9537AE 先判定物品能否落地，堆叠数量大于一时才构造 CNRDStackNumberSet。
    pub(super) fn discard_events(
        &mut self,
        assets: &Assets,
        scene: &Scene,
        events: &[UiEvent],
        dungeon: bool,
    ) -> Result<Option<InventoryCommand>> {
        if let Some(handle) = self.manager.find(WindowKind::Popup(36)) {
            for e in events.iter().filter(|e| {
                e.window_generation == Some(handle.generation)
                    && matches!(e.kind, EventKind::Clicked)
            }) {
                if matches!(
                    e.name.as_str(),
                    "discard:accept" | "discard:cancel" | "discard:close"
                ) {
                    let pending = self.inventory.discard.take();
                    let kind = self.inventory.discard_kind.take();
                    self.cancel_discard()?;
                    if e.name == "discard:accept"
                        && let Some(row) = pending
                        && let Some(kind) = kind
                        && self.discard_available(assets, &row)?
                        && self.data.inventory.item(0, row.slot).is_some_and(|i|
                            assets.equipped_catalog().is_ok_and(|catalog| discard_kind(catalog, &assets.pvf, i, dungeon) == Some(kind)))
                    {
                        return Ok(Some(InventoryCommand::Discard(row, kind)));
                    }
                    break;
                }
            }
            return Ok(None);
        }
        let Some(source) = events.iter().find_map(|e| {
            if let EventKind::ItemDiscarded(src) = e.kind {
                Some(src)
            } else {
                None
            }
        }) else {
            return Ok(None);
        };
        let Some(pointer) = scene.pointer else {
            return Ok(None);
        };
        let Some(item) = self
            .data
            .inventory
            .item(0, source.slot)
            .filter(|i| i.id == source.id)
        else {
            return Ok(None);
        };
        let catalog = assets.equipped_catalog()?;
        let Some(kind) = discard_kind(catalog, &assets.pvf, item, dungeon)
            .filter(|_| self.data.item_lock(0, source.slot).is_none())
        else {
            self.inventory_notice(assets, 0x18f)?;
            return Ok(None);
        };
        let maximum = if catalog.1.stackables.contains_key(&item.id) {
            item.additional
        } else {
            1
        };
        if maximum > 1 {
            let initial = if kind == DiscardKind::Destroy {
                0
            } else {
                maximum
            };
            self.inventory.stack_number = Some(CNRDStackNumberSet {
                action: super::stack_number::StackAction::Discard(source, kind),
                pointer,
                maximum,
                text: initial.to_string(),
            });
            return Ok(None);
        }
        self.select_discard(assets, source, pointer, kind, 1)
    }
}
