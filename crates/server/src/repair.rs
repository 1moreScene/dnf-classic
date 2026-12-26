//! Citris EquipmentDurabilityHandlers、CharacterStore.Equipment 的 25 号交易。
use crate::{Session, Store};
use anyhow::Result;
use dnf_protocol::inventory::RepairTarget;
use crate::db::params;

impl Session {
    /// 与磨损使用同一角色租约。服务端独立报价，余额和所有原槽位须在同一事务中匹配。
    pub(super) fn repair_equipment(&mut self, store: &mut Store, body: &[u8]) -> Result<Vec<u8>> {
        let (Some(row), Some(data)) = (&self.selected, &mut self.loading_data) else {
            return Ok(vec![0, 19]);
        };
        if !store.leases.contains(&row.id) {
            return Ok(vec![0, 19]);
        }
        let target = match RepairTarget::parse(body) {
            Ok(t) => t,
            Err(code) => return Ok(vec![0, code]),
        };
        let quote = match store
            .equipment_rules
            .repair_quote(&store.equipment, data, target)
        {
            Ok(q) => q,
            Err(code) => return Ok(vec![0, code]),
        };
        let now = crate::avatar::now()?;
        let tx = store.database.transaction()?;
        let gold: u32 = tx.query_row(
            "SELECT gold FROM character_progress WHERE character_id=?1",
            [row.id],
            |r| r.get(0),
        )?;
        let Some(balance) = gold.checked_sub(quote.cost) else {
            return Ok(vec![0, 10]);
        };
        for item in &quote.changes {
            if tx.execute(
                "UPDATE character_items SET durability=?1
                WHERE character_id=?2 AND space=?3 AND slot=?4 AND item_id=?5 AND durability=?6
                AND attribute=?7 AND (expires_at=0 OR expires_at>?8)",
                params![
                    item.maximum,
                    row.id,
                    item.target.space,
                    item.target.slot,
                    item.id,
                    item.before,
                    item.attribute,
                    now
                ],
            )? != 1
            {
                return Ok(vec![0, 17]);
            }
        }
        if tx.execute(
            "UPDATE character_progress SET gold=?1 WHERE character_id=?2 AND gold=?3",
            params![balance, row.id, gold],
        )? != 1
        {
            return Ok(vec![0, 19]);
        }
        let mut updated = data.clone();
        updated.apply_repair(&quote.changes, balance)?;
        tx.commit()?;
        *data = updated;
        store.parties.slots_changed(self.actor_id, data);
        let mut response = vec![1];
        response.extend(balance.to_le_bytes());
        response.extend(target.body());
        Ok(response)
    }
}
