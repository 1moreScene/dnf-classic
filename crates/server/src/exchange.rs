//! PlayerTrades 只在所属频道锁内修改。报价保持原槽快照，双方确认后才提交同一事务。
use crate::{
    Session, Store,
    db::{OptionalExtension, params},
    party::PartyRegistry,
    town_presence::{Outbox, notification},
};
use anyhow::{Context, Result, ensure};
use dnf_game::inventory::{destination, transferable};
use dnf_protocol::{
    Frame,
    exchange::*,
    inventory::{CLAIM_ITEM, CNRDInventory, ITEM_LIST, Item, ItemList},
    party::{ACCEPTED, INVITATION_DURATION, REQUEST, RES_PEER},
};
use std::{collections::BTreeMap, time::Instant};

#[derive(Clone)]
struct Identity {
    actor: u16,
    id: i64,
    out: Outbox,
}

impl Identity {
    /// 同一连接返回选角后可能仍用旧 ActorId，必须同时核对在线角色和选角队列。
    fn lookup(store: &Store, actor: u16) -> Option<Self> {
        let (row, _) = store.parties.participant(actor).ok()?;
        let (who, _, out) = store.world.recipient(row.id)?;
        (who == actor
            && store.leases.contains(&row.id)
            && store.town.contains(actor)
            && !store.busy.contains(&actor)
            && store.parties.run(actor).is_none()
            && store.parties.war_room(actor).is_none()
            && store.parties.pvp_room(actor).is_none()
            && !store.disjoint_shops.contains_key(&actor)
            && !store.private_stores.contains(actor))
        .then_some(Self {
            actor,
            id: row.id,
            out,
        })
    }

    /// 重新选角、加载房间、开店、断线都不得沿用先前的应答。
    fn valid(&self, store: &Store) -> bool {
        Self::lookup(store, self.actor)
            .is_some_and(|now| now.id == self.id && self.out.same(&now.out))
    }

    /// 通知 7 与 8 的末尾字段是发送方创角时间，原版据此显示新角色提醒。
    fn notify(&self, store: &Store, to: &Self, opcode: u16, argument: u32) -> Result<bool> {
        let created: u32 = store.database.query_row(
            "SELECT created_at FROM characters WHERE character_id=?1",
            [self.id],
            |r| r.get(0),
        )?;
        let mut b = self.actor.to_le_bytes().to_vec();
        b.push(1);
        b.extend(argument.to_le_bytes());
        if opcode == ACCEPTED {
            b.push(0);
        }
        b.extend(created.to_le_bytes());
        Ok(to.out.queue(&notification(opcode, b)))
    }
}

struct Invitation {
    from: Identity,
    to: Identity,
    start: Instant,
}
#[derive(Clone)]
struct Offer {
    space: u8,
    original: Item,
    stackable: bool,
    expires: i64,
    amount: u32,
    slot: u16,
}
#[derive(Default, Clone)]
struct Quote {
    gold: u32,
    items: Vec<Offer>,
}

struct Trade {
    members: [Identity; 2],
    quotes: [Quote; 2],
    states: [u8; 2],
}
#[derive(Default)]
pub(super) struct PlayerTrades {
    invitations: BTreeMap<u16, Invitation>,
    owners: BTreeMap<u16, u16>,
    trades: BTreeMap<u16, Trade>,
}
impl PlayerTrades {
    /// 双方共享发起人名下的唯一实例。
    pub(super) fn active(&self, actor: u16) -> bool {
        self.owners.contains_key(&actor)
    }

    /// 移出后处理，只有尚在等待的会话才放回去。终态与异常不会留下悬空的所有者索引。
    fn take(&mut self, actor: u16) -> Option<Trade> {
        let key = *self.owners.get(&actor)?;
        let trade = self.trades.remove(&key)?;
        for m in &trade.members {
            self.owners.remove(&m.actor);
        }
        Some(trade)
    }

    /// 同一次锁内登记双方，任何一方旧的交叉邀请同时作废。
    fn insert(&mut self, trade: Trade) {
        let key = trade.members[0].actor;
        for m in &trade.members {
            self.owners.insert(m.actor, key);
            self.invitations
                .retain(|target, inv| *target != m.actor && inv.from.actor != m.actor);
        }
        self.trades.insert(key, trade);
    }

    /// 撤销时数据库尚未扣物。旧连接只接收原选角队列的通知 16。
    pub(super) fn cancel(&mut self, actor: u16, parties: &PartyRegistry) {
        if let Some(trade) = self.take(actor) {
            trade.cancel(parties);
        }
        self.remove_invitations(actor);
    }

    /// 换角前与其它库存命令前均清理发起和接收的邀请。
    fn remove_invitations(&mut self, actor: u16) {
        self.invitations
            .retain(|target, inv| *target != actor && inv.from.actor != actor);
    }
}

impl Store {
    /// PlayerTrades.BeforeCommand 与建摊前的 Cancel。命令 19 只允许涉及空间 4 的移动。
    pub(super) fn before_exchange(&mut self, actor: u16, f: &Frame) -> Vec<Frame> {
        if self.exchanges.owners.is_empty() && self.exchanges.invitations.is_empty() {
            return Vec::new();
        }
        let cancel = match f.opcode {
            17 => matches!(f.body.first(), Some(13..=15)),
            19 => !is_command(f),
            3
            | 7
            | 9
            | 15
            | 16
            | 18
            | 20
            | 21
            | 24
            | 25
            | 27..=29
            | 36
            | 38
            | 47
            | 50
            | 51
            | 65
            | 67
            | 71
            | 83..=86
            | 88
            | 97
            | 98
            | 102
            | 103
            | 105
            | 170
            | 179
            | 193
            | 195
            | 214
            | 215
            | 218
            | 219
            | 221
            | 234
            | 241
            | 253..=255
            | 257
            | 259
            | 270
            | 275
            | 282
            | 286..=288
            | 290
            | 298
            | CLAIM_ITEM => true,
            _ => false,
        };
        if cancel {
            self.exchanges.remove_invitations(actor);
            if let Some(trade) = self.exchanges.take(actor) {
                return trade.cancel_before(&self.parties, Some(actor));
            }
        }
        Vec::new()
    }
}

/// 失败正文按 REQ_PEER/RES_PEER 类型、移动两端或状态码分别返回。
fn failure(frame: &Frame, code: u8) -> Vec<u8> {
    let mut b = vec![0, code];
    match frame.opcode {
        dnf_protocol::party::REQ_PEER | RES_PEER => b.push(1),
        dnf_protocol::avatar::MOVE_ITEMSPACE => {
            b.push(frame.body.first().copied().unwrap_or_default());
            b.push(frame.body.get(11).copied().unwrap_or(SPACE));
        }
        _ => {}
    }
    b
}

impl Session {
    /// 同频道入口；任何业务失败都以拒绝回复，不能将另一方置于无法退出的锁定状态。
    pub(super) fn exchange(&mut self, store: &mut Store, frame: &Frame) -> Result<Vec<u8>> {
        let actor = self.actor_id;
        let Ok(cmd) = Command::parse(frame) else {
            return Ok(failure(
                frame,
                match frame.opcode {
                    SET_TRADE_STATE => 1,
                    dnf_protocol::avatar::MOVE_ITEMSPACE => 23,
                    _ => 19,
                },
            ));
        };
        if self.commerce_owner(store).is_none() {
            store.exchanges.cancel(actor, &store.parties);
            return Ok(failure(frame, 19));
        }
        match cmd {
            Command::Invite(to, arg) => {
                store
                    .exchanges
                    .invitations
                    .retain(|_, i| i.start.elapsed() < INVITATION_DURATION);
                let (Some(from), Some(target)) =
                    (Identity::lookup(store, actor), Identity::lookup(store, to))
                else {
                    return Ok(failure(frame, 3));
                };
                if actor == to || from.id == target.id {
                    return Ok(failure(frame, 3));
                }
                if store.exchanges.active(actor)
                    || store.exchanges.active(to)
                    || store.exchanges.invitations.contains_key(&to)
                {
                    return Ok(failure(frame, 18));
                }
                if !from.notify(store, &target, REQUEST, arg)? {
                    return Ok(failure(frame, 3));
                }
                store.exchanges.invitations.insert(
                    to,
                    Invitation {
                        from,
                        to: target,
                        start: Instant::now(),
                    },
                );
                Ok(vec![1])
            }
            Command::Accept(source, _) | Command::Reject(source) => {
                if store
                    .exchanges
                    .invitations
                    .get(&actor)
                    .is_none_or(|i| i.from.actor != source)
                {
                    return Ok(failure(frame, 19));
                }
                let i = store.exchanges.invitations.remove(&actor).unwrap();
                if i.start.elapsed() >= INVITATION_DURATION
                    || !i.from.valid(store)
                    || !i.to.valid(store)
                {
                    return Ok(failure(frame, 19));
                }
                let Command::Accept(_, arg) = cmd else {
                    let delivered = i.from.out.queue(&Frame {
                        kind: 1,
                        opcode: RES_PEER,
                        body: vec![0, 0x83, 1],
                    });
                    return Ok(failure(frame, if delivered { 0 } else { 3 }));
                };
                if store.exchanges.active(actor) || store.exchanges.active(source) {
                    return Ok(failure(frame, 18));
                }
                if !i.to.notify(store, &i.from, ACCEPTED, arg)? {
                    return Ok(failure(frame, 3));
                }
                store.exchanges.insert(Trade {
                    members: [i.from, i.to],
                    quotes: Default::default(),
                    states: [0, 0],
                });
                let mut b = vec![1];
                b.extend(source.to_le_bytes());
                b.extend([1, 0]);
                Ok(b)
            }
            Command::Move(_) | Command::State(_) => {
                let Some(mut trade) = store.exchanges.take(actor) else {
                    return Ok(failure(
                        frame,
                        if matches!(cmd, Command::Move(_)) {
                            23
                        } else {
                            1
                        },
                    ));
                };
                if !trade.members.iter().all(|m| m.valid(store)) {
                    trade.cancel(&store.parties);
                    return Ok(failure(frame, 19));
                }
                let owner = usize::from(actor == trade.members[1].actor);
                let result = trade.execute(store, owner, cmd, frame);
                match result {
                    Ok((reply, true)) => {
                        store.exchanges.insert(trade);
                        Ok(reply)
                    }
                    Ok((reply, false)) => {
                        store.parties.sync_progress(self);
                        Ok(reply)
                    }
                    Err(err) => {
                        server_error!("交易失败，已关闭双方窗口：{err:#}");
                        trade.cancel(&store.parties);
                        Ok(failure(frame, 1))
                    }
                }
            }
        }
    }
}

impl Trade {
    /// 只有取消时才发通知 16，成功路径由带映射的 18 关闭。
    fn cancel(&self, parties: &PartyRegistry) {
        self.cancel_before(parties, None);
    }

    /// 普通改物命令前的撤销先于该命令的库存更新写出，避免旧的全量 13 覆盖刚获得的物品。
    fn cancel_before(&self, parties: &PartyRegistry, sender: Option<u16>) -> Vec<Frame> {
        let mut before = Vec::new();
        for m in &self.members {
            let mut updates = vec![notification(CANCEL, vec![0, 0])];
            if let Ok((row, data)) = parties.participant(m.actor)
                && row.id == m.id
            {
                match transfer_frames(&data.inventory, &data.inventory) {
                    Ok(frames) => updates.extend(frames),
                    Err(e) => {
                        server_error!("交易取消后同步失败：{e:#}");
                    }
                }
            }
            if sender == Some(m.actor) {
                before = updates;
            } else {
                for f in updates {
                    m.out.queue(&f);
                }
            }
        }
        before
    }

    /// 先锁定、再双方分别确认。移动使双方报价解锁；一方已最终确认时不再允许编辑。
    fn execute(
        &mut self,
        store: &mut Store,
        owner: usize,
        cmd: Command,
        f: &Frame,
    ) -> Result<(Vec<u8>, bool)> {
        let peer = 1 - owner;
        let state = match cmd {
            Command::Move(m) => {
                if !self.states.contains(&0) || self.states.contains(&3) {
                    return Ok((failure(f, 17), true));
                }
                let mut next = self.quotes[owner].clone();
                let (reply, visible) = match next.move_item(store, &self.members[owner], m)? {
                    Ok(v) => v,
                    Err(e) => return Ok((failure(f, e), true)),
                };
                if !self.members[peer].out.queue(&visible) {
                    self.cancel(&store.parties);
                    return Ok((failure(f, 19), false));
                }
                self.quotes[owner] = next;
                self.states = [0, 0];
                return Ok((reply, true));
            }
            Command::State(s) => s,
            _ => unreachable!(),
        };
        match state {
            2 => {
                self.cancel(&store.parties);
                return Ok((vec![1], false));
            }
            4 if !self.states.contains(&0) => self.states = [0, 0],
            0 | 1 if self.states.contains(&0) && !self.states.contains(&3) => {
                self.states[owner] = state
            }
            3 if self.states[owner] == 1 && matches!(self.states[peer], 1 | 3) => {
                self.states[owner] = 3;
                if self.states[peer] != 3 {
                    return Ok((vec![1], true));
                }
                match self.settle(store)? {
                    Ok(frames) => {
                        for (m, updates) in self.members.iter().zip(frames) {
                            store.publish_character(m.id, updates)?;
                        }
                        return Ok((vec![1], false));
                    }
                    Err(code) => {
                        if code == 4 {
                            self.members[peer].out.queue(&Frame {
                                kind: 1,
                                opcode: SET_TRADE_STATE,
                                body: vec![0, 4],
                            });
                        }
                        self.cancel(&store.parties);
                        return Ok((failure(f, code), false));
                    }
                }
            }
            _ => return Ok((failure(f, 7), true)),
        }
        for (m, state) in self.members.iter().zip(self.states) {
            let mut body = m.actor.to_le_bytes().to_vec();
            body.push(state);
            let frame = notification(STATE, body);
            for to in &self.members {
                to.out.queue(&frame);
            }
        }
        Ok((vec![1], true))
    }

    /// 先同时扣除双方，再互相发放。按角色号锁定余额，分堆映射只记录每条报价的首个目标槽。
    fn settle(&self, store: &Store) -> Result<Result<[Vec<Frame>; 2], u8>> {
        let ids = self.members.each_ref().map(|m| m.id);
        ensure!(ids[0] != ids[1]);
        let mut bags = [
            store
                .parties
                .participant(self.members[0].actor)?
                .1
                .inventory
                .clone(),
            store
                .parties
                .participant(self.members[1].actor)?
                .1
                .inventory
                .clone(),
        ];
        let tx = store
            .database
            .unchecked_transaction()?;
        let order = if ids[0] < ids[1] { [0usize, 1] } else { [1, 0] };
        let mut sent: [Vec<Item>; 2] = Default::default();
        for i in order {
            let id = ids[i];
            let old: u32 = tx.query_row_for_update(
                "SELECT gold FROM character_progress WHERE character_id=?1",
                [id],
                |r| r.get(0),
            )?;
            let Some(total) = old
                .checked_sub(self.quotes[i].gold)
                .and_then(|n| n.checked_add(self.quotes[1 - i].gold))
                .filter(|n| *n <= i32::MAX as u32)
            else {
                return Ok(Err(1));
            };
            if bags[i].currency(0) != Some(old) {
                return Ok(Err(1));
            }
            if total != old {
                if tx.execute(
                    "UPDATE character_progress SET gold=?1 WHERE character_id=?2 AND gold=?3",
                    params![total, id, old],
                )? != 1
                {
                    return Ok(Err(1));
                }
                bags[i]
                    .spaces
                    .get_mut(&0)
                    .and_then(|b| b.get_mut(&0))
                    .context("缺少金币槽")?
                    .additional = total;
            }
            for offer in &self.quotes[i].items {
                let Some((item, change, expires)) = store.take_exchange_transfer(
                    &tx,
                    id,
                    offer.space,
                    &offer.original,
                    offer.amount,
                )?
                else {
                    return Ok(Err(1));
                };
                let bag = bags[i].spaces.entry(offer.space).or_default();
                if expires != offer.expires || bag.get(&change.slot) != Some(&offer.original) {
                    return Ok(Err(1));
                }
                if change.id == u32::MAX {
                    bag.remove(&change.slot);
                } else {
                    bag.insert(change.slot, change);
                }
                sent[i].push(item);
            }
        }
        let mut frames: [Vec<Frame>; 2] = Default::default();
        for i in order {
            let peer = 1 - i;
            let mut mapping = Vec::new();
            if self.quotes[peer].gold != 0 {
                mapping.push((0u16, 0u16));
            }
            for (offer, item) in self.quotes[peer].items.iter().zip(&sent[peer]) {
                let Some((space, plan)) =
                    store.receive_transfer_until(&tx, ids[i], item, &mut bags[i], offer.expires)?
                else {
                    return Ok(Err(4));
                };
                ensure!(space == offer.space, "交易物品转入空间不符");
                mapping.push((offer.slot, plan.first().context("交易未分配槽位")?.slot));
            }
            let mut b = (mapping.len() as u16).to_le_bytes().to_vec();
            for (slot, target) in mapping {
                b.extend(slot.to_le_bytes());
                b.extend(target.to_le_bytes());
            }
            frames[i].push(notification(COMPLETE, b));
            let (row, data) = store.parties.participant(self.members[i].actor)?;
            frames[i].extend(transfer_frames(&data.inventory, &bags[i])?);
            let mut preview = data.clone();
            for f in &frames[i] {
                preview.receive(f.opcode, &f.body)?;
            }
            ensure!(row.id == ids[i], "交易对象已换角");
        }
        tx.commit()?;
        for i in order {
            if let Some(end) = self.quotes[1 - i]
                .items
                .iter()
                .map(|item| item.expires)
                .filter(|&t| t > 0)
                .min()
            {
                self.members[i].out.schedule_pickup_expiry(end);
            }
        }
        Ok(Ok(frames))
    }
}

impl Quote {
    /// 交易槽由第一处空位分配。同一个原槽分次报出只占一个位置，装备只转一件。
    fn move_item(
        &mut self,
        store: &Store,
        who: &Identity,
        m: Movement,
    ) -> Result<Result<(Vec<u8>, Frame), u8>> {
        let inv = &store.parties.participant(who.actor)?.1.inventory;
        let add = m.to == SPACE;
        let (slot, id, n) = (m.source.slot, m.source.id, m.amount);
        let (target, visible) = if id == 0 && slot == 0 && (if add { m.from } else { m.to }) == 0 {
            let Some(gold) = (if add {
                self.gold.checked_add(n)
            } else {
                self.gold.checked_sub(n)
            })
            .filter(|&v| v <= i32::MAX as u32 && v <= inv.currency(0).unwrap_or_default()) else {
                return Ok(Err(17));
            };
            self.gold = gold;
            (
                0,
                Item {
                    additional: gold,
                    ..Default::default()
                },
            )
        } else if add {
            let Some(source) = inv.item(m.from, slot).filter(|i| i.id == id && id != 0) else {
                return Ok(Err(23));
            };
            let Ok(dst) = destination(&store.equipment, &store.archive, id) else {
                return Ok(Err(23));
            };
            if !dst.accepts(m.from, slot)
                || (m.from == 0 && dst.slots.start == 105)
                || (m.from == 7
                    && slot < 140
                    && store
                        .equipment
                        .0
                        .get(&id)
                        .and_then(|e| e.parameters.as_ref()?.sub_type)
                        != Some(1))
                || (m.from == 1 && source.avatar_sockets.len() != 30)
                || !transferable(&store.equipment.item_info(&store.archive, id)?, source)
                || crate::item_attr::locked(&store.database, who.id, m.from, slot)?
            {
                return Ok(Err(23));
            }
            let Some((acquired, deadline)) = store.database.query_row(
                "SELECT acquired_at,expires_at FROM character_items
                 WHERE character_id=?1 AND space=?2 AND slot=?3 AND item_id=?4 AND look=0 AND creature_uid=0",
                params![who.id,m.from,slot,id], |r| Ok((r.get(0)?, r.get(1)?))
            ).optional()? else {return Ok(Err(23));};
            let expires = store.grant_deadline(id, acquired, deadline)?;
            let time = crate::avatar::now()?;
            if expires != 0 && expires <= time {
                return Ok(Err(23));
            }
            let offer = if let Some(existing) = self
                .items
                .iter_mut()
                .find(|v| v.space == m.from && v.original.slot == slot)
            {
                if !dst.stackable || existing.original != *source || existing.expires != expires {
                    return Ok(Err(23));
                }
                let Some(total) = existing.amount.checked_add(n) else {
                    return Ok(Err(23));
                };
                existing.amount = total;
                existing
            } else {
                let Some(cell) = SLOTS
                    .into_iter()
                    .find(|s| self.items.iter().all(|o| o.slot != *s))
                else {
                    return Ok(Err(4));
                };
                self.items.push(Offer {
                    original: source.clone(),
                    stackable: dst.stackable,
                    expires,
                    amount: n,
                    slot: cell,
                    space: m.from,
                });
                self.items.last_mut().unwrap()
            };
            if offer.amount > if dst.stackable { source.additional } else { 1 } {
                return Ok(Err(23));
            }
            let mut visible = source.clone();
            visible.slot = offer.slot;
            if dst.stackable {
                visible.additional = offer.amount;
            } else if m.from == 1 {
                visible.additional = crate::avatar::remaining_seconds(expires, time);
            }
            (offer.slot, visible)
        } else {
            let Some(index) = self.items.iter().position(|o| {
                o.slot == slot && o.space == m.to && o.original.id == id && o.amount >= n
            }) else {
                return Ok(Err(23));
            };
            let offer = &mut self.items[index];
            let target = offer.original.slot;
            offer.amount -= n;
            let mut visible = offer.original.clone();
            visible.slot = slot;
            // PlayerTrades.Move 删除时只覆盖编号，装备种子、装扮剩余期限和附加属性仍按原实例写出。
            if offer.stackable {
                visible.additional = offer.amount;
            } else if offer.space == 1 {
                visible.additional =
                    crate::avatar::remaining_seconds(offer.expires, crate::avatar::now()?);
            }
            if offer.amount == 0 {
                visible.id = u32::MAX;
                self.items.remove(index);
            }
            (target, visible)
        };
        let average = if matches!(visible.id, 0 | u32::MAX) {
            0
        } else {
            store
                .auction_average(visible.id, visible.attribute & 31)
                .unwrap_or_else(|e| {
                    server_error!("交易物品 {} 暂无拍卖成交均价：{e:#}", visible.id);
                    0
                })
        };
        Ok(Ok((
            m.reply(target, average),
            notification(UPDATE, offer_body(&visible, average)),
        )))
    }
}

/// PlayerTrades.Close 的两份完整背包与宠物栏差分。个人商店和直接交易共用槽位删除及新增顺序。
pub(super) fn transfer_frames(before: &CNRDInventory, after: &CNRDInventory) -> Result<Vec<Frame>> {
    let mut frames = Vec::new();
    for space in [0, 1] {
        let items = after
            .spaces
            .get(&space)
            .into_iter()
            .flat_map(|b| b.values().cloned())
            .collect();
        let list = ItemList {
            space,
            items,
            cargo_capacity: None,
        };
        frames.push(notification(ITEM_LIST, list.body(true)?));
    }
    let old = before.spaces.get(&7);
    let after = after.spaces.get(&7);
    let removed: Vec<_> = old
        .into_iter()
        .flat_map(|b| b.values())
        .filter(|v| {
            after
                .and_then(|b| b.get(&v.slot))
                .is_none_or(|i| i.id != v.id)
        })
        .map(|v| Item {
            slot: v.slot,
            id: u32::MAX,
            ..Default::default()
        })
        .collect();
    let changed: Vec<_> = after
        .into_iter()
        .flat_map(|b| b.values())
        .filter(|v| old.and_then(|b| b.get(&v.slot)) != Some(*v))
        .cloned()
        .collect();
    for rows in [removed, changed] {
        if !rows.is_empty() {
            frames.push(crate::avatar::changed(7, rows)?);
        }
    }
    Ok(frames)
}
