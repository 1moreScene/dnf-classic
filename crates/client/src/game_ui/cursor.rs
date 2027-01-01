//! CNRDInterfaceManager +19A0，重建场景时从操作所有者恢复指针。
use super::{GameUi, WindowKind, item_info::ItemHover};
use crate::{cursor::CursorAction, scene::Scene};
use anyhow::Result;

impl GameUi {
    /// 94E0D0 的操作类型同时决定指针、释放目标和右键取消。模态层不继承背后的操作。
    pub(super) fn cursor_action(&self) -> CursorAction {
        use CursorAction::*;
        if self.options.modal()
            || self.options.hidden
            || self.npc_dialog.is_some()
            || self.npc_modal()
            || self.setting_stack_number()
        {
            return Normal;
        }
        if let Some(action) = self.private_store.cursor() {
            return action;
        }
        if let Some(action) = self.auction_cursor() {
            return action;
        }
        if self.private_store.placing {
            return PlacePrivateStore;
        }
        if self.disjoint.placing() {
            return PlaceStore;
        }
        if self.convert.active {
            return if self.drilling() {
                Drill
            } else {
                AvatarConvert
            };
        }
        if self.gift_active() {
            return Gift;
        }
        if let Some(action) = self.upgrade_cursor() {
            return action;
        }
        if self.manager.find(WindowKind::Resident(5)).is_some()
            && let Some(lock) = self.command_mode
        {
            return if lock { Lock } else { Unlock };
        }
        if self.learning_open() && self.learning.learn_mode {
            return Learn;
        }
        if self.storage_open() {
            return self.inventory.storage_action.unwrap_or_default();
        }
        self.shop_cursor()
    }

    /// 953DCE..953DFC 仅取消释放时未被窗口消费的原操作，保留同帧新打开的操作。
    pub fn cancel_cursor(&mut self, scene: &mut Scene) -> Result<bool> {
        use CursorAction::*;
        let Some(action) = scene.cancelled_action.take() else {
            return Ok(false);
        };
        if self.cursor_action() != action {
            return Ok(false);
        }
        match action {
            Normal | Skill | Item | Waiting => return Ok(false),
            AuctionBid | AuctionBuy | AuctionWithdraw => self.cancel_auction_cursor(),
            Lock | Unlock => self.command_mode = None,
            Learn => self.learning.learn_mode = false,
            Deposit | Withdraw | Buy if self.private_store.cursor() == Some(action) => self.private_store.cancel_cursor(),
            Deposit | Withdraw => self.inventory.storage_action = None,
            Buy | Produce | Sell | Repair => self.clear_shop_action(),
            AvatarConvert | Drill => self.close_convert(true)?,
            Disjoint | Upgrade | Amplify | Purify | Twist | Invest => self.cancel_upgrade_cursor()?,
            Gift => self.cancel_gift()?,
            PlacePrivateStore => self.private_store.placing = false,
            PlaceStore => self.disjoint.cancel(),
        }
        scene.audio.play("CLICK_BUTTON1");
        Ok(true)
    }
}

impl Scene {
    /// 94F3A0 的技能、物品由实际捕获决定，Alt 物品锁只在普通模式覆盖目标图标。
    pub(crate) fn effective_cursor(&self, hover: Option<&ItemHover>) -> CursorAction {
        use CursorAction::*;
        if self.cursor_action == Waiting {
            return Waiting;
        }
        if self.modal_start != 0 && !self.item_modal {
            return Normal;
        }
        if self.dragged_item().is_some() {
            return Item;
        }
        if let Some((index, _)) = self.pressed
            && self.cursor_action.command().is_none()
            && self.skill_source(index).is_some()
        {
            return Skill;
        }
        if self.cursor_action == Normal {
            return self.item_action_cursor(hover).unwrap_or_default();
        }
        self.cursor_action
    }
}
