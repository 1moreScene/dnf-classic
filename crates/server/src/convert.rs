//! 装扮的原实例与徽章在同一事务内交换。
use crate::{Session, Store, avatar, item_attr::locked};
use anyhow::{Context, Result, ensure};
use dnf_game::inventory::{booster_info, convert::avatar_disjoint_booster, destination};
use dnf_protocol::{Frame, avatar::disjoint_avatar_cell, inventory::Item};
use rand::Rng;
use crate::db::params;
use std::collections::BTreeMap;

impl Session {
    /// 不信任背包快照中的有效期。装备锁、转换资格、选择能力和原孔位均需匹配。
    pub(super) fn disjoint_avatar(
        &mut self,
        store: &mut Store,
        f: &Frame,
        before: &mut Vec<Frame>,
    ) -> Result<Vec<u8>> {
        let denied = vec![0, 17];
        let (Some(id), Some(data), Ok(cell)) = (
            self.item_owner(store),
            &self.loading_data,
            disjoint_avatar_cell(&f.body),
        ) else {
            return Ok(denied);
        };
        let Some(source) = data
            .inventory
            .item(1, cell.slot)
            .filter(|i| i.id == cell.id)
        else {
            return Ok(denied);
        };
        let tx = store.database.unchecked_transaction()?;
        if locked(&tx, id, 1, cell.slot)? {
            return Ok(denied);
        }
        let mut rng = rand::rng();
        let key =
            match avatar_disjoint_booster(&store.equipment, &store.archive, source, rng.random()) {
                Ok(v) => v,
                Err(e) => return Ok(vec![0, e]),
            };
        let Ok(info) = booster_info(&store.equipment, &store.archive, key, avatar::now()?) else {
            return Ok(denied);
        };
        if tx.execute("DELETE FROM character_items WHERE character_id=?1 AND space=1 AND slot=?2 AND item_id=?3 AND durability=?4 AND avatar_sockets=?5 AND expires_at=0",
 params![id,cell.slot,cell.id,source.durability,source.avatar_sockets])?!=1{return Ok(denied)}
        let mut bag = data.inventory.spaces.get(&0).cloned().unwrap_or_default();
        let mut changed = BTreeMap::new();
        for g in &info.groups {
            for _ in 0..g.draws {
                let reward = g
                    .choose(rng.random_range(0..g.total))
                    .context("invalid conversion weights")?;
                let dst = destination(&store.equipment, &store.archive, reward.item)?;
                ensure!(dst.stackable && dst.space == 0, "invalid conversion grant");
                let Some(plan) = store.deliver(&tx, id, reward.item, reward.count, &mut bag)?
                else {
                    return Ok(vec![0, 4]);
                };
                for item in plan {
                    changed.insert(item.slot, item);
                }
            }
        }
        if changed.is_empty() {
            return Ok(denied);
        }
        let mut body = vec![1];
        body.extend(cell.slot.to_le_bytes());
        body.extend(u16::try_from(changed.len())?.to_le_bytes());
        for row in changed.values() {
            body.push(row.slot.try_into()?);
            body.extend(row.id.to_le_bytes());
            body.extend(row.additional.to_le_bytes());
        }
        let frames = [
            avatar::changed(
                1,
                vec![Item {
                    slot: cell.slot,
                    id: u32::MAX,
                    ..Default::default()
                }],
            )?,
            avatar::changed(0, changed.into_values().collect())?,
        ];
        let mut preview = data.clone();
        for f in &frames {
            preview.receive(f.opcode, &f.body)?;
        }
        tx.commit()?;
        self.install_updates(store, &frames)?;
        before.extend(frames);
        Ok(body)
    }
}
