//! 先按当前可见范围和原始脚本筛选，再读取一页物品实例和已成交均价。
use super::*;
use dnf_pvf::auction::category_matches;
use std::collections::{BTreeMap, BTreeSet};

/// 只用已成交整组总额除以总件数，品质种子不能计为数量。
fn average(total: i64, count: i64) -> Result<u32> {
    let n = if count == 0 { 0 } else { total / count };
    ensure!(
        (0..i64::from(PRICE_LIMIT)).contains(&n),
        "invalid auction average"
    );
    Ok(n as u32)
}

/// 数量来自已验证的一页，所有编号使用参数绑定。
fn placeholders(len: usize) -> String {
    (1..=len)
        .map(|i| format!("?{i}"))
        .collect::<Vec<_>>()
        .join(",")
}

/// 一次查询取得本页涉及物品在各强化级别的历史成交，避免逐行查询。
fn prices(tx: &Connection, rows: &mut [Row]) -> Result<()> {
    let keys = rows.iter().map(|r| r.item.id).collect::<BTreeSet<_>>();
    let sql = format!(
        "SELECT item,(attr&31),sum(highest_bid),sum(count) FROM auction_escrow
        WHERE closed=1 AND settlement=1 AND item IN ({}) GROUP BY item,(attr&31)",
        placeholders(keys.len())
    );
    let values = tx
        .prepare(&sql)?
        .query_map(keys.into_iter().collect::<Vec<_>>(), |r| {
            Ok((
                (r.get::<_, u32>(0)?, r.get::<_, u8>(1)?),
                average(r.get(2)?, r.get(3)?)?,
            ))
        })?
        .collect::<Result<BTreeMap<_, _>>>()?;
    for row in rows {
        if let Some(&price) = values.get(&(row.item.id, row.item.attribute & 31)) {
            row.average = price;
        }
    }
    Ok(())
}

impl Store {
    /// 192 和玩家交易共用同一均价口径。没有成交时返回 0。
    pub(crate) fn auction_average(&self, item: u32, enhancement: u8) -> Result<u32> {
        self.database.query_row(
            "SELECT coalesce(sum(highest_bid),0),coalesce(sum(count),0)
            FROM auction_escrow WHERE closed=1 AND settlement=1 AND item=?1 AND (attr&31)=?2",
            params![item, enhancement],
            |r| average(r.get(0)?, r.get(1)?),
        )
    }

    /// TryResolveAuctionCategory 只对目录未登记的宠物相关物品查脚本类型。
    fn auction_category(&self, item: u32) -> Result<Option<u16>> {
        if let Some(entry) = self.auction_catalog.0.get(&item) {
            return Ok(Some(entry.category));
        }
        if self.stackables.contains(&item) {
            let dst = dnf_game::inventory::destination(&self.equipment, &self.archive, item)?;
            return Ok((dst.space == 7).then_some(136));
        }
        let info = self.equipment.item_info(&self.archive, item)?;
        Ok(match info.value("[equipment type]") {
            "[creature]" => Some(132),
            "[artifact red]" => Some(133),
            "[artifact blue]" => Some(134),
            "[artifact green]" => Some(135),
            _ => None,
        })
    }

    /// 196 的分类零表示全部。197 的分类零仍是武器，另须按实际 STK、EQU 过滤。
    fn auction_match(&self, s: &Search, item: u32) -> Result<bool> {
        let keyed = !s.keys.is_empty();
        if keyed && !s.keys.contains(&item) {
            return Ok(false);
        }
        if !matches!(s.category, 10002 | u16::MAX)
            && !(keyed && s.category == 0)
            && !self
                .auction_category(item)?
                .is_some_and(|c| category_matches(s.category, c))
        {
            return Ok(false);
        }
        if keyed || (s.rarity == 6 && s.min_level == 0 && s.max_level == 0) {
            return Ok(true);
        }
        let info = self.equipment.item_info(&self.archive, item)?;
        if s.rarity != 6 && i32::from(s.rarity) != info.number("[rarity]").unwrap_or(0) {
            return Ok(false);
        }
        let level = info
            .number("[minimum level]")
            .or_else(|| info.number("[creature minimum level]"))
            .unwrap_or(0);
        Ok((s.min_level == 0 && s.max_level == 0)
            || (i32::from(s.min_level)..=i32::from(s.max_level)).contains(&level))
    }

    /// ListAuctionEscrow 的筛选、分页、行数据和均价共用一个只读快照。
    pub(super) fn browse_auction(
        &self,
        id: i64,
        req: &Request,
        now: i64,
    ) -> Result<Result<Reply, u8>> {
        let tx = self.database.unchecked_transaction()?;
        let (filter, search) = match req {
            Request::Mine => ("seller=?2", None),
            Request::Bids => ("bidder=?2", None),
            Request::Search(s) => ("?2>0", Some(s)),
            _ => anyhow::bail!("invalid auction browse command"),
        };
        let sql = format!(
            "SELECT id,item,attr FROM auction_escrow WHERE {filter} AND closed=0 AND deadline>?1
            AND (expires_at=0 OR expires_at>?1) ORDER BY id LIMIT 10000"
        );
        let mut stmt = tx.prepare_cached(&sql)?;
        let mut candidates = stmt.query(params![now, id])?;
        let mut matches = BTreeMap::new();
        let mut keys = vec![];
        let mut total = 0;
        while let Some(candidate) = candidates.next()? {
            if let Some(s) = search {
                let enhance = candidate.get::<_, u8>(2)? & 31;
                if !(s.min_enhance..=s.max_enhance).contains(&enhance) {
                    continue;
                }
                let item = candidate.get::<_, u32>(1)?;
                let matched = match matches.entry(item) {
                    std::collections::btree_map::Entry::Occupied(e) => *e.get(),
                    std::collections::btree_map::Entry::Vacant(e) => {
                        *e.insert(self.auction_match(s, item)?)
                    }
                };
                if !matched {
                    continue;
                }
                if total >= s.offset && keys.len() < PAGE_SIZE {
                    keys.push(candidate.get::<_, i64>(0)?);
                }
            } else {
                if keys.len() == u8::MAX as usize {
                    return Ok(Err(151));
                }
                keys.push(candidate.get::<_, i64>(0)?);
            }
            total += 1;
        }
        let mut rows = vec![];
        if !keys.is_empty() {
            let sql=format!("SELECT a.space,a.slot,a.item,CASE WHEN a.quality_seed<0 THEN a.count ELSE a.quality_seed END,
                a.attr,a.durability,a.sealed,a.enchant_card,a.enhance_type,a.enhance_value,a.avatar_sockets,
                a.id,a.bid,a.highest_bid,a.buyout,s.name,coalesce(b.name,''),a.deadline
                FROM auction_escrow a JOIN characters s ON s.character_id=a.seller LEFT JOIN characters b ON b.character_id=a.bidder
                WHERE a.id IN ({}) ORDER BY a.id",placeholders(keys.len()));
            rows = tx
                .prepare(&sql)?
                .query_map(keys, |r| {
                    let highest: u32 = r.get(13)?;
                    let deadline: i64 = r.get(17)?;
                    let mut item = crate::player_store::inventory_item(r)?;
                    item.slot = 0;
                    Ok(Row {
                        id: r.get::<_, i64>(11)?.try_into()?,
                        price: if highest > 0 { highest } else { r.get(12)? },
                        buyout: r.get(14)?,
                        average: u32::MAX,
                        name: r.get(if matches!(req, Request::Mine) { 16 } else { 15 })?,
                        my_bid: if matches!(req, Request::Bids) {
                            highest
                        } else {
                            0
                        },
                        hours: ((deadline - now + 3599) / 3600).clamp(0, 255) as u8,
                        item,
                    })
                })?
                .collect::<Result<_>>()?;
            if search.is_some() {
                prices(&tx, &mut rows)?;
            }
        }
        tx.commit()?;
        Ok(Ok(Reply::Rows { total, rows }))
    }
}
