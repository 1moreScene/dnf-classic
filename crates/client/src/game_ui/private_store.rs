//! CNRDPrivateStoreWindow_Display、Sell、Buy 共用街道摊位、十四格与交易确认。
use super::{
    GameUi, WindowKind,
    item_info::{self, ItemAddress},
    item_inventory::{currency_number, item_icon},
    stack_number::{CNRDStackNumberSet, StackAction},
    window,
};
use crate::{
    appearance::AppearanceMotion,
    assets::Assets,
    characters::Modal,
    cursor::CursorAction,
    font::Font,
    layout,
    scene::{EventKind, Scene, UiEvent},
    town::TownScene,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::{Character, Frame, Reader, inventory::Item, private_store::*};
use dnf_pvf::ui::{Control, Parameters, parameters::Button};
use std::collections::BTreeMap;

mod donkey;
mod draw;
/// 984E6A 以类型 5 创建临时容器，十四格独立于原库存。
pub(super) const SPACE: u8 = 5;
/// 982151 将对应子类写进间接槽，982197 以编号 10 挂上常驻管理器。
const STORE: WindowKind = WindowKind::Resident(10);

#[derive(Debug, Clone)]
struct Stall {
    town: u8,
    area: u8,
    position: [u16; 2],
    title: Option<String>,
}
#[derive(Debug, Clone)]
struct Lot {
    item: Item,
    price: u32,
    source: Option<(u8, Item)>,
}
impl Lot {
    /// 商品虚表 +34 的件数读取。非堆叠物品的 additional 是品质等附加数据。
    fn quantity(&self, assets: &Assets) -> Result<u32> {
        Ok(
            if assets
                .equipped_catalog()?
                .1
                .stackables
                .contains_key(&self.item.id)
            {
                self.item.additional
            } else {
                1
            },
        )
    }
}
#[derive(Debug, Clone)]
enum Dialog {
    Price {
        slot: u16,
        space: u8,
        source: Item,
        pointer: [i32; 2],
        price: String,
    },
    Buy {
        slot: u16,
        count: u32,
        lot: Lot,
    },
}
#[derive(Debug, Clone, Default)]
struct Window {
    owner: u16,
    visitor: bool,
    selling: bool,
    title: String,
    title_focus: bool,
    sold_out: bool,
    notice: Option<i32>,
    lots: BTreeMap<u16, Lot>,
    action: Option<CursorAction>,
    dialog: Option<Dialog>,
    seller: Option<Character>,
}
#[derive(Clone, Debug, Default)]
pub(crate) struct Stores {
    stalls: BTreeMap<u16, Stall>,
    followers: BTreeMap<u16, donkey::Donkey>,
    window: Option<Window>,
    pub(crate) placing: bool,
}
impl Stores {
    /// A754BD..A754CC 局部售出使存量不足时，弹出 493，保留数量窗口等候重新输入。
    pub(super) fn insufficient_stock(
        &mut self,
        assets: &Assets,
        slot: u16,
        item: u32,
        amount: u32,
    ) -> Result<bool> {
        if let Some(w) = &mut self.window
            && w.visitor
            && let Some(lot) = w.lots.get(&slot).filter(|lot| lot.item.id == item)
            && lot.quantity(assets)? < amount
        {
            w.notice = Some(493);
            return Ok(true);
        }
        Ok(false)
    }
    /// 982E1B..982E2E 卖光后通过虚表 +128 发送 89。仅在网络空闲时由频道循环取一次。
    pub(crate) fn take_sold_out(&mut self) -> bool {
        self.window
            .as_mut()
            .is_some_and(|w| std::mem::take(&mut w.sold_out))
    }
    /// 数量框交接完毕后才允许 43 号公告接管键盘，不能在旧模态层下面另开提示。
    pub(crate) fn take_notice(&mut self, assets: &Assets, modal: &mut Option<Modal>) -> Result<()> {
        if let Some(key) = self.window.as_mut().and_then(|w| w.notice.take()) {
            notice(assets, modal, key)?;
        }
        Ok(())
    }
    /// 在商店占用街道输入期间，键盘、背包和场景不再独立派发使用命令。
    pub(crate) fn active(&self) -> bool {
        self.placing || self.window.is_some()
    }
    /// 9832CB、9832F7、983405 在按钮释放时设置 14、15、4，下一次物品释放才选格。
    pub(super) fn cursor(&self) -> Option<CursorAction> {
        self.window
            .as_ref()
            .and_then(|w| if w.dialog.is_none() { w.action } else { None })
    }
    /// 右键取消当前物品操作，保留正在编辑的商品。
    pub(super) fn cancel_cursor(&mut self) {
        if let Some(w) = &mut self.window {
            w.action = None;
        }
    }
    /// 只有同区摊位才隐藏店主的常规姓名。
    pub(crate) fn open_in(&self, who: u16, area: &dnf_protocol::town::AreaState) -> bool {
        self.stalls
            .get(&who)
            .is_some_and(|s| (s.town, s.area) == (area.town, area.area))
    }
    /// Esc 先退报价及购买确认，再关闭店主或访客会话。
    pub(crate) fn escape(&mut self) -> Option<Command> {
        self.placing = false;
        let w = self.window.as_mut()?;
        if w.dialog.take().is_some() {
            return None;
        }
        Some(if w.visitor {
            Command::Exit
        } else {
            Command::Close
        })
    }
    /// 分堆上架只影响临时预览；正式背包等待频道通知。
    pub(super) fn reserved(&self) -> impl Iterator<Item = (ItemAddress, u32)> + '_ {
        self.window
            .iter()
            .filter(|w| !w.selling && !w.visitor)
            .flat_map(|w| w.lots.values())
            .filter_map(|lot| {
                let (space, old) = lot.source.as_ref()?;
                Some((
                    ItemAddress {
                        space: *space,
                        slot: old.slot,
                        id: old.id,
                    },
                    old.additional.saturating_sub(lot.item.additional),
                ))
            })
    }
}
/// 951100 的 43 号窗口与背包单行系统消息走不同的输入路由。
fn notice(assets: &Assets, modal: &mut Option<Modal>, key: i32) -> Result<()> {
    if modal.is_none() {
        *modal = Some(Modal::Notice {
            message: assets.strings.getStr(key)?.to_owned(),
        });
    }
    Ok(())
}
/// 984A80 逐行计算已有商品总额，非堆叠物品的附加值并非件数。
fn listing_total(w: &Window, assets: &Assets) -> Result<u64> {
    w.lots.values().try_fold(0u64, |total, lot| {
        Ok(total + u64::from(lot.price) * u64::from(lot.quantity(assets)?))
    })
}
/// 买方和卖方分别消费 83 和 82。非堆叠物品的附加值是品级，不能对它做数量减法。
fn reduce(w: &mut Window, slot: u16, n: u32, assets: &Assets) -> Result<()> {
    if let Some(lot) = w.lots.get_mut(&slot) {
        if lot.quantity(assets)? > n {
            lot.item.additional -= n;
        } else {
            w.lots.remove(&slot);
        }
    }
    Ok(())
}
/// 装备、装扮、材料共用 42 号说明窗获取的实例名称。
fn name(assets: &Assets, i: &Item) -> Result<String> {
    let cat = assets.equipped_catalog()?;
    let info = cat.item_info(&assets.pvf, i.id)?;
    item_info::instance_name(assets, &info, cat.0.get(&i.id).map(|e| e.slot), i.attribute)
}
impl GameUi {
    /// 收摊时销毁依附它的编辑、堆数和确认操作，不关闭其他业务弹窗。
    fn end_private_visit(&mut self) -> Result<()> {
        if let Some(handle) = self.manager.find(STORE) {
            self.manager.close(handle)?;
        }
        self.private_store.window = None;
        if matches!(
            self.inventory.stack_number.as_ref().map(|n| &n.action),
            Some(StackAction::PrivateStore { .. })
        ) {
            self.cancel_stack_number();
        }
        Ok(())
    }
    /// 955D51、955DB5、955E19 初始化三种左侧子类，981F50、982940 同时打开右侧物品栏。
    fn show_private_store(&mut self, w: Window) -> Result<()> {
        self.close_npc()?;
        self.manager.open(WindowKind::Resident(0), [334, 40])?;
        self.manager.open_on_side(STORE, [29, 168], 0)?;
        self.private_store.window = Some(w);
        Ok(())
    }
    /// 78 至 84 分别按店主、当前访客及街道列表寻址，跨区列表整体替换。
    pub(crate) fn private_store_notice(
        &mut self,
        f: &Frame,
        local: u16,
        assets: &Assets,
        modal: &mut Option<crate::characters::Modal>,
    ) -> Result<()> {
        let mut r = Reader::new(&f.body);
        match f.opcode {
            REMOVE_PRIVATE_STORE => {
                if r.u8()? == 1 {
                    self.private_store.stalls.remove(&local);
                    if self
                        .private_store
                        .window
                        .as_ref()
                        .is_some_and(|w| w.owner == local)
                    {
                        self.end_private_visit()?;
                    }
                }
            }
            CREATED => {
                let id = r.u16()?;
                let stall = Stall {
                    town: r.u8()?,
                    area: r.u8()?,
                    position: [r.u16()?, r.u16()?],
                    title: None,
                };
                self.private_store.stalls.insert(id, stall);
            }
            REMOVED => {
                let id = r.u16()?;
                self.private_store.stalls.remove(&id);
                if self
                    .private_store
                    .window
                    .as_ref()
                    .is_some_and(|w| w.owner == id)
                {
                    self.end_private_visit()?;
                }
            }
            FORCE_REMOVE => {
                if self
                    .private_store
                    .window
                    .as_ref()
                    .is_some_and(|w| w.visitor)
                {
                    self.end_private_visit()?;
                    if modal.is_none() {
                        *modal = Some(crate::characters::Modal::Notice {
                            message: assets.strings.getStr(1336)?.to_owned(),
                        });
                    }
                }
            }
            COMPLETE_DISPLAY => {
                let actor = r.u16()?;
                let title = r.gbk_text(40)?;
                if let Some(s) = self.private_store.stalls.get_mut(&actor) {
                    s.title = Some(title);
                }
            }
            SOLD => {
                let sale = match Sale::parse(&f.body)? {
                    Err(22) => return notice(assets, modal, 1328),
                    Err(_) => return Ok(()),
                    Ok(sale) => sale,
                };
                sale.apply(&mut self.data.inventory)?;
                if let Some(w) = &mut self.private_store.window
                    && w.owner == local
                    && let Some(lot) = w.lots.get(&sale.slot)
                    && lot.item.id == sale.item
                {
                    // 982D14 经 483830 查物品定义，售出公告不使用实例的强化前缀。
                    let text = assets
                        .strings
                        .getStr(1338)?
                        .replacen("%s", &Self::item_definition_name(assets, sale.item)?, 1)
                        .replacen("%s", &sale.buyer, 1)
                        .replacen("%d", &sale.gross.to_string(), 1)
                        .replacen("%d", &sale.fee.to_string(), 1);
                    // 982E34..982E45 售出信息走公告 43，遮挡店主窗口及下层背包。
                    if modal.is_none() {
                        *modal = Some(Modal::Notice { message: text });
                    }
                    reduce(w, sale.slot, sale.amount, assets)?;
                    w.sold_out = w.selling && w.lots.is_empty();
                }
                return Ok(());
            }
            PRIVATE_STORE_ITEM => {
                let slot = r.u16()?;
                let n = r.u32()?;
                if let Some(w) = &mut self.private_store.window
                    && w.visitor
                {
                    // 432396 → 9849F0 仅更新货架。其他人买走商品时，当前确认仍显示原报价。
                    reduce(w, slot, n, assets)?;
                }
            }
            PRIVATE_STORE_LIST => {
                let mut list = BTreeMap::new();
                for _ in 0..r.u8()? {
                    let id = r.u16()?;
                    let title = r.gbk_text(40)?;
                    let open = r.u8()? != 0;
                    let stall = Stall {
                        town: r.u8()?,
                        area: r.u8()?,
                        position: [r.u16()?, r.u16()?],
                        title: open.then_some(title),
                    };
                    list.insert(id, stall);
                }
                self.end_private_visit()?;
                self.private_store = Stores {
                    stalls: list,
                    ..Default::default()
                };
            }
            _ => return Ok(()),
        }
        r.finish()
    }
    /// 成交明细和展示回包不直接改背包，只有频道的 13/14 才能覆盖实际库存。
    pub(crate) fn private_store_reply(
        &mut self,
        cmd: Command,
        f: &Frame,
        assets: &Assets,
        modal: &mut Option<Modal>,
        beginner: bool,
    ) -> Result<()> {
        let mut r = Reader::new(&f.body);
        if r.u8()? == 0 {
            let code = r.u8()?;
            // 41B5C5..41B894 按原命令分别调用五个错误处理函数，同一错误码会对应不同正文。
            let key = match (&cmd, code) {
                (Command::Create { .. }, 56) => {
                    // 982594..9825C0 仅本分支输出系统消息，随后恢复 16 号选址光标。
                    self.chatting.system_notice_color(
                        31,
                        assets.strings.getStr(1323)?.to_owned(),
                        Some(0xff9bc8e6u32.to_le_bytes()),
                    );
                    self.private_store.placing = true;
                    return r.finish();
                }
                (Command::Create { .. }, 58) => 1321,
                (Command::Create { .. }, 20) => 1322,
                // 9825DB..9825F6 读取 440240 的当前频道判断，仅类型 2 使用新手频道公告。
                (Command::Create { .. }, 62) if beginner => 23027,
                (Command::Create { .. }, 62) => 1351,
                (Command::Create { .. }, 63) => 1352,
                (Command::Create { .. }, 82) => 1357,
                (Command::Create { .. }, 121) => 7529,
                (Command::Create { .. }, 120) => 7538,
                (Command::Create { .. }, 135) => 13006,
                (Command::Create { .. }, 134) => 13011,
                (Command::Create { .. }, 192) => 60218,
                (Command::Enter(_), 59) => 1333,
                (Command::Complete { .. }, 17) => 1332,
                (Command::Close, 59) => 1326,
                (Command::Close, 22) => 1324,
                (Command::Buy { .. }, 60) => 1342,
                (Command::Buy { .. }, 70) => 1480,
                (Command::Buy { .. }, 116) => 7543,
                (_, 58) => 1325,
                (_, 57) => 1326,
                (_, 17) => 1327,
                (_, 22) => 1328,
                (_, 10) => 1329,
                (_, 4) => 1330,
                (_, 21) => 1355,
                (_, 114) => 7520,
                _ => 1331,
            };
            notice(assets, modal, key)?;
            return r.finish();
        }
        let avatar = |id| {
            assets
                .equipped_catalog()
                .is_ok_and(|c| c.0.get(&id).is_some_and(|e| e.avatar.is_some()))
        };
        match cmd {
            Command::Create { .. } => {
                let owner = self.data.current.as_ref().context("缺少本机角色")?.actor_id;
                self.show_private_store(Window {
                    owner,
                    title_focus: true,
                    ..Default::default()
                })?;
            }
            Command::Complete { title, .. } => {
                if let Some(w) = &mut self.private_store.window {
                    w.title = title;
                    w.selling = true;
                    w.action = None;
                    for lot in w.lots.values_mut() {
                        lot.source = None;
                    }
                }
            }
            Command::Enter(owner) => {
                ensure!(r.u16()? == owner, "商店主人不一致");
                let count = r.u8()?;
                ensure!(u16::from(count) <= SLOTS, "商品超出商店容量");
                let mut w = Window {
                    owner,
                    visitor: true,
                    title: self
                        .private_store
                        .stalls
                        .get(&owner)
                        .and_then(|s| s.title.clone())
                        .unwrap_or_default(),
                    ..Default::default()
                };
                for _ in 0..count {
                    let slot = r.u16()?;
                    let price = r.u32()?;
                    let item = read_item(&mut r, slot, avatar)?;
                    let item = super::item_info::offered_item(assets, item)?;
                    ensure!(
                        slot < SLOTS
                            && price > 0
                            && w.lots
                                .insert(
                                    slot,
                                    Lot {
                                        price,
                                        item,
                                        source: None
                                    }
                                )
                                .is_none(),
                        "错误的商品格"
                    );
                }
                self.show_private_store(w)?;
            }
            Command::Exit | Command::Close => self.end_private_visit()?,
            Command::Buy { .. } => {
                r.take(12)?;
                let slot = r.u16()?;
                read_item(&mut r, slot, avatar)?;
            }
        }
        r.finish()
    }
    /// 从当前库存取源实例，只有实际可交易、未锁定且尚未占用的背包格才能进入标价流程。
    fn private_store_select(
        &mut self,
        assets: &Assets,
        source: ItemAddress,
        slot: u16,
        pointer: [i32; 2],
        modal: &mut Option<Modal>,
    ) -> Result<()> {
        let Some(w) = &self.private_store.window else {
            return Ok(());
        };
        if w.selling
            || w.visitor
            || slot >= SLOTS
            || w.lots.contains_key(&slot)
            || !matches!(source.space, 0 | 1 | 7)
        {
            return Ok(());
        }
        let Some(i) = self
            .data
            .inventory
            .item(source.space, source.slot)
            .filter(|i| i.id == source.id)
        else {
            return Ok(());
        };
        let cat = assets.equipped_catalog()?;
        let Ok(dst) = dnf_game::inventory::destination(cat, &assets.pvf, i.id) else {
            return Ok(());
        };
        let fields = cat.item_info(&assets.pvf, i.id)?;
        if !dst.accepts(source.space, source.slot)
            || source.space == 7
                && dnf_protocol::inventory::CREATURE_SLOTS.contains(&source.slot)
                && fields.number("[sub type]") != Some(1)
            || self
                .data
                .item_locks
                .iter()
                .any(|l| l.space == source.space && l.slot == source.slot && l.state != 0)
            || !dnf_game::inventory::transferable(&fields, i)
            || w.lots.values().any(|l| {
                l.source
                    .as_ref()
                    .is_some_and(|(space, old)| *space == source.space && old.slot == source.slot)
            })
        {
            notice(assets, modal, 19010)?;
            return Ok(());
        }
        let w = self
            .private_store
            .window
            .as_mut()
            .context("个人商店展示窗")?;
        w.action = None;
        w.dialog = Some(Dialog::Price {
            slot,
            space: source.space,
            source: i.clone(),
            pointer,
            price: String::new(),
        });
        Ok(())
    }
    /// A6D460..A6D539 的价格先确定，堆叠物品再以 A74BA0 选择数量，单件直接调用上架回调。
    fn private_store_amount(
        &mut self,
        assets: &Assets,
        slot: u16,
        item: u32,
        available: u32,
        maximum: u32,
        sale: Option<(u8, Item, u32)>,
        pointer: [i32; 2],
    ) -> Result<()> {
        // 983DE8 按货架件数决定是否需要数量框，即使买方只够买一件也先选数量。
        if available > 1 {
            let initial = if sale.is_some() { maximum } else { 1 };
            self.inventory.stack_number = Some(CNRDStackNumberSet {
                action: StackAction::PrivateStore { slot, item, sale },
                pointer,
                maximum,
                text: initial.to_string(),
            });
        } else {
            self.private_store_quantity(assets, slot, item, 1, sale)?;
        }
        Ok(())
    }
    /// 数量框关闭后再次核对商品实例；装备附加值保留，堆叠物品写入实际数量。
    pub(super) fn private_store_quantity(
        &mut self,
        assets: &Assets,
        slot: u16,
        item: u32,
        amount: u32,
        sale: Option<(u8, Item, u32)>,
    ) -> Result<()> {
        let Some(w) = self.private_store.window.as_mut() else {
            return Ok(());
        };
        if let Some((space, source, price)) = sale {
            if w.visitor || w.selling || source.id != item || w.lots.contains_key(&slot) {
                return Ok(());
            }
            if self.data.inventory.item(space, source.slot) != Some(&source) {
                w.notice = Some(492);
                return Ok(());
            }
            // 984B7C..984BAF 在修改展示格前检查累计总价，超额用 1356。
            if listing_total(w, assets)? + u64::from(price) * u64::from(amount) > i32::MAX as u64 {
                w.notice = Some(1356);
                return Ok(());
            }
            let mut item = source.clone();
            if assets
                .equipped_catalog()?
                .1
                .stackables
                .contains_key(&item.id)
            {
                item.additional = amount;
            }
            w.lots.insert(
                slot,
                Lot {
                    item,
                    price,
                    source: Some((space, source)),
                },
            );
            w.action = None;
        } else if w.visitor {
            // A753E6 在数量框确认时重新取实例，格子失效走 492 且结束当前选取。
            let Some(lot) = w.lots.get(&slot).filter(|l| l.item.id == item) else {
                w.notice = Some(492);
                return Ok(());
            };
            if lot
                .price
                .checked_mul(amount)
                .is_none_or(|n| n > i32::MAX as u32)
            {
                w.notice = Some(1354);
                return Ok(());
            }
            w.dialog = Some(Dialog::Buy {
                slot,
                count: amount,
                lot: lot.clone(),
            });
        }
        Ok(())
    }
    /// 只在按下个人商店按钮、命中真实摊位或窗口已接管输入时消费事件。
    pub(crate) fn private_store_events(
        &mut self,
        assets: &Assets,
        scene: &mut Scene,
        events: &[UiEvent],
        town: &TownScene,
        position: Option<[i32; 2]>,
        active: &crate::active_character::ActiveCharacter,
        modal: &mut Option<crate::characters::Modal>,
    ) -> Result<(bool, Option<Command>)> {
        let pointer = scene.pointer.unwrap_or_default();
        if self.private_store.placing {
            let Some([x, y]) = position else {
                return Ok((true, None));
            };
            self.private_store.placing = false;
            return Ok((
                true,
                Some(Command::Create {
                    town: town.entry.town,
                    area: town.entry.area,
                    position: [x.try_into()?, y.try_into()?],
                }),
            ));
        }
        for e in events {
            let key = e.name.as_str();
            let click = matches!(e.kind, EventKind::Clicked);
            let Some(w) = &mut self.private_store.window else {
                if click && key == "private:donkey" {
                    self.private_store.placing = true;
                    return Ok((true, None));
                }
                if click
                    && let Some(id) = key
                        .strip_prefix("private:enter:")
                        .or_else(|| key.strip_prefix("private:body:"))
                        .and_then(|v| v.parse().ok())
                    && let Some(stall) = self.private_store.stalls.get(&id)
                {
                    if stall.title.is_none() {
                        notice(assets, modal, 1333)?;
                        return Ok((true, None));
                    }
                    return Ok((true, Some(Command::Enter(id))));
                }
                continue;
            };
            if key.starts_with("private:")
                && !key.starts_with("private:edit:")
                && key != "private:price"
                && let Some(handle) = self.manager.find(STORE)
            {
                if e.window_generation.is_some_and(|n| n != handle.generation) {
                    continue;
                }
                match e.kind {
                    EventKind::WindowActivated { .. } => self.manager.focus(handle)?,
                    EventKind::WindowMoved(p) => self.manager.move_window(handle, p)?,
                    _ => {}
                }
            }
            if let Some(dialog) = w.dialog.as_mut() {
                if click && matches!(key, "private:edit:close" | "private:edit:cancel") {
                    w.dialog = None;
                    return Ok((true, None));
                }
                if key == "private:price"
                    && let EventKind::TextChanged(v) | EventKind::Submitted(v) = &e.kind
                    && let Dialog::Price { price, .. } = dialog
                {
                    price.clone_from(v);
                }
                if !(click && key == "private:edit:ok"
                    || key == "private:price" && matches!(e.kind, EventKind::Submitted(_)))
                {
                    continue;
                }
                match dialog.clone() {
                    Dialog::Price {
                        slot,
                        space,
                        source,
                        price,
                        ..
                    } => {
                        let Some(price) = price.parse::<u32>().ok().filter(|&n| n > 0) else {
                            return Ok((true, None));
                        };
                        w.dialog = None;
                        if self.data.inventory.item(space, source.slot) != Some(&source) {
                            notice(assets, modal, 492)?;
                            return Ok((true, None));
                        }
                        let amount = if assets
                            .equipped_catalog()?
                            .1
                            .stackables
                            .contains_key(&source.id)
                        {
                            source.additional
                        } else {
                            1
                        };
                        self.private_store_amount(
                            assets,
                            slot,
                            source.id,
                            amount,
                            amount,
                            Some((space, source, price)),
                            pointer,
                        )?;
                        self.private_store.take_notice(assets, modal)?;
                    }
                    Dialog::Buy { slot, count, lot } => {
                        w.dialog = None;
                        // 9AFA55..9AFA7C 按下购买才核对货架，缺货时关闭确认并且不发 85。
                        let available = w
                            .lots
                            .get(&slot)
                            .filter(|current| {
                                current.item.id == lot.item.id && current.price == lot.price
                            })
                            .map(|current| current.quantity(assets))
                            .transpose()?
                            .unwrap_or(0);
                        if available < count {
                            notice(assets, modal, 1353)?;
                            return Ok((true, None));
                        }
                        return Ok((
                            true,
                            Some(Command::Buy {
                                slot,
                                amount: count,
                            }),
                        ));
                    }
                }
                return Ok((true, None));
            }
            if key == "private:title-input" {
                match &e.kind {
                    EventKind::TextChanged(v) => w.title.clone_from(v),
                    EventKind::Focus(focused) => w.title_focus = *focused,
                    _ => {}
                }
            }
            if click
                && matches!(
                    key,
                    "private:close" | "private:cancel" | "game-window:inventory:close"
                )
            {
                return Ok((true, self.private_store.escape()));
            }
            if click && key == "private:open" && !w.visitor && !w.selling {
                if w.title.trim().is_empty() {
                    notice(assets, modal, 1334)?;
                    return Ok((true, None));
                }
                if put_title(&mut vec![], &w.title).is_err() {
                    notice(assets, modal, 44057)?;
                    return Ok((true, None));
                }
                if w.lots.is_empty() {
                    notice(assets, modal, 1350)?;
                    return Ok((true, None));
                }
                // 98325A..983281 对 D13B08 的百分号执行宽字符串查找。
                if w.title.contains('%') {
                    notice(assets, modal, 1122)?;
                    return Ok((true, None));
                }
                let mut items = vec![];
                for (&slot, lot) in &w.lots {
                    let Some((space, old)) = &lot.source else {
                        continue;
                    };
                    if self.data.inventory.item(*space, old.slot) != Some(old) {
                        notice(assets, modal, 1332)?;
                        return Ok((true, None));
                    }
                    items.push(Display {
                        slot,
                        space: *space,
                        source: old.slot,
                        price: lot.price,
                        additional: lot.item.additional,
                    });
                }
                if listing_total(w, assets)? > i32::MAX as u64 {
                    notice(assets, modal, 1356)?;
                    return Ok((true, None));
                }
                return Ok((
                    true,
                    Some(Command::Complete {
                        title: w.title.clone(),
                        items,
                    }),
                ));
            }
            if click {
                let action = match key {
                    "private:insert" if !w.visitor && !w.selling => Some(CursorAction::Deposit),
                    "private:remove" if !w.visitor && !w.selling => Some(CursorAction::Withdraw),
                    "private:buy" if w.visitor => Some(CursorAction::Buy),
                    _ => None,
                };
                if action.is_some() {
                    w.action = action;
                    return Ok((true, None));
                }
            }
            let picked = match e.kind {
                EventKind::ItemRightClicked(a) | EventKind::ItemInspected(a) => Some(a),
                EventKind::ItemPicked(a)
                    if a.space == SPACE
                        && matches!(w.action, Some(CursorAction::Buy | CursorAction::Withdraw)) =>
                {
                    Some(a)
                }
                EventKind::ItemPicked(a)
                    if a.space != SPACE && w.action == Some(CursorAction::Deposit) =>
                {
                    Some(a)
                }
                EventKind::ItemDropped {
                    source,
                    destination,
                } if !w.selling && !w.visitor => {
                    if source.space == SPACE && destination.space != SPACE {
                        w.lots.remove(&source.slot);
                    } else if destination.space == SPACE {
                        self.private_store_select(
                            assets,
                            source,
                            destination.slot,
                            pointer,
                            modal,
                        )?;
                    }
                    return Ok((true, None));
                }
                _ => None,
            };
            if let Some(a) = picked {
                w.action = None;
                if a.space == SPACE
                    && w.visitor
                    && let Some(lot) = w.lots.get(&a.slot)
                {
                    let item = lot.item.id;
                    let count = lot.quantity(assets)?;
                    // 983D9E..983DDF 在打开数量框前只核对单件负重和单价。
                    let price = lot.price;
                    let grams = dnf_game::inventory::item_grams(&active.catalog, item, 1)?;
                    let left = super::exchange::remaining(active, self)? as i32;
                    let gold = self.data.inventory.currency(0).context("缺少买家金币")?;
                    let message = if grams > 0 && grams > left {
                        let excess = f64::from(grams - left) * f64::from(0.001_f32);
                        Some(assets.strings.getStr(954)?.replacen(
                            "%.3f",
                            &format!("{excess:.3}"),
                            1,
                        ))
                    } else if price > gold {
                        Some(format!(
                            "{}{}{}",
                            assets.strings.getStr(952)?,
                            currency_number(price - gold),
                            assets.strings.getStr(953)?
                        ))
                    } else {
                        None
                    };
                    if let Some(message) = message {
                        *modal = Some(crate::characters::Modal::Notice { message });
                    } else {
                        // A74D10..A74F02 模式 2 先按金钱和存货取小，再按剩余负重限制。
                        // 982A70、983410 已在上面保证余额和负重足以买一件。
                        let mut maximum = count.min(gold / price);
                        if grams > 0 {
                            maximum = maximum.min((left / grams) as u32);
                        }
                        self.private_store_amount(
                            assets, a.slot, item, count, maximum, None, pointer,
                        )?;
                        self.private_store.take_notice(assets, modal)?;
                    }
                } else if !w.selling && !w.visitor {
                    if a.space == SPACE {
                        w.lots.remove(&a.slot);
                    } else if let Some(slot) = (0..SLOTS).find(|s| !w.lots.contains_key(s)) {
                        self.private_store_select(assets, a, slot, pointer, modal)?;
                    }
                }
                return Ok((true, None));
            }
            // 按下物品时激活的是物品栏父窗口。重建场景前须同步业务焦点，
            // 否则拖放和“放入”的左键释放都会丢失原窗口捕获。
            if !w.selling
                && !w.visitor
                && ((key.starts_with("inventory:") && !matches!(e.kind, EventKind::ItemPicked(_)))
                    || (key.starts_with("game-window:inventory:")
                        && matches!(e.kind, EventKind::WindowActivated { .. } | EventKind::WindowMoved(_))))
            {
                self.events(std::slice::from_ref(e), scene, assets)?;
            }
        }
        Ok((self.private_store.active(), None))
    }
}

/// 街道快照和开张通知用同一代码页。标题允许换行，不能套用角色姓名的控制字符限制。
#[test]
fn private_store_gbk_titles() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let assets = Assets::open(&root)?;
    let mut ui = GameUi::default();
    let mut modal = None;
    let actor = 11u16;
    let mut body = vec![1];
    body.extend(actor.to_le_bytes());
    put_title(&mut body, "十一")?;
    body.extend([1, 2, 6, 0, 0, 0, 0]);
    let frame = Frame { kind: 0, opcode: PRIVATE_STORE_LIST, body };
    ui.private_store_notice(&frame, 18, &assets, &mut modal)?;
    assert_eq!(ui.private_store.stalls[&actor].title.as_deref(), Some("十一"));
    let mut body = actor.to_le_bytes().to_vec();
    put_title(&mut body, "十一\n一一")?;
    let frame = Frame { kind: 0, opcode: COMPLETE_DISPLAY, body };
    ui.private_store_notice(&frame, 18, &assets, &mut modal)?;
    assert_eq!(ui.private_store.stalls[&actor].title.as_deref(), Some("十一\n一一"));
    Ok(())
}
