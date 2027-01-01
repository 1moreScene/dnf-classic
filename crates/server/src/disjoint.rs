//! DisjointStoreHandlers、DisjointServiceHandlers、DisjointAtPlayerShop。店主身份来自在线租约。
use crate::{Session, Store, town_presence::notification};
use anyhow::{Context, Result, ensure};
use dnf_game::inventory::destination;
use dnf_protocol::{Frame, Reader, disjoint::*, inventory::Item, town::AreaState};
use dnf_pvf::{
    equipment::{DisjointMachine, ItemFields},
    town::{Map, Town},
};
use rand::Rng;
use crate::db::{OptionalExtension, params};
use std::collections::BTreeMap;

pub(super) struct Shop {
    info: StoreInfo,
    character: i64,
    channel: u8,
    fee: u32,
    approaching: Option<std::time::Instant>,
}

/// DisjointShopRuleHelpers.RollDisjointPool 在原顺序上累计权重，剩余区间无产出。
fn roll(pool: &[[i32; 3]], group: u32, rng: &mut impl Rng) -> Option<u32> {
    let mut n = rng.random_range(0..10000);
    for &[key, item, weight] in pool {
        if key as u32 != group {
            continue;
        }
        if n < weight {
            return u32::try_from(item).ok().filter(|&i| i != 0);
        }
        n -= weight;
    }
    None
}

/// ItemDisjointRules.DisjointBaseCount 在售价和除数两处分别进行整数截断。
fn products(
    store: &Store,
    item: &Item,
    m: &DisjointMachine,
    level: u32,
    rng: &mut impl Rng,
) -> Result<BTreeMap<u32, u32>> {
    let fields = store.equipment.item_info(&store.archive, item.id)?;
    let rarity = fields.number("[rarity]").unwrap_or_default();
    let row = m
        .results
        .iter()
        .find(|v| v.machine + 1 == level && v.rarity as i32 == rarity)
        .context("missing disjoint result")?;
    let (price, sell) = crate::upgrade::disjoint_price(store, &fields)?;
    ensure!(
        sell <= 1000 && m.base_const > 0 && m.additional_const > 0,
        "invalid disjoint rates"
    );
    let price = (price * 11 / 10) * sell / 1000;
    let count =
        |d: u32, k: f32| ((price * 1000 / u64::from(d)) as f64 * f64::from(k) / 1000.) as u32;
    let mut out = BTreeMap::from([(row.item, count(m.base_const, row.rate).max(1))]);
    for (key, pool, jackpot) in [
        (row.additional, &m.additional, false),
        (row.big_win, &m.big_win, true),
    ] {
        if key != 0
            && (!jackpot || rng.random_range(0..100) < row.jackpot_percent)
            && let Some(id) = roll(pool, key, rng)
        {
            let n = out.entry(id).or_default();
            *n = n
                .saturating_add(count(m.additional_const, row.bonus_rate).max(1))
                .min(i32::MAX as u32);
        }
    }
    Ok(out)
}

/// 接近摊位按两个坐标分别比较。
fn near(a: [u16; 2], b: [u16; 2]) -> bool {
    a[0].abs_diff(b[0]) <= 24 && a[1].abs_diff(b[1]) <= 24
}

impl Store {
    /// 分解商店、个人商店共用等级金币上限表，各调用方保留自己的缺表处理规则。
    pub(super) fn gold_limit(&self, level: u8) -> Result<Option<u32>> {
        let limits = ItemFields::parse(&self.archive.read("etc/goldlimitbylevel.etc")?)?;
        Ok(limits
            .args("[gold limit from level]")
            .chunks_exact(2)
            .find(|v| v[0].parse::<u8>().ok() == Some(level))
            .and_then(|v| v[1].parse::<u32>().ok())
            .filter(|&v| v > 0))
    }


    /// 参考服的移动收摊判定。首次接近仅宽限十秒，到位后任一轴超出二十四即收摊。
    pub(super) fn move_shop_owner(&mut self, actor: u16, position: [u16; 2]) {
        let Some(shop) = self.disjoint_shops.get_mut(&actor) else {
            return;
        };
        if near(shop.info.position, position) {
            shop.approaching = None;
        } else if shop
            .approaching
            .is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(10))
        {
            self.close_shop(actor);
        }
    }
    /// 新进同一街道的角色补收现存商店。私有区域不向其他人公布。
    pub(super) fn send_shops(
        &self,
        channel: u8,
        area: &AreaState,
        updates: &mut Vec<Frame>,
    ) -> Result<()> {
        for shop in self.disjoint_shops.values() {
            if shop.channel == channel && self.parties.same_street(area.actor_id, shop.info.owner) {
                updates.push(notification(DISJOINT_STORE_INFO, shop.info.body()?));
            }
        }
        Ok(())
    }

    /// 回城、换区、离线和耐久耗尽共用收摊逻辑，重复关闭不重复广播。
    pub(super) fn close_shop(&mut self, actor: u16) {
        if self.disjoint_shops.remove(&actor).is_some() {
            let f = notification(DISJOINT_STORE_CLOSED, actor.to_le_bytes().to_vec());
            if self.town.contains(actor) {
                self.town.send_to_area(actor, &f);
            } else if self.parties.participant(actor).is_ok() {
                self.parties.whisper(actor, &f);
            }
        }
    }
}

impl Session {
    /// 49E4C7 请求开店，EXJ 校验费用，MAP 的 virtual movable area 校验摊位坐标。
    pub(super) fn disjoint_shop(
        &mut self,
        store: &mut Store,
        f: &Frame,
        updates: &mut Vec<Frame>,
    ) -> Result<Option<Vec<u8>>> {
        let fail = |e| Ok(Some(vec![0, e]));
        let Some(id) = self.item_owner(store) else {
            return fail(19);
        };
        let mut r = Reader::new(&f.body);
        if f.opcode == CLOSE_DISJOINT_STORE {
            if r.padding().is_ok() {
                store.close_shop(self.actor_id)
            }
            return Ok(None);
        }
        if f.opcode == CREATE_DISJOINT_STORE {
            // PrivateStores.BeforeCommand 在分解店请求前撤销现有个人商店和访客记录。
            if store.private_stores.contains(self.actor_id) {
                store.close_private_store(self.actor_id)?;
                store.parties.sync_progress(self);
            }
            let (Ok(title), Ok(fee), Ok(x), Ok(y)) = (r.gbk_text(256), r.u32(), r.u16(), r.u16())
            else {
                return fail(19);
            };
            if r.padding().is_err() || title.contains('\0') || title.is_empty() {
                return fail(19);
            }
            let area = self.area.as_ref().context("shop outside town")?;
            let map = Map::load(
                &store.archive,
                Town::load(&store.archive, area.town)?.area(area.area)?,
            )?
            .1;
            if store.disjoint_shops.contains_key(&self.actor_id)
                || !map.virtual_movable_area.iter().any(|&[l, t, w, h]| {
                    (l..=l + w).contains(&i32::from(x)) && (t..=t + h).contains(&i32::from(y))
                })
            {
                return fail(190);
            }
            if crate::enchant::expert(&store.database, id)?.0 != 3 {
                return fail(19);
            }
            if fee
                > store
                    .equipment
                    .1
                    .expert_job(3)
                    .context("missing EXJ")?
                    .machine
                    .limit
            {
                return fail(10);
            }
            if !self
                .loading_data
                .as_ref()
                .and_then(|d| d.expert_machine)
                .is_some_and(|[l, n]| l > 0 && n > 0)
            {
                return fail(22);
            }
            let info = StoreInfo {
                owner: self.actor_id,
                town: area.town,
                area: area.area,
                position: [x, y],
                title,
            };
            let notice = notification(DISJOINT_STORE_INFO, info.body()?);
            store.disjoint_shops.insert(
                self.actor_id,
                Shop {
                    info,
                    character: id,
                    approaching: (!near([x, y], area.position)).then(std::time::Instant::now),
                    channel: self.channel,
                    fee,
                },
            );
            if store.town.contains(self.actor_id) {
                store.town.send_to_area(self.actor_id, &notice)
            } else {
                updates.push(notice)
            }
            return Ok(Some(vec![1]));
        }
        let Ok(owner) = r.u16() else { return fail(19) };
        let Some(shop) = store.disjoint_shops.get(&owner) else {
            return fail(19);
        };
        if !store.parties.same_street(self.actor_id, owner)
            || store.parties.participant(owner)?.0.id != shop.character
        {
            return fail(19);
        }
        let (seller, fee) = (shop.character, shop.fee);
        let Some((level,hp))=store.database.query_row("SELECT level,endurance FROM character_disjoint_machines WHERE character_id=?1 AND endurance>0",[seller],|v|Ok((v.get::<_,u8>(0)?,v.get::<_,u32>(1)?))).optional()?else{return fail(19)};
        if f.opcode == ENTER_DISJOINT_STORE {
            if r.padding().is_err() {
                return fail(19);
            }
            let mut b = vec![1, level];
            b.extend(fee.to_le_bytes());
            b.extend(hp.to_le_bytes());
            return Ok(Some(b));
        }
        let (Ok(slot), Ok(space @ (0 | 7))) = (r.u16(), r.u8()) else {
            return fail(19);
        };
        if r.padding().is_err() {
            return fail(19);
        }
        let fee = if seller == id { 0 } else { fee };
        let data = self.loading_data.as_ref().context("missing customer")?;
        let Some(gold) = data.inventory.currency(0).and_then(|v| v.checked_sub(fee)) else {
            return fail(21);
        };
        let Some(item) = data.inventory.item(space, slot) else {
            return fail(19);
        };
        let Ok(route) = destination(&store.equipment, &store.archive, item.id) else {
            return fail(19);
        };
        if route.stackable
            || !route.accepts(space, slot)
            || !crate::production::can_disjoint(store, item, space)?
        {
            return fail(23);
        }
        let tx = store.database.unchecked_transaction()?;
        if crate::item_attr::locked(&tx, id, space, slot)? {
            return fail(23);
        }
        let (job, exp) = crate::enchant::expert(&tx, seller)?;
        if job != 3 {
            return fail(19);
        }
        let table = store.equipment.1.expert_job(job).context("missing EXJ")?;
        let m = &table.machine;
        let mut rng = rand::rng();
        let Ok(products) = products(store, item, m, level.into(), &mut rng) else {
            return fail(23);
        };
        let left = hp.saturating_sub(rng.random_range(m.reduce[0]..=m.reduce[1]));
        let next = exp
            .saturating_add(rng.random_range(m.gain[0]..=m.gain[1]))
            .min(table.experience.last().context("missing EXP")?.0);
        let (row, seller_data) = store.parties.participant(owner)?;
        let mut current = data
            .inventory
            .spaces
            .get(&0)
            .context("missing inventory")?
            .clone();
        let Some(income) = seller_data
            .inventory
            .currency(0)
            .and_then(|g| g.checked_add(fee))
        else {
            return fail(10);
        };
        if seller != id {
            let cap = store.gold_limit(row.character.level)?.unwrap_or(i32::MAX as u32);
            if income > cap {
                drop(tx);
                store
                    .parties
                    .whisper(owner, &notification(DISJOINT_STORE_RESULT, vec![0, 10]));
                store.close_shop(owner);
                return fail(10);
            }
            for (who, before, after) in [(id, gold + fee, gold), (seller, income - fee, income)] {
                if tx.execute(
                    "UPDATE character_progress SET gold=?1 WHERE character_id=?2 AND gold=?3",
                    params![after, who, before],
                )? != 1
                {
                    return fail(21);
                }
            }
        }
        if !crate::item_attr::remove_equipment(&tx, id, space, item)? {
            return fail(19);
        }
        if tx.execute("UPDATE character_disjoint_machines SET endurance=?1 WHERE character_id=?2 AND level=?3 AND endurance=?4",params![left,seller,level,hp])?!=1{return fail(19)}
        if tx.execute("UPDATE character_expert_jobs SET experience=?1 WHERE character_id=?2 AND job=3 AND experience=?3",params![next,seller,exp])?!=1{return fail(19)}
        let leveled = table.rank(exp) != table.rank(next);
        if leveled {
            for &(key, _) in &table.skills {
                if tx.execute(
                    "UPDATE character_skills SET level=?1 WHERE character_id=?2 AND skill_id=?3",
                    params![table.rank(next), seller, key],
                )? != 1
                {
                    return fail(19);
                }
            }
        }
        let mut changes = BTreeMap::from([(
            0,
            Item {
                additional: gold,
                ..Default::default()
            },
        )]);
        let deleted = Item {
            slot,
            id: u32::MAX,
            ..Default::default()
        };
        let mut frames = vec![];
        if space == 0 {
            current.remove(&slot);
            changes.insert(slot, deleted);
        } else {
            frames.push(crate::avatar::changed(space, vec![deleted])?);
        }
        let mut delivered = Vec::new();
        for (key, n) in products {
            let Some(plan) = store.deliver(&tx, id, key, n, &mut current)? else {
                return fail(4);
            };
            delivered.extend(plan);
        }
        let mut body = vec![1];
        body.extend(slot.to_le_bytes());
        body.extend([space, delivered.len().try_into()?]);
        for item in delivered {
            body.extend(item.slot.to_le_bytes());
            body.extend(item.id.to_le_bytes());
            body.extend(item.additional.to_le_bytes());
            changes.insert(item.slot, item);
        }
        body.extend(gold.to_le_bytes());
        body.extend(left.to_le_bytes());
        frames.push(crate::avatar::changed(0, changes.into_values().collect())?);
        let doc = store
            .character_documents
            .get(&row.character.job)
            .context("missing seller CHR")?;
        let mut seller_frames = vec![];
        if seller != id {
            let mut result = vec![1];
            result.extend(income.to_le_bytes());
            result.extend(left.to_le_bytes());
            seller_frames.push(notification(DISJOINT_STORE_RESULT, result));
            seller_frames.push(crate::avatar::changed(
                0,
                vec![Item {
                    additional: income,
                    ..Default::default()
                }],
            )?);
        }
        seller_frames.extend(
            store
                .character_frames(&tx, row, owner, doc, false)?
                .into_iter()
                .filter(|f| f.opcode == dnf_protocol::USERINFO && f.body.first() == Some(&0)),
        );
        seller_frames.push(crate::production::machine_info(&tx, seller)?);
        if leveled {
            seller_frames.push(notification(
                dnf_protocol::skill::SKILL_INFO,
                store.skill_info(&tx, row, doc)?.body()?,
            ));
        }
        if seller == id {
            frames.append(&mut seller_frames)
        }
        let mut preview = data.clone();
        for f in &frames {
            preview.receive(f.opcode, &f.body)?;
        }
        let mut preview = seller_data.clone();
        for f in &seller_frames {
            preview.receive(f.opcode, &f.body)?;
        }
        tx.commit()?;
        if seller != id {
            store.publish_character(seller, seller_frames)?;
        }
        self.install_updates(store, &frames)?;
        updates.extend(frames);
        if left == 0 {
            if seller != id {
                store
                    .parties
                    .whisper(owner, &notification(DISJOINT_STORE_RESULT, vec![0, 188]));
            }
            store.close_shop(owner)
        }
        Ok(Some(body))
    }
}
