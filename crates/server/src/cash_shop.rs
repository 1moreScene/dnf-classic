//! CashShopHandlers 逐件提交购物车。货号、套餐内容、价格和期限始终由服务端重读。
use crate::{Session, Store, Stored, avatar, mail, town_presence::notification};
use anyhow::Result;
use dnf_game::inventory::{
    self,
    cash_shop::{Grant, cargo_offer, expand_package, is_cargo_upgrade, quote},
};
use dnf_protocol::{Frame, cash_shop::*, inventory::Item};
use dnf_pvf::cash_shop::Category;
use rand::Rng;
use crate::db::{OptionalExtension, Transaction, params};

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

/// 通知 53 的子类型 1 保存账号点券总额，购物券与商城支付使用同一格式。
fn balance_notice(balance: u32) -> Frame {
    let mut body = vec![1];
    body.extend(balance.to_le_bytes());
    notification(CERA, body)
}

/// CharacterStore.Trade.cs:526 与扣券共用事务。只允许给当前角色所属账号入账。
pub(crate) fn credit_voucher(
    tx: &Transaction<'_>,
    account: i64,
    owner: i64,
    amount: u32,
) -> Result<Option<Frame>> {
    let value = tx.update_value(
        "UPDATE account_currency SET cera=LEAST(2000000000,cera+?3)
         WHERE account_id=?1 AND EXISTS(SELECT 1 FROM characters WHERE character_id=?2 AND account_id=?1)",
        params![account, owner, amount], "SELECT cera FROM account_currency WHERE account_id=?1", account, |r| r.get::<_,u32>(0),
    ).optional()?;
    Ok(value.map(balance_notice))
}

impl Store {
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
        if let Some(contract) = self.equipment.1.premium.contract(item.id) {
            return Ok(Some(
                self.extend_contract(tx, row.id, contract, item.additional)?
                    .0,
            ));
        }
        if item.id == 1 {
            let coins=tx.update_value("UPDATE character_progress SET revival_coins=revival_coins+?2 WHERE character_id=?1 AND revival_coins BETWEEN 0 AND 2147483647-?2",params![row.id,item.additional],"SELECT revival_coins FROM character_progress WHERE character_id=?1", row.id, |r|r.get::<_,u32>(0)).optional()?;
            return coins.map(|n| currency(1, n)).transpose();
        }
        if let Some(capacity) = inventory::cargo_reward_capacity(item.id) {
            return Ok(Some(Self::upgrade_cargo(tx, row.id, capacity)?));
        }
        // 邮件附件已保存购买时的孔位和属性，领取时不能按物品编号重新生成。
        let mut template = item.clone();
        let amount = if self.equipment.0.contains_key(&item.id) {
            1
        } else {
            std::mem::replace(&mut template.additional, 1)
        };
        self.store_template_until(tx, row, template, amount, end)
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
        let countdown = self.cash_shop.countdown == Some(s.goods);
        if (!countdown && !price.accepts(g, s))
            || s.payment != 0
            || (g.category == Category::Premium
                && self.equipment.1.premium.contract(g.item).is_none()
                && g.item != dnf_pvf::equipment::LETHE_CONFIRM)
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
        if g.limit_group!=0&&tx.insert_if_absent("INSERT INTO account_cash_purchase_limits(account_id,limit_group) SELECT account_id,?2 FROM characters WHERE character_id=?1",params![row.id,g.limit_group])?==0{return Ok(vec![])}
        if is_cargo_upgrade(g) && target.is_none() {
            let current = tx.query_row(
                "SELECT cargo_capacity FROM character_progress WHERE character_id=?1",
                [row.id],
                |r| r.get::<_, u16>(0),
            )?;
            if g.count != 1 || cargo_offer(Some(current)) != Some((s.goods, g.item)) {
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
            expand_package(
                &self.archive,
                &self.equipment,
                base,
                &mut vec![],
                &mut extras,
                &mut grants,
            )?;
            if !extras.choices.is_empty() || target.is_some() && grants.len() > 36 {
                return Ok(vec![]);
            }
        } else {
            grants.push(base);
        }
        let Some(balance)=tx.update_value("UPDATE account_currency SET cera=cera-?2 WHERE account_id=(SELECT account_id FROM characters WHERE character_id=?1) AND cera>=?2",params![row.id,price.cera],"SELECT cera FROM account_currency WHERE account_id=(SELECT account_id FROM characters WHERE character_id=?1)", row.id, |r|r.get::<_,u32>(0)).optional()? else{reply.error=Some(11);return Ok(vec![])};
        if price.gold != 0 {
            let Some(amount)=tx.update_value("UPDATE character_progress SET gold=gold-?2 WHERE character_id=?1 AND gold>=?2",params![row.id,price.gold],"SELECT gold FROM character_progress WHERE character_id=?1", row.id, |r|r.get::<_,u32>(0)).optional()? else{reply.error=Some(10);return Ok(vec![])};
            updates.push(currency(0, amount)?);
        }
        if countdown {
            // CharacterStore.Trade.RequireEmptyRevival 与扣点券共用事务，余额变化时整笔撤销。
            let coin = crate::experience::grant_coins(&tx, row.id, 0, g.count)?;
            updates.push(avatar::changed(0, vec![coin])?);
        } else {
            let sockets = (g.category == Category::Avatar).then_some(price.sockets);
            match self.deliver_grants(
                &tx,
                row,
                target,
                g.category,
                sockets,
                grants,
                extras,
                &mut reply.rewards,
            )? {
                Ok(frames) => updates.extend(frames),
                Err(code) => {
                    reply.error = Some(code);
                    return Ok(vec![]);
                }
            }
        }
        tx.commit()?;
        reply.error = None;
        updates.push(balance_notice(balance));
        Ok(updates)
    }

    /// 项目自助领取和本机 GM 按同一份契约表及商城礼包明细发放，不虚构未上架的商城货号。
    pub(super) fn grant_requested_item(
        &self,
        tx: &Transaction<'_>,
        row: &Stored,
        id: u32,
        count: u32,
        selection: u16,
        claim: bool,
    ) -> Result<Option<Vec<Frame>>> {
        let rules = &self.equipment.1;
        let mut extras = CashSelection::normal(id);
        let base = Grant { id, count, days: 0 };
        let mut grants = Vec::new();
        let package = rules
            .stackables
            .get(&id)
            .is_some_and(|v| v.kind == "[cera package]");
        if package {
            expand_package(
                &self.archive,
                &self.equipment,
                base,
                &mut vec![],
                &mut extras,
                &mut grants,
            )?;
        } else if let Some(rewards) = inventory::contract_booster(
            &self.equipment, id, count, row.character.level.into(), avatar::now()?, claim,
        )? {
            grants = rewards;
        } else {
            grants.push(base);
        }
        if !grants.iter().any(|g| {
            rules.premium.contract(g.id).is_some() || g.id == dnf_pvf::equipment::LETHE_CONFIRM
        }) {
            return Ok(self
                .store_item(tx, row, id, count, 0, selection)?
                .map(|f| vec![f]));
        }
        let category = if package || grants.iter().any(|g| g.id != id) {
            Category::Package
        } else {
            Category::Premium
        };
        match self.deliver_grants(tx, row, None, category, None, grants, extras, &mut vec![])? {
            Ok(frames) => Ok(Some(frames)),
            Err(4) => Ok(None),
            Err(_) => anyhow::bail!("invalid contract grant"),
        }
    }

    /// 单次领取或购买的所有契约、货币与物品共用调用者的事务，失败不发布任何部分结果。
    fn deliver_grants(
        &self,
        tx: &Transaction<'_>,
        row: &Stored,
        target: Option<i64>,
        category: Category,
        sockets: Option<[u16; 5]>,
        grants: Vec<Grant>,
        mut extras: CashSelection,
        rewards: &mut Vec<(u32, u32)>,
    ) -> Result<Result<Vec<Frame>, u8>> {
        let mut updates = vec![];
        let now = avatar::now()?;
        let mut attachments = 0;
        for grant in grants {
            let id = grant.id;
            let end = if grant.days == 0 {
                0
            } else {
                now + i64::from(grant.days) * 86400
            };
            if id == dnf_pvf::equipment::LETHE_CONFIRM {
                if target.is_some() || grant.count != 1 {
                    return Ok(Err(1));
                }
                let Some(frame) = crate::premium::confirm(tx, row.id)? else {
                    return Ok(Err(1));
                };
                updates.push(frame);
                continue;
            }
            let contract = self.equipment.1.premium.contract(id);
            if category == Category::Package && target.is_some() && contract.is_some() {
                return Ok(Err(1));
            }
            let special =
                contract.is_some() || id == 1 || inventory::cargo_reward_capacity(id).is_some();
            let end = if special {
                end
            } else {
                self.grant_deadline(id, now, end)?
            };
            if end != 0 && end <= now {
                return Ok(Err(1));
            }
            let equ = self.equipment.0.get(&id);
            let repeats = if equ.is_some() { grant.count } else { 1 };
            attachments += repeats;
            if repeats > 100 || target.is_some() && attachments > 36 {
                return Ok(Err(1));
            }
            let av = equ.and_then(|it| it.avatar.as_ref());
            let abilities = av.map_or(0, |a| a.select_ability.len());
            let option = if category == Category::Avatar {
                extras.option
            } else if av.is_some()
                && let Some(pos) = extras.item_options.iter().position(|&(n, _)| n == id)
            {
                extras.item_options.remove(pos).1
            } else {
                u8::MAX
            };
            if option != u8::MAX && usize::from(option) >= abilities {
                return Ok(Err(1));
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
                    let sockets = if category == Category::Avatar {
                        sockets
                    } else {
                        (end != 0).then_some([0; 5])
                    };
                    inventory::template_with_sockets(
                        &self.equipment,
                        &self.archive,
                        id,
                        0,
                        selection,
                        sockets,
                    )?
                    .1
                };
                if equ.is_none() {
                    item.additional = grant.count
                }
                if let Some(to) = target {
                    mail::post(
                        tx,
                        to,
                        &row.character.name,
                        &format!("{}赠送的商城礼物。", row.character.name),
                        0,
                        &item,
                    )?;
                    tx.execute(
                        "INSERT INTO cash_gifts VALUES(LAST_INSERT_ID(),?1)",
                        [end],
                    )?;
                } else if let Some(contract) = contract {
                    let (frame, saved) = self.extend_contract(tx, row.id, contract, grant.count)?;
                    updates.push(frame);
                    if saved {
                        updates.push(crate::premium::lethe_notice(2));
                    }
                } else if let Some(frame) = self.receive_gift(tx, row, &item, end)? {
                    updates.push(frame)
                } else {
                    return Ok(Err(4));
                }
            }
            if category == Category::Package {
                rewards.push((id, grant.count))
            }
        }
        if !extras.item_options.is_empty() {
            return Ok(Err(1));
        }
        Ok(Ok(updates))
    }
}

impl Session {
    /// 67 是逐件应答，68 是 Citris 的独立按钮探测。死亡期间只开放倒计时的单枚原价购买。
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
                let eligible = if Some(s.goods) == store.cash_shop.countdown {
                    reply.category = Category::Coin as u32;
                    store.cash_shop.countdown_coin().is_some()
                        && p.countdown_goods() == Some(s.goods)
                        && self.selected.as_ref().is_some_and(|row| store.leases.contains(&row.id))
                        && self.loading_data.as_ref().and_then(|d| d.inventory.currency(1)) == Some(0)
                        && self.can_buy_revival_coin(store)
                } else {
                    self.item_owner(store).is_some()
                };
                if eligible
                    && let Some(row) = self.selected.as_ref()
                {
                    let id = row.id;
                    match store.buy_goods(row, p.recipient.as_deref(), s, &mut reply) {
                        Ok(changes) if reply.error.is_none() => {
                            self.install_grant(store, id, &changes)?;
                            out.extend(changes)
                        }
                        Ok(_) => {}
                        Err(e) => server_error!("商城货号 {} 结算失败 {e:#}", s.goods),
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
