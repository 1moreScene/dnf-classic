//! A6E81A 进入赛丽亚商城，使用 NewCashShop 的货号顺序及 EQU 价格，不发送本地报价。
use crate::global::window::SetEnableControl;
use super::item_info::CashSlot;
use super::{GameUi, avatar_ability::option_name, item_inventory::item_icon, mail::editor, window};
use crate::{
    assets::Assets,
    characters::Modal,
    font::Font,
    layout,
    scene::{ControlId, EventKind, Item, Scene, UiEvent},
};
use anyhow::{Context, Result};
use dnf_game::inventory::{
    self,
    cash_shop::{Grant, cargo_offer, expand_package, is_cargo_upgrade, quote},
};
use dnf_protocol::Character;
use dnf_protocol::cash_shop::{CashSelection, Purchase, PurchaseReply};
use dnf_pvf::equipment::JOBS;
use dnf_pvf::{
    cash_shop::{CashGoods, CashShopRules, Category},
    ui::{
        Control, Parameters,
        parameters::{Button, ComboBox, ListBox},
    },
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
mod checkout;
mod preview;

const TAG: &str = "interface/cashshop/cs_eventtag.img";
// EBF630 的词条、EQU 部位与 EBF680 的职业表。
const PARTS: [u8; 10] = [3, 4, 1, 0, 2, 6, 7, 5, 8, 9];
const SUBTABS: [&[i32]; 4] = [
    &[
        23028, 23029, 23030, 23031, 23032, 23033, 23034, 23035, 23036, 23037,
    ],
    &[23058, 23059, 23089],
    &[23056, 23057],
    &[],
];

/// 按 EQU 槽号反查商城装扮页签的部位短名，供穿戴格共用同一编号词条。
pub(super) fn part_string_id(slot: u8) -> Result<i32> {
    let index = PARTS
        .iter()
        .position(|&part| part == slot)
        .context("unknown avatar part")?;
    Ok(SUBTABS[0][index])
}

pub(super) const SHOP: &str = "interface/cashshop/newcashshop.img";
const CHECKOUT: &str = "interface/cashshop/cs_buywindow.img";
const PAGE: usize = 8;

#[derive(Clone, Debug)]
pub(super) struct Shop {
    rules: Arc<CashShopRules>,
    goods: Vec<u32>,
    periods: BTreeMap<u32, Vec<u32>>,
    packages: BTreeMap<u32, Vec<u32>>,
    cargo_offer: Option<(u32, u32)>,
    scroll: usize,
    tab: usize,
    sub: usize,
    job: u8,
    sort: usize,
    hover: Option<usize>,
    choices: Vec<(usize, u32)>,
    choice_page: Option<usize>,
    preview: preview::FittingRoom,
    page: usize,
    basket: Vec<CashSelection>,
    confirm_lethe: bool,
    order: Option<Purchase>,
    from_basket: bool,
    current: usize,
    busy: bool,
}

/// 图片按钮保持帧序，禁用时不允许继续发送操作。
fn button(
    scene: &mut Scene,
    assets: &mut Assets,
    key: &str,
    xy: [i32; 2],
    path: &str,
    n: i32,
    disabled: bool,
) -> Result<()> {
    let id = scene.add_control(
        Control::new(
            key,
            xy,
            Parameters::Button(Button {
                path: path.into(),
                frames: [n, n + 1, n + 2, n + 3],
            }),
        )?,
        assets,
    )?;
    SetEnableControl(scene, id, !(disabled))
}

/// EBF5F0 的八个商品位，菜单起点由 A8A5D8 和 A8A5E2 给出。
fn card(i: usize) -> [i32; 2] {
    [12 + 193 * (i % 2) as i32, 150 + 80 * (i / 2) as i32]
}

/// 仅在进入或离开卡片时改变菜单，允许指针移到超出卡片边缘的按钮上。
fn hit([px, py]: [i32; 2], [x, y, w, h]: [i32; 4]) -> bool {
    (x..x + w).contains(&px) && (y..y + h).contains(&py)
}

/// 共享原数值组绘制商品图标上的堆叠数量。
fn count(
    scene: &mut Scene,
    assets: &mut Assets,
    key: &str,
    [x, y]: [i32; 2],
    n: u32,
) -> Result<()> {
    if n > 1 {
        let spec = super::item_info::IconDecoration::count_spec(n, None)?;
        scene.add_control(
            Control::new(key, [x + 27, y + 1], Parameters::NumberSet(spec))?,
            assets,
        )?;
    }
    Ok(())
}

/// 原生组合框同一处处理未选提示、禁用项和下拉列表。
fn combo(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    key: &str,
    [x, y, width]: [i32; 3],
    choices: Vec<String>,
    selection: Option<usize>,
    prompt: &str,
) -> Result<()> {
    let id = scene.add_control(
        Control::new(
            key,
            [x, y],
            Parameters::BasicComboBox(ComboBox {
                list: ListBox {
                    width,
                    rows: 9,
                    alignment: 0,
                    scroll_bar: true,
                    selection: selection.map_or(-1, |v| v as i32),
                },
                editable: false,
                max_units: 30,
            }),
        )?,
        assets,
    )?;
    let empty = choices.is_empty();
    scene.set_items(
        id,
        choices
            .into_iter()
            .enumerate()
            .map(|(i, text)| Item {
                text,
                value: i as i64,
                enabled: true,
            })
            .collect(),
    )?;
    scene.set_text(id, prompt, font)?;
    SetEnableControl(scene, id, !(empty))
}

/// 按字体实测长度裁剪并对齐卡片、金额与页码。
fn label(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    key: &str,
    value: String,
    [x, y, w]: [i32; 3],
    align: i32,
) -> Result<()> {
    // 保留完整商品名，交给公共单行文字控件绘制超宽省略号。
    let left = x + (w - font.width(&value)?).max(0) * align / 2;
    layout::text(scene, assets, font, key, &value, [left, y, w, 13], [255; 4])?;
    Ok(())
}

/// 250 与 251 使用套装后缀，单件省略后缀。
fn quantity(assets: &Assets, n: u32) -> Result<String> {
    Ok(assets
        .strings
        .getStr(250)?
        .replace("%d", &n.to_string())
        .replace(
            "%s",
            if n > 1 {
                assets.strings.getStr(251)?
            } else {
                ""
            },
        ))
}

/// 商品卡、结算和 42 号说明共用 EQU/STK 名称及 Citris 商城译文。
pub(super) fn product_name(assets: &Assets, item: u32) -> Result<String> {
    if item == 1 {
        return Ok(assets.strings.getStr(23058)?.to_owned());
    }
    let catalog = assets.equipped_catalog()?;
    if let Some(raw) = catalog
        .0
        .get(&item)
        .and_then(|e| e.name.as_ref())
        .or_else(|| catalog.1.stackables.get(&item).and_then(|e| e.name.as_ref()))
        && let Some(text) = assets.optional_script_text(raw)?
    {
        return Ok(assets
            .shop_language()?
            .lookup(&text)
            .unwrap_or_else(|| text.trim().to_owned()));
    }
    Ok(String::new())
}

/// 特殊权益可能没有 STK 图标，不能以任意物品填补。
fn icon(scene: &mut Scene, assets: &mut Assets, key: &str, item: u32, pos: [i32; 2]) -> Result<()> {
    if assets.equipped_catalog()?.icon(item).is_ok() {
        item_icon(scene, assets, key, item, pos)?;
    }
    Ok(())
}

impl Shop {
    /// A8A850 按角色当前档位筛掉旧档和跨档工具，普通商品不受金库影响。
    fn available(&self, id: u32) -> bool {
        let g = &self.rules.goods[&id];
        !is_cargo_upgrade(g) || (g.count == 1 && self.cargo_offer == Some((id, g.item)))
    }

    /// A90190、A9075F 的分类索引。装扮以物品合并不同期限，价格仍从各自货号读取。
    fn list(&mut self, assets: &Assets) -> Result<()> {
        let catalog = assets.equipped_catalog()?;
        self.page = 0;
        self.hover = None;
        self.goods.clear();
        if self.tab == 3 {
            self.goods.extend(
                self.rules
                    .order
                    .iter()
                    .rev()
                    .filter(|id| self.packages.contains_key(id)),
            );
            return Ok(());
        }
        let mut seen = BTreeSet::new();
        for &id in &self.rules.order {
            let g = &self.rules.goods[&id];
            if g.sticker == 99 {
                continue;
            }
            let show = match (self.tab, self.sub, g.category) {
                (0, part, Category::Avatar) => {
                    self.periods.contains_key(&g.item)
                        && catalog.0.get(&g.item).is_some_and(|e| {
                            e.allows_job(self.job)
                                && if part == 9 {
                                    e.clear_avatar()
                                } else {
                                    e.slot == PARTS[part] && !e.clear_avatar()
                                }
                        })
                        && seen.insert(g.item)
                }
                // 本版单枚是倒计时专用行，普通商城仅列套装。
                (1, 0, Category::Coin) => Some(id) != self.rules.countdown,
                (1, 1, Category::Item) if is_cargo_upgrade(g) => self.available(id),
                (1, 1, Category::Item) => {
                    g.item != 821
                        && (inventory::cargo_reward_capacity(g.item).is_some()
                            || inventory::destination(catalog, &assets.pvf, g.item).is_ok())
                }
                (1, 2, Category::Premium) => true,
                (2, 0, Category::Creature) => (63000..=63499).contains(&g.item),
                (2, 1, Category::Creature) => (24..=26).contains(&g.item),
                _ => false,
            };
            if show {
                let key = if self.tab == 0 {
                    self.periods[&g.item][0]
                } else {
                    id
                };
                if quote(catalog, &self.rules.goods[&key]).is_some() {
                    self.goods.push(key);
                }
            }
        }
        if self.tab == 0 {
            match self.sort {
                2 | 3 => self
                    .goods
                    .sort_by_key(|id| catalog.0[&self.rules.goods[id].item].minimum_level),
                4 | 5 => {
                    let mut names = BTreeMap::new();
                    for &id in &self.goods {
                        names.insert(
                            id,
                            product_name(assets, self.rules.goods[&id].item)?,
                        );
                    }
                    self.goods.sort_by(|a, b| names[a].cmp(&names[b]));
                }
                _ => {}
            }
            if matches!(self.sort, 0 | 2 | 5) {
                self.goods.reverse();
            }
        } else if self.tab == 2 || self.sub != 0 {
            self.goods.reverse();
        }
        Ok(())
    }

    /// 尚无专用发放链的商品仅展示，所有入口均在构造订单前复核。
    fn supported(&self, assets: &Assets, g: &CashGoods) -> Result<bool> {
        Ok((g.category != Category::Premium
            || assets
                .equipped_catalog()?
                .1
                .premium
                .contract(g.item)
                .is_some()
            || g.item == dnf_pvf::equipment::LETHE_CONFIRM)
            && (g.category != Category::Creature
                || inventory::destination(assets.equipped_catalog()?, &assets.pvf, g.item).is_ok()))
    }
    /// 购物篮与单个商品的确认窗共用收件人和选择属性。
    fn review(&mut self, selections: Vec<CashSelection>, gift: bool, from_basket: bool) {
        if selections.is_empty() {
            return;
        }
        self.confirm_lethe = false;
        self.current = 0;
        self.choice_page = None;
        self.choices.clear();
        self.order = Some(Purchase {
            recipient: gift.then(String::new),
            selections,
        });
        self.from_basket = from_basket;
    }
}

impl GameUi {
    /// A90FA6..A90FE3 从原商品目录移出末件复活币，首次入场和首次开商城共用一次解析。
    pub(crate) fn load_cash_rules(&mut self, assets: &Assets) -> Result<Arc<CashShopRules>> {
        if let Some(rules) = &self.cash_rules {
            return Ok(rules.clone());
        }
        let rules = Arc::new(CashShopRules::load(&assets.pvf)?);
        self.cash_rules = Some(rules.clone());
        Ok(rules)
    }

    /// 94E75C、94E787 和 AA02CB 共用主背包槽 1、当前点券和折扣活动未启用时的实际售价。
    pub(crate) fn countdown_cera(&self) -> Option<(u32, u32)> {
        let (_, price) = self.cash_rules.as_ref()?.countdown_coin()?;
        let balance = self.data.cera?;
        (self.data.inventory.currency(1)? == 0 && balance >= price).then_some((balance, price))
    }

    /// 确认和提交对照同一笔货号与价格，其他途径先取得复活币后不再发购买请求。
    pub(crate) fn countdown_offer(&self) -> Option<(u32, u32)> {
        self.countdown_cera()?;
        self.cash_rules.as_ref()?.countdown_coin()
    }

    /// 商城接管鼠标和键盘，避免点击穿透至赛丽亚和主界面。
    pub(crate) fn cash_open(&self) -> bool {
        self.npc.cash.is_some()
    }

    /// 预先建立期限表和角色可用礼包，不在指针移动时解析整张 PVF。
    pub(super) fn open_cash_shop(&mut self, assets: &Assets, job: u8) -> Result<()> {
        let rules = self.load_cash_rules(assets)?;
        let catalog = assets.equipped_catalog()?;
        let mut periods = BTreeMap::<u32, Vec<u32>>::new();
        let mut packages = BTreeMap::new();
        assets.shop_language()?;
        for &id in &rules.order {
            let g = &rules.goods[&id];
            if g.sticker == 99 || quote(catalog, g).is_none() {
                continue;
            }
            match g.category {
                Category::Avatar => periods.entry(g.item).or_default().push(id),
                Category::Package => {
                    let mut grants = vec![];
                    let base = Grant {
                        id: g.item,
                        count: g.count,
                        days: 0,
                    };
                    if expand_package(
                        &assets.pvf,
                        catalog,
                        base,
                        &mut vec![],
                        &mut CashSelection::normal(id),
                        &mut grants,
                    )
                    .is_err()
                    {
                        continue;
                    }
                    let mut parts = Vec::new();
                    for grant in grants {
                        if catalog.0.get(&grant.id).is_some_and(|e| e.avatar.is_some())
                            && !parts.contains(&grant.id)
                        {
                            parts.push(grant.id);
                        }
                    }
                    let fields = catalog.item_info(&assets.pvf, g.item)?;
                    let jobs = fields.args("[suitable job]");
                    let allowed = if jobs.is_empty() {
                        parts.iter().all(|id| catalog.0[id].allows_job(job))
                    } else {
                        jobs.iter()
                            .any(|j| j == "[all]" || Some(&j.as_str()) == JOBS.get(job as usize))
                    };
                    if allowed {
                        packages.insert(id, parts);
                    }
                }
                _ => {}
            }
        }
        let mut w = Shop {
            rules,
            periods,
            packages,
            cargo_offer: cargo_offer(self.data.inventory.cargo_capacity),
            scroll: 0,
            goods: vec![],
            tab: 1,
            sub: 0,
            job,
            sort: 0,
            hover: None,
            preview: preview::FittingRoom::new(job),
            choices: vec![],
            choice_page: None,
            page: 0,
            basket: vec![],
            confirm_lethe: false,
            order: None,
            from_basket: false,
            current: 0,
            busy: false,
        };
        w.list(assets)?;
        self.npc.cash = Some(w);
        Ok(())
    }

    /// A27B03 → A92830 从金库进入商城，仍须经过道具目录和普通结算确认。
    pub(super) fn open_cargo_upgrade(&mut self, assets: &Assets, job: u8) -> Result<()> {
        if cargo_offer(self.data.inventory.cargo_capacity).is_none() {
            return Ok(());
        }
        self.open_cash_shop(assets, job)?;
        let w = self.npc.cash.as_mut().context("missing cash shop")?;
        w.sub = 1;
        w.list(assets)?;
        if let Some(&id) = w.goods.iter().find(|id| is_cargo_upgrade(&w.rules.goods[id])) {
            w.begin_order(assets, vec![CashSelection::normal(id)], false, false)?;
        }
        Ok(())
    }

    /// 13 或 66 改变容量时更新可售工具，旧订单不自动换成下一档价格。
    pub(crate) fn refresh_cash_cargo(&mut self, assets: &Assets) -> Result<()> {
        let Some(w) = &mut self.npc.cash else {
            return Ok(());
        };
        w.cargo_offer = cargo_offer(self.data.inventory.cargo_capacity);
        w.basket
            .retain(|s| !is_cargo_upgrade(&w.rules.goods[&s.goods]));
        if !w.busy
            && w.order.as_ref().is_some_and(|order| {
                order.selections.iter().any(|s| !w.available(s.goods))
            })
        {
            w.order = None;
            w.confirm_lethe = false;
        }
        if (w.tab, w.sub) == (1, 1) {
            w.list(assets)?;
        }
        Ok(())
    }

    /// 指针在菜单与卡片之间移动时维持同一商品，模态期间冻结底层。
    pub(crate) fn cash_hover(&mut self, scene: &Scene) -> bool {
        let Some(w) = &mut self.npc.cash else {
            return false;
        };
        if w.order.is_some() || scene.pressed.is_some() {
            return false;
        }
        let next = scene
            .pointer
            .filter(|_| scene.open_combo.is_none())
            .and_then(|pos| {
                if let Some(i) = w.hover {
                    let [x, y] = card(i);
                    if hit(pos, [x + 106, y + 29, 100, 59]) {
                        return Some(i);
                    }
                }
                (0..w.goods.len().saturating_sub(w.page * PAGE).min(PAGE)).find(|&i| {
                    let [x, y] = card(i);
                    hit(pos, [x, y, 191, 77])
                })
            });
        if next == w.hover {
            return false;
        }
        w.hover = next;
        true
    }

    /// 98C663..98C6AB 从技能栏定位优惠页上的契约。
    pub(super) fn open_skill_contract(
        &mut self,
        assets: &Assets,
        job: u8,
        item: u32,
    ) -> Result<()> {
        self.open_cash_shop(assets, job)?;
        let shop = self.npc.cash.as_mut().context("missing cash shop")?;
        shop.sub = 2;
        shop.list(assets)?;
        if let Some(i) = shop
            .goods
            .iter()
            .position(|id| shop.rules.goods[id].item == item)
        {
            shop.page = i / PAGE;
        } else {
            self.npc.cash = None;
        }
        Ok(())
    }

    /// A94370 → 951000 的 BF 分支会关闭 24 号窗，退出时一并清理金库关联的物品栏和输入。
    fn close_cash_shop(&mut self) -> Result<()> {
        self.close_storage()?;
        self.npc.cash = None;
        Ok(())
    }

    /// 结算发出前可取消，不允许丢弃飞行中的请求。
    pub(super) fn escape_cash(&mut self) -> Result<()> {
        if let Some(w) = &mut self.npc.cash
            && w.confirm_lethe
        {
            w.confirm_lethe = false;
            return Ok(());
        }
        if let Some(w) = &mut self.npc.cash
            && !w.busy
            && w.order.take().is_none()
        {
            self.close_cash_shop()?;
        }
        Ok(())
    }

    /// 只接受当前控件层的命令，结算层消费完输入后不再处理商城按钮。
    pub(crate) fn cash_events(
        &mut self,
        assets: &Assets,
        events: &[UiEvent],
        now: u64,
    ) -> Result<Option<Purchase>> {
        let Some(w) = &mut self.npc.cash else {
            return Ok(None);
        };
        if w.busy {
            return Ok(None);
        }
        if w.confirm_lethe {
            for event in events
                .iter()
                .filter(|e| matches!(e.kind, EventKind::Clicked))
            {
                match event.name.as_str() {
                    "dialog-ok" => {
                        w.confirm_lethe = false;
                        w.busy = true;
                        return Ok(w.order.clone());
                    }
                    "dialog-cancel" | "dialog-close" => {
                        w.confirm_lethe = false;
                        break;
                    }
                    _ => {}
                }
            }
            return Ok(None);
        }
        if w.order.is_some() {
            return w.order_events(assets, events);
        }
        for e in events {
            let Some(action) = e.name.strip_prefix("cash:") else {
                continue;
            };
            if let EventKind::Selection(n) = e.kind
                && (0..6).contains(&n)
            {
                match action {
                    "job" => {
                        w.job = n as u8;
                        w.preview.change_job(w.job);
                    }
                    "sort" => w.sort = n as usize,
                    _ => continue,
                }
                w.list(assets)?;
                break;
            }
            if !matches!(e.kind, EventKind::Clicked) {
                continue;
            }
            let (op, index) = action.split_once(':').unwrap_or((action, ""));
            let n = index.parse::<usize>().unwrap_or(usize::MAX);
            match op {
                "exit" => self.close_cash_shop()?,
                "tab" if n < SUBTABS.len() => {
                    if n == 0 && w.tab != 0 {
                        w.preview.start(now);
                    }
                    w.tab = n;
                    w.scroll = 0;
                    w.sub = 0;
                    w.list(assets)?;
                }
                "sub" if n < SUBTABS[w.tab].len() => {
                    w.scroll = 0;
                    w.sub = n;
                    w.list(assets)?;
                }
                "prev" => w.page = w.page.saturating_sub(1),
                "next" if (w.page + 1) * PAGE < w.goods.len() => w.page += 1,
                "remove" if n < w.basket.len() => {
                    w.basket.remove(n);
                }
                "reset" | "turn" | "recommend" | "preset" | "save" | "unequip" if w.tab == 0 => {
                    w.fitting_event(assets, op, n, now)?;
                }
                "up" => w.scroll = w.scroll.saturating_sub(1),
                "down" => w.scroll = (w.scroll + 1).min(w.max_scroll()),
                "all" | "send" => w.begin_order(assets, w.basket.clone(), op == "send", true)?,
                "add" | "buy" | "give" | "try" if n < PAGE => {
                    let Some(&id) = w.goods.get(w.page * PAGE + n) else {
                        continue;
                    };
                    let g = &w.rules.goods[&id];
                    if op == "try" && g.category == Category::Avatar {
                        let slot = assets.equipped_catalog()?.0[&g.item].slot;
                        w.preview.try_on(w.job, slot, g.item);
                        break;
                    }
                    if !w.available(id)
                        || !w.supported(assets, g)?
                        || op == "try"
                        || w.hover != Some(n)
                    {
                        continue;
                    }
                    let selection = CashSelection::normal(id);
                    if op != "add" {
                        w.begin_order(assets, vec![selection], op == "give", false)?;
                    } else if w.basket.len() < 35
                        && (!w.rules.not_stackable_buy.contains(&id)
                            || !w.basket.iter().any(|s| s.goods == id))
                    {
                        // A944EC → A8D3C0 复用篮中已有的金库工具格。
                        if is_cargo_upgrade(g)
                            && let Some(old) = w.basket.iter_mut()
                                .find(|s| is_cargo_upgrade(&w.rules.goods[&s.goods]))
                        {
                            *old = selection;
                        } else {
                            w.basket.push(selection);
                        }
                    }
                }
                _ => continue,
            }
            break;
        }
        Ok(None)
    }

    /// 仅移除结算成功的购物篮行，混合成功时其余行保留原来的选择。
    pub(crate) fn cash_result(
        &mut self,
        assets: &Assets,
        replies: &[PurchaseReply],
        modal: &mut Option<Modal>,
    ) -> Result<()> {
        let Some(w) = &mut self.npc.cash else {
            // 倒计时购买不创建常驻商城。14、53 已先于应答生效，成功后保留币等本人再次按键。
            if let [reply] = replies
                && self.cash_rules.as_ref().and_then(|r| r.countdown) == Some(reply.goods)
                && let Some(code) = reply.error
            {
                self.inventory_notice(assets, if code == 11 { 19093 } else { 1117 })?;
            }
            return Ok(());
        };
        w.busy = false;
        let gift = w.order.as_ref().is_some_and(|o| o.recipient.is_some());
        if w.from_basket
            && let Some(order) = &w.order
        {
            w.basket = order
                .selections
                .iter()
                .zip(replies)
                .filter(|(sel, r)| r.error.is_some() && w.available(sel.goods))
                .map(|(sel, _)| sel.clone())
                .collect();
        }
        w.order = None;
        let id = match replies.iter().find_map(|r| r.error) {
            None => 46044,
            // A88260 按错误码查原词条。服务端拒绝过期的购买信息时返回 1。
            Some(1) => 264,
            Some(20) => 253,
            Some(11) => 19093,
            Some(10) => 1660,
            Some(7) => 5559,
            Some(21) if gift => 5558,
            Some(4) => 255,
            _ => 1117,
        };
        *modal = Some(Modal::Notice {
            message: assets.strings.getStr(id)?.to_owned(),
        });
        Ok(())
    }

    /// 按原绘制层次保留底层商品，结算窗口最后注册模态范围。
    pub(super) fn draw_cash_shop(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        character: &Character,
    ) -> Result<()> {
        let w = self.npc.cash.as_ref().context("missing shop")?;
        scene.begin_modal();
        layout::image(scene, assets, "cash:background", SHOP, 76, [0, 0])?;
        layout::image(scene, assets, "cash:slots", SHOP, 75, [0, 0])?;
        for (i, x) in [6, 100, 194, 288].into_iter().enumerate() {
            button(
                scene,
                assets,
                &format!("cash:tab:{i}"),
                [x, 5],
                SHOP,
                2 + i as i32 * 4,
                false,
            )?;
            sticker(
                scene,
                assets,
                &format!("cash:tag:{i}"),
                w.rules.category_event_tag[i],
                [x + 57, 17],
                false,
            )?;
        }
        button(scene, assets, "cash:exit", [541, 5], SHOP, 18, false)?;
        w.categories(scene, assets, font)?;
        pager(
            scene,
            assets,
            font,
            "cash",
            [311, 126],
            w.page,
            w.goods.len().div_ceil(PAGE),
        )?;
        for (i, &id) in w.goods.iter().skip(w.page * PAGE).take(PAGE).enumerate() {
            w.product(scene, assets, font, i, id)?;
        }
        w.sidebar(scene, assets, font, character, &self.data)?;
        if let Some(i) = w.hover
            && let Some(id) = w.goods.get(w.page * PAGE + i)
        {
            let g = &w.rules.goods[id];
            let [x, y] = card(i);
            let unavailable = !w.supported(assets, g)?;
            for (op, dy, frame, disabled) in [
                ("add", 29, 90, w.basket.len() >= 35),
                (
                    "give",
                    48,
                    93,
                    g.limit_group != 0 || w.rules.gift_disallowance.contains(id),
                ),
                ("buy", 67, 96, w.rules.gift_only.contains(id)),
            ] {
                let id = scene.add_control(
                    Control::new(
                        format!("cash:{op}:{i}"),
                        [x + 106, y + dy],
                        Parameters::Button(Button {
                            path: SHOP.into(),
                            frames: [frame, frame + 1, frame + 2, frame],
                        }),
                    )?,
                    assets,
                )?;
                SetEnableControl(scene, id, !(disabled || unavailable))?;
            }
        }
        if let Some(order) = &w.order {
            w.draw_order(
                scene,
                assets,
                font,
                order,
                self.data.cera.unwrap_or_default(),
            )?;
        }
        Ok(())
    }
}

/// A8F01E 和 A8B8BD 共用两秒周期，商品取绝对差，分类取相反相位。
fn sticker(
    scene: &mut Scene,
    assets: &mut Assets,
    key: &str,
    tag: i32,
    pos: [i32; 2],
    reverse: bool,
) -> Result<()> {
    if matches!(tag, 1 | 2) {
        let frame = (tag - 1) * 2;
        layout::image(scene, assets, key, TAG, frame, pos)?;
        let glow =
            layout::additive_image(scene, assets, &format!("{key}:glow"), TAG, frame + 1, pos)?;
        scene.alpha_cycles.push((glow, 1000, if reverse { [255, 0] } else { [0, 255] }));
    }
    Ok(())
}

/// 商城和结算共用 WindowCommon 的翻页器，单页仅绘制两侧灰箭头。
fn pager(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    prefix: &str,
    [x, y]: [i32; 2],
    page: usize,
    pages: usize,
) -> Result<()> {
    layout::image(
        scene,
        assets,
        &format!("{prefix}:track"),
        layout::COMMON,
        33,
        [x, y],
    )?;
    button(
        scene,
        assets,
        &format!("{prefix}:prev"),
        [x + 5, y + 3],
        layout::COMMON,
        34,
        page == 0,
    )?;
    button(
        scene,
        assets,
        &format!("{prefix}:next"),
        [x + 66, y + 3],
        layout::COMMON,
        38,
        page + 1 >= pages,
    )?;
    if pages > 1 {
        label(
            scene,
            assets,
            font,
            &format!("{prefix}:page"),
            format!("{} / {}", page + 1, pages),
            [x + 19, y + 4, 50],
            1,
        )?;
    }
    Ok(())
}

impl Shop {
    /// A8F670 的装扮窄页签及复活币、宠物普通页签。
    fn categories(&self, scene: &mut Scene, assets: &mut Assets, font: &mut Font) -> Result<()> {
        let tabs = SUBTABS[self.tab];
        if !tabs.is_empty() {
            let (frame, step, line) = if self.tab == 0 {
                (82, 39, 85)
            } else {
                (29, 60, if self.tab == 1 { 87 } else { 88 })
            };
            layout::image(scene, assets, "cash:tabline", SHOP, line, [7, 120])?;
            let mut buttons = Vec::new();
            for (i, &id) in tabs.iter().enumerate() {
                let button = layout::numbered_button(
                    scene,
                    assets,
                    font,
                    &format!("cash:sub:{i}"),
                    id,
                    [10 + step * i as i32, 102],
                    frame,
                )?;
                buttons.push(crate::tabs::Tab {
                    button,
                    controls: vec![],
                });
            }
            let group = scene.add_tab_group(buttons)?;
            scene.select_tab(group, self.sub)?;
        }
        if self.tab == 0 {
            for (key, x, start, selected) in [
                ("cash:job", 13, 23038, self.job as usize),
                ("cash:sort", 102, 23050, self.sort),
            ] {
                let names = (start..start + 6)
                    .map(|n| Ok(assets.strings.getStr(n)?.to_owned()))
                    .collect::<Result<_>>()?;
                combo(
                    scene,
                    assets,
                    font,
                    key,
                    [x, 127, 85],
                    names,
                    Some(selected),
                    "",
                )?;
            }
        }
        Ok(())
    }

    /// A8B140..A8B8B2 以物品表绘制图标、数量和等级，再绘制各行说明。
    fn product(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        i: usize,
        id: u32,
    ) -> Result<()> {
        let [x, y] = card(i);
        let g = &self.rules.goods[&id];
        let catalog = assets.equipment()?;
        let p = quote(&catalog, g).context("missing cash price")?;
        let owner = layout::image(scene, assets, &format!("cash:card:{i}"), SHOP, 0, [x, y])?;
        if self.hover == Some(i) {
            layout::additive_image(scene, assets, &format!("cash:hover:{i}"), SHOP, 1, [x, y])?;
        }
        let title = product_name(assets, g.item)?;
        label(
            scene,
            assets,
            font,
            &format!("cash:name:{i}"),
            title.clone(),
            [x + 8, y + 7, 164],
            1,
        )?;
        let pos = [x + 9, y + 26];
        icon(scene, assets, &format!("cash:icon:{i}"), g.item, pos)?;
        scene.cash_product_slot(owner, pos, i as u16, g.item, CashSlot::Card);
        count(scene, assets, &format!("cash:stack:{i}"), pos, g.count)?;
        sticker(
            scene,
            assets,
            &format!("cash:sticker:{i}"),
            g.sticker as i32,
            [x + 48, y + 27],
            true,
        )?;
        let cost = assets
            .strings
            .getStr(if p.gold > 0 { 247 } else { 248 })?
            .replace("%d", &if p.gold > 0 { p.gold } else { p.cera }.to_string());
        label(
            scene,
            assets,
            font,
            &format!("cash:cost:{i}"),
            cost,
            [x + 48, y + 26, 132],
            2,
        )?;
        let detail = match g.category {
            Category::Avatar => {
                level(
                    scene,
                    assets,
                    &format!("cash:level:{i}"),
                    g.item,
                    [x + 9, y + 59],
                    false,
                )?;
                let hit = layout::text(
                    scene,
                    assets,
                    font,
                    &format!("cash:try:{i}"),
                    "",
                    [x, y, 191, 77],
                    [255; 4],
                )?;
                scene.activation_rects.insert(hit.index(), [x, y, 191, 77]);
                let av = catalog.0[&g.item]
                    .avatar
                    .as_ref()
                    .context("missing avatar")?;
                if self.periods[&g.item]
                    .iter()
                    .any(|key| self.rules.goods[key].period == Some(4))
                {
                    let sockets = assets.strings.getStr(23091)?.to_owned();
                    label(
                        scene,
                        assets,
                        font,
                        &format!("cash:sockets:{i}"),
                        sockets,
                        [x + 48, y + 57, 132],
                        2,
                    )?;
                }
                if av.select_ability.is_empty() {
                    String::new()
                } else {
                    assets.strings.getStr(249)?.to_owned()
                }
            }
            Category::Package | Category::Creature if self.sub == 0 => {
                let language = assets.shop_language()?;
                g.name
                    .as_deref()
                    .and_then(|s| language.lookup(s))
                    .unwrap_or(title)
            }
            _ => quantity(assets, g.count)?,
        };
        label(
            scene,
            assets,
            font,
            &format!("cash:count:{i}"),
            detail,
            [x + 48, y + 42, 132],
            2,
        )?;

        Ok(())
    }

    /// A872DA..A87377 的背包空间、起点和容量，礼包页不绘制持有物品。
    fn inventory_range(&self) -> (u8, u16, u16) {
        match (self.tab, self.sub) {
            (0, _) => (1, 0, 105),
            (1, _) => (0, 41, 32),
            (2, 0) => (7, 0, 140),
            (2, _) => (7, 189, 49),
            _ => (0, 0, 0),
        }
    }

    /// A6C33D 的滚动值乘以整页可见格数。
    fn max_scroll(&self) -> usize {
        usize::from(self.inventory_range().2)
            .div_ceil(21)
            .saturating_sub(1)
    }

    /// 上侧购物篮与试穿、宠物预览互斥，下侧按当前栏目选择物品栏。
    fn sidebar(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        character: &Character,
        data: &dnf_protocol::player::PlayerData,
    ) -> Result<()> {
        let heading = match self.tab {
            0 => 82,
            2 => 83,
            _ => 81,
        };
        let owner = layout::image(scene, assets, "cash:heading", SHOP, heading, [0, 0])?;
        if self.tab == 0 {
            self.fitting_room(scene, assets, font, character, data)?;
        } else if self.tab == 2 {
            layout::image(scene, assets, "cash:pet", SHOP, 103, [429, 198])?;
        } else {
            for i in 0..35 {
                let x = 416 + (i % 7) as i32 * 30;
                let y = 85 + (i / 7) as i32 * 30;
                let cell = layout::image(
                    scene,
                    assets,
                    &format!("cash:basket:{i}"),
                    layout::COMMON,
                    57,
                    [x, y],
                )?;
                if let Some(s) = self.basket.get(i) {
                    let g = &self.rules.goods[&s.goods];
                    icon(
                        scene,
                        assets,
                        &format!("cash:chosen:{i}"),
                        g.item,
                        [x + 2, y + 2],
                    )?;
                    scene.cash_product_slot(cell, [x, y], i as u16, g.item, CashSlot::Basket);
                    count(
                        scene,
                        assets,
                        &format!("cash:chosen-count:{i}"),
                        [x + 2, y + 2],
                        g.count,
                    )?;
                    let remove = layout::text(
                        scene,
                        assets,
                        font,
                        &format!("cash:remove:{i}"),
                        "",
                        [x, y, 30, 30],
                        [255; 4],
                    )?;
                    scene
                        .activation_rects
                        .insert(remove.index(), [x, y, 30, 30]);
                }
            }
        }
        let (space, start, capacity) = self.inventory_range();
        for i in 0..21 {
            let pos = [411 + (i % 7) * 30, 295 + (i / 7) * 30];
            let offset = i as u16 + 21 * self.scroll as u16;
            if offset >= capacity {
                break;
            }
            let slot = start + offset;
            if let Some(item) = data.inventory.item(space, slot) {
                icon(scene, assets, &format!("cash:owned:{i}"), item.id, pos)?;
                // A8762C 以物品实例、上下文 21 打开无焦点的 42 号详情窗。
                scene.item_slot(
                    owner,
                    pos,
                    super::item_info::CASH_INVENTORY,
                    space,
                    slot,
                    Some(item),
                );
                if self.tab != 0 && self.tab != 2 {
                    count(
                        scene,
                        assets,
                        &format!("cash:owned-count:{i}"),
                        pos,
                        item.additional,
                    )?;
                }
            }
        }
        button(
            scene,
            assets,
            "cash:up",
            [622, 294],
            layout::COMMON,
            16,
            false,
        )?;
        button(
            scene,
            assets,
            "cash:down",
            [622, 370],
            layout::COMMON,
            22,
            false,
        )?;
        button(
            scene,
            assets,
            "cash:send",
            [432, 241],
            SHOP,
            26,
            self.basket.is_empty(),
        )?;
        button(
            scene,
            assets,
            "cash:all",
            [521, 241],
            SHOP,
            30,
            self.basket.is_empty(),
        )?;
        for (key, right, y, amount, unit) in [
            ("coins", 487, 395, data.inventory.currency(1), 21094),
            ("cera", 492, 420, data.cera, 23068),
            ("points", 625, 395, data.inventory.currency(2), 23070),
            ("gold", 625, 420, data.inventory.currency(0), 23069),
        ] {
            let text = format!(
                "{}{}",
                amount.unwrap_or_default(),
                assets.strings.getStr(unit)?
            );
            label(
                scene,
                assets,
                font,
                &format!("cash:{key}"),
                text,
                [right - 87, y, 87],
                2,
            )?;
        }
        layout::image(scene, assets, "cash:charge", SHOP, 34, [409, 441])?;
        layout::image(scene, assets, "cash:refresh", SHOP, 105, [492, 418])?;
        Ok(())
    }
}

/// A8B1BA、A84364 使用不同的等级底图和数字组。两者均由 BB6D10 左对齐绘制两位数。
fn level(
    scene: &mut Scene,
    assets: &mut Assets,
    key: &str,
    item: u32,
    [x, y]: [i32; 2],
    checkout: bool,
) -> Result<()> {
    if let Some(lv) = assets
        .equipped_catalog()?
        .0
        .get(&item)
        .and_then(|e| e.minimum_level)
        .filter(|&n| n > 1)
    {
        const BILL: &str = "interface/cashshop/cashshopimg.img";
        let (image, frame, path, first_frame) = if checkout {
            (BILL, 10, BILL, 28)
        } else {
            (SHOP, 102, "interface/digit/small_nonstroke.img", -1)
        };
        layout::image(scene, assets, key, image, frame, [x, y])?;
        let digits = dnf_pvf::ui::parameters::NumberSet {
            path: path.into(),
            first_frame,
            digits: 2,
            spacing: 0,
            alignment: 0,
            zero_pad: false,
            value: lv.try_into()?,
        };
        scene.add_control(
            Control::new(
                format!("{key}:n"),
                [x + 17, y + 2],
                Parameters::NumberSet(digits),
            )?,
            assets,
        )?;
    }
    Ok(())
}
