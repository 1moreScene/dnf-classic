//! ReadHellEntry、MissingHellTickets 和 BuildHellEntryMessages。选图阶段只读，扣票在疲劳事务内完成。
use super::*;
use dnf_protocol::{
    chat::{CHAT, Chat},
    inventory::Material,
};
use dnf_pvf::character::TextValue;
use std::collections::BTreeMap;

/// 每种票的消耗数量相加，仅检查持有量的条件取最大值；同一叠可同时满足两类条件。
fn requirements(rows: impl Iterator<Item = [i32; 3]>) -> Result<BTreeMap<u32, [u32; 2]>> {
    let mut needed = BTreeMap::new();
    for [key, count, consume] in rows {
        ensure!(
            key > 0 && count > 0 && matches!(consume, 0 | 1),
            "invalid ticket"
        );
        let [required, cost] = needed.entry(key as u32).or_insert([0u32; 2]);
        if consume == 1 {
            *cost = cost
                .checked_add(count as u32)
                .context("ticket count overflow")?;
        }
        *required = (*required).max(*cost).max(count as u32);
    }
    Ok(needed)
}

impl Store {
    /// 使用原 STK 的 [name] 和同版本 string.lst 第 13 表，不能将脚本键名显示给玩家。
    fn ticket_name(&self, key: u32) -> Result<&str> {
        match self
            .equipment
            .1
            .stackables
            .get(&key)
            .and_then(|s| s.name.as_ref())
        {
            Some(TextValue::Literal { text }) => Ok(text),
            Some(TextValue::Reference { table: 13, key }) => self
                .stackable_text
                .get(key)
                .map(String::as_str)
                .context("missing ticket name"),
            _ => anyhow::bail!("missing ticket stackable {key}"),
        }
    }

    /// 逐席读取未过期主背包行，先收齐全队缺口，再交给已有材料扣减与加载值校验。
    pub(super) fn check_tickets(
        &self,
        tx: &crate::db::Transaction<'_>,
        seats: [Option<u16>; 4],
        dungeon: Option<[i32; 3]>,
        hell: Option<&WorldMap>,
        frames: &mut Vec<Frame>,
    ) -> Result<Result<[Vec<Material>; 4], SelectDungeonReply>> {
        let needed = requirements(
            dungeon.into_iter().chain(
                hell.into_iter()
                    .flat_map(|w| w.item_condition.iter().map(|&[key, n]| [key, n, 1])),
            ),
        )?;
        let mut costs: [Vec<Material>; 4] = Default::default();
        if needed.is_empty() {
            return Ok(Ok(costs));
        }
        let mut missing = Vec::new();
        let mut stacks = tx.prepare_cached(
            "SELECT slot, additional FROM character_items
             WHERE character_id=?1 AND space=0 AND slot>=3 AND item_id=?2
             AND (expires_at=0 OR expires_at>UNIX_TIMESTAMP()) ORDER BY slot",
        )?;
        for (seat, actor) in seats.into_iter().enumerate() {
            let Some(actor) = actor else { continue };
            let (member, data) = self.parties.participant(actor)?;
            let mut short = false;
            for (&key, &[mut required, mut cost]) in &needed {
                let mut rows = stacks.query(crate::db::params![member.id, key])?;
                while let Some(row) = rows.next()? {
                    let slot = row.get::<_, u16>(0)?;
                    let quantity = row.get::<_, u32>(1)?;
                    if !data
                        .inventory
                        .spaces
                        .get(&0)
                        .and_then(|bag| bag.get(&slot))
                        .is_some_and(|item| item.id == key && item.additional == quantity)
                    {
                        continue;
                    }
                    let amount = cost.min(quantity);
                    if amount > 0 {
                        costs[seat].push(Material {
                            slot,
                            id: key,
                            amount,
                        });
                    }
                    cost -= amount;
                    required = required.saturating_sub(quantity);
                    if required == 0 {
                        break;
                    }
                }
                if required == 0 {
                    continue;
                }
                if hell.is_none() {
                    return Ok(Err(SelectDungeonReply::Rejected {
                        code: 0x11,
                        detail: Some(seat.try_into()?),
                    }));
                }
                short = true;
                let text = format!(
                    "玩家[{}]缺少[{}]{}个，无法进入深渊派对。",
                    member.character.name,
                    self.ticket_name(key)?,
                    required
                );
                frames.push(crate::town_presence::notification(
                    CHAT,
                    Chat::system_body(&text)?,
                ));
            }
            if short {
                missing.push(seat.try_into()?);
            }
        }
        if missing.is_empty() {
            Ok(Ok(costs))
        } else {
            Ok(Err(SelectDungeonReply::MissingHellTickets {
                seats: missing,
            }))
        }
    }
}
