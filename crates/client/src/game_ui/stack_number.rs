//! CNRDStackNumberSet 共用数量输入。窗口暂存打开时的操作，不修改物品实例。
use super::InventoryCommand;
use super::{GameUi, item_info::ItemAddress};
use crate::{
    assets::Assets,
    font::Font,
    layout,
    scene::{EventKind, Scene, UiEvent},
};
use anyhow::{Context, Result};
use dnf_game::inventory::DiscardKind;
use dnf_pvf::ui::{
    Control, Parameters,
    parameters::{Button, EditBox},
};

#[derive(Debug, Clone)]
pub(super) enum StackAction {
    Storage(ItemAddress, Option<ItemAddress>),
    GuildStorage(ItemAddress, Option<ItemAddress>, u32),
    GuildGold { deposit: bool, revision: u32 },
    Exchange(dnf_protocol::exchange::Movement),
    Discard(ItemAddress, DiscardKind),
    Mail(ItemAddress),
    Auction(ItemAddress),
    Gift(ItemAddress),
    /// A74BD5 的 +3C 保存进入数量框之前是否使用出售光标。
    Sell { source: ItemAddress, shop: super::window::WindowHandle, resume_sell: bool },
    Claim(u32),
    PrivateStore { slot: u16, item: u32, sale: Option<(u8, dnf_protocol::inventory::Item, u32)> },
}

#[derive(Debug, Clone)]
pub(super) struct CNRDStackNumberSet {
    pub action: StackAction,
    pub pointer: [i32; 2],
    pub maximum: u32,
    pub text: String,
}

impl CNRDStackNumberSet {
    /// A75030 的 Popup 50～62、原编辑区与四个步进按钮。A74F81 按鼠标位置限制在屏幕内。
    pub(super) fn build(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
    ) -> Result<()> {
        let buying = matches!(&self.action, StackAction::PrivateStore { sale: None, .. });
        Self::draw_amount_dialog(scene, assets, font, self.pointer, &self.text, 0, buying)
    }

    /// 物品移动与副职业制作共用一套数量控件，弹窗代号由调用者提供。
    pub(super) fn amount_dialog(
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        pointer: [i32; 2],
        text: &str,
        generation: u64,
    ) -> Result<()> {
        Self::draw_amount_dialog(scene, assets, font, pointer, text, generation, false)
    }

    /// A74C56 的购买模式 2 以指针居中，其他模式走 A74F81 的固定偏移，最后统一限制四边。
    fn draw_amount_dialog(
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        pointer: [i32; 2],
        text: &str,
        generation: u64,
        buying: bool,
    ) -> Result<()> {
        let path = "interface/popup.img";
        let [w, h] = assets.sprite(path, 50)?.canvas;
        let [dx, dy] = if buying { [w / 2, h / 2] } else { [51, 53] };
        let x = (crate::global::window::GetMouseXPos(pointer) - dx).clamp(0, 640 - w);
        let y = (crate::global::window::GetMouseYPos(pointer) - dy).clamp(0, 480 - h);
        scene.begin_modal();
        layout::image(scene, assets, "stack-number:panel", path, 50, [x, y])?;
        let edit = scene.add_control(
            Control::new(
                "stack-number:input",
                [x + 38, y + 17],
                Parameters::EditBox(EditBox {
                    background: None,
                    size: [70, font.height],
                    max_units: 10,
                    text_width_limit: 70,
                    string_id: 0,
                }),
            )?,
            assets,
        )?;
        scene.set_edit_color(edit, [255, 227, 171, 255])?;
        scene.set_text(edit, text, font)?;
        scene.focus(Some(edit))?;
        let editor = scene.states[edit.index()]
            .editor
            .as_mut()
            .context("missing stack number edit")?;
        editor.digits_only = true;
        editor.anchor = 0;
        for (name, dx, dy, base) in [
            ("plus", 115, 15, 51),
            ("minus", 115, 23, 54),
            ("plus-ten", 130, 8, 57),
            ("minus-ten", 130, 22, 60),
        ] {
            scene.add_control(
                Control::new(
                    format!("stack-number:{name}"),
                    [x + dx, y + dy],
                    Parameters::Button(Button {
                        path: path.into(),
                        frames: [base, base + 1, base + 2, base],
                    }),
                )?,
                assets,
            )?;
        }
        layout::numbered_button(
            scene,
            assets,
            font,
            "stack-number:ok",
            0x5398,
            [x + 25, y + 41],
            12,
        )?;
        layout::numbered_button(
            scene,
            assets,
            font,
            "stack-number:cancel",
            0x5399,
            [x + 86, y + 41],
            12,
        )?;
        scene.register_window(
            scene.id(scene.modal_start)?,
            generation,
            [x, y, w, h],
            [0; 4],
            true,
        )
    }
}

impl GameUi {
    /// 物品数量输入独占键鼠，确认时重新校验槽位，外层窗口关闭时丢弃本次输入。
    pub(crate) fn setting_stack_number(&self) -> bool {
        self.inventory.stack_number.is_some()
    }

    /// A749D0 取消时不向频道提交命令。
    pub(crate) fn cancel_stack_number(&mut self) {
        self.inventory.stack_number = None;
    }

    /// A758F0 按一或十改变数字。A75390 重新检查来源后才交给 488820。
    pub(crate) fn stack_number_events(
        &mut self,
        assets: &Assets,
        scene: &mut Scene,
        events: &[UiEvent],
    ) -> Result<(bool, Option<InventoryCommand>)> {
        let Some(pending) = self.inventory.stack_number.as_mut() else {
            return Ok((false, None));
        };
        for event in events {
            let Some(name) = event.name.strip_prefix("stack-number:") else {
                continue;
            };
            match &event.kind {
                EventKind::TextChanged(text) if name == "input" => {
                    if text
                        .parse::<u64>()
                        .is_ok_and(|n| n > u64::from(pending.maximum))
                    {
                        pending.text = pending.maximum.to_string();
                        // 同代窗口会继承焦点编辑框。同步正文，避免回车再次提交截断前的数字。
                        scene.states[event.control.index()].editor.as_mut()
                            .context("missing stack number edit")?
                            .replace(&pending.text);
                        return Ok((true, None));
                    }
                    pending.text.clone_from(text);
                    continue;
                }
                EventKind::Submitted(text) if name == "input" => pending.text.clone_from(text),
                EventKind::Clicked if name == "cancel" => {
                    self.cancel_stack_number();
                    return Ok((true, None));
                }
                EventKind::Clicked if name == "ok" => {}
                EventKind::Clicked => {
                    let delta = match name {
                        "plus" => 1,
                        "minus" => -1,
                        "plus-ten" => 10,
                        "minus-ten" => -10,
                        _ => continue,
                    };
                    let next = pending
                        .text
                        .parse::<u32>()
                        .unwrap_or(0)
                        .saturating_add_signed(delta);
                    pending.text = next.min(pending.maximum).to_string();
                    return Ok((true, None));
                }
                _ => continue,
            }
            let amount = pending.text.parse::<u32>().unwrap_or(0);
            let clear_gold = pending.text == "0"
                && matches!(pending.action, StackAction::Exchange(m) if m.source.id == 0);
            if (amount == 0 && !clear_gold) || amount > pending.maximum {
                self.cancel_stack_number();
                return Ok((true, None));
            }
            // A754BD 检查个人商店最新库存。数量不足时仍在本次输入中，不销毁数量框。
            if let StackAction::PrivateStore { slot, item, sale: None } = &pending.action
                && self.private_store.insufficient_stock(assets, *slot, *item, amount)?
            {
                return Ok((true, None));
            }
            let request = self.inventory.stack_number.take().unwrap();
            let command = match request.action {
                StackAction::Exchange(m) => self.exchange_amount(m, amount).map(InventoryCommand::Exchange),
                StackAction::PrivateStore { slot, item, sale } => {
                    self.private_store_quantity(assets, slot, item, amount, sale)?;
                    None
                }
                StackAction::Claim(id) => {
                    self.confirm_claim_amount(id, amount);
                    None
                }
                StackAction::Auction(source) => {
                    self.auction_item(source, amount)?;
                    None
                }
                StackAction::Mail(source) if self.mail_choosing() => {
                    self.attach_mail(source, amount);
                    None
                }
                StackAction::Gift(source) if self.gift_active() => {
                    self.select_gift(source, request.pointer, amount)?;
                    None
                }
                StackAction::Sell { source, shop, resume_sell } => {
                    self.confirm_sale_amount(assets, source, shop, resume_sell, amount, request.pointer)?;
                    None
                }
                StackAction::Discard(source, kind) => {
                    self.select_discard(assets, source, request.pointer, kind, amount)?
                }
                StackAction::GuildStorage(source, destination, revision) if self.guild_storage_open() => self
                    .guild_storage_move(assets, source, destination, request.pointer, Some((amount, revision)))?
                    .map(InventoryCommand::GuildStorage),
                StackAction::GuildGold { deposit, revision } if self.guild_storage_open() => self
                    .guild_storage_gold(deposit, amount, revision).map(InventoryCommand::GuildStorage),
                StackAction::Storage(source, destination) if self.storage_open() && !self.guild_storage_open() => self
                    .storage_move(assets, source, destination, request.pointer, Some(amount))?
                    .map(InventoryCommand::Move),
                _ => None,
            };
            return Ok((true, command));
        }
        Ok((false, None))
    }
}
