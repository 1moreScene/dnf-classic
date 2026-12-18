//! A6E81A 进入赛丽亚商城，使用 NewCashShop 的货号顺序及 EQU 价格，不发送本地报价。
use super::{
    GameUi,
    avatar_ability::option_name,
    item_inventory::{currency_number, item_icon},
    mail::editor,
};
use crate::{
    assets::Assets,
    characters::Modal,
    font::Font,
    layout,
    scene::{EventKind, Scene, UiEvent},
};
use anyhow::{Context, Result};
use dnf_game::inventory::{
    self,
    cash_shop::{package, quote},
};
use dnf_protocol::cash_shop::{CashSelection, Purchase, PurchaseReply};
use dnf_pvf::{
    cash_shop::{CashShopRules, Category},
    ui::{Control, Parameters, parameters::Button},
};
use std::sync::Arc;

const SHOP: &str = "interface/cashshop/newcashshop.img";
const CHECKOUT: &str = "interface/cashshop/cs_buywindow.img";
const PAGE: usize = 8;

#[derive(Clone, Debug)]
pub(super) struct Shop {
    rules: Arc<CashShopRules>,
    tabs: [Vec<u32>; 4],
    tab: usize,
    page: usize,
    basket: Vec<CashSelection>,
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
    scene.set_disabled(id, disabled)
}

/// 金额使用现有货币分隔符；长商品名按字体实测宽度截取。
fn label(
    scene: &mut Scene,
    assets: &mut Assets,
    font: &mut Font,
    key: &str,
    mut value: String,
    [x, y, w]: [i32; 3],
    color: [u8; 4],
) -> Result<()> {
    while !value.is_empty() && font.width(&value)? > w {
        value.pop();
    }
    layout::text(scene, assets, font, key, &value, [x, y, w, 15], color)?;
    Ok(())
}

/// 商品英文内部名不直接显示，优先读取注册道具的原始名称。
fn name(assets: &Assets, category: Category, item: u32) -> Result<String> {
    if category == Category::Coin {
        return Ok(assets.strings.getStr(23058)?.to_owned());
    }
    let catalog = assets.equipped_catalog()?;
    if let Ok(fields) = catalog.item_info(&assets.pvf, item)
        && let Some(raw) = fields.field("[name]").and_then(|v| v.text.as_ref())
        && let Some(text) = assets.optional_script_text(raw)?
    {
        return Ok(text);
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
    /// 点选商品时记录原期限；可选装扮用原选择属性表第一项作为初始选项。
    fn selection(&self, assets: &Assets, id: u32) -> Result<CashSelection> {
        let g = &self.rules.goods[&id];
        let mut s = CashSelection::normal(id);
        s.period = g.period.unwrap_or(u8::MAX);
        if quote(assets.equipped_catalog()?, g).is_some_and(|p| p.options > 0) {
            s.option = 0
        }
        Ok(s)
    }
    /// 购物篮与单个商品的确认窗共用收件人和选择属性。
    fn review(&mut self, selections: Vec<CashSelection>, gift: bool, from_basket: bool) {
        if selections.is_empty() {
            return;
        }
        self.current = 0;
        self.order = Some(Purchase {
            recipient: gift.then(String::new),
            selections,
        });
        self.from_basket = from_basket;
    }
}

impl GameUi {
    /// 商城接管鼠标和键盘，避免点击穿透至赛丽亚和主界面。
    pub(crate) fn cash_open(&self) -> bool {
        self.npc.cash.is_some()
    }

    /// 目录按 PVF 顺序分组。装扮只显示本职业，未接通发放消费者的商品不可结算。
    pub(super) fn open_cash_shop(&mut self, assets: &Assets, job: u8) -> Result<()> {
        let rules = Arc::new(CashShopRules::load(&assets.pvf)?);
        let catalog = assets.equipped_catalog()?;
        let mut tabs: [Vec<u32>; 4] = Default::default();
        for &id in &rules.order {
            let g = &rules.goods[&id];
            if quote(catalog, g).is_none() {
                continue;
            }
            let i = match g.category {
                Category::Avatar if catalog.0.get(&g.item).is_some_and(|e| e.allows_job(job)) => 0,
                Category::Coin => 1,
                // 98C694 通过类别 5、物品 194 跳转。限时服务尚无发放消费者，只可预览。
                Category::Premium if g.item == 194 => 1,
                Category::Item if inventory::cargo_reward_capacity(g.item).is_some() => 1,
                Category::Item | Category::Creature
                    if g.item != 821
                        && inventory::destination(catalog, &assets.pvf, g.item).is_ok() =>
                {
                    if g.category == Category::Item { 1 } else { 2 }
                }
                Category::Package if package(&assets.pvf, catalog, g.item).is_ok() => 3,
                _ => continue,
            };
            tabs[i].push(id);
        }
        self.npc.cash = Some(Shop {
            rules,
            tabs,
            tab: 1,
            page: 0,
            basket: vec![],
            order: None,
            from_basket: false,
            current: 0,
            busy: false,
        });
        Ok(())
    }

    /// 98C663..98C6AB 用物品编号 194 定位契约，商品编号、价格与页码从当前商城表取。
    pub(super) fn open_skill_contract(&mut self, assets: &Assets, job: u8) -> Result<()> {
        self.open_cash_shop(assets, job)?;
        let shop = self.npc.cash.as_mut().context("missing cash shop")?;
        for (tab, ids) in shop.tabs.iter().enumerate() {
            if let Some(i) = ids.iter().position(|id| {
                let g = &shop.rules.goods[id];
                g.category == Category::Premium && g.item == 194
            }) {
                shop.tab = tab;
                shop.page = i / PAGE;
                return Ok(());
            }
        }
        self.npc.cash = None;
        Ok(())
    }

    /// 先退出结算，结算请求飞行期间不能重复提交或弃置购物篮。
    pub(super) fn escape_cash(&mut self) {
        if let Some(w) = &mut self.npc.cash
            && !w.busy
            && w.order.take().is_none()
        {
            self.npc.cash = None
        }
    }

    /// 所有价格、可选属性和礼包明细均由原目录导出。
    pub(crate) fn cash_events(
        &mut self,
        assets: &Assets,
        events: &[UiEvent],
    ) -> Result<Option<Purchase>> {
        let Some(w) = &mut self.npc.cash else {
            return Ok(None);
        };
        if w.busy {
            return Ok(None);
        }
        for e in events {
            let key = e.name.as_str();
            if let EventKind::TextChanged(value) = &e.kind
                && key == "cash:recipient"
            {
                if let Some(name) = w.order.as_mut().and_then(|p| p.recipient.as_mut()) {
                    *name = value.clone()
                }
                continue;
            }
            if !matches!(e.kind, EventKind::Clicked) {
                continue;
            }
            if let Some(order) = &mut w.order {
                match key {
                    "cash:cancel" => w.order = None,
                    "cash:confirm" => {
                        if order
                            .recipient
                            .as_ref()
                            .is_some_and(|s| s.trim().is_empty())
                            || order.body().is_err()
                        {
                            return Ok(None);
                        }
                        w.busy = true;
                        return Ok(Some(order.clone()));
                    }
                    "cash:previous" => w.current = w.current.saturating_sub(1),
                    "cash:following" => w.current = (w.current + 1).min(order.selections.len() - 1),
                    "cash:attribute" => {
                        let sel = &mut order.selections[w.current];
                        let g = &w.rules.goods[&sel.goods];
                        if let Some(q) = quote(assets.equipped_catalog()?, g)
                            && q.options > 0
                        {
                            sel.option = ((usize::from(sel.option) + 1) % q.options) as u8;
                        }
                    }
                    _ => {}
                }
                break;
            }
            let Some(action) = key.strip_prefix("cash:") else {
                continue;
            };
            let (op, index) = action.split_once(':').unwrap_or((action, ""));
            let n = index.parse::<usize>().unwrap_or(usize::MAX);
            match op {
                "exit" => self.npc.cash = None,
                "tab" if n < w.tabs.len() => {
                    w.tab = n;
                    w.page = 0;
                }
                "prev" => w.page = w.page.saturating_sub(1),
                "next" if (w.page + 1) * PAGE < w.tabs[w.tab].len() => w.page += 1,
                "remove" if n < w.basket.len() => {
                    w.basket.remove(n);
                }
                "all" | "send" => w.review(w.basket.clone(), op == "send", true),
                "add" | "buy" | "give" if n < PAGE => {
                    if let Some(&id) = w.tabs[w.tab].get(w.page * PAGE + n) {
                        if w.rules.goods[&id].category == Category::Premium {
                            continue;
                        }
                        let selection = w.selection(assets, id)?;
                        if op != "add" {
                            w.review(vec![selection], op == "give", false)
                        } else if w.basket.len() < 21
                            && (!w.rules.not_stackable_buy.contains(&id)
                                || !w.basket.iter().any(|it| it.goods == id))
                        {
                            w.basket.push(selection)
                        }
                    }
                }
                _ => {}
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
                .filter(|(_, r)| r.error.is_some())
                .map(|(sel, _)| sel.clone())
                .collect();
        }
        w.order = None;
        let id = match replies.iter().find_map(|r| r.error) {
            None => 46044,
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

    /// A94A1C 的 640×480 底图和前景分层，右下槽位按原图三行七列，金额直接来自角色通知。
    pub(super) fn draw_cash_shop(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
    ) -> Result<()> {
        let w = self.npc.cash.as_ref().context("missing shop")?;
        let catalog = assets.equipment()?;
        scene.begin_modal();
        layout::image(scene, assets, "cash:background", SHOP, 76, [0, 0])?;
        if let Some(p) = &w.order {
            return w.draw_order(scene, assets, font, p, self.data.cera.unwrap_or_default());
        }
        layout::image(scene, assets, "cash:slots", SHOP, 75, [0, 0])?;
        for i in 0..4 {
            button(
                scene,
                assets,
                &format!("cash:tab:{i}"),
                [8 + 98 * i, 8],
                SHOP,
                2 + i * 4,
                w.tabs[i as usize].is_empty(),
            )?;
        }
        button(scene, assets, "cash:exit", [536, 8], SHOP, 18, false)?;
        let goods = &w.tabs[w.tab];
        for (i, &id) in goods.iter().skip(PAGE * w.page).take(PAGE).enumerate() {
            let x = 11 + 195 * (i as i32 % 2);
            let y = 62 + 87 * (i as i32 / 2);
            let g = &w.rules.goods[&id];
            let p = quote(&catalog, g).context("missing price")?;
            layout::image(scene, assets, &format!("cash:card:{i}"), SHOP, 0, [x, y])?;
            let title = name(assets, g.category, g.item)?;
            label(
                scene,
                assets,
                font,
                &format!("cash:name:{i}"),
                title,
                [x + 6, y + 4, 179],
                [255, 235, 177, 255],
            )?;
            icon(
                scene,
                assets,
                &format!("cash:icon:{i}"),
                g.item,
                [x + 7, y + 25],
            )?;
            let amount = if g.period.is_some() {
                if p.days == 0 {
                    assets.strings.getStr(23085)?.to_owned()
                } else {
                    assets
                        .strings
                        .getStr(42041)?
                        .replace("%d", &p.days.to_string())
                }
            } else {
                assets
                    .strings
                    .getStr(46031)?
                    .replace("%d", &g.count.to_string())
            };
            label(
                scene,
                assets,
                font,
                &format!("cash:count:{i}"),
                amount,
                [x + 41, y + 25, 50],
                [255; 4],
            )?;
            let cost = assets
                .strings
                .getStr(182)?
                .replace("%d", &currency_number(p.cera));
            label(
                scene,
                assets,
                font,
                &format!("cash:cost:{i}"),
                cost,
                [x + 5, y + 58, 85],
                [255, 211, 90, 255],
            )?;
            for (op, offset, n, off) in [
                ("add", 15, 90, w.basket.len() >= 21),
                (
                    "give",
                    35,
                    94,
                    g.limit_group != 0
                        || g.sticker == 99
                        || w.rules.gift_disallowance.contains(&id),
                ),
                ("buy", 55, 98, w.rules.gift_only.contains(&id)),
            ] {
                button(
                    scene,
                    assets,
                    &format!("cash:{op}:{i}"),
                    [x + 90, y + offset],
                    SHOP,
                    n,
                    off || g.category == Category::Premium,
                )?;
            }
        }
        button(
            scene,
            assets,
            "cash:prev",
            [147, 433],
            layout::COMMON,
            34,
            w.page == 0,
        )?;
        button(
            scene,
            assets,
            "cash:next",
            [244, 433],
            layout::COMMON,
            38,
            (w.page + 1) * PAGE >= goods.len(),
        )?;
        label(
            scene,
            assets,
            font,
            "cash:page",
            format!("{}/{}", w.page + 1, goods.len().div_ceil(PAGE)),
            [174, 434, 68],
            [255; 4],
        )?;
        button(
            scene,
            assets,
            "cash:send",
            [432, 241],
            SHOP,
            26,
            w.basket.is_empty(),
        )?;
        button(
            scene,
            assets,
            "cash:all",
            [521, 241],
            SHOP,
            30,
            w.basket.is_empty(),
        )?;
        for (i, s) in w.basket.iter().enumerate() {
            let x = 412 + i as i32 % 7 * 30;
            let y = 296 + i as i32 / 7 * 30;
            let g = &w.rules.goods[&s.goods];
            icon(
                scene,
                assets,
                &format!("cash:chosen:{i}"),
                g.item,
                [x + 2, y + 2],
            )?;
            let value = if g.category == Category::Coin {
                g.count.to_string()
            } else {
                String::new()
            };
            let id = layout::text(
                scene,
                assets,
                font,
                &format!("cash:remove:{i}"),
                &value,
                [x, y, 28, 28],
                [255; 4],
            )?;
            scene.activation_rects.insert(id.index(), [x, y, 28, 28]);
        }
        for (k, x, y, amount) in [
            ("coins", 438, 396, self.data.inventory.currency(1)),
            ("cera", 438, 421, self.data.cera),
            ("points", 540, 396, self.data.inventory.currency(2)),
            ("gold", 540, 421, self.data.inventory.currency(0)),
        ] {
            label(
                scene,
                assets,
                font,
                &format!("cash:{k}"),
                currency_number(amount.unwrap_or_default()),
                [x, y, 89],
                [255; 4],
            )?;
        }

        Ok(())
    }
}

impl Shop {
    /// 结算窗逐件核对货号、期限选项及收件人，整篮合计采用宽整数。
    fn draw_order(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        order: &Purchase,
        balance: u32,
    ) -> Result<()> {
        let catalog = assets.equipment()?;
        let sel = &order.selections[self.current];
        let g = &self.rules.goods[&sel.goods];
        let total: u64 = order
            .selections
            .iter()
            .filter_map(|s| quote(&catalog, &self.rules.goods[&s.goods]))
            .map(|q| u64::from(q.cera))
            .sum();
        layout::image(scene, assets, "cash:bill", CHECKOUT, 1, [77, 58])?;
        layout::image(scene, assets, "cash:row", CHECKOUT, 0, [97, 116])?;
        icon(scene, assets, "cash:preview", g.item, [105, 124])?;
        let mut title = name(assets, g.category, g.item)?;
        let price = quote(&catalog, g).context("missing price")?;
        let amount = if g.period.is_none() {
            assets
                .strings
                .getStr(46031)?
                .replace("%d", &g.count.to_string())
        } else if price.days == 0 {
            assets.strings.getStr(23085)?.to_owned()
        } else {
            assets
                .strings
                .getStr(42041)?
                .replace("%d", &price.days.to_string())
        };
        title.push(' ');
        title.push_str(&amount);
        label(
            scene,
            assets,
            font,
            "cash:product",
            title,
            [143, 125, 221],
            [255, 222, 156, 255],
        )?;
        if let Some(av) = catalog.0.get(&g.item).and_then(|e| e.avatar.as_ref())
            && let Some(opt) = av.select_ability.get(usize::from(sel.option))
        {
            let value = option_name(assets, opt, scene.npc_job)?;
            let id = layout::text(
                scene,
                assets,
                font,
                "cash:attribute",
                &value,
                [143, 151, 226, 20],
                [189, 247, 255, 255],
            )?;
            scene
                .activation_rects
                .insert(id.index(), [143, 151, 226, 20]);
        }
        if order.selections.len() > 1 {
            button(
                scene,
                assets,
                "cash:previous",
                [180, 193],
                layout::COMMON,
                34,
                self.current == 0,
            )?;
            button(
                scene,
                assets,
                "cash:following",
                [257, 193],
                layout::COMMON,
                38,
                self.current + 1 == order.selections.len(),
            )?;
            label(
                scene,
                assets,
                font,
                "cash:index",
                format!("{}/{}", self.current + 1, order.selections.len()),
                [206, 194, 50],
                [255; 4],
            )?;
        }
        for (id, x, y, amt) in [
            (23065, 281, 73, None),
            (23068, 110, 233, Some(i64::from(balance))),
            (23072, 110, 257, Some(total as i64)),
            (23073, 110, 281, Some(i64::from(balance) - total as i64)),
        ] {
            let title = assets.strings.getStr(id)?.to_owned();
            label(
                scene,
                assets,
                font,
                &format!("cash:label:{id}"),
                title,
                [x, y, 150],
                [255; 4],
            )?;
            if let Some(n) = amt {
                label(
                    scene,
                    assets,
                    font,
                    &format!("cash:value:{id}"),
                    n.to_string(),
                    [249, y, 112],
                    [255, 221, 129, 255],
                )?;
            }
        }
        if let Some(recipient) = &order.recipient {
            let prompt = assets.strings.getStr(5557)?.to_owned();
            label(
                scene,
                assets,
                font,
                "cash:prompt",
                prompt,
                [110, 312, 215],
                [255; 4],
            )?;
            editor(
                scene,
                assets,
                font,
                "cash:recipient",
                recipient,
                [110, 334, 218],
                12,
            )?;
        }
        for (k, id, x) in [("cash:confirm", 0x5398, 261), ("cash:cancel", 0x5399, 325)] {
            let control = layout::numbered_button(scene, assets, font, k, id, [x, 378], 12)?;
            scene.set_disabled(control, self.busy)?;
        }
        Ok(())
    }
}
