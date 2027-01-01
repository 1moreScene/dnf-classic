//! CNRDAuctionWindow 和工厂 74..77。通道响应决定余额、库存和托管状态。
use super::{
    GameUi, IRDWindow,
    WindowKind::{self, Popup, Resident},
    item_info::{self, ItemAddress},
    item_inventory::{currency_number, item_icon},
    mail,
    stack_number::{CNRDStackNumberSet, StackAction},
    window,
};
use crate::{
    assets::Assets,
    characters::Modal,
    font::Font,
    global::window::SetEnableControl,
    layout,
    scene::{EventKind, Scene, UiEvent},
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::{auction::*, inventory::Item};
use std::sync::Arc;
mod draw;
mod row_menu;
mod search;
use row_menu::RowMode;
use search::{Conditions, Directory};

const MAIN: WindowKind = Resident(18);
const BID: WindowKind = Popup(74);
const REGISTER: WindowKind = Popup(75);
const BUY: WindowKind = Popup(76);
const WARNING: WindowKind = Popup(77);
// A3B6E0 对每二十行分页；A3B38F 的滚动上限为十六。
const ROWS_PER_PAGE: usize = 20;
const VISIBLE: usize = 5;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Page {
    #[default]
    Search,
    Mine,
    Bids,
}

#[derive(Debug, Clone)]
struct Preview {
    row: Row,
    name: String,
    color: [u8; 4],
    count: u32,
    level: u8,
}

impl Preview {
    /// 物品数量和品质种子共用 additional，按目录种类解释。
    fn load(assets: &Assets, dir: &Directory, row: Row) -> Result<Self> {
        let cat = assets.equipped_catalog()?;
        let id = row.item.id;
        let fields = cat.item_info(&assets.pvf, id)?;
        let slot = cat.0.get(&id).map(|e| e.slot);
        let name = item_info::instance_name(assets, &fields, slot, 0)?;
        // A3CE2E 取物品自身品级色，装扮专用名称颜色只用于物品说明。
        let color = item_info::name_color(&fields, None).to_le_bytes();
        let count = if cat.1.stackables.contains_key(&id) {
            row.item.additional
        } else {
            1
        };
        let level = fields
            .number("[minimum level]")
            .and_then(|n| u8::try_from(n).ok())
            .or_else(|| dir.items.0.get(&id).map(|entry| entry.level))
            .unwrap_or_default();
        Ok(Self {
            row,
            name,
            color,
            count,
            level,
        })
    }
    /// 960E85、A3B452 在整组价格达到最近单价乘数量的十倍时二次询问。
    fn high(&self, amount: u32) -> bool {
        let average = self.row.average;
        !matches!(average, 0 | u32::MAX)
            && u64::from(amount) >= u64::from(average) * u64::from(self.count) * 10
    }
}

#[derive(Debug, Clone, Default)]
struct Registry {
    source: Option<ItemAddress>,
    item: Option<Item>,
    count: u32,
    average: Option<u32>,
    prices: [String; 2],
    focused_price: Option<usize>,
}

impl Registry {
    /// 961B90 将每件均价换算成整组总价，起拍价乘 D156D4、截去小数。
    fn suggest(&mut self, average: u32) {
        // 961BAE 只把 -1 当作空白。均价为零时仍写入两个「0」，以便直接改价。
        self.average = Some(if average == u32::MAX { 0 } else { average });
        self.focused_price = Some(0);
        self.prices = Default::default();
        if let Some(total) = (average != u32::MAX)
            .then_some(average)
            .and_then(|v| v.checked_mul(self.count))
            .filter(|&v| v <= i32::MAX as u32)
        {
            self.prices = [
                ((f64::from(total) * f64::from(0.8f32)) as u32).to_string(),
                total.to_string(),
            ];
        }
    }
    /// 960C00→961D36，保留只有竞价、只有一口价和两价相等的原始哨兵。
    fn registration(&self) -> Result<Registration, i32> {
        let a = self.source.ok_or(60133)?;
        let parse = |t: &str| {
            if t.is_empty() {
                Ok(0)
            } else {
                t.parse::<u32>().map_err(|_| 60129)
            }
        };
        let (bid, buyout) = (parse(&self.prices[0])?, parse(&self.prices[1])?);
        if bid == 0 && buyout == 0 {
            return Err(60130);
        }
        // 960C1F 的有符号 jg 允许恰好三亿送交服务端，由参考频道以 150 拒绝。
        if bid > PRICE_LIMIT || buyout > PRICE_LIMIT {
            return Err(60131);
        }
        if buyout > 0 && bid > buyout {
            return Err(60132);
        }
        Ok(Registration {
            space: a.space,
            slot: a.slot.try_into().map_err(|_| 60110)?,
            item: a.id,
            count: self.count,
            bid: if bid == buyout || bid == 0 {
                u32::MAX
            } else {
                bid
            },
            buyout: if buyout == 0 { u32::MAX } else { buyout },
        })
    }
}

#[derive(Clone, Debug)]
enum Confirmation {
    Bid(u64, u32),
    Buy(u64, u32, String),
    Cancel(u64),
}

/// 95FAF0 清空的七个双字。当前版本 198、199 只带列表，尚未找到非零统计写入者。
#[derive(Clone, Debug, Default)]
struct Record {
    listings: u32,
    cancellations: u32,
    bids: u32,
    income: i64,
    expense: i64,
}

impl Record {
    /// 9617B5 计算取消次数占上架次数的百分比并截断，原版在零分母下显示 0。
    fn reputation(&self) -> u32 {
        (u64::from(self.cancellations) * 100)
            .checked_div(u64::from(self.listings))
            .unwrap_or(0) as u32
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct CNRDAuctionWindow {
    record: Record,
    enabled: bool,
    directory: Option<Arc<Directory>>,
    conditions: Conditions,
    page: Page,
    search: Option<Search>,
    rows: Vec<Preview>,
    total: u32,
    selected: Option<u64>,
    row_mode: RowMode,
    menu_origin: Option<[i32; 2]>,
    start: usize,
    previous_batch: bool,
    order: Vec<(usize, bool)>,
    registry: Registry,
    bid: String,
    confirm: Option<Confirmation>,
    queued: Option<Request>,
    pending: Option<Request>,
}

impl CNRDAuctionWindow {
    /// 保留服务状态与目录索引，回收旧窗口内的临时物品和报价。
    fn reset(&mut self) {
        *self = Self {
            enabled: self.enabled,
            record: self.record.clone(),
            directory: self.directory.take(),
            ..Default::default()
        };
    }
    /// A3C14B 先用页号定位二十行缓存，再以滚动条选择首行。
    fn page_begin(&self) -> usize {
        self.start / ROWS_PER_PAGE * ROWS_PER_PAGE
    }
    /// A3DD0B 为二十个固定物品行设置滚动范围。最后一个位置留给页脚。
    fn scroll_max(&self) -> usize {
        ROWS_PER_PAGE + 1 - VISIBLE
    }
    /// 排序、滚动后仍以服务器的挂单编号定位选中行。
    fn selected(&self) -> Option<&Preview> {
        let id = self.selected?;
        self.rows.iter().find(|p| p.row.id == id)
    }
    /// 已发出的请求只接受对应返回，禁止按住确认键重复扣款。
    fn queue(&mut self, request: Request) {
        if self.pending.is_none() && self.queued.is_none() {
            self.queued = Some(request);
        }
    }
    /// A3D370 在新检索校验前清空旧列表，避免条件无效时仍能操作上一页的挂单。
    fn clear_results(&mut self) {
        self.row_mode = RowMode::Normal;
        self.rows.clear();
        self.total = 0;
        self.selected = None;
        self.order.clear();
        self.start = 0;
        self.previous_batch = false;
    }
    /// 961910 的我的拍卖品两个页签分别向服务器获取。
    fn switch(&mut self, page: Page) {
        self.page = page;
        self.clear_results();
        match page {
            Page::Bids => self.queue(Request::Bids),
            Page::Mine => self.queue(Request::Mine),
            Page::Search => {
                if let Some(s) = self.search.clone() {
                    self.queue(Request::Search(s))
                }
            }
        }
    }
    /// A3E90A..A3E9D2 各列独立切换升降序，新点的列移到最前，保持其余列的次序。
    fn sort(&mut self, column: usize) {
        let Some(dir) = &self.directory else {
            return;
        };
        let descending = self.order.contains(&(column, false));
        self.order.retain(|&(i, _)| i != column);
        self.order.insert(0, (column, descending));
        self.rows.sort_by(|a, b| {
            let (Some(left), Some(right)) = (
                dir.items.0.get(&a.row.item.id),
                dir.items.0.get(&b.row.item.id),
            ) else {
                return std::cmp::Ordering::Equal;
            };
            for &(column, descending) in &self.order {
                let ord = match column {
                    0 => (a.row.item.attribute & 31).cmp(&(b.row.item.attribute & 31)),
                    1 => left.name.encode_utf16().cmp(right.name.encode_utf16()),
                    2 => left.level.cmp(&right.level),
                    3 => a.row.hours.cmp(&b.row.hours),
                    4 => a.row.name.encode_utf16().cmp(b.row.name.encode_utf16()),
                    // A3EE58 用有符号比较协议行 +8，只有一口价的行按 -1 排序。
                    _ => (a.row.price as i32).cmp(&(b.row.price as i32)),
                };
                if !ord.is_eq() {
                    return if descending { ord.reverse() } else { ord };
                }
            }
            std::cmp::Ordering::Equal
        });
        self.start = self.page_begin();
    }
}

/// 962130 的失败跳表，149 还检查账号是否有拍卖行优惠券。
fn error_text(code: u8, coupon: bool) -> i32 {
    match code {
        138..=147 => 60105 + i32::from(code - 138),
        148 => 60116,
        149 => {
            if coupon {
                60118
            } else {
                60117
            }
        }
        150 => 60115,
        151..=156 => 60119 + i32::from(code - 151),
        135 => 13006,
        192 => 60218,
        _ => 60119,
    }
}

/// 所有提示从当前语言编号表读取。
fn notice(assets: &Assets, modal: &mut Option<Modal>, key: i32) -> Result<()> {
    let message = assets.strings.getStr(key)?.to_owned();
    *modal = Some(Modal::Notice { message });
    Ok(())
}

impl GameUi {
    /// 436E80 → 962C70。来自频道的结算通知不依赖拍卖窗当前是否展开。
    pub(crate) fn auction_result(&mut self, assets: &Assets, body: &[u8]) -> Result<()> {
        let result = AuctionResult::parse(body)?;
        let catalog = assets.equipped_catalog()?;
        let slot = catalog.0.get(&result.item).map(|item| item.slot);
        let name = catalog
            .item_info(&assets.pvf, result.item)
            .and_then(|fields| item_info::instance_name(assets, &fields, slot, 0))
            .unwrap_or_default();
        let text = assets
            .strings
            .getStr(60086 + i32::from(result.kind))?
            .replace("%s", &name);
        self.chatting
            .system_notice_color(31, text, Some(0xff0061ff_u32.to_le_bytes()));
        self.update_mail_count(result.mail_count);
        Ok(())
    }

    /// 通知 197 不进入同号的条件查询请求。
    pub(crate) fn auction_service(&mut self, assets: &Assets, body: &[u8]) -> Result<()> {
        ensure!(matches!(body, [0] | [1]), "invalid auction service state");
        let enabled = body == [1];
        self.auction.enabled = enabled;
        self.chatting.system_notice_color(
            31,
            assets
                .strings
                .getStr(if enabled { 42128 } else { 42129 })?
                .to_owned(),
            Some(0xff3232ffu32.to_le_bytes()),
        );
        if !enabled {
            self.close_auction()?;
        }
        Ok(())
    }
    /// 961130 按当前服务状态放行按键 58 和菜单命令。
    pub(crate) fn toggle_auction(
        &mut self,
        assets: &Assets,
        modal: &mut Option<Modal>,
    ) -> Result<()> {
        if self.manager.find(MAIN).is_some() {
            return self.close_auction();
        }
        if !self.auction.enabled {
            return notice(assets, modal, 42129);
        }
        self.close_npc()?;
        self.close_storage()?;
        self.auction.reset();
        if self.auction.directory.is_none() {
            self.auction.directory = Some(Arc::new(Directory::load(assets)?));
        }
        self.manager.open(MAIN, [30, 120])?;
        Ok(())
    }
    /// 主窗关闭或被同侧窗口替换时，回收子窗，撤销未发出的命令。
    pub(crate) fn close_auction(&mut self) -> Result<()> {
        if self.manager.find(MAIN).is_none() && self.auction_popup().is_none() {
            self.auction.reset();
            return Ok(());
        }
        if self
            .inventory
            .stack_number
            .as_ref()
            .is_some_and(|entry| matches!(entry.action, StackAction::Auction(_)))
        {
            self.inventory.stack_number = None;
        }
        for kind in [WARNING, BUY, BID, REGISTER, MAIN] {
            if let Some(h) = self.manager.find(kind) {
                self.manager.close(h)?;
            }
        }
        self.manager.proc();
        self.auction.reset();
        Ok(())
    }
    /// 关闭主窗后不能让已脱离主窗的价格弹框继续受理输入。
    pub(super) fn sync_auction(&mut self) -> Result<()> {
        if self.manager.find(MAIN).is_none()
            && (self.auction_popup().is_some()
                || self.auction.pending.is_some()
                || !self.auction.rows.is_empty())
        {
            self.close_auction()?;
        }
        Ok(())
    }
    /// 关闭竞拍、撤单或上架弹窗时不关闭拍卖主窗。
    fn close_auction_popup(&mut self) -> Result<()> {
        if let Some(kind) = self.auction_popup() {
            self.manager.close_popup_type(match kind {
                Popup(id) => id,
                _ => unreachable!(),
            })?;
            self.manager.proc();
            if kind == REGISTER {
                self.auction.registry = Default::default();
                if let Some(window) = self.manager.find(MAIN) {
                    self.manager.raise(window)?;
                    self.manager.focus(window)?;
                }
            }
            self.auction.confirm = None;
            self.auction.bid.clear();
        }
        Ok(())
    }
    /// 弹窗顺序由确认、输入、登记依次向下查询。
    fn auction_popup(&self) -> Option<WindowKind> {
        [WARNING, BUY, BID, REGISTER]
            .into_iter()
            .find(|&k| self.manager.find(k).is_some())
    }
    /// 物品栏必须能接收拖放，只有购买、竞价和警告层独占输入。
    pub(crate) fn auction_modal(&self) -> bool {
        matches!(self.auction_popup(), Some(BID | BUY | WARNING))
    }
    /// 输入价格或确认时仍允许角色松键，禁止新的移动或道具快捷键穿透。
    pub(crate) fn auction_dialog(&self) -> bool {
        self.auction_popup().is_some() || self.auction.row_mode == RowMode::Menu
    }
    /// 升级或过图期间只发布仍属于已打开窗口的请求。
    pub(crate) fn take_auction_request(&mut self) -> Option<Request> {
        self.manager.find(MAIN)?;
        let req = self.auction.queued.take()?;
        self.auction.pending = Some(req.clone());
        Some(req)
    }
    /// 数量框完成后重查背包，保存实例快照并向服务器询价。
    pub(super) fn auction_item(&mut self, source: ItemAddress, count: u32) -> Result<()> {
        if self.manager.find(REGISTER).is_none() {
            return Ok(());
        }
        let Some(item) = self
            .data
            .inventory
            .item(source.space, source.slot)
            .filter(|i| i.id == source.id)
            .cloned()
        else {
            return Ok(());
        };
        self.auction
            .queue(Request::Average(item.id, item.attribute & 31));
        self.auction.registry = Registry {
            source: Some(source),
            item: Some(item),
            count,
            ..Default::default()
        };
        Ok(())
    }
    /// 按原物品栏空间和可交易规则过滤拖入或右键选择的物品。
    fn select_auction_item(
        &mut self,
        assets: &Assets,
        source: ItemAddress,
        pointer: [i32; 2],
        modal: &mut Option<Modal>,
    ) -> Result<()> {
        let catalog = assets.equipped_catalog()?;
        if let Some(item) = self
            .data
            .inventory
            .item(source.space, source.slot)
            .filter(|i| i.id == source.id && i.id != 0)
            && matches!(source.space, 0 | 1 | 7)
            && self.data.item_lock(source.space, source.slot).is_none()
            && let Ok(dst) = dnf_game::inventory::destination(catalog, &assets.pvf, source.id)
            && dst.accepts(source.space, source.slot)
            && !(source.space == 0 && dst.slots.start == 105)
            && let info = catalog.item_info(&assets.pvf, item.id)?
            && dnf_game::inventory::transferable(&info, item)
        {
            if self.data.premium_seconds(29) == 0 && dnf_pvf::auction::requires_coupon(&info) {
                return notice(assets, modal, 60114);
            }
            // 966A82 直接归还 4332，966AAA 拒绝目录没有物品键的实例。
            if item.id == 4332 {
                return Ok(());
            }
            if self
                .auction
                .directory
                .as_ref()
                .is_none_or(|dir| !dir.items.can_list(item.id))
            {
                return notice(assets, modal, 60142);
            }
            if dst.stackable && item.additional > 1 {
                self.inventory.stack_number = Some(CNRDStackNumberSet {
                    action: StackAction::Auction(source),
                    pointer,
                    maximum: item.additional,
                    text: item.additional.to_string(),
                });
            } else {
                self.auction_item(source, 1)?;
            }
        } else {
            notice(assets, modal, 60110)?;
        }
        Ok(())
    }
    /// 登记页只在临时容器隐藏已选择的份数，频道没有确认时不能改写库存。
    pub(super) fn reserved_auction_item(
        &self,
        assets: &Assets,
    ) -> Result<Option<(ItemAddress, u32)>> {
        let draft = &self.auction.registry;
        let Some(source) = draft
            .source
            .filter(|_| self.manager.find(REGISTER).is_some())
        else {
            return Ok(None);
        };
        let Some(item) = self
            .data
            .inventory
            .item(source.space, source.slot)
            .filter(|i| Some(*i) == draft.item.as_ref())
        else {
            return Ok(None);
        };
        let remaining = if assets
            .equipped_catalog()?
            .1
            .stackables
            .contains_key(&source.id)
        {
            item.additional.saturating_sub(draft.count)
        } else {
            0
        };
        Ok(Some((source, remaining)))
    }

    /// 只按返回请求更新当前窗口。离开、关闭或取消后，迟到的均价不能覆盖下一次登记。
    pub(crate) fn auction_reply(
        &mut self,
        assets: &Assets,
        request: Request,
        result: Result<Reply, u8>,
        modal: &mut Option<Modal>,
    ) -> Result<Option<Request>> {
        if self.manager.find(MAIN).is_none() || self.auction.pending.as_ref() != Some(&request) {
            return Ok(None);
        }
        self.auction.pending = None;
        let reply = match result {
            Ok(reply) => reply,
            Err(code) => {
                self.auction.previous_batch = false;
                let key = error_text(code, self.data.premium_seconds(29) > 0);
                notice(assets, modal, key)?;
                if matches!(code, 148 | 155)
                    && matches!(request, Request::Bid(..) | Request::Cancel(_))
                {
                    self.auction.switch(self.auction.page);
                }
                return Ok(self.take_auction_request());
            }
        };
        match (request, reply) {
            (Request::Average(id, enhance), Reply::Average(value)) => {
                let draft = &mut self.auction.registry;
                if draft
                    .item
                    .as_ref()
                    .is_some_and(|i| i.id == id && i.attribute & 31 == enhance)
                {
                    draft.suggest(value);
                }
            }
            (request, Reply::Rows { total, rows }) => {
                let dir = self
                    .auction
                    .directory
                    .as_ref()
                    .context("missing auction catalog")?;
                self.auction.rows = rows
                    .into_iter()
                    .map(|r| Preview::load(assets, dir, r))
                    .collect::<Result<_>>()?;
                self.auction.total = total;
                self.auction.row_mode = RowMode::Normal;
                self.auction.start = 0;
                self.auction.order.clear();
                self.auction.selected = None;
                if let Request::Search(search) = request {
                    if self.auction.rows.is_empty() && search.offset > 0 && total > 0 {
                        let offset = (total - 1) / PAGE_SIZE as u32 * PAGE_SIZE as u32;
                        self.auction
                            .queue(Request::Search(Search { offset, ..search }));
                    } else {
                        if std::mem::take(&mut self.auction.previous_batch) {
                            self.auction.start = self.auction.rows.len().saturating_sub(1)
                                / ROWS_PER_PAGE
                                * ROWS_PER_PAGE;
                        }
                        self.auction.search = Some(search);
                        if total == 0 {
                            notice(assets, modal, 60102)?;
                        }
                    }
                }
            }
            (request, Reply::Done) => {
                self.close_auction_popup()?;
                let (key, page) = match request {
                    Request::Register(_) => (60083, Page::Mine),
                    Request::Cancel(_) => (60084, Page::Mine),
                    Request::Bid(..) => (60085, self.auction.page),
                    _ => anyhow::bail!("unexpected auction acknowledgement"),
                };
                notice(assets, modal, key)?;
                self.auction.switch(page);
            }
            _ => anyhow::bail!("unexpected auction response"),
        }
        Ok(self.take_auction_request())
    }

    /// 竞拍和一口价共用本人、金额与最新余额检查，实际结算仍在频道事务中完成。
    fn auction_purchase(
        &mut self,
        assets: &Assets,
        modal: &mut Option<Modal>,
        buyout: bool,
        pointer: [i32; 2],
    ) -> Result<()> {
        let Some(p) = self.auction.selected() else {
            return Ok(());
        };
        let amount = if buyout {
            p.row.buyout
        } else {
            self.auction.bid.parse().unwrap_or(0)
        };
        let balance = self.data.inventory.currency(0).unwrap_or_default();
        let error = if amount == 0 || amount > i32::MAX as u32 {
            Some(60167)
        } else if amount > balance {
            Some(60168)
        } else if !buyout && amount < p.row.price {
            Some(60169)
        } else if !buyout && amount != p.row.buyout && amount < next_bid(p.row.price) {
            Some(60170)
        } else if amount > p.row.buyout {
            Some(60171)
        } else {
            None
        };
        if let Some(key) = error {
            let n = if key == 60168 {
                amount.saturating_sub(balance)
            } else {
                5
            };
            *modal = Some(Modal::Notice {
                message: assets
                    .strings
                    .getStr(key)?
                    .replace("%d", &n.to_string())
                    .replace("%%", "%"),
            });
            return Ok(());
        }
        let id = p.row.id;
        let high = p.high(amount);
        let action = if buyout {
            Confirmation::Buy(id, amount, p.name.clone())
        } else {
            Confirmation::Bid(id, amount)
        };
        self.close_auction_popup()?;
        if high || buyout {
            self.auction.confirm = Some(action);
            self.manager
                .open(if high { WARNING } else { BUY }, pointer)?;
        } else {
            self.auction.queue(Request::Bid(id, amount));
        }
        Ok(())
    }

    /// A39F00 的高价一口价需继续打开普通购买确认，警告本身不提交购买。
    fn confirm_auction(
        &mut self,
        assets: &Assets,
        modal: &mut Option<Modal>,
        pointer: [i32; 2],
    ) -> Result<()> {
        let Some(kind) = self.auction_popup() else {
            return Ok(());
        };
        match kind {
            REGISTER => {
                let draft = &self.auction.registry;
                if draft.item.is_none() || draft.average.is_none() {
                    return Ok(());
                }
                match draft.registration() {
                    Err(key) => notice(assets, modal, key)?,
                    Ok(r) => {
                        let slot = u16::from(r.slot);
                        if self.data.inventory.item(r.space, slot) != draft.item.as_ref()
                            || self.data.item_lock(r.space, slot).is_some()
                        {
                            notice(assets, modal, 60113)?;
                        } else if self.data.inventory.currency(0).unwrap_or_default() < DEPOSIT {
                            notice(assets, modal, 60112)?;
                        } else {
                            self.auction.queue(Request::Register(r));
                        }
                    }
                }
            }
            BID => self.auction_purchase(assets, modal, false, pointer)?,
            BUY | WARNING => {
                let Some(action) = self.auction.confirm.take() else {
                    return Ok(());
                };
                self.close_auction_popup()?;
                match action {
                    Confirmation::Buy(..) if kind == WARNING => {
                        self.auction.confirm = Some(action);
                        self.manager.open(BUY, pointer)?;
                    }
                    Confirmation::Bid(id, amount) | Confirmation::Buy(id, amount, _) => {
                        self.auction.queue(Request::Bid(id, amount))
                    }
                    Confirmation::Cancel(id) => self.auction.queue(Request::Cancel(id)),
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Esc、回车与对话框按钮走相同的关闭及确认路径。
    pub(crate) fn auction_key(&mut self, key: &str, scene: &mut Scene) -> Result<bool> {
        if self.manager.find(MAIN).is_none() {
            return Ok(false);
        }
        if let Some(popup) = self.auction_popup() {
            match key {
                "Escape" => self.close_auction_popup()?,
                "Enter" if !scene.is_editing() => {
                    let control = scene.find("game-window:auction:ok")?;
                    scene.emit(control.index(), EventKind::Clicked);
                }
                _ => return Ok(popup != REGISTER && !scene.is_editing()),
            }
            return Ok(true);
        }
        if key == "Escape" && self.auction.row_mode != RowMode::Normal {
            self.auction.row_mode = RowMode::Normal;
            return Ok(true);
        }
        if self.auction.row_mode == RowMode::Menu {
            return Ok(true);
        }
        if key == "Escape" && self.manager.find(MAIN) == self.manager.top() {
            self.close_auction()?;
            return Ok(true);
        }
        Ok(false)
    }

    /// 搜索页的六十条为一次网络结果，翻过本批后重新提交同一套条件。
    fn auction_page(&mut self, next: bool) {
        let a = &mut self.auction;
        let first = a.page_begin();
        a.selected = None;
        if next && first + ROWS_PER_PAGE < a.rows.len() {
            a.start = first + ROWS_PER_PAGE;
            return;
        }
        if !next && first > 0 {
            a.start = first - ROWS_PER_PAGE;
            return;
        }
        if a.page != Page::Search {
            return;
        }
        let Some(mut q) = a.search.clone() else {
            return;
        };
        if next && q.offset.saturating_add(PAGE_SIZE as u32) < a.total {
            q.offset += PAGE_SIZE as u32;
        } else if !next && q.offset > 0 {
            q.offset = q.offset.saturating_sub(PAGE_SIZE as u32);
        } else {
            return;
        }
        a.previous_batch = !next;
        a.queue(Request::Search(q));
    }

    /// 页面选择、按钮和编辑框事件按真实窗口代际匹配，物品拖入事件归属抓取时的物品栏。
    pub(crate) fn auction_events(
        &mut self,
        assets: &Assets,
        scene: &mut Scene,
        events: &[UiEvent],
        modal: &mut Option<Modal>,
        player: &str,
    ) -> Result<bool> {
        if self.manager.find(MAIN).is_none() || events.is_empty() {
            return Ok(false);
        }
        let pointer = scene.pointer.unwrap_or_default();
        let popup = self.auction_popup();
        let kind = popup.unwrap_or(MAIN);
        let handle = self.manager.find(kind).context("missing auction window")?;
        if self.auction.row_mode == RowMode::Menu {
            self.auction_menu_events(assets, scene, events, modal, player)?;
            return Ok(true);
        }
        let mut handled = false;
        for e in events {
            if kind == REGISTER {
                let source = match e.kind {
                    EventKind::ItemDropped {
                        source,
                        destination,
                    } if destination.space == super::emblem::TEMP_SPACE => Some(source),
                    EventKind::ItemRightClicked(source) if matches!(source.space, 0 | 1 | 7) => {
                        Some(source)
                    }
                    EventKind::ItemDiscarded(_) | EventKind::ItemDropped { .. } => return Ok(true),
                    _ => None,
                };
                if let Some(source) = source {
                    self.select_auction_item(
                        assets,
                        source,
                        scene.pointer.unwrap_or_default(),
                        modal,
                    )?;
                    return Ok(true);
                }
            }
            let Some(action) = e.name.strip_prefix("game-window:auction:") else {
                continue;
            };
            handled = true;
            if e.window_generation != Some(handle.generation) {
                continue;
            }
            match &e.kind {
                EventKind::Focus(active) if matches!(action, "opening" | "instant") => {
                    let field = usize::from(action == "instant");
                    let focus = &mut self.auction.registry.focused_price;
                    if *active {
                        *focus = Some(field);
                    } else if *focus == Some(field) {
                        *focus = None;
                    }
                    continue;
                }
                EventKind::WindowMoved(p) => {
                    self.manager.move_window(handle, *p)?;
                    continue;
                }
                EventKind::WindowActivated { raise } => {
                    self.manager.focus(handle)?;
                    if *raise {
                        self.manager.raise(handle)?;
                    }
                    continue;
                }
                EventKind::TextChanged(text) | EventKind::Submitted(text) => {
                    let f = &mut self.auction.conditions;
                    let dest = match action {
                        "name" => &mut f.name,
                        "min" => &mut f.level[0],
                        "max" => &mut f.level[1],
                        "reinforce" => &mut f.enhance[0],
                        "reinforce-max" => &mut f.enhance[1],
                        "opening" => &mut self.auction.registry.prices[0],
                        "instant" => &mut self.auction.registry.prices[1],
                        "amount" => &mut self.auction.bid,
                        _ => continue,
                    };
                    dest.clone_from(text);
                    if !matches!(e.kind, EventKind::Submitted(_)) {
                        continue;
                    }
                }
                EventKind::Selection(index) => {
                    if let Some(d) = action.strip_prefix("category:") {
                        self.auction.conditions.select(d.parse()?, *index);
                    } else if action == "rarity" {
                        self.auction.conditions.rarity_chosen = true;
                        self.auction.conditions.rarity = (*index > 0).then(|| (*index - 1) as u8);
                    }
                    continue;
                }
                EventKind::ValueChanged(v) if action == "scroll" => {
                    self.auction.start =
                        self.auction.page_begin() + (*v as usize).min(self.auction.scroll_max());
                    continue;
                }
                EventKind::Clicked => {}
                _ => continue,
            }
            let action = if matches!(e.kind, EventKind::Submitted(_)) {
                if popup.is_some() { "ok" } else { "search" }
            } else {
                action
            };
            if popup.is_some() {
                match action {
                    "ok" => self.confirm_auction(assets, modal, pointer)?,
                    "remove" => self.auction.registry = Default::default(),
                    "dismiss" | "cancel" => self.close_auction_popup()?,
                    _ => continue,
                }
                return Ok(true);
            }
            match action {
                "close" | "exit" => self.close_auction()?,
                "tab:0" if self.auction.page != Page::Search => self.auction.switch(Page::Search),
                "tab:1" if self.auction.page == Page::Search => self.auction.switch(Page::Bids),
                "mine" => self.auction.switch(Page::Mine),
                "bids" => self.auction.switch(Page::Bids),
                "search" => {
                    if self.auction.pending.is_some() || self.auction.queued.is_some() {
                        continue;
                    }
                    self.auction.clear_results();
                    self.auction.search = None;
                    let dir = self
                        .auction
                        .directory
                        .as_ref()
                        .context("auction directory")?;
                    match self.auction.conditions.search(dir) {
                        Ok(query) => self.auction.queue(Request::Search(query)),
                        Err(code) => notice(assets, modal, code)?,
                    }
                }
                "reset" => self.auction.conditions = Default::default(),
                "prev" | "next" => self.auction_page(action == "next"),
                "action:0" => {
                    self.auction.row_mode = RowMode::Normal;
                    self.manager.open(Resident(0), [334, 40])?;
                    self.manager.open(REGISTER, [61, 170])?;
                    self.auction.registry = Default::default();
                }
                "action:1" if self.auction.page == Page::Search => {
                    self.auction.row_mode = RowMode::Bid;
                }
                "action:2" if self.auction.page != Page::Mine => {
                    self.auction.row_mode = RowMode::Buy;
                }
                "withdraw" if self.auction.page == Page::Mine => {
                    self.auction.row_mode = RowMode::Withdraw;
                }
                key if key.starts_with("column:") => self.auction.sort(key[7..].parse()?),
                key if key.starts_with("row:") => {
                    let id = key[4..].parse()?;
                    self.auction_row_click(id, pointer, assets, modal, player)?;
                }
                _ => continue,
            }
            return Ok(true);
        }
        Ok(handled || self.auction_modal())
    }
}
