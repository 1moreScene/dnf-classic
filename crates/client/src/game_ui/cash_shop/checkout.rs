//! 结算和套装选择共用选项列表，订单保留原货号与每个部件的属性编号。
use crate::global::window::SetEnableControl;
use super::*;

const ROWS: usize = 4;

impl Shop {
    /// 由礼包奖励建立部件列表，保留所属订单行，避免同款礼包串用属性。
    pub(super) fn begin_order(
        &mut self,
        assets: &Assets,
        selections: Vec<CashSelection>,
        gift: bool,
        basket: bool,
    ) -> Result<()> {
        if selections.is_empty() {
            return Ok(());
        }
        let mut choices = Vec::new();
        for (i, s) in selections.iter().enumerate() {
            let g = &self.rules.goods[&s.goods];
            if !self.available(s.goods) || !self.supported(assets, g)?
                || if gift {
                    g.limit_group != 0 || self.rules.gift_disallowance.contains(&s.goods)
                } else {
                    self.rules.gift_only.contains(&s.goods)
                }
            {
                return Ok(());
            }
            if let Some(parts) = self.packages.get(&s.goods) {
                choices.extend(parts.iter().map(|&id| (i, id)));
            }
        }
        self.review(selections, gift, basket);
        self.choice_page = (!choices.is_empty()).then_some(0);
        self.choices = choices;
        Ok(())
    }

    /// 属性和期限选择必须完整，未选择时保留首档价格用于预览。
    fn complete(&self, assets: &Assets, order: &Purchase) -> Result<bool> {
        let catalog = assets.equipped_catalog()?;
        for sel in &order.selections {
            let g = &self.rules.goods[&sel.goods];
            if !self.available(sel.goods) || !quote(catalog, g).is_some_and(|q| q.accepts(g, sel)) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// 截止当前页的全部装扮有选择后才可继续。
    fn page_ready(&self, assets: &Assets, order: &Purchase, page: usize) -> Result<bool> {
        let catalog = assets.equipped_catalog()?;
        Ok(self.choices.iter().take((page + 1) * ROWS).all(|&(i, id)| {
            catalog.0[&id]
                .avatar
                .as_ref()
                .is_none_or(|av| av.select_ability.is_empty())
                || order.selections[i]
                    .item_options
                    .iter()
                    .any(|&(item, _)| item == id)
        }))
    }

    /// 组合框修改本地选择，只有购买按钮发送命令 67。
    pub(super) fn order_events(
        &mut self,
        assets: &Assets,
        events: &[UiEvent],
    ) -> Result<Option<Purchase>> {
        for e in events {
            let Some(action) = e.name.strip_prefix("cash:") else {
                continue;
            };
            let (op, key) = action.split_once(':').unwrap_or((action, ""));
            let index = key.parse::<usize>().unwrap_or(usize::MAX);
            let order = self.order.as_ref().context("missing order")?;
            if let EventKind::Selection(n) = e.kind
                && n >= 0
            {
                let n = n as usize;
                if op == "part"
                    && let Some(&(i, item)) = self.choices.get(index)
                    && self.choice_page == Some(index / ROWS)
                {
                    let sel = &mut self.order.as_mut().unwrap().selections[i];
                    sel.item_options.retain(|&(id, _)| id != item);
                    sel.item_options.push((item, n.try_into()?));
                } else if self.choice_page.is_none()
                    && index / ROWS == self.current
                    && index < order.selections.len()
                {
                    let sel = &mut self.order.as_mut().unwrap().selections[index];
                    let g = &self.rules.goods[&sel.goods];
                    match op {
                        "attribute" => sel.option = n.try_into()?,
                        "period" => {
                            if let Some(&id) = self.periods.get(&g.item).and_then(|v| v.get(n)) {
                                sel.goods = id;
                                sel.period =
                                    self.rules.goods[&id].period.context("missing period")?;
                            }
                        }
                        _ => {}
                    }
                }
                continue;
            }
            if let EventKind::TextChanged(value) = &e.kind
                && op == "recipient"
            {
                if let Some(name) = self.order.as_mut().and_then(|o| o.recipient.as_mut()) {
                    *name = value.clone();
                }
                continue;
            }
            if !matches!(e.kind, EventKind::Clicked) {
                continue;
            }
            if matches!(op, "cancel" | "dialog" | "parts-close") {
                self.order = None;
                break;
            }
            if let Some(page) = self.choice_page {
                match action {
                    "back" if page == 0 => self.order = None,
                    "parts:prev" | "back" => self.choice_page = Some(page.saturating_sub(1)),
                    "parts:next" if (page + 1) * ROWS < self.choices.len() => {
                        self.choice_page = Some(page + 1);
                    }
                    "forward" if self.page_ready(assets, order, page)? => {
                        self.choice_page =
                            ((page + 1) * ROWS < self.choices.len()).then_some(page + 1);
                    }
                    _ => {}
                }
                break;
            }
            match action {
                "bill:prev" => self.current = self.current.saturating_sub(1),
                "bill:next" if (self.current + 1) * ROWS < order.selections.len() => {
                    self.current += 1
                }
                "confirm" => {
                    if order
                        .recipient
                        .as_ref()
                        .is_some_and(|s| s.trim().is_empty())
                        || !self.complete(assets, order)?
                        || order.body().is_err()
                    {
                        return Ok(None);
                    }
                    if order.selections.iter().any(|s| {
                        self.rules.goods[&s.goods].item == dnf_pvf::equipment::LETHE_CONFIRM
                    }) {
                        self.confirm_lethe = true;
                        return Ok(None);
                    }
                    self.busy = true;
                    return Ok(Some(order.clone()));
                }
                _ if op == "drop" && index < order.selections.len() => {
                    let order = self.order.as_mut().unwrap();
                    order.selections.remove(index);
                    if self.from_basket {
                        self.basket.remove(index);
                    }
                    if order.selections.is_empty() {
                        self.order = None;
                    } else {
                        self.current = self.current.min((order.selections.len() - 1) / ROWS);
                    }
                }
                _ => {}
            }
            break;
        }
        Ok(None)
    }

    /// 0x9EB28E 和 0x9EB2C6 的属性与期限使用同一行内的两个下拉框。
    fn avatar_row(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        [x, y]: [i32; 2],
        index: usize,
        item: u32,
        sel: &CashSelection,
        part: bool,
    ) -> Result<()> {
        let catalog = assets.equipment()?;
        let av = catalog.0[&item].avatar.as_ref().context("missing avatar")?;
        let options = av
            .select_ability
            .iter()
            .map(|opt| option_name(assets, opt, scene.npc_job))
            .collect::<Result<_>>()?;
        let selected = if part {
            sel.item_options
                .iter()
                .find(|t| t.0 == item)
                .map(|t| t.1 as usize)
        } else {
            (sel.option != u8::MAX).then_some(sel.option as usize)
        };
        let prompt = assets
            .strings
            .getStr(if av.select_ability.is_empty() {
                394
            } else {
                916
            })?
            .to_owned();
        let kind = if part { "part" } else { "attribute" };
        combo(
            scene,
            assets,
            font,
            &format!("cash:{kind}:{index}"),
            [
                x + if part { 48 } else { 42 },
                y + if part { 27 } else { 24 },
                231,
            ],
            options,
            selected,
            &prompt,
        )?;
        let mut periods = Vec::new();
        let mut selected = None;
        if !part {
            for &id in &self.periods[&item] {
                let g = &self.rules.goods[&id];
                if g.period == Some(sel.period) {
                    selected = Some(periods.len());
                }
                let q = quote(&catalog, g).context("missing choice")?;
                let days = if q.days == 0 {
                    assets.strings.getStr(23085)?.to_owned()
                } else {
                    assets
                        .strings
                        .getStr(42041)?
                        .replace("%d", &q.days.to_string())
                };
                let price = assets
                    .strings
                    .getStr(248)?
                    .replace("%d", &q.cera.to_string());
                periods.push(format!("{days}  {price}"));
            }
        }
        let prompt = assets
            .strings
            .getStr(if part { 23085 } else { 911 })?
            .to_owned();
        combo(
            scene,
            assets,
            font,
            &format!("cash:period:{index}"),
            [
                x + if part { 48 } else { 42 },
                y + if part { 48 } else { 46 },
                231,
            ],
            periods,
            selected,
            &prompt,
        )?;
        level(
            scene,
            assets,
            &format!("cash:row-level:{index}"),
            item,
            [x + 9, y + 48],
            true,
        )?;
        Ok(())
    }

    /// 套装与普通结算都按四行翻页，部件不拆分为可单独购买的商品。
    fn rows(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        order: &Purchase,
    ) -> Result<()> {
        let part = self.choice_page.is_some();
        let page = self.choice_page.unwrap_or(self.current);
        let len = if part {
            self.choices.len()
        } else {
            order.selections.len()
        };
        for i in (page * ROWS..len).take(ROWS) {
            let (row, item) = if part {
                self.choices[i]
            } else {
                (i, self.rules.goods[&order.selections[i].goods].item)
            };
            let sel = &order.selections[row];
            let g = &self.rules.goods[&sel.goods];
            let [x, top] = if part { [162, 67] } else { [80, 116] };
            let y = top + (i % ROWS) as i32 * 74;
            let owner = layout::image(scene, assets, &format!("cash:row:{i}"), CHECKOUT, 0, [x, y])?;
            let pos = [x + 8, y + 8];
            icon(scene, assets, &format!("cash:preview:{i}"), item, pos)?;
            scene.cash_product_slot(owner, pos, i.try_into()?, item, CashSlot::Checkout);
            let title = product_name(assets, item)?;
            label(
                scene,
                assets,
                font,
                &format!("cash:product:{i}"),
                title,
                [
                    x + if part { 48 } else { 42 },
                    y + if part { 13 } else { 7 },
                    215,
                ],
                0,
            )?;
            if part {
                layout::image(
                    scene,
                    assets,
                    &format!("cash:part-mark:{i}"),
                    layout::COMMON,
                    42,
                    [x + 258, y + 8],
                )?;
            } else {
                button(
                    scene,
                    assets,
                    &format!("cash:drop:{i}"),
                    [x + 261, y + 9],
                    layout::COMMON,
                    42,
                    self.busy,
                )?;
            }
            if part || g.category == Category::Avatar {
                self.avatar_row(scene, assets, font, [x, y], i, item, sel, part)?;
            } else {
                count(
                    scene,
                    assets,
                    &format!("cash:row-count:{i}"),
                    [x + 8, y + 8],
                    g.count,
                )?;
                let amount = quantity(assets, g.count)?;
                label(
                    scene,
                    assets,
                    font,
                    &format!("cash:amount:{i}"),
                    amount,
                    [x + 47, y + 30, 208],
                    0,
                )?;
                let q = quote(assets.equipped_catalog()?, g).context("missing price")?;
                let price = assets
                    .strings
                    .getStr(248)?
                    .replace("%d", &q.cera.to_string());
                label(
                    scene,
                    assets,
                    font,
                    &format!("cash:price:{i}"),
                    price,
                    [x + 54, y + 50, 210],
                    0,
                )?;
            }
        }
        let (prefix, pos) = if part {
            ("cash:parts", [260, 363])
        } else {
            ("cash:bill", [174, 411])
        };
        pager(scene, assets, font, prefix, pos, page, len.div_ceil(ROWS))
    }

    /// A85E96..A86039 的窗口原点 (76,58)，40×29 单元。属性页复用公共标题与遮罩。
    pub(super) fn draw_order(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
        order: &Purchase,
        balance: u32,
    ) -> Result<()> {
        scene.begin_modal();
        scene.modal_tint = Some((ControlId(scene.modal_start), [255, 255, 255, 102]));
        if self.confirm_lethe {
            let text = assets.strings.getStr(42103)?.to_owned();
            return crate::dialog::lethe_question(scene, assets, font, &text);
        }
        let parts = self.choice_page.is_some();
        let (pos, cells, title) = if parts {
            ([158, 28], [24, 30], 23090)
        } else {
            ([76, 58], [40, 29], 23065)
        };
        let title = assets.strings.getStr(title)?.to_owned();
        window::frame_at(
            scene,
            assets,
            font,
            pos,
            false,
            window::FrameStyle {
                name: "cash:dialog",
                cells,
                accessory: 15,
                title: &title,
            },
            true,
            None,
        )?;
        if let Some(page) = self.choice_page {
            layout::image(
                scene,
                assets,
                "cash:part-bg",
                "interface/cashshop/cs_setavataedit.img",
                0,
                [157, 45],
            )?;
            self.rows(scene, assets, font, order)?;
            for (key, x, text, disabled) in [
                ("back", 159, 19164, false),
                (
                    "forward",
                    247,
                    19165,
                    !self.page_ready(assets, order, page)?,
                ),
                ("cancel", 304, 23063, false),
            ] {
                let id = layout::numbered_button(
                    scene,
                    assets,
                    font,
                    &format!("cash:{key}"),
                    text,
                    [x, 396],
                    12,
                )?;
                SetEnableControl(scene, id, !(disabled))?;
            }
            return Ok(());
        }
        layout::image(scene, assets, "cash:bill", CHECKOUT, 1, [76, 73])?;
        layout::image(scene, assets, "cash:totals", CHECKOUT, 2, [367, 307])?;
        let prompt = assets.strings.getStr(23093)?.to_owned();
        label(scene, assets, font, "cash:prompt", prompt, [80, 91, 278], 1)?;
        let help = assets.strings.getStr(23066)?.to_owned();
        for (i, line) in help.lines().enumerate() {
            label(
                scene,
                assets,
                font,
                &format!("cash:help:{i}"),
                line.into(),
                [373, 85 + i as i32 * 13, 170],
                0,
            )?;
        }
        self.rows(scene, assets, font, order)?;
        let total = order
            .selections
            .iter()
            .try_fold(0i64, |sum, s| -> Result<_> {
                Ok(sum
                    + i64::from(
                        quote(assets.equipped_catalog()?, &self.rules.goods[&s.goods])
                            .context("missing price")?
                            .cera,
                    ))
            })?;
        let unit = assets.strings.getStr(23068)?.to_owned();
        let balance = i64::from(balance);
        for (id, y, value) in [
            (23071, 317, balance),
            (23072, 331, total),
            (23073, 359, balance - total),
        ] {
            let text = format!("{}{}", assets.strings.getStr(id)?, unit);
            label(
                scene,
                assets,
                font,
                &format!("cash:label:{id}"),
                text,
                [376, y, 90],
                0,
            )?;
            label(
                scene,
                assets,
                font,
                &format!("cash:value:{id}"),
                format!("{value} {unit}"),
                [458, y, 87],
                2,
            )?;
        }
        let line = assets.strings.getStr(23076)?.to_owned();
        label(scene, assets, font, "cash:line", line, [376, 344, 152], 0)?;
        if let Some(name) = &order.recipient {
            let title = assets.strings.getStr(5557)?.to_owned();
            label(
                scene,
                assets,
                font,
                "cash:recipient-title",
                title,
                [373, 256, 176],
                0,
            )?;
            editor(
                scene,
                assets,
                font,
                "cash:recipient",
                name,
                [373, 276, 176],
                12,
            )?;
        }
        for (key, x, text, frame) in [
            (
                "confirm",
                377,
                if order.recipient.is_none() {
                    23062
                } else {
                    23061
                },
                3,
            ),
            ("cancel", 434, 23063, 12),
            ("recharge", 491, 23064, 3),
        ] {
            let text = assets.strings.getStr(text)?.to_owned();
            let path = if frame == 3 { CHECKOUT } else { layout::COMMON };
            let id = scene.add_control(
                Control::new(
                    format!("cash:{key}"),
                    [x, 412],
                    Parameters::TextButton {
                        button: Button {
                            path: path.into(),
                            frames: [frame, frame + 1, frame + 2, frame + 3],
                        },
                        string_id: 0,
                    },
                )?,
                assets,
            )?;
            scene.set_text(id, &text, font)?;
            SetEnableControl(scene, id, !(self.busy))?;
        }
        Ok(())
    }
}
