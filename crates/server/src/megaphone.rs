//! 命令 17 的喇叭模式，通知 130 只在库存事务提交后广播。
use crate::{SERVER_GROUP, Session, Store, avatar, dungeon, item_attr, town_presence};
use anyhow::{Context, Result, ensure};
use dnf_protocol::{
    Frame,
    chat::{MEGAPHONE, Megaphone},
    inventory::Material,
};

impl Session {
    /// sendMegaphone 重查实际角色、频道、物品与锁定状态，拒绝时没有库存通知。
    pub(super) fn megaphone(
        &mut self,
        store: &mut Store,
        body: &[u8],
        updates: &mut Vec<Frame>,
    ) -> Result<()> {
        let (request, raw) = Megaphone::parse(body)?;
        let row = self.selected.as_ref().context("missing character")?;
        let owner = row.id;
        ensure!(
            store.leases.contains(&owner)
                && store.parties.connected_character(owner) == Some((self.actor_id, self.channel)),
            "inactive character"
        );
        let channel = store.channels.script.channel(SERVER_GROUP, self.channel)?;
        ensure!(
            !matches!(channel.kind, 2 | 8..=10),
            "restricted megaphone channel"
        );
        let data = self.loading_data.as_ref().context("missing inventory")?;
        let slot = request.slot;
        let item = data
            .inventory
            .item(0, slot)
            .context("empty megaphone slot")?;
        let id = item.id;
        let stk = store
            .equipment
            .1
            .stackables
            .get(&id)
            .context("not a stackable")?;
        ensure!(
            Megaphone::from_item(id, slot).is_some_and(|m| m.kind == request.kind)
                && stk.kind == "[waste]"
                && stk.meets_level_and_enabled(row.character.level.into())
                && dnf_game::inventory::stackable_destination(stk)?.accepts(0, slot),
            "invalid megaphone"
        );
        let notice = town_presence::notification(
            MEGAPHONE,
            request.notification(self.channel, self.actor_id, &row.character.name, raw)?,
        );
        let tx = store.database.unchecked_transaction()?;
        let cost = [Material {
            slot,
            id,
            amount: 1,
        }];
        ensure!(
            !item_attr::locked(&tx, owner, 0, slot)?
                && dungeon::consume_stacks(&tx, owner, data, &cost)?,
            "locked or stale megaphone"
        );
        let delta = avatar::changed(0, Material::remaining(&cost, &data.inventory)?.items)?;
        tx.commit()?;
        self.install_grant(store, owner, std::slice::from_ref(&delta))?;
        if request.kind == 14 {
            store.parties.broadcast_channel(self.channel, &notice);
        } else {
            store.parties.broadcast_online(&notice);
        }
        updates.push(delta);
        Ok(())
    }
}
