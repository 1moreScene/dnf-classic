//! 副本命令按当前在线席位串行，释放所在频道的名册锁后才向 MySQL 取连接。
//! 同队下一个命令、时钟和离线清理等待本次归还，其他队可同时进行。
use crate::{Session, Shared, Store, db::Connection, party::PartyRegistry};
use anyhow::{Result, anyhow};
use std::sync::MutexGuard;

impl Store {
    /// 只复制参与者的可变状态；地图、脚本、物品和成长规则共享只读实例。
    pub(crate) fn worker(&self, database: Connection, parties: PartyRegistry) -> Self {
        Self {
            database,
            parties,
            channels: self.channels.clone(),
            character_documents: self.character_documents.clone(),
            reward_rules: self.reward_rules.clone(),
            creature_growth: self.creature_growth.clone(),
            quest_letters: self.quest_letters.clone(),
            stackable_text: self.stackable_text.clone(),
            quests: self.quests.clone(),
            tutorial_rewards: self.tutorial_rewards.clone(),
            guild_rates: self.guild_rates.clone(),
            guild_rules: self.guild_rules.clone(),
            power_rules: self.power_rules.clone(),
            cash_shop: self.cash_shop.clone(),
            pvp: self.pvp.clone(),
            progression: self.progression.clone(),
            favor: self.favor.clone(),
            npc_recipes: self.npc_recipes.clone(),
            archive: self.archive.clone(),
            entry_consumables: self.entry_consumables.clone(),
            require_party_size: self.require_party_size,
            equipment: self.equipment.clone(),
            equipment_rules: self.equipment_rules.clone(),
            equipment_types: self.equipment_types.clone(),
            stackables: self.stackables.clone(),
            maps: self.maps.clone(),
            names: self.names.clone(),
            dev_seed: self.dev_seed.clone(),
            busy: Default::default(),
            guild_updates: Default::default(),
            disjoint_shops: Default::default(),
            world: self.world.clone(),
            leases: self.leases.clone(),
            town: Default::default(),
        }
    }
}

impl Session {
    /// 执行独立房间事件。处理失败也先归还房间并唤醒本队，再沿原路径处理会话错误。
    pub(crate) fn room_event<'a, T>(
        &mut self,
        shared: &'a Shared,
        mut store: MutexGuard<'a, Store>,
        work: impl FnOnce(&mut Self, &mut Store) -> Result<T>,
    ) -> Result<(MutexGuard<'a, Store>, T)> {
        let actor = self.actor_id;
        let party = store.parties.find(actor);
        if self.dungeon.is_none()
            && self.selecting_dungeon.is_none()
            && !matches!(
                store.parties.run(actor),
                Some(crate::party::Run::Dungeon { .. } | crate::party::Run::Selecting(_))
            )
        {
            let answer = work(self, &mut store)?;
            return Ok((store, answer));
        }
        let held = std::time::Instant::now();
        let database = store.database.for_room()?;
        let seats = party.map_or([Some(actor), None, None, None], |p| p.members);
        for id in seats.into_iter().flatten() {
            let key = store.parties.participant(id)?.0.id;
            anyhow::ensure!(store.leases.contains(&key), "角色租约失效");
            store.parties.apply_patches(id)?;
        }
        let members = store.parties.checkout(party, seats)?;
        let mut room = store.worker(database, members);
        for id in seats.into_iter().flatten() {
            store.busy.insert(id);
        }
        let concurrently = shared.pool.is_some();
        let mut locked = Some(store);
        if concurrently {
            drop(locked.take());
        }
        crate::metrics::sample("checkout", held);
        let start = std::time::Instant::now();
        let outcome =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(self, &mut room)));
        crate::metrics::sample("room", start);
        // 归还连接在名册锁外，禁止持有连接等待其他房间的数据库配额。
        let mail = room.database.take_mail();
        drop(room.database);
        // 公会广播需要读取其他在线成员的资料，不能在持有频道锁时逐个查询。
        let guilds = if concurrently && !room.guild_updates.is_empty() {
            Some(std::mem::take(&mut room.guild_updates))
        } else {
            None
        };
        let mut store = match locked {
            Some(s) => s,
            None => shared
                .lane(self.channel)
                .store
                .lock()
                .map_err(|_| anyhow!("store poisoned"))?,
        };
        let start = std::time::Instant::now();
        store.parties.checkin(
            room.parties,
            party,
            seats,
            outcome.as_ref().is_ok_and(|r| r.is_ok()),
        );
        for id in seats.into_iter().flatten() {
            store.busy.remove(&id);
        }
        shared.lane(self.channel).done.notify_all();
        for (id, count) in mail {
            store.notify_character(id, &crate::mail::notice(count));
        }
        for seat in seats.into_iter().flatten() {
            store.parties.apply_patches(seat)?;
        }
        crate::metrics::sample("checkin", start);
        if let Some(guilds) = guilds {
            let mut worker = store.detached()?;
            drop(store);
            for member in guilds {
                let guild = crate::guild::membership(&worker.database, member)?;
                worker.database.release();
                if let Some((id, _)) = guild {
                    let key = worker.world.guilds.key(id);
                    let _guard = key.lock().map_err(|_| anyhow!("guild poisoned"))?;
                    if crate::guild::membership(&worker.database, member)?
                        .is_some_and(|(current, _)| current == id)
                    {
                        worker.publish_guild(member, Some(member), false)?;
                    }
                    worker.database.release();
                }
            }
            drop(worker);
            store = shared.actor_store(self.channel, actor)?;
        }
        for member in room.guild_updates {
            store.publish_guild(member, Some(member), false)?;
        }
        match outcome {
            Ok(result) => Ok((store, result?)),
            Err(panic) => {
                drop(store);
                std::panic::resume_unwind(panic)
            }
        }
    }
}
