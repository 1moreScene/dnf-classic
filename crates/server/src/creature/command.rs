//! 489910、A22976、48915B 的真实物品槽请求。消费、昵称或饱食度和期限在同一事务中提交。
use super::*;
use crate::{Session, db::Transaction, town_presence::notification};
use dnf_game::inventory::CreatureConsumable;
use dnf_protocol::{
    Frame,
    creature::*,
    inventory::{Item, Material},
};
use std::time::{SystemTime, UNIX_EPOCH};

/// CharacterStore.FeedCreature 的两个绝对期限按毫秒保存。
pub(crate) fn unix_ms() -> Result<i64> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)?
        .as_millis()
        .try_into()?)
}

/// 433922 的第二个字段为四字节无符号数。小数保留在服务器存档。
pub(super) fn state(uid: u32, stomach: u8) -> Frame {
    let mut body = uid.to_le_bytes().to_vec();
    body.extend(u32::from(stomach).to_le_bytes());
    notification(CREATURE_STATE, body)
}

impl Store {
    /// 试用身份属于 105 中的实例。只转换本角色此刻仍在 19 号槽的同一只，不改普通物品期限。
    fn authorize_creature(&self, tx: &Transaction, id: i64, pet: Creature, item: &Item) -> Result<bool> {
        if !pet.trial || !crate::timed_items::activate(
            tx, id, item.id, &self.equipment.1.stackables[&item.id], crate::avatar::now()?,
        )? {
            return Ok(false);
        }
        Ok(tx.execute(
            "UPDATE character_creatures SET no_charge=0
             WHERE character_id=?1 AND creature_uid=?2 AND item_key=?3 AND no_charge=1
             AND EXISTS(SELECT 1 FROM character_items WHERE character_id=?1 AND creature_uid=?2
                 AND item_id=?3 AND space=3 AND slot=19 AND (expires_at=0 OR expires_at>UNIX_TIMESTAMP()))",
            params![id, pet.uid, pet.item],
        )? == 1)
    }

    /// 饲料剩余时长只属于当前出战者，和同一物品的角色冷却分别记录。
    fn feed(&self, tx: &Transaction, id: i64, pet: Creature, food: &Item) -> Result<Option<u8>> {
        let Some(rule) = self
            .equipment
            .item_info(&self.archive, food.id)?
            .creature_feed()?
        else {
            return Ok(None);
        };
        let now = unix_ms()?;
        let Some(stomach) = tx
            .query_row_for_update(
                "SELECT stomach FROM character_creatures WHERE character_id=?1 AND creature_uid=?2",
                params![id, pet.uid],
                |r| r.get::<_, f64>(0),
            )
            .optional()?
        else {
            return Ok(None);
        };
        if tx.prepare_cached("SELECT 1 FROM creature_feed_effects WHERE creature_uid=?1 AND cooldown_until_ms>?2")?.exists(params![pet.uid,now+500])? ||
            !crate::timed_items::activate(tx,id,food.id,&self.equipment.1.stackables[&food.id],now/1000)? {return Ok(None)}
        let after =
            (stomach + f64::from(rule.restore)).min(f64::from(self.creature_growth.maximum_fill));
        ensure!(tx.execute("UPDATE character_creatures SET stomach=?1 WHERE character_id=?2 AND creature_uid=?3",params![after,id,pet.uid])?==1,"creature changed");
        tx.execute("INSERT INTO creature_feed_effects(creature_uid,item_id,expires_at_ms,cooldown_until_ms,charge_rate) VALUES(?1,?2,?3,?4,?5)
            ON DUPLICATE KEY UPDATE item_id=VALUES(item_id),expires_at_ms=VALUES(expires_at_ms),cooldown_until_ms=VALUES(cooldown_until_ms),charge_rate=VALUES(charge_rate)",
            params![pet.uid,food.id,now+i64::from(rule.seconds)*1000,now+i64::from(rule.cooldown_ms),rule.charge_rate])?;
        Ok(Some(after as u8))
    }
}

impl Session {
    /// 在角色自己的会话内处理命令。回复只确认成功，实际数量由后续 14 同步，失败不提交任何改动。
    pub(crate) fn creature_command(
        &mut self,
        store: &mut Store,
        frame: &Frame,
        updates: &mut Vec<Frame>,
    ) -> Result<Vec<u8>> {
        let mut failure = match frame.opcode {
            HATCH_CREATURE => vec![0, 21],
            RENAME_CREATURE => vec![0, 159],
            _ => vec![0, 19, 7],
        };
        let Ok((command, check)) = Command::parse(frame.opcode, &frame.body) else {
            return Ok(failure);
        };
        if let Command::Rename { name, .. } = &command {
            if !store.creature_names.accepts(name) {
                return Ok(failure);
            }
            failure[1] = 19;
        }
        let (Some(row), Some(data)) = (&self.selected, &self.loading_data) else {
            return Ok(failure);
        };
        let town = self.area.is_some()
            && self.dungeon.is_none()
            && self.selecting_dungeon.is_none()
            && store.parties.run(self.actor_id).is_none();
        if !store.leases.contains(&row.id)
            || !(town
                || (frame.opcode != RENAME_CREATURE
                    && self
                        .ready_room(store)
                        .is_some_and(|(_, combat)| combat.can_use_item(self.actor_id))))
        {
            return Ok(failure);
        }
        let slot = command.slot();
        let Some(item) = data.inventory.item(7, slot) else {
            return Ok(failure);
        };
        let mask = if let Some(value) = check {
            let mask = value ^ data.inventory_value()?;
            if mask > 0x7fff || self.loading_mask.is_some_and(|known| known != mask) {
                return Ok(failure);
            }
            Some(mask)
        } else {
            self.loading_mask
        };
        let id = row.id;
        let tx = store.database.unchecked_transaction()?;
        if crate::item_attr::locked(&tx, id, 7, slot)? {
            return Ok(failure);
        }
        let mut frames = Vec::new();
        let mut end = 0;
        let changed = if matches!(command, Command::Hatch { .. }) {
            let Some(expires) = store.hatch(&tx, row, slot, item.id)? else {
                return Ok(failure);
            };
            end = expires;
            frames.push(store.creature_list(&tx, id)?);
            store
                .inventory(&tx, row, true)?
                .into_iter()
                .find(|(s, i, _)| *s == 7 && i.slot == slot)
                .context("missing hatched creature")?
                .1
        } else {
            let Some(pet) = store.creature(&tx, id)? else {
                return Ok(failure);
            };
            let Some(stk) = store.equipment.1.stackables.get(&item.id) else {
                return Ok(failure);
            };
            let Some(kind) = CreatureConsumable::kind(item.id, stk) else {
                return Ok(failure);
            };
            if data.active_creature_uid() != Some(pet.uid.try_into()?)
                || item.additional == 0
                || !town && !self.ready_room(store).is_some_and(|(entry, _)| {
                    dnf_pvf::equipment::meets_tower_item_limit(item.id, entry.script().tower_consumables_only())
                })
                || !stk.meets_level_and_enabled(row.character.level.into())
                || stk.usable_jobs.get(row.character.job as usize) != Some(&true)
                || !kind.permits(&store.equipment.item_info(&store.archive, item.id)?, pet.level, pet.trial)
                || kind != CreatureConsumable::Feed && crate::item_attr::locked(&tx, id, 3, 19)?
            {
                return Ok(failure);
            }
            match (kind, &command) {
                (CreatureConsumable::Feed, Command::UseStackable { .. }) => {
                    let Some(after) = store.feed(&tx, id, pet, item)? else {
                        return Ok(failure);
                    };
                    if !pet.fed {
                        frames.push(notification(
                            CREATURE_REVIVAL,
                            self.actor_id.to_le_bytes().to_vec(),
                        ))
                    }
                    frames.push(state(pet.uid.try_into()?, after));
                    if !pet.fed {
                        frames.extend(store.worn_frames(&tx, row, self.actor_id)?)
                    }
                    crate::timed_items::restore(&tx, id, &mut frames)?;
                }
                (CreatureConsumable::Authorize, Command::UseStackable { .. }) => {
                    if !store.authorize_creature(&tx, id, pet, item)? {
                        return Ok(failure);
                    }
                    frames.push(store.creature_list(&tx, id)?);
                    // 免消耗结束后若旧存档的饱食度已为零，沿用普通死亡和属性同步。
                    if store.creature(&tx, id)?.is_some_and(|current| !current.fed) {
                        frames.push(notification(CREATURE_DIE, self.actor_id.to_le_bytes().to_vec()));
                        frames.extend(store.worn_frames(&tx, row, self.actor_id)?);
                    }
                    crate::timed_items::restore(&tx, id, &mut frames)?;
                }
                (CreatureConsumable::Rename, Command::Rename { name, .. }) => {
                    if tx.execute("UPDATE character_creatures SET name=?1 WHERE character_id=?2 AND creature_uid=?3",params![name,id,pet.uid])?!=1{return Ok(failure)}
                    let mut body = self.actor_id.to_le_bytes().to_vec();
                    dnf_protocol::put_string(&mut body, &encoded_name(name)?);
                    frames.push(notification(CREATURE_RENAMED, body));
                    frames.push(store.creature_list(&tx, id)?);
                    frames.extend(
                        store
                            .worn_frames(&tx, row, self.actor_id)?
                            .into_iter()
                            .filter(|f| f.body.first() == Some(&0)),
                    );
                }
                _ => return Ok(failure),
            }
            if !crate::dungeon::consume_space(
                &tx,
                id,
                data,
                7,
                &[Material {
                    slot,
                    id: item.id,
                    amount: 1,
                }],
            )? {
                return Ok(failure);
            }
            let mut remaining = item.clone();
            remaining.additional -= 1;
            if remaining.additional == 0 {
                remaining = Item {
                    slot,
                    id: u32::MAX,
                    ..Default::default()
                }
            }
            remaining
        };
        frames.push(crate::avatar::changed(7, vec![changed])?);
        tx.commit()?;
        if end > 0 && (self.next_expiry == 0 || end < self.next_expiry) {
            self.next_expiry = end
        }
        self.loading_mask = mask;
        self.install_updates(store, &frames)?;
        updates.extend(frames);
        Ok(command.success())
    }
}
