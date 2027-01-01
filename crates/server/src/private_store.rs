//! Citris60 PrivateStores。街道内持有摊位和访客，货物、成交与退还由角色库事务承载。
use crate::{
    Session, Store,
    avatar::changed,
    cash_shop::currency,
    db::{Connection, params},
    exchange::transfer_frames,
    mail,
    player_store::inventory_item,
    town_presence::notification,
};
use anyhow::{Context, Result, ensure};
use dnf_game::inventory::destination;
use dnf_protocol::{Frame, inventory::Item, private_store::*};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Registry {
    shops: BTreeMap<u16, Shop>,
    browsers: BTreeMap<u16, u16>,
}
struct Shop {
    id: i64,
    town: u8,
    area: u8,
    position: [u16; 2],
    title: String,
}
impl Registry {
    /// 开店准备中及浏览中的角色均不能接收其他玩家的交易。
    pub(super) fn contains(&self, actor: u16) -> bool {
        self.shops.contains_key(&actor) || self.browsers.contains_key(&actor)
    }
}
/// 资格以账号有效期为准，与客户端剩余倒计时无关。
pub(super) fn enabled(db: &Connection, id: i64) -> Result<bool> {
    use dnf_pvf::equipment::{AUCTION_COUPON, PRIVATE_STORE};
    Ok(crate::premium::active(db, id, PRIVATE_STORE)?
        || crate::premium::active(db, id, AUCTION_COUPON)?)
}
/// 只响应 66 的账号服务变更。首次选角已下发 USERINFO0，不需要重复广播。
pub(super) fn premium_changed(updates: &[Frame]) -> bool {
    use dnf_pvf::equipment::{AUCTION_COUPON, PRIVATE_STORE};
    updates.iter().any(|f| {
        f.kind == 0
            && f.opcode == dnf_protocol::inventory::PREMIUM
            && matches!(
                f.body.as_slice(),
                [2, 0, PRIVATE_STORE | AUCTION_COUPON, ..]
            )
    })
}
/// 账号可同时有两项资格。续期或其中一项到期时不能误删另一项维持的跟随对象。
pub(super) fn active_in(data: &dnf_protocol::player::PlayerData) -> bool {
    use dnf_pvf::equipment::{AUCTION_COUPON, PRIVATE_STORE};
    [PRIVATE_STORE, AUCTION_COUPON]
        .into_iter()
        .any(|k| data.premium_seconds(k) > 0)
}
/// 浏览、成交及收摊均从尚未成交的持久行取货，不信任客户端的物品或余额。
fn stock(db: &Connection, id: i64) -> Result<Vec<(u32, Item, i64)>> {
    let now = crate::avatar::now()?;
    db.prepare_cached("SELECT price,store_slot,item_id,additional,attribute,durability,sealed,enchant,enhance_type,enhance_value,avatar_sockets,expires_at
        FROM private_store_items WHERE character_id=?1 AND (expires_at=0 OR expires_at>?2) ORDER BY store_slot")?
        .query_map(params![id,now], |r|{
            let mut item=inventory_item(r)?;
            let end:i64=r.get(11)?;
            if end>0 && !item.avatar_sockets.is_empty(){
                item.additional=crate::avatar::remaining_seconds(end, now);
            }
            Ok((r.get(0)?,item,end))
        })?.collect()
}
/// 按参考服 ClosePrivateStoreLocked 投递未售物品，保留其原始品级和所有孔位。
fn return_mail(db: &Connection, id: i64, item: &Item, end: i64) -> Result<()> {
    mail::post_until(
        db,
        id,
        "Private store",
        "Unsold item returned",
        0,
        item,
        end,
    )
}
/// 开服或重新取得离线角色前，按原期限退回未收摊的寄售物品。投递和删除共用同一事务。
pub(super) fn recover_owner(tx: &crate::db::Transaction<'_>, id: i64) -> Result<()> {
    for (_, item, end) in stock(tx, id)? {
        return_mail(tx, id, &item, end)?;
    }
    tx.execute(
        "DELETE FROM private_store_items WHERE character_id=?1",
        [id],
    )?;
    Ok(())
}
/// 在接受任何连接前只回收上次退出未能完成收摊的实例。
pub(super) fn recover(db: &Connection) -> Result<()> {
    let tx = db.unchecked_transaction()?;
    let owners = tx
        .prepare("SELECT DISTINCT character_id FROM private_store_items")?
        .query_map([], |r| r.get::<_, i64>(0))?
        .collect::<Result<Vec<_>>>()?;
    for id in owners {
        recover_owner(&tx, id)?;
    }
    tx.commit()
}
impl Store {
    /// PrivateStores.CloseLocked 强制收摊还需要单独给店主发送 89。离区会抛弃尚未发出的 79。
    pub(super) fn close_private_store(&mut self, actor: u16) -> Result<()> {
        let open = self.private_stores.shops.contains_key(&actor);
        self.remove_private_store(actor)?;
        if open && self.parties.participant(actor).is_ok() {
            self.parties.whisper(
                actor,
                &Frame {
                    kind: 1,
                    opcode: REMOVE_PRIVATE_STORE,
                    body: vec![1],
                },
            );
        }
        Ok(())
    }
    /// 选角、换线、离区、开始副本、到期与主动关闭统一撤销。先提交返还，再移除摊位和访客。
    fn remove_private_store(&mut self, actor: u16) -> Result<()> {
        self.private_stores.browsers.remove(&actor);
        let Some(shop) = self.private_stores.shops.get(&actor) else {
            return Ok(());
        };
        let id = shop.id;
        let mut updates = vec![];
        let mut deadline: Option<i64> = None;
        if !shop.title.is_empty() {
            let tx = self.database.unchecked_transaction()?;
            let before = self
                .parties
                .participant(actor)
                .ok()
                .filter(|(row, _)| row.id == id)
                .map(|(_, data)| &data.inventory);
            let mut bag = before.cloned();
            for (_, item, end) in stock(&tx, id)? {
                if let Some(current) = &mut bag
                    && self
                        .receive_transfer_until(&tx, id, &item, current, end)?
                        .is_some()
                {
                    if end > 0 {
                        deadline = Some(deadline.map_or(end, |old| old.min(end)));
                    }
                    continue;
                }
                return_mail(&tx, id, &item, end)?;
            }
            if let Some((old, after)) = before.zip(bag.as_ref()) {
                updates = transfer_frames(old, after)?;
            }
            tx.execute(
                "DELETE FROM private_store_items WHERE character_id=?1",
                [id],
            )?;
            tx.commit()?;
        } else if let Ok((_, data)) = self.parties.participant(actor) {
            // CloseLocked 也刷新尚在准备中的背包，解除所有临时预留。
            updates = transfer_frames(&data.inventory, &data.inventory)?;
        }
        if let Some(end) = deadline {
            self.parties.schedule_pickup_expiry(actor, end);
        }
        let result = if updates.is_empty() {
            Ok(())
        } else {
            self.publish_character(id, updates)
        };
        self.forget_private_store(actor);
        result
    }
    /// 仅撤销街道上的摊位和访客。断线收摊回滚时，数据库中的原物留待下次选角回收。
    pub(super) fn forget_private_store(&mut self, actor: u16) {
        if self.private_stores.shops.remove(&actor).is_none() {
            return;
        }
        self.private_stores.browsers.retain(|&visitor, owner| {
            if *owner != actor {
                return true;
            }
            if self.parties.participant(visitor).is_ok() {
                self.parties
                    .whisper(visitor, &notification(FORCE_REMOVE, vec![]));
            }
            false
        });
        self.town
            .send_to_area(actor, &notification(REMOVED, actor.to_le_bytes().to_vec()));
    }
}
impl Session {
    /// 参考服 List 仅发送同频道、同一公开街道现存的摊位，准备中的标题为空。
    pub(super) fn private_stores_in_area(&self, store: &Store) -> Result<Frame> {
        let mut b = vec![0];
        for (&actor, shop) in &store.private_stores.shops {
            if actor == self.actor_id || !store.parties.same_street(self.actor_id, actor) {
                continue;
            }
            b.extend(actor.to_le_bytes());
            put_title(&mut b, &shop.title)?;
            b.extend([u8::from(!shop.title.is_empty()), shop.town, shop.area]);
            for x in shop.position {
                b.extend(x.to_le_bytes())
            }
            b[0] += 1;
            if b[0] == u8::MAX {
                break;
            }
        }
        Ok(notification(PRIVATE_STORE_LIST, b))
    }
    /// 与账号权益刷新共用秒级检查。无商店的连接不访问物品库。
    pub(super) fn check_private_store(&mut self, store: &mut Store) -> Result<()> {
        if let Some(shop) = store.private_stores.shops.get(&self.actor_id)
            && (self.commerce_owner(store) != Some(shop.id) || !enabled(&store.database, shop.id)?)
        {
            store.close_private_store(self.actor_id)?;
            store.parties.sync_progress(self);
            mail::deliver_notices(store);
        }
        Ok(())
    }
    /// Handle_PRIVATE_STORE 的成功回执与变更按原顺序共用队列。88 的回执先于 78，仍直接写出。
    pub(super) fn private_store(
        &mut self,
        store: &mut Store,
        f: &Frame,
    ) -> Result<Option<Vec<u8>>> {
        let mut after = Vec::new();
        let body = self.private_store_command(store, f, &mut after)?;
        if body.first() == Some(&1)
            && matches!(
                f.opcode,
                BUY_PRIVATE_STORE_ITEM | COMPLETE_PRIVATE_STORE | REMOVE_PRIVATE_STORE
            )
        {
            store.parties.whisper(
                self.actor_id,
                &Frame {
                    kind: 1,
                    opcode: f.opcode,
                    body,
                },
            );
            for delta in after {
                store.parties.whisper(self.actor_id, &delta);
            }
            return Ok(None);
        }
        Ok(Some(body))
    }
    /// 只在开张事务提交后允许浏览。分堆购买的额外回执和背包变更紧随首个购买回执。
    fn private_store_command(
        &mut self,
        store: &mut Store,
        f: &Frame,
        updates: &mut Vec<Frame>,
    ) -> Result<Vec<u8>> {
        let actor = self.actor_id;
        let reject = vec![0, 3];
        let (Some(id), Some(area)) = (self.commerce_owner(store), self.area.as_ref()) else {
            return Ok(reject);
        };
        let Ok(cmd) = Command::parse(f) else {
            return Ok(if f.opcode == BUY_PRIVATE_STORE_ITEM {
                vec![0, 57]
            } else {
                reject
            });
        };
        if store.disjoint_shops.contains_key(&actor) || !store.town.contains(actor) {
            return Ok(reject);
        }
        match cmd {
            Command::Create {
                town,
                area: street,
                position,
            } => {
                let kind = store
                    .channels
                    .script
                    .channel(crate::SERVER_GROUP, self.channel)?
                    .kind;
                if matches!(kind, 4..=10 | 13)
                    || (area.town, area.area) != (town, street)
                    || store.private_stores.contains(actor)
                    || !enabled(&store.database, id)?
                {
                    return Ok(reject);
                }
                let mut b = actor.to_le_bytes().to_vec();
                b.extend([town, street]);
                for x in position {
                    b.extend(x.to_le_bytes())
                }
                store.private_stores.shops.insert(
                    actor,
                    Shop {
                        id,
                        town,
                        area: street,
                        position,
                        title: String::new(),
                    },
                );
                store.town.send_to_area(actor, &notification(CREATED, b));
            }
            Command::Close => {
                store.remove_private_store(actor)?;
                store.parties.sync_progress(self);
            }
            Command::Exit => {
                store.private_stores.browsers.remove(&actor);
            }
            Command::Enter(owner) => {
                store.private_stores.browsers.remove(&actor);
                let Some(shop) = store.private_stores.shops.get(&owner) else {
                    return Ok(reject);
                };
                if actor == owner
                    || shop.title.is_empty()
                    || store.private_stores.shops.contains_key(&actor)
                    || !store.parties.same_street(actor, owner)
                    || store.parties.participant(owner)?.0.id != shop.id
                    || !enabled(&store.database, shop.id)?
                {
                    return Ok(reject);
                }
                let rows = stock(&store.database, shop.id)?;
                let mut b = vec![1];
                b.extend(owner.to_le_bytes());
                b.push(rows.len().try_into()?);
                for (price, i, _) in rows {
                    b.extend(i.slot.to_le_bytes());
                    b.extend(price.to_le_bytes());
                    put_item(&mut b, &i)?;
                }
                store.private_stores.browsers.insert(actor, owner);
                return Ok(b);
            }
            Command::Complete { title, items } => {
                let Some(shop) = store.private_stores.shops.get(&actor) else {
                    return Ok(reject);
                };
                if !shop.title.is_empty()
                    || shop.id != id
                    || (area.town, area.area) != (shop.town, shop.area)
                {
                    return Ok(reject);
                }
                let tx = store.database.unchecked_transaction()?;
                if !enabled(&tx, id)? || !stock(&tx, id)?.is_empty() {
                    return Ok(reject);
                }
                let mut total = 0u64;
                let data = self.loading_data.as_ref().context("缺少摊主背包")?;
                let mut changes = vec![];
                for request in items {
                    let Some(source) = data.inventory.item(request.space, request.source) else {
                        return Ok(reject);
                    };
                    let Ok(dst) = destination(&store.equipment, &store.archive, source.id) else {
                        return Ok(reject);
                    };
                    // PrivateStores.Complete 只允许宠物栏中的蛋；宠物本体有 UID，胶囊也不可出售。
                    if request.space == 7
                        && dnf_protocol::inventory::CREATURE_SLOTS.contains(&request.source)
                        && store
                            .equipment
                            .item_info(&store.archive, source.id)?
                            .number("[sub type]")
                            != Some(1)
                    {
                        return Ok(reject);
                    }
                    let amount = if dst.stackable { request.additional } else { 1 };
                    total += u64::from(request.price) * u64::from(amount);
                    if total > i32::MAX as u64 {
                        return Ok(reject);
                    }
                    let Some((i, row, end)) =
                        store.take_exchange_transfer(&tx, id, request.space, source, amount)?
                    else {
                        return Ok(reject);
                    };
                    tx.execute("INSERT INTO private_store_items(character_id,store_slot,price,item_id,additional,attribute,durability,sealed,enchant,enhance_type,enhance_value,avatar_sockets,expires_at)
                       VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",params![id,request.slot,request.price,i.id,i.additional,i.attribute,i.durability,i.sealed,i.enchant,i.enhance_type,i.enhance_value,i.avatar_sockets,end])?;
                    changes.push(changed(request.space, vec![row])?);
                }
                let mut b = actor.to_le_bytes().to_vec();
                put_title(&mut b, &title)?;
                let mut preview = data.inventory.clone();
                for change in &changes {
                    preview.apply(&change.body, false)?;
                }
                let changes = transfer_frames(&data.inventory, &preview)?;
                tx.commit()?;
                store
                    .private_stores
                    .shops
                    .get_mut(&actor)
                    .context("缺少准备中的摊位")?
                    .title = title;
                self.install_updates(store, &changes)?;
                for change in &changes {
                    store.parties.whisper(actor, change);
                }
                store
                    .town
                    .send_to_area(actor, &notification(COMPLETE_DISPLAY, b));
            }
            Command::Buy { slot, amount } => {
                return self.buy_private_store(store, id, slot, amount, updates);
            }
        }
        Ok(vec![1])
    }
    /// BuyPrivateStore 以访客会话反查摊主。受让、双方金币和托管减量在同一事务中完成。
    fn buy_private_store(
        &mut self,
        store: &mut Store,
        id: i64,
        slot: u16,
        amount: u32,
        updates: &mut Vec<Frame>,
    ) -> Result<Vec<u8>> {
        let fail = |code| Ok(vec![0, code]);
        let Some(&owner) = store.private_stores.browsers.get(&self.actor_id) else {
            return fail(21);
        };
        let Some(shop) = store.private_stores.shops.get(&owner) else {
            return fail(58);
        };
        if shop.title.is_empty() || !store.parties.same_street(self.actor_id, owner) {
            return fail(21);
        }
        let (seller, remote) = store.parties.participant(owner)?;
        let seller_id = seller.id;
        if seller_id == id || seller_id != shop.id {
            return fail(21);
        }
        let local = self.loading_data.as_ref().context("缺少买家背包")?;
        let tx = store.database.unchecked_transaction()?;
        if !enabled(&tx, seller_id)? {
            return fail(3);
        }
        let Some((price, mut item, end)) = stock(&tx, seller_id)?
            .into_iter()
            .find(|(_, i, _)| i.slot == slot)
        else {
            return fail(57);
        };
        let dst = destination(&store.equipment, &store.archive, item.id)?;
        let available = if dst.stackable { item.additional } else { 1 };
        let Some(left) = available.checked_sub(amount) else {
            return fail(57);
        };
        if dst.stackable {
            item.additional = amount;
        }
        let before = local.inventory.currency(0).context("缺少买家金币")?;
        let balance = remote.inventory.currency(0).context("缺少摊主金币")?;
        let Ok(Some(limit)) = store.gold_limit(seller.character.level) else {
            return fail(21);
        };
        let Some(gross) = price
            .checked_mul(amount)
            .filter(|&v| balance.checked_add(v).is_some_and(|n| n <= limit))
        else {
            store
                .parties
                .whisper(owner, &notification(SOLD, vec![0, 22]));
            return fail(22);
        };
        let Some(after) = before.checked_sub(gross) else {
            return fail(10);
        };
        let percent = if store
            .channels
            .script
            .channel(crate::SERVER_GROUP, self.channel)?
            .kind
            == 3
        {
            3
        } else {
            4
        };
        let fee = (u64::from(gross) * percent / 100) as u32;
        let income = balance + gross - fee;
        let mut preview = local.inventory.clone();
        let Some((_, rows)) = store.receive_transfer_until(&tx, id, &item, &mut preview, end)?
        else {
            return fail(4);
        };
        for (who, old, new) in [(id, before, after), (seller_id, balance, income)] {
            if tx.execute(
                "UPDATE character_progress SET gold=?1 WHERE character_id=?2 AND gold=?3",
                params![new, who, old],
            )? != 1
            {
                return fail(3);
            }
        }
        let count = if left == 0 {
            tx.execute("DELETE FROM private_store_items WHERE character_id=?1 AND store_slot=?2 AND item_id=?3",params![seller_id,slot,item.id])?
        } else {
            tx.execute("UPDATE private_store_items SET additional=?1 WHERE character_id=?2 AND store_slot=?3 AND additional=?4",params![left,seller_id,slot,available])?
        };
        ensure!(count == 1, "成交时商店库存已改变");
        let mut delta = slot.to_le_bytes().to_vec();
        delta.extend(amount.to_le_bytes());
        let sold = notification(PRIVATE_STORE_ITEM, delta);
        let sale = Sale {
            balance: income,
            item: item.id,
            slot,
            amount,
            buyer: self
                .selected
                .as_ref()
                .context("缺少买家")?
                .character
                .name
                .clone(),
            gross,
            fee,
        }
        .body()?;
        let mut reply = vec![1];
        reply.extend(after.to_le_bytes());
        reply.extend(
            local
                .inventory
                .currency(2)
                .context("缺少胜点")?
                .to_le_bytes(),
        );
        let cera=tx.query_row("SELECT cera FROM account_currency JOIN characters USING(account_id) WHERE character_id=?1",[id],|r|r.get::<_,u32>(0))?;
        reply.extend(cera.to_le_bytes());
        // Buy 为每个被补堆的目标格给出一帧 85，最后发送空间 0、1 和宠物增量。
        let mut receipts = vec![];
        for row in rows {
            let mut body = reply.clone();
            body.extend(row.slot.to_le_bytes());
            put_item(&mut body, &row)?;
            receipts.push(Frame {
                kind: 1,
                opcode: BUY_PRIVATE_STORE_ITEM,
                body,
            });
        }
        ensure!(!receipts.is_empty(), "成交没有目标格");
        let reply = receipts.remove(0).body;
        preview.apply(&currency(0, after)?.body, false)?;
        let changes = transfer_frames(&local.inventory, &preview)?;
        tx.commit()?;
        if end > 0 {
            store.parties.schedule_pickup_expiry(self.actor_id, end);
        }
        for (&visitor, &target) in &store.private_stores.browsers {
            if target == owner && store.parties.same_street(visitor, owner) {
                store.parties.whisper(visitor, &sold);
            }
        }
        // 原 82 已携带净收入结算后的持金。一次更新摊主在线资料，避免追加重复的 14。
        store.publish_character(seller_id, vec![notification(SOLD, sale)])?;
        self.install_updates(store, &changes)?;
        updates.extend(receipts);
        updates.extend(changes);
        Ok(reply)
    }
}
