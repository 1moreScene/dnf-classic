//! 83、217、218 的频道结算。扣料、金币、装备实例及分解所得共用一个事务。
use crate::{Session, Store};
use anyhow::{Context, Result, ensure};
use dnf_game::inventory::destination;
use dnf_protocol::{
    Frame,
    inventory::{Item, Material, UPDATE_ITEM_LIST},
    upgrade::{Operation, Reply, Request},
};
use dnf_pvf::equipment::ItemFields;
use rand::Rng;
use crate::db::params;

/// 两种分解共享原 EQU 定价和装备价格表的出售倍率。
pub(super) fn disjoint_price(store: &Store, fields: &ItemFields) -> Result<(u64, u64)> {
    let price = u64::try_from(
        fields
            .number("[value]")
            .or_else(|| fields.number("[price]"))
            .context("missing price")?,
    )?;
    let rates = ItemFields::parse(&store.archive.read("equipment/pricetable.tbl")?)?;
    let rate = u64::try_from(rates.number("[비율]").context("missing sell rate")?)?;
    Ok((price, rate))
}

/// ItemDisjointRules.RollDisjoint。无色晶体以售价折算，额外产物按稀有度查独立奖池。
pub(super) fn disjoint(store: &Store, item: &Item, rng: &mut impl Rng) -> Result<Vec<(u32, u32)>> {
    let fields = store.equipment.item_info(&store.archive, item.id)?;
    let grade = fields.number("[grade]").unwrap_or_default();
    let rarity = usize::try_from(fields.number("[rarity]").unwrap_or_default())?;
    ensure!(rarity <= 5, "invalid rarity");
    let (price, rate) = disjoint_price(store, &fields)?;
    let rules = ItemFields::parse(&store.archive.read("etc/disjoint.etc")?)?;
    let cube = rules
        .0
        .iter()
        .find(|v| v.tag == "[cube index]" && v.values.first().is_some_and(|s| s == "[no element]"))
        .context("missing cube table")?;
    let base = rules.args("[cube creation const]");
    let divisor = base.first().context("missing divisor")?.parse::<u64>()?;
    ensure!(divisor > 0 && rate <= 1000, "invalid cube price");
    let weight = base
        .get(1 + rarity)
        .context("missing factor")?
        .parse::<f32>()?;
    let count = ((price * 11 / 10 * rate / 1000 * 1000 / divisor) as f64 * f64::from(weight)
        / 1000.) as u32;
    let mut rewards = vec![(
        cube.values.get(1).context("missing cube")?.parse()?,
        count.max(1),
    )];
    let mut pool = rules.args("[additional result]").iter();
    let mut odds = rules.args("[additional result const]").iter();
    for i in 0..=rarity {
        let n = pool.next().context("missing pool")?.parse::<usize>()?;
        let ids = pool.by_ref().take(n).collect::<Vec<_>>();
        ensure!(ids.len() == n, "truncated pool");
        let jackpot = odds.next().context("missing jackpot")?.parse::<f32>()?;
        if jackpot == 0. {
            ensure!(n == 0, "empty odds");
            continue;
        }
        let normal = odds.next().context("missing normal")?.parse::<f32>()?;
        let chance = odds.next().context("missing chance")?.parse::<u32>()?;
        if i == rarity && n > 0 {
            let id = ids[rng.random_range(0..n)].parse()?;
            let factor = if rng.random_range(0..10000) < chance * 100 {
                jackpot
            } else {
                normal
            };
            ensure!(factor > 0., "invalid disjoint divisor");
            rewards.push((id, ((grade as f32 / factor) as u32).max(1)));
        }
    }

    Ok(rewards)
}

impl Session {
    /// 仅对有租约、完成城镇加载的角色生效，拒绝未解锁、过期或已变动的实例。
    pub(super) fn upgrade_item(
        &mut self,
        store: &mut Store,
        frame: &Frame,
        updates: &mut Vec<Frame>,
    ) -> Result<Vec<u8>> {
        let Ok(req) = Request::parse(frame.opcode, &frame.body) else {
            return Ok(vec![0, 17]);
        };
        let (Some(id), Some(data)) = (self.item_owner(store), &self.loading_data) else {
            return Ok(vec![0, 19]);
        };
        let Some(bag) = data.inventory.spaces.get(&0) else {
            return Ok(vec![0, 17]);
        };
        let (Some(item), Some(material)) = (bag.get(&req.slot), bag.get(&req.material_slot)) else {
            return Ok(vec![0, 17]);
        };
        if item.id != req.item
            || req.slot == req.material_slot
            || (!matches!(req.operation, Operation::Upgrade(_)) && material.id != req.material)
        {
            return Ok(vec![0, 17]);
        }
        let tx = store.database.unchecked_transaction()?;
        let locked = |slot| crate::item_attr::locked(&tx, id, 0, slot);
        if locked(req.slot)? || locked(req.material_slot)? {
            return Ok(vec![0, 199]);
        }
        let mut q = match store.equipment_rules.upgrade_quote(
            &store.archive,
            &store.equipment,
            item,
            req.operation,
            material.id,
        ) {
            Ok(q) => q,
            Err(code) => return Ok(vec![0, code]),
        };
        if material.id != q.material {
            return Ok(vec![0, 22]);
        }
        // 命令的剩余量字段只描述原首堆，卷轴也只允许使用所选格。
        let candidates =
            std::iter::once(material).chain(bag.values().filter(|m| {
                m.slot != material.slot && matches!(req.operation, Operation::Upgrade(_))
            }));
        let Some(mut costs) = store.material_costs(&tx, id, q.material, q.count, candidates)?
        else {
            return Ok(vec![0, 22]);
        };
        if costs.first().is_none_or(|m| m.slot != material.slot) {
            return Ok(vec![0, 22]);
        }
        let Some(balance) = data
            .inventory
            .currency(0)
            .and_then(|n| n.checked_sub(q.gold))
        else {
            return Ok(vec![0, 10]);
        };
        let mut rng = rand::rng();
        let mut changed = item.clone();
        let mut destroyed = false;
        let mut reply = if let Operation::Upgrade(amp) = q.operation {
            // UpgradeHandlers 只将仍生效的强化秘药计入普通材料强化。
            if !amp && q.ticket.is_none() && tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM character_timed_items WHERE character_id=?1 AND kind=1 AND item_id=?2 AND expires_at>UNIX_TIMESTAMP())", params![id, dnf_game::inventory::UPGRADE_POTION], |row| row.get::<_,bool>(0)
            )? {
                q.failure = (f64::from(q.failure)*0.95 - 5000.).max(0.) as u32;
            }
            #[cfg(all(debug_assertions, not(feature = "packaged")))]
            if q.ticket.is_none() && let Some(success) = crate::chat_gm::take_upgrade(&tx,id,amp)? {
                q.failure = if success { 0 } else { 100000 };
            }
            let before = item.attribute & 31;
            let roll = rng.random_range(0..100000);
            let mut outcome = q.outcome(before, roll, false);
            if outcome.0 == 3 {
                let protection = if amp { 10014791 } else { 8050 };
                if let Some(tokens) = store.material_costs(&tx, id, protection, 1, bag.values())? {
                    costs.extend(tokens);
                    outcome = q.outcome(before, roll, true);
                }
            }
            let (result, after) = outcome;
            destroyed = result == 3;
            changed.attribute = (item.attribute & !31) | after;
            Reply::Level {
                before,
                result,
                after,
                ticket: q.ticket.is_some(),
                rewards: vec![],
            }
        } else {
            let total = q.options.iter().map(|v| v.1).sum::<u32>();
            if total == 0 {
                return Ok(vec![0, 17]);
            }
            let (kind, value) = q
                .option(rng.random_range(0..total))
                .context("missing amplify weight")?;
            changed.enhance_type = kind;
            changed.enhance_value = value;
            Reply::Option { kind, value }
        };
        let mut changes = Material::remaining(&costs, &data.inventory)?;
        if !crate::dungeon::consume_stacks(&tx, id, data, &costs)? {
            return Ok(vec![0, 22]);
        }
        let written = tx.execute(
            "UPDATE character_items SET attribute=?1,enhance_type=?2,enhance_value=?3
          WHERE character_id=?4 AND space=0 AND slot=?5 AND item_id=?6 AND attribute=?7
          AND enhance_type=?8 AND enhance_value=?9 AND additional=?10 AND durability=?11
          AND sealed=?12 AND enchant=?13 AND (expires_at=0 OR (?14 AND expires_at>UNIX_TIMESTAMP()))",
            params![
                changed.attribute,
                changed.enhance_type,
                changed.enhance_value,
                id,
                item.slot,
                item.id,
                item.attribute,
                item.enhance_type,
                item.enhance_value,
                item.additional,
                item.durability,
                item.sealed,
                item.enchant,
                matches!(q.operation, Operation::Upgrade(_))
            ],
        )?;
        if written != 1 {
            return Ok(vec![0, 17]);
        }
        if tx.execute(
            "UPDATE character_progress SET gold=?1 WHERE character_id=?2 AND gold=?3",
            params![balance, id, balance + q.gold],
        )? != 1
        {
            return Ok(vec![0, 10]);
        }
        if destroyed && let Reply::Level { rewards, .. } = &mut reply {
            let mut result = disjoint(store, item, &mut rng)?;
            result.extend(q.bonus(&store.equipment_rules, item.attribute & 31));
            tx.execute(
                "DELETE FROM character_items WHERE character_id=?1 AND space=0 AND slot=?2",
                params![id, item.slot],
            )?;
            changed = Item {
                slot: item.slot,
                id: u32::MAX,
                ..Default::default()
            };
            let mut current = bag.clone();
            current.remove(&item.slot);
            for m in &changes.items {
                if m.id == u32::MAX {
                    current.remove(&m.slot);
                } else {
                    current.insert(m.slot, m.clone());
                }
            }
            // 先尝试整批入包。有任一结晶放不下时仅回滚入包部分。
            tx.execute_batch("SAVEPOINT destroy_rewards")?;
            let consumed = changes.items.clone();
            for &(key, amount) in &result {
                let dst = destination(&store.equipment, &store.archive, key)?;
                ensure!(dst.stackable && dst.space == 0, "invalid disjoint reward");
                let Some(plan) = store.deliver(&tx, id, key, amount, &mut current)? else {
                    tx.execute_batch("ROLLBACK TO destroy_rewards")?;
                    changes.items = consumed;
                    rewards.clear();
                    for &(index, count) in &result {
                        crate::mail::post(
                            &tx,
                            id,
                            "凯丽",
                            "强化损毁结晶\n由于物品栏空间不足，强化损毁产生的结晶已通过邮件发送。",
                            0,
                            &Item {
                                id: index,
                                additional: count,
                                ..Default::default()
                            },
                        )?;
                    }
                    break;
                };
                for row in plan {
                    rewards.push((row.slot, key, row.additional));
                    changes.items.retain(|m| m.slot != row.slot);
                    changes.items.push(row);
                }
            }
            tx.execute_batch("RELEASE SAVEPOINT destroy_rewards")?;
        }
        changes.items.push(changed);
        if q.gold != 0 {
            changes.items.push(Item {
                additional: balance,
                ..bag[&0].clone()
            });
        }
        let update = Frame {
            kind: 0,
            opcode: UPDATE_ITEM_LIST,
            body: changes.body(false)?,
        };
        let mut preview = data.clone();
        preview.receive(update.opcode, &update.body)?;
        let body = reply.body(req, material.additional - costs[0].amount);
        tx.commit()?;
        self.install_updates(store, std::slice::from_ref(&update))?;
        updates.push(update);
        // 只有提交成功才广播。失败采用惩罚前等级，保护券不会改变公告的等级。
        if let (
            Operation::Upgrade(amp),
            Reply::Level {
                before,
                result,
                after,
                ..
            },
        ) = (req.operation, reply)
        {
            let rules = store.equipment_rules.upgrade_table(amp);
            let success = result == 0;
            let level = if success { after } else { before };
            if level >= rules.notice {
                let notice = dnf_protocol::upgrade::UpgradeNotice {
                    lottery: false,
                    success,
                    actor: self.actor_id,
                    item: req.item,
                    level,
                };
                store.parties.broadcast_channel(
                    self.channel,
                    &crate::town_presence::notification(
                        dnf_protocol::upgrade::ITEM_NOTICE,
                        notice.body(),
                    ),
                );
            }
        }
        Ok(body)
    }
}
