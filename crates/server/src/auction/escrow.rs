//! CharacterStore.Auction 的托管交易。每笔挂单用 revision 和 closed 保证只结算一次。
use super::*;
use dnf_protocol::inventory::{CNRDInventory, CREATURE_SLOTS};
use dnf_pvf::equipment::AUCTION_COUPON;

const LIFETIME: i64 = 259_200;
const EXPIRE_BATCH: usize = 32;
const SENDER: &str = "Auction";
/// 成功时返回本次应扣金币，由会话在同一事务核对余额并生成通知。
type Outcome = Result<Result<u32, u8>>;

#[derive(Default)]
pub(super) struct Notices(Vec<(i64, AuctionResult)>);

impl Notices {
    /// 423170 写入当前邮件数。同一事务内一人可收到多封邮件，只查一次最终数量。
    /// 提交成功后才按原投递顺序发送 181。离线角色下次入城走通用的通知 99。
    pub(super) fn commit(mut self, tx: Transaction<'_>, store: &Store) -> Result<()> {
        use std::collections::btree_map::Entry;
        let mut counts = std::collections::BTreeMap::new();
        for (recipient, notice) in &mut self.0 {
            let count = match counts.entry(*recipient) {
                Entry::Occupied(entry) => *entry.get(),
                Entry::Vacant(entry) => *entry.insert(mail::pending(&tx, *recipient)?),
            };
            notice.mail_count = count.min(i64::from(i16::MAX)) as i16;
        }
        tx.commit()?;
        for (recipient, notice) in self.0 {
            let frame = crate::town_presence::notification(AUCTION_RESULT, notice.body());
            store.notify_character(recipient, &frame);
        }
        Ok(())
    }
}

impl Store {
    /// 服务端按背包中的实例和有效账号权益登记，入库时固定期限、价格及手续费率。
    pub(super) fn register_auction(
        &self,
        tx: &Transaction<'_>,
        id: i64,
        reg: &Registration,
        inventory: &CNRDInventory,
        balance: u32,
        now: i64,
        updates: &mut Vec<Frame>,
    ) -> Outcome {
        if !reg.valid() {
            return Ok(Err(150));
        }
        let Some(source) = inventory
            .item(reg.space, u16::from(reg.slot))
            .filter(|s| s.id == reg.item)
        else {
            return Ok(Err(146));
        };
        if !matches!(reg.space, 0 | 1 | 7) || !self.auction_catalog.can_list(source.id) {
            return Ok(Err(149));
        }
        let stackable = self.stackables.contains(&source.id);
        if reg.count > if stackable { source.additional } else { 1 } {
            return Ok(Err(144));
        }
        if reg.space == 7
            && CREATURE_SLOTS.contains(&source.slot)
            && self
                .equipment
                .0
                .get(&source.id)
                .and_then(|e| e.parameters.as_ref()?.sub_type)
                != Some(1)
        {
            return Ok(Err(149));
        }
        let coupon = premium::active(tx, id, AUCTION_COUPON)?;
        let info = self.equipment.item_info(&self.archive, source.id)?;
        if !coupon && dnf_pvf::auction::requires_coupon(&info) {
            return Ok(Err(149));
        }
        let limit = if coupon { 30 } else { 10 };
        let count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM auction_escrow WHERE seller=?1 AND closed=0",
            [id],
            |r| r.get(0),
        )?;
        if count >= limit {
            return Ok(Err(149));
        }
        if balance < DEPOSIT {
            return Ok(Err(145));
        }
        let Some((item, change, expires)) =
            self.take_transfer_with_deadline(tx, id, reg.space, source, reg.count, true)?
        else {
            return Ok(Err(149));
        };
        let quality = if stackable {
            -1
        } else {
            i64::from(item.additional)
        };
        let fee = if coupon { 3 } else { 5 };
        // 961D36 同价按仅一口价发送。未填一栏在数据库和回包中始终保留 FFFFFFFF。
        let starting = if reg.bid == reg.buyout {
            u32::MAX
        } else {
            reg.bid
        };
        tx.execute("INSERT INTO auction_escrow(seller,created_at,space,slot,item,count,durability,enhance_type,
            enhance_value,sealed,attr,expires_at,bid,buyout,deadline,fee_percent,enchant_card,quality_seed,avatar_sockets)
            VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19)",
            params![id,now,reg.space,reg.slot,item.id,reg.count,item.durability,item.enhance_type,item.enhance_value,
                item.sealed,item.attribute,expires,starting,reg.buyout,now+LIFETIME,fee,item.enchant,quality,item.avatar_sockets])?;
        updates.push(avatar::changed(reg.space, vec![change])?);
        Ok(Ok(DEPOSIT))
    }
}

struct Escrow {
    id: i64,
    item: Item,
    seller: i64,
    bidder: i64,
    highest: u32,
    fee: u32,
    expires: i64,
    deadline: i64,
    bid: u32,
    buyout: u32,
    revision: i64,
}

impl Escrow {
    /// 在同一事务锁定最新未结行，避免跨频道读到旧快照。
    fn lock(tx: &Transaction<'_>, id: i64) -> Result<Option<Self>> {
        tx.query_row_for_update("SELECT space,slot,item,CASE WHEN quality_seed<0 THEN count ELSE quality_seed END,
            attr,durability,sealed,enchant_card,enhance_type,enhance_value,avatar_sockets,
            seller,bidder,highest_bid,fee_percent,expires_at,deadline,bid,buyout,revision FROM auction_escrow WHERE id=?1 AND closed=0",
            [id], |r|Ok(Self{id,item:crate::player_store::inventory_item(r)?,seller:r.get(11)?,bidder:r.get(12)?,highest:r.get(13)?,
                fee:r.get(14)?,expires:r.get(15)?,deadline:r.get(16)?,bid:r.get(17)?,buyout:r.get(18)?,revision:r.get(19)?})).optional()
    }

    /// 道具和挂单分别到期，前者提前到期时不能发回原物。
    fn due(&self, now: i64) -> bool {
        self.deadline <= now || (self.expires != 0 && self.expires <= now)
    }

    /// 即使仅退金币，通知中仍为挂单物品编号。转移或退回附件沿用原期限。
    fn post(
        &self,
        tx: &Transaction<'_>,
        notices: &mut Notices,
        id: i64,
        kind: u8,
        body: &str,
        gold: u32,
        with_item: bool,
    ) -> Result<()> {
        let empty = Item::default();
        mail::insert(
            tx,
            id,
            SENDER,
            body,
            gold,
            if with_item { &self.item } else { &empty },
            if with_item { self.expires } else { 0 },
        )?;
        notices.0.push((
            id,
            AuctionResult {
                kind,
                item: self.item.id,
                mail_count: 0,
            },
        ));
        Ok(())
    }

    /// 参考 CloseAuctionLocked 的四种结算编号。所有邮件及关闭状态同进同退。
    fn close(
        &self,
        tx: &Transaction<'_>,
        cancelled: bool,
        now: i64,
        notices: &mut Notices,
    ) -> Result<()> {
        let price = self.highest;
        ensure!(
            price < PRICE_LIMIT
                && matches!(self.fee, 3 | 5)
                && ((self.bidder == 0) == (price == 0)),
            "invalid auction escrow"
        );
        let expired = self.expires > 0 && self.expires <= now;
        let settlement = if expired {
            4
        } else if cancelled {
            3
        } else if self.bidder == 0 {
            2
        } else {
            1
        };
        ensure!(
            tx.execute(
                "UPDATE auction_escrow SET closed=1,revision=revision+1,settlement=?2
            WHERE id=?1 AND closed=0 AND revision=?3",
                params![self.id, settlement, self.revision]
            )? == 1,
            "auction already closed"
        );
        if settlement == 1 {
            self.post(
                tx,
                notices,
                self.bidder,
                AuctionResult::WON,
                &format!("竞拍成功\n竞拍成功，成交价：{price}金币。请领取附件中的物品。"),
                0,
                true,
            )?;
            let fee = (u64::from(price) * u64::from(self.fee) / 100) as u32;
            let total = price - fee + DEPOSIT;
            let text = format!(
                "拍卖成交\n成交价：{price}金币；手续费：{fee}金币；返还押金：{DEPOSIT}金币。合计：{total}金币。"
            );
            self.post(
                tx,
                notices,
                self.seller,
                AuctionResult::SOLD,
                &text,
                total,
                false,
            )?;
        } else {
            let deposit = if settlement == 3 { 0 } else { DEPOSIT };
            let reason = match settlement {
                4 => "拍卖物品已到期，物品不再返还。",
                3 => "拍卖已取消，物品已退回。",
                _ => "拍卖未成交，物品已退回。",
            };
            let text = format!("拍卖物品退回\n{reason}返还押金：{deposit}金币。");
            let kind = if cancelled {
                AuctionResult::CANCELLED
            } else {
                AuctionResult::UNSOLD
            };
            self.post(tx, notices, self.seller, kind, &text, deposit, !expired)?;
            if self.bidder != 0 {
                let text = format!("竞拍款退回\n拍卖已结束且未成交，退还竞拍款：{price}金币。");
                self.post(
                    tx,
                    notices,
                    self.bidder,
                    AuctionResult::REFUNDED,
                    &text,
                    price,
                    false,
                )?;
            }
        }
        Ok(())
    }
}

/// 只有未到期挂单的卖家能撤销。已有竞拍者时同时退款。
pub(super) fn cancel(
    tx: &Transaction<'_>,
    id: i64,
    key: u64,
    now: i64,
    notices: &mut Notices,
) -> Outcome {
    let Ok(key) = i64::try_from(key) else {
        return Ok(Err(151));
    };
    let Some(row) = Escrow::lock(tx, key)? else {
        return Ok(Err(151));
    };
    let now = now.max(avatar::now()?);
    if row.seller != id || row.due(now) {
        return Ok(Err(151));
    }
    row.close(tx, true, now, notices)?;
    Ok(Ok(0))
}

/// 竞拍全额预扣。出价替代时退回原款，一口价直接完成成交。
pub(super) fn bid(
    tx: &Transaction<'_>,
    id: i64,
    key: u64,
    amount: u32,
    balance: u32,
    now: i64,
    notices: &mut Notices,
) -> Outcome {
    let Ok(key) = i64::try_from(key) else {
        return Ok(Err(151));
    };
    if key == 0 {
        return Ok(Err(151));
    }
    if !(1..PRICE_LIMIT).contains(&amount) {
        return Ok(Err(150));
    }
    if balance < amount {
        return Ok(Err(145));
    }
    let Some(mut row) = Escrow::lock(tx, key)? else {
        return Ok(Err(154));
    };
    let now = now.max(avatar::now()?);
    if row.due(now) {
        return Ok(Err(154));
    }
    if row.seller == id {
        return Ok(Err(153));
    }
    let sold = amount == row.buyout;
    if !sold
        && (amount >= row.buyout
            || amount < row.bid
            || (row.bidder != 0 && amount < next_bid(row.highest)))
    {
        return Ok(Err(155));
    }
    if tx.execute("UPDATE auction_escrow SET bidder=?2,highest_bid=?3,revision=revision+1
        WHERE id=?1 AND closed=0 AND revision=?4 AND deadline>?5 AND (expires_at=0 OR expires_at>?5)",
        params![key,id,amount,row.revision,now])?!=1{return Ok(Err(154))}
    if row.bidder != 0 {
        let text = format!(
            "竞拍款退回\n您的出价已被新的出价替代，退还原竞拍款：{}金币。",
            row.highest
        );
        row.post(
            tx,
            notices,
            row.bidder,
            AuctionResult::OUTBID,
            &text,
            row.highest,
            false,
        )?;
    }
    if sold {
        row.bidder = id;
        row.highest = amount;
        row.revision += 1;
        row.close(tx, false, now, notices)?;
    }
    Ok(Ok(amount))
}

/// 先只读取到期编号，空闲时不打开写事务。锁定后复查截止时间和状态。
pub(super) fn expire(store: &Store) -> Result<()> {
    let db = &store.database;
    let now = avatar::now()?;
    let ids = db
        .prepare_cached(
            "SELECT id FROM auction_escrow WHERE closed=0 AND
        (deadline<=?1 OR (expires_at>0 AND expires_at<=?1)) ORDER BY deadline,id LIMIT ?2",
        )?
        .query_map(params![now, EXPIRE_BATCH as i64], |r| r.get::<_, i64>(0))?
        .collect::<Result<Vec<_>>>()?;
    if ids.is_empty() {
        return Ok(());
    }
    let tx = db.unchecked_transaction()?;
    let mut notices = Notices::default();
    for id in ids {
        if let Some(row) = Escrow::lock(&tx, id)?
            && row.due(now)
        {
            row.close(&tx, false, now, &mut notices)?;
        }
    }
    notices.commit(tx, store)
}
