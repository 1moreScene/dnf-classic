//! CashShopHandlers 逐件提交购物车。货号、套餐内容、价格和期限始终由服务端重读。
use crate::{Session, Store, Stored, avatar, mail, town_presence::notification};
use anyhow::{Context, Result, ensure};
use dnf_game::inventory::{
    self,
    cash_shop::{Grant, package, quote},
};
use dnf_protocol::{Frame, cash_shop::*, inventory::Item};
use dnf_pvf::cash_shop::Category;
use rand::Rng;
use rusqlite::{OptionalExtension, Transaction, params};

/// 复活币与金币都占用主背包的固定槽，不能按普通 STK 发放。
pub(crate) fn currency(slot: u16, value: u32) -> Result<Frame> {
    avatar::changed(
        0,
        vec![Item {
            slot,
            id: slot.into(),
            additional: value,
            ..Default::default()
        }],
    )
}

impl Store {
    /// 递归展开子礼包。祖先只约束当前路径，每个自选组准确消费一条选择。
    fn expand_package(
        &self,
        entry: Grant,
        ancestors: &mut Vec<u32>,
        s: &mut CashSelection,
        grants: &mut Vec<Grant>,
    ) -> Result<()> {
        ensure!(
            grants.len() < 100 && ancestors.len() < 16 && entry.count <= i32::MAX as u32,
            "invalid reward size"
        );
        if !self
            .equipment
            .1
            .stackables
            .get(&entry.id)
            .is_some_and(|it| it.kind == "[cera package]")
        {
            grants.push(entry);
            return Ok(());
        }
        ensure!(
            entry.days == 0 && !ancestors.contains(&entry.id),
            "invalid nested package"
        );
        ancestors.push(entry.id);
        let (mut items, groups) = package(&self.archive, &self.equipment, entry.id)?;
        for (group, choices) in groups.iter().enumerate() {
            let pos = s
                .choices
                .iter()
                .position(|&(id, i, _)| id == entry.id && usize::from(i) == group)
                .context("missing choice")?;
            let idx = s.choices.remove(pos).2;
            items.push(*choices.get(usize::from(idx)).context("wrong choice")?);
        }
        for mut it in items {
            it.count = it
                .count
                .checked_mul(entry.count)
                .context("package overflow")?;
            self.expand_package(it, ancestors, s, grants)?;
        }
        ancestors.pop();
        Ok(())
    }

    /// 商城直接发放和邮件领取共用同一入库路径，邮件转交时不重置期限。
    pub(super) fn receive_gift(
        &self,
        tx: &Transaction<'_>,
        row: &Stored,
        item: &Item,
        end: i64,
    ) -> Result<Option<Frame>> {
        if end != 0 && end <= avatar::now()? {
            return Ok(None);
        }
        if item.id == 1 {
            let coins=tx.query_row("UPDATE character_progress SET revival_coins=revival_coins+?2 WHERE character_id=?1 AND revival_coins+?2<=4294967295 RETURNING revival_coins",params![row.id,item.additional],|r|r.get::<_,u32>(0)).optional()?;
            return coins.map(|n| currency(1, n)).transpose();
        }
        if let Some(capacity) = inventory::cargo_reward_capacity(item.id) {
            return Ok(Some(Self::upgrade_cargo(tx, row.id, capacity)?));
        }
        let equ = self.equipment.0.get(&item.id);
        self.store_item_until(
            tx,
            row,
            item.id,
            if equ.is_some() { 1 } else { item.additional },
            0,
            if equ.is_some_and(|e| e.avatar.is_some()) {
                item.durability
            } else {
                0
            },
            end,
        )
    }

    /// 每个商品完全校验后再提交。提前返回时依靠 Transaction 回滚扣费、限购和先前的奖励行。
    fn buy_goods(
        &self,
        row: &Stored,
        recipient: Option<&str>,
        s: &CashSelection,
        reply: &mut PurchaseReply,
    ) -> Result<Vec<Frame>> {
        let mut updates = vec![];
        let Some(g) = self.cash_shop.goods.get(&s.goods) else {
            reply.error = Some(21);
            return Ok(vec![]);
        };
        reply.category = g.category as u32;
        let Some(price) = quote(&self.equipment, g) else {
            return Ok(vec![]);
        };
        if !price.accepts(g, s)
            || s.payment != 0
            || g.category == Category::Premium
            || g.item == 821
        {
            return Ok(vec![]);
        }
        let tx = self.database.unchecked_transaction()?;
        let target = if let Some(name) = recipient {
            if price.gold != 0
                || price.cera == 0
                || self.cash_shop.gift_disallowance.contains(&s.goods)
                || g.sticker == 99
                || g.limit_group != 0
            {
                return Ok(vec![]);
            }
            let Some(id) = tx
                .query_row(
                    "SELECT character_id FROM characters WHERE name=?1",
                    [name],
                    |r| r.get::<_, i64>(0),
                )
                .optional()?
            else {
                reply.error = Some(21);
                return Ok(vec![]);
            };
            if id == row.id {
                reply.error = Some(7);
                return Ok(vec![]);
            }
            Some(id)
        } else {
            if self.cash_shop.gift_only.contains(&s.goods) {
                return Ok(vec![]);
            }
            None
        };
        if g.limit_group!=0&&tx.execute("INSERT OR IGNORE INTO account_cash_purchase_limits(account_id,limit_group) SELECT account_id,?2 FROM characters WHERE character_id=?1",params![row.id,g.limit_group])?==0{return Ok(vec![])}
        if matches!(g.item, 50 | 57..=62) && target.is_none() {
            let current = tx.query_row(
                "SELECT cargo_capacity FROM character_progress WHERE character_id=?1",
                [row.id],
                |r| r.get::<_, u16>(0),
            )?;
            if g.count != 1 || inventory::cargo_reward_capacity(g.item) != current.checked_add(16) {
                return Ok(vec![]);
            }
        }
        let mut extras = s.clone();
        let mut grants = vec![];
        let base = Grant {
            id: g.item,
            count: g.count,
            days: price.days,
        };
        if g.category == Category::Package {
            self.expand_package(base, &mut vec![], &mut extras, &mut grants)?;
            if !extras.choices.is_empty() || target.is_some() && grants.len() > 36 {
                return Ok(vec![]);
            }
        } else {
            grants.push(base);
        }
        let Some(balance)=tx.query_row("UPDATE account_currency SET cera=cera-?2 WHERE account_id=(SELECT account_id FROM characters WHERE character_id=?1) AND cera>=?2 RETURNING cera",params![row.id,price.cera],|r|r.get::<_,u32>(0)).optional()? else{reply.error=Some(11);return Ok(vec![])};
        if price.gold != 0 {
            let Some(amount)=tx.query_row("UPDATE character_progress SET gold=gold-?2 WHERE character_id=?1 AND gold>=?2 RETURNING gold",params![row.id,price.gold],|r|r.get::<_,u32>(0)).optional()? else{reply.error=Some(10);return Ok(vec![])};
            updates.push(currency(0, amount)?);
        }
        let now = avatar::now()?;
        let mut attachments = 0;
        for grant in grants {
            let id = grant.id;
            let end = if grant.days == 0 {
                0
            } else {
                now + i64::from(grant.days) * 86400
            };
            let special = id == 1 || inventory::cargo_reward_capacity(id).is_some();
            let end = if special {
                end
            } else {
                self.grant_deadline(id, now, end)?
            };
            if end != 0 && end <= now {
                return Ok(vec![]);
            }
            let equ = self.equipment.0.get(&id);
            let repeats = if equ.is_some() { grant.count } else { 1 };
            attachments += repeats;
            if repeats > 100 || target.is_some() && attachments > 36 {
                return Ok(vec![]);
            }
            let av = equ.and_then(|it| it.avatar.as_ref());
            let abilities = av.map_or(0, |a| a.select_ability.len());
            let option = if g.category == Category::Avatar {
                s.option
            } else if av.is_some()
                && let Some(pos) = extras.item_options.iter().position(|&(n, _)| n == id)
            {
                extras.item_options.remove(pos).1
            } else {
                u8::MAX
            };
            if option != u8::MAX && usize::from(option) >= abilities {
                return Ok(vec![]);
            }
            if !special {
                inventory::destination(&self.equipment, &self.archive, id)?;
            }
            for _ in 0..repeats {
                let selection = if option != u8::MAX {
                    u16::from(option)
                } else if abilities != 0 {
                    rand::rng().random_range(0..abilities) as u16
                } else {
                    0
                };
                let mut item = if special {
                    Item {
                        id,
                        ..Default::default()
                    }
                } else {
                    inventory::template(&self.equipment, &self.archive, id, 0, selection)?.1
                };
                if equ.is_none() {
                    item.additional = grant.count
                }
                if let Some(to) = target {
                    // 邮件 97 的装扮字段固定三十字节，未镶嵌时也必须写出空孔。
                    if av.is_some() && item.avatar_sockets.is_empty() {
                        item.avatar_sockets.resize(30, 0);
                    }
                    mail::post(
                        &tx,
                        to,
                        &row.character.name,
                        &format!("{}赠送的商城礼物。", row.character.name),
                        0,
                        &item,
                    )?;
                    tx.execute(
                        "INSERT INTO cash_gifts VALUES(last_insert_rowid(),?1)",
                        [end],
                    )?;
                } else if let Some(frame) = self.receive_gift(&tx, row, &item, end)? {
                    updates.push(frame)
                } else {
                    reply.error = Some(4);
                    return Ok(vec![]);
                }
            }
            if g.category == Category::Package {
                reply.rewards.push((id, grant.count))
            }
        }
        if !extras.item_options.is_empty() {
            return Ok(vec![]);
        }
        tx.commit()?;
        reply.error = None;
        let mut b = vec![1];
        b.extend(balance.to_le_bytes());
        updates.push(notification(CERA, b));
        Ok(updates)
    }
}

impl Session {
    /// 67 是逐件应答，68 是 Citris 的独立按钮探测。无城镇租约不能改变余额。
    pub(super) fn cash_command(
        &mut self,
        store: &mut Store,
        frame: &Frame,
        out: &mut Vec<Frame>,
    ) -> Result<()> {
        if frame.opcode == CITRIS_CASH_BUTTON_PROBE {
            out.push(Frame {
                kind: 1,
                opcode: frame.opcode,
                body: if frame.body.is_empty() {
                    vec![1, 0, 0, 0, 0, 0, 0, 0, 0, 0]
                } else {
                    vec![0, 1]
                },
            });
            return Ok(());
        }
        let parsed = Purchase::parse(&frame.body).ok();
        let total = parsed.as_ref().map_or(1, |p| p.selections.len());
        for n in 0..total {
            let mut reply = PurchaseReply {
                error: Some(1),
                gift: frame.body.first() == Some(&1),
                category: u32::MAX,
                goods: 0,
                ordinal: (n + 1) as u32,
                total: total as u32,
                rewards: vec![],
            };
            if let Some(p) = &parsed {
                let s = &p.selections[n];
                reply.goods = s.goods;
                if self.item_owner(store).is_some()
                    && let Some(row) = self.selected.as_ref()
                {
                    let id = row.id;
                    match store.buy_goods(row, p.recipient.as_deref(), s, &mut reply) {
                        Ok(changes) if reply.error.is_none() => {
                            self.install_grant(store, id, &changes)?;
                            out.extend(changes)
                        }
                        Ok(_) => {}
                        Err(e) => eprintln!("商城货号 {} 结算失败 {e:#}", s.goods),
                    }
                }
            }
            out.push(Frame {
                kind: 1,
                opcode: BUY_CERASHOP_ITEM,
                body: reply.body()?,
            });
        }
        Ok(())
    }
}
