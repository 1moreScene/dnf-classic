//! 单人和队伍首次进图。只在当前连接持有选图资格时建立会话，不接受客户端指定的房间和落点。
mod dimension;
pub(crate) use dimension::require_party_size;
mod maze;
mod tickets;
mod play;
mod rewards;
mod skill_gold;
pub(crate) use rewards::RewardRules;
use crate::{Session, Store};
use anyhow::{Context, Result, ensure};
use dnf_game::combat::named_monster;
use dnf_game::dungeon::{DungeonEntry, LoadingValues, MapCatalog};
use dnf_protocol::{
    Frame,
    dungeon::{
        DungeonInfo, FinishLoading, MapInfo, Notification, SelectDungeon,
        SelectDungeonReply, StartMap,
    },
    player::PlayerData,
};
use dnf_pvf::town::WorldMap;
pub(super) use play::{Combat,clear_tower_items,consume_revival_coin};
use rand::{Rng, seq::IndexedRandom};

/// 在频道当前请求内按角色学习等级和装备重算。技能筛选、学习上限和扣料资格由调用方判断。
fn equipped_skills(
    job: u8,
    equipment: &dnf_game::character::equipment::EquipmentBonuses,
    learned: impl IntoIterator<Item = (dnf_game::skill::CNRDSkill, u8)>,
) -> (dnf_game::skill::SkillCollection, dnf_game::skill::SkillModifierChain) {
    use dnf_game::skill::{SkillCollection, SkillModifierChain};
    let mut modifier = SkillModifierChain {
        job: job.into(),
        mode: 3,
        slots: Default::default(),
        ai: None,
    };
    equipment.install_modifiers(&mut modifier);
    let mut skills = SkillCollection::default();
    let mut maximums = std::collections::BTreeMap::new();
    for (mut skill, level) in learned {
        maximums.insert(skill.index, skill.data.maximum_level);
        skill.set_learned_level(level.into());
        skills.skills.insert(skill.index, skill);
    }
    skills.recalculate_levels(job.into(), &maximums, &equipment.common.skills, &[], &mut modifier);
    (skills, modifier)
}

/// 普通地下城由 FINISH_LOADING 固定校验值。战场没有该命令，按城镇消耗品规则在首次成功时固定。
fn valid_inventory_mask(known: Option<u32>, mask: u32, war: bool) -> bool {
    known.map_or(war && mask <= 0x7fff, |value| value == mask)
}

pub(super) struct Instance {
    pub(super) entry: DungeonEntry,
    pub(super) combat: Combat,
    expected: LoadingValues,
}

/// 从已下发的角色帧取得同一份库存和技能，不额外推算角色等级或赠送物品。
pub(super) fn snapshot(
    actor_id: u16,
    frames: &[Frame],
    types: std::sync::Arc<std::collections::BTreeMap<u32, bool>>,
) -> Result<PlayerData> {
    let mut data = PlayerData {
        actor_id: Some(actor_id),
        ..Default::default()
    };
    data.inventory.equipment_types = Some(types);
    for frame in frames {
        data.receive(frame.opcode, &frame.body)?;
    }
    Ok(data)
}

impl Store {
    /// 命令 15 与选定地下城时的命令 16 共用角色任务查询，不能用难度解锁代替任务。
    pub(super) fn worldmap_gate(
        &self,
        row: &crate::Stored,
        world: &WorldMap,
    ) -> Result<dnf_game::town::WorldMapGate> {
        dnf_game::town::worldmap_gate(&self.archive, world, row.character.level, |key| {
            dimension::quest_access(&self.database, row.id, &[key])
        })
    }

    /// BuildHellSelection 与 ReadHellEntry 共享完成记录，接取中的前置任务不能开门。
    fn hell_eligible(&self, world: &WorldMap, seats: [Option<u16>; 4]) -> Result<bool> {
        if world.hell_dungeon != Some(1) {
            return Ok(false);
        }
        let mut completed = self.database.prepare_cached(
            "SELECT 1 FROM character_completed_quests WHERE character_id=?1 AND quest_id=?2",
        )?;
        for actor in seats.into_iter().flatten() {
            let id = self.parties.participant(actor)?.0.id;
            for &quest in &world.hell_quest {
                if quest <= 0 || !completed.exists(crate::db::params![id, u16::try_from(quest)?])? {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    /// 通知 27 与 221 使用相同百分比。真正单人选图时清零，剩一席的队伍重置累计。
    pub(super) fn world_selection(&self, actor: u16, world: &WorldMap) -> Result<Vec<Frame>> {
        use crate::town_presence::notification;
        use dnf_protocol::{
            chat::{CHAT, Chat},
            town::{WORLD_MAP_NOTIFICATION, WorldMapSelection},
        };
        let party = self.parties.find(actor);
        let seats = party.map_or([Some(actor), None, None, None], |p| p.members);
        let hell_percent = if let Some(p) = party.filter(|p| p.actors().count() > 1) {
            let rules = dnf_pvf::town::hellparty::HellParty::load(&self.archive)?;
            let value = self
                .parties
                .hell_progress
                .get(&p.id)
                .copied()
                .unwrap_or_else(|| rules.initial());
            rules.percent(value)
        } else {
            0
        };
        let selection = WorldMapSelection {
            hell_percent,
            hell_enabled: self.hell_eligible(world, seats)?,
            missing_seats: Vec::new(),
        }
        .body()?;
        let mut frames = vec![notification(WORLD_MAP_NOTIFICATION, selection)];
        // DungeonSelectionHandler 216..225 依据区域开关判断，成员完成任务与否不影响等级差提示。
        if let Some(p) = party.filter(|_| world.hell_dungeon == Some(1)) {
            let (mut low, mut high) = (u8::MAX, u8::MIN);
            for member in p.actors() {
                let level = self.parties.participant(member)?.0.character.level;
                low = low.min(level);
                high = high.max(level);
            }
            if high.saturating_sub(low) > 8 {
                let text = format!(
                    "队伍最高{high}级、最低{low}级，等级差{}级，超过8级，无法开启深渊派对。",
                    high - low
                );
                frames.push(notification(CHAT, Chat::system_body(&text)?));
            }
        }
        Ok(frames)
    }
}

impl Session {
    /// 单人和队伍都以当前地图的加载确认为准，选图和等待其他席位时不能消耗装备或材料。
    pub(super) fn room_ready(&self, store: &Store) -> bool {
        self.ready_room(store).is_some()
    }

    /// 耗材、补币和倒计时购买使用同一份已加载场景及战斗记录，塔内限制和生死以频道为准。
    pub(super) fn ready_room<'a>(&'a self, store: &'a Store) -> Option<(&'a DungeonEntry, &'a Combat)> {
        let (entry, combat) = match store.parties.run(self.actor_id) {
            Some(crate::party::Run::Dungeon { entry, combat, .. }) => (entry.as_ref(), combat.as_ref()),
            Some(crate::party::Run::Selecting(_) | crate::party::Run::Busy) => return None,
            None => {
                let Some(instance) = &self.dungeon else {
                    return None;
                };
                (&instance.entry, &instance.combat)
            }
        };
        (entry.phase() == dnf_game::dungeon::EntryPhase::Ready).then_some((entry, combat))
    }

    /// 487D50 的副本耗材请求。先验证连接、模板、槽位和余量，整批提交后再更新房间与客户端。
    pub(super) fn consume_materials(
        &mut self,
        store: &mut Store,
        body: &[u8],
        frames: &mut Vec<Frame>,
    ) -> Result<Vec<u8>> {
        use dnf_protocol::inventory::{Material, UPDATE_ITEM_LIST};
        let denied = vec![0, 23, 0];
        let war = store.parties.war_alive(self.actor_id);
        let tower = if war {
            false
        } else {
            let Some((entry, _)) = self.ready_room(store) else { return Ok(denied) };
            entry.tower_floor().is_some_and(|(floor, _)| floor != 0)
        };
        let (Some(row), Some(data)) = (&self.selected, &mut self.loading_data) else {
            return Ok(denied);
        };
        if !store.leases.contains(&row.id) {
            return Ok(denied);
        }
        let Ok((rows, value)) = Material::parse(body) else {
            return Ok(denied);
        };
        let mask = data.inventory_value()? ^ value;
        if !valid_inventory_mask(self.loading_mask, mask, war) {
            return Ok(denied);
        }
        let Ok(remaining) = Material::remaining(&rows, &data.inventory) else {
            return Ok(denied);
        };
        for item in &rows {
            if item.slot == 0 && item.id == 0 {
                if !skill_gold::accepts(store, &row.character, data, item.amount)? {
                    return Ok(denied);
                }
                continue;
            }
            // InventoryHandlers.cs 238..243 的副本耗材范围。6515 仅塔内可用。持有材料不等于可以任意删除。
            let Some(stk) = store.equipment.1.stackables.get(&item.id) else {
                return Ok(denied);
            };
            if !(matches!(item.id, 3187 | 3033..=3037) || (tower && item.id == 6515))
                || stk.kind != "[material]"
                || !dnf_game::inventory::stackable_destination(stk)?.accepts(0, item.slot)
            {
                return Ok(denied);
            }
        }
        let update = Frame {
            kind: 0,
            opcode: UPDATE_ITEM_LIST,
            body: remaining.body(false)?,
        };
        let mut inventory = data.inventory.clone();
        inventory.apply(&update.body, false)?;
        let tx = store.database.transaction()?;
        if !skill_gold::consume(&tx, row.id, data, &rows)? {
            return Ok(denied);
        }
        tx.commit()?;
        self.loading_mask = Some(mask);
        data.inventory = inventory;
        store.parties.slots_changed(self.actor_id, data);
        frames.push(update);
        Ok(Material::success(&rows))
    }

    /// 当前连接持有的角色、已就绪的房间和装备快照须同时匹配。单条条件更新原子提交。
    pub(super) fn decrease_durability(&mut self, store: &mut Store, slot: u8) -> Result<bool> {
        let ready = self.room_ready(store) || store.parties.war_alive(self.actor_id);
        let (Some(row), Some(data)) = (&self.selected, &mut self.loading_data) else {
            return Ok(false);
        };
        if !dnf_protocol::inventory::equipment_wear_slot(slot)
            || !store.leases.contains(&row.id)
            || !ready
        {
            return Ok(false);
        }
        let Some(item) = data
            .local_details()
            .and_then(|d| d.equipment.iter().find(|e| e.slot == slot))
        else {
            return Ok(false);
        };
        if item.durability == 0
            || !store
                .equipment
                .0
                .get(&item.id)
                .is_some_and(|equ| equ.slot == slot && equ.max_durability.unwrap_or_default() > 0)
        {
            return Ok(false);
        }
        let changed=store.database.execute(
            "UPDATE character_items SET durability=durability-1 WHERE character_id=?1 AND space=3 AND slot=?2 AND item_id=?3 AND durability=?4 AND durability>0",
            crate::db::params![row.id,slot,item.id,item.durability])?;
        if changed != 1 {
            return Ok(false);
        }
        data.decrease_durability(slot)
            .context("durability snapshot mismatch")?;
        store.parties.slots_changed(self.actor_id, data);
        Ok(true)
    }

    /// 通知 29 或 155 到全队收到 30 之间，物品和技能的加载校验值均已冻结。
    pub(super) fn loading_frozen(&self, store: &Store) -> bool {
        self.dungeon
            .as_ref()
            .is_some_and(|room| room.entry.phase() != dnf_game::dungeon::EntryPhase::Ready)
            || store
                .parties
                .run(self.actor_id)
                .is_some_and(crate::party::Run::loading)
    }

    /// 成功换位必须和持久化、组队快照在同一把锁内完成。
    pub(super) fn change_skill_slot(&mut self, store: &mut Store, slots: [u8; 2]) -> Result<bool> {
        if self.loading_frozen(store) {
            return Ok(false);
        }
        let (Some(row), Some(data)) = (&self.selected, &mut self.loading_data) else {
            return Ok(false);
        };
        let info = data.skill_info.as_mut().context("missing SKILL_INFO")?;
        if !dnf_game::skill::slots::can_move_skill(info, slots, |id| {
            dnf_game::skill::learning::load(&store.archive, row.character.job, id).ok()
        }) {
            return Ok(false);
        }
        if !store.move_skill_slot(row.id, slots)? {
            return Ok(false);
        }
        info.swap(slots);
        store.parties.slots_changed(self.actor_id, data);
        Ok(true)
    }

    /// 4122D6/4122F3 分别为地下城不存在和状态不允许。未开放的玩法不创建空壳实例。
    pub(super) fn select_dungeon(
        &mut self,
        store: &mut Store,
        request: SelectDungeon,
        frames: &mut Vec<Frame>,
    ) -> Result<SelectDungeonReply> {
        let reject = |code| SelectDungeonReply::Rejected { code, detail: None };
        let party = store.parties.find(self.actor_id);
        let seats = party.map_or([Some(self.actor_id), None, None, None], |p| p.members);
        let tutorial = request == dnf_protocol::dungeon::TUTORIAL;
        let mut dimension = None;
        let mut hell_world = None;
        let mut random_candidate = false;
        let mut entry = if tutorial {
            let (Some(area), Some(row)) = (self.pending_entry.as_ref(), self.selected.as_ref()) else {
                return Ok(reject(0x13));
            };
            if party.is_some() || self.area.is_some() || self.dungeon.is_some()
                || !store.leases.contains(&row.id) || !crate::tutorial::pending(&store.database, row.id)? {
                return Ok(reject(0x13));
            }
            let entry = DungeonEntry::tutorial(&store.archive, row.character.level)?;
            // 战斗需要角色快照和队列，教学结束前不发布街道位置。
            self.outbox.get_or_insert_default();
            store.parties.enter(self, area, true, None)?;
            store.world.register(self)?;
            entry
        } else {
            let selection = if let Some(p) = party {
                if p.host() != self.actor_id {
                    return Ok(reject(8));
                }
                match store.parties.run(self.actor_id) {
                    Some(crate::party::Run::Selecting(world)) => Some(*world),
                    _ => None,
                }
            } else {
                self.selecting_dungeon
            };
            let (Some(world_id), Some(row)) = (selection, self.selected.as_ref()) else {
                return Ok(reject(0x13));
            };
            if self.area.is_none() || self.dungeon.is_some() || !store.leases.contains(&row.id) {
                return Ok(reject(0x13));
            }
            let world = WorldMap::load(&store.archive, world_id)?;
            if request.dungeon_difficulty > dnf_protocol::dungeon::MAX_DIFFICULTY || request.dungeon_difficulty > store.database.query_row(
                "SELECT coalesce(max(difficulty),0) FROM dungeon_permissions JOIN characters USING(character_id)
                 WHERE account_id=?1 AND dungeon_id=?2",crate::db::params![self.account,request.dungeon_index], |r|r.get::<_,u8>(0))? {
                return Ok(reject(8));
            }
            if request.mode > 1 {
                return Ok(reject(0x13));
            }
            let Ok(entry) = DungeonEntry::select(&store.archive, &world, row.character.level, request.clone())
            else {
                // WDM 可以允许深渊，但单个 DGN 未必有封印格。不可用模式保留命令 16 的拒绝码。
                return Ok(reject(if request.mode == 1 { 0x13 } else { 0x15 }));
            };
            // 选图期间人员或资格可能变化，抽图和消耗疲劳前复查当前队伍的所有席位。
            if entry.script().power_entry() {
                if let Some(reply) = store.power_dungeon_denial(self.actor_id)? {
                    return Ok(reply);
                }
            } else if !entry.script().normal_entry() && !(entry.tower_floor().is_some() && request.mode==0 && request.dungeon_difficulty==0) {
                return Ok(reject(0x15));
            }
            let requirements: Vec<_> = world.dungeons.iter()
                .filter(|row| row[0] == i32::from(request.dungeon_index))
                .map(|row| row[1]).collect();
            let script = dnf_game::global::stage::GetDungeonByStage(&entry);
            if dnf_game::global::stage::IsDimensionDungeon(script) != 0 {
                dimension = dimension::DimensionEntry::new(script, store.require_party_size, requirements);
            } else if !requirements.contains(&-1) {
                // DungeonEntryHandler 239…242、273…286：队长能开选图，不代表每位队员都能进这张图。
                for actor in seats.into_iter().flatten() {
                    let member = store.parties.participant(actor)?.0;
                    if !dimension::quest_access(&store.database, member.id, &requirements)? {
                        return Ok(reject(0x15));
                    }
                }
            }
            random_candidate = request.mode == 0
                && world.hell_dungeon == Some(1)
                && entry.script().has_seal();
            if request.mode == 1 {
                hell_world = Some(world);
            }
            // 4124D2..412513 在等级不足时读取一个席位。抽图和扣费前保留全队选图状态。
            if let Some(seat) = party.and_then(|p| store.parties.underlevel_seat(p, &entry)) {
                return Ok(SelectDungeonReply::Rejected {
                    code: 0xab,
                    detail: Some(seat),
                });
            }
            entry
        };
        let Some(mut expected) = self
            .loading_data
            .as_ref()
            .and_then(|data| LoadingValues::from_player(data).ok())
        else {
            return Ok(reject(0x13));
        };
        if store.maps.is_none() {
            store.maps = Some(std::sync::Arc::new(MapCatalog::load(&store.archive)?));
        }
        let maps = store.maps.as_ref().context("missing map catalog")?;
        // 本地服务在脚本允许的候选中等概率选择。未取得原始服务端的随机分布。
        let mut random = rand::rng();
        let mut random_hell = false;
        let mut progress = None;
        if let Some(p) = party
            && !tutorial
            && entry.script().uses_fatigue()
        {
            let rules = dnf_pvf::town::hellparty::HellParty::load(&store.archive)?;
            let value = store
                .parties
                .hell_progress
                .get(&p.id)
                .copied()
                .unwrap_or_else(|| rules.initial());
            if random_candidate {
                let levels = p
                    .actors()
                    .map(|a| Ok(store.parties.participant(a)?.0.character.level))
                    .collect::<Result<Vec<_>>>()?;
                random_hell = rules.selected(
                    value,
                    &levels,
                    entry.script().basis_level.context("missing basis")?,
                    random.random_range(0..100),
                );
            }
            if random_hell || hell_world.is_some() {
                let reduced = rules.reduced(value);
                progress = Some((reduced, rules.percent(reduced)));
            }
        }
        let mut combat = Combat::default();
        combat.rules = Some(store.reward_rules.clone());
        let members = party.map_or(1, |p| p.actors().count());
        let notifications = if let Some(info) = entry.tower_info() {
            // 旧版本的 3 号存档可能没有塔表。在入场事务扣票前确认两张持久表已安装。
            if store.database.query_row(
                "SELECT COUNT(*) FROM information_schema.tables WHERE table_schema=DATABASE() AND table_name IN ('tower_records','tower_reward_runs')",
                [], |r| r.get::<_, i64>(0),
            )? != 2 {
                eprintln!("两塔尚未安装成绩与奖励表，请在当前库执行 crates/server/tower_upgrade.sql");
                return Ok(reject(0x15));
            }
            let header = info.frame()?;
            entry.notify(&store.archive, maps, &header)?;
            let first = combat.tower_map(&mut entry, &store.archive, maps, members)?;
            [header, first]
        } else {
            let eligible = maze::candidates(store, &entry, seats, hell_world.is_some(), random_hell)?;
            let Some(&index) = eligible.indices.choose(&mut random) else {
                return Ok(reject(0x15));
            };
            let maze = &entry.script().mazes[index];
            let boss = *maze.boss_map.choose(&mut random).context("missing boss")?;
            let start = *maze
                .start_map
                .choose(&mut random)
                .context("missing start")?;
            let info = DungeonInfo {
                dungeon_index: request.dungeon_index,
                dungeon_difficulty: request.dungeon_difficulty,
                maze_index: index.try_into()?,
                boss_position: if tutorial && boss == [-1,-1] { Default::default() }
                    else { [boss[0].try_into()?, boss[1].try_into()?] },
                // 9F6872 先检查地狱状态，普通模式该坐标无消费者。
                seal_door_position: entry
                    .script()
                    .seal(index)
                    .filter(|_| hell_world.is_some() || random_hell)
                    .map_or([0; 2], |s| s.0),
            };
            let map_index = *maps
                .initial_maps(&info, maze, start)?
                .choose(&mut random)
                .context("missing initial MAP")?;
            if let Some(world) = &hell_world && !store.hell_eligible(world, seats)? {
                return Ok(reject(0x15));
            }
            if (hell_world.is_some() || random_hell)
                && combat
                    .plan_hell(
                        &store.archive,
                        &entry,
                        maps,
                        index,
                        hell_world.is_some(),
                        random.random_range(1..=100),
                    )
                    .is_err()
            {
                return Ok(reject(0x15));
            }
            let position = [start[0].try_into()?, start[1].try_into()?];
            // DungeonEntryHandler 在首房分配活动前已选定迷宫。此处只更新本地状态，扣费成功后再发两份通知。
            let dungeon_frame = Notification::DungeonInfo(info).frame()?;
            entry.notify(&store.archive, maps, &dungeon_frame)?;
            combat.build_dummy_route(&entry, &mut random)?;
            let seed = play::room_random::fresh_seed();
            let room = StartMap {
                position,
                map_random_seed: seed,
                dungeon_flags: combat.grade(),
                info: MapInfo::Create(combat.prepare_room(
                    &store.archive, &entry, maps, map_index, members, position, &store.database, seed,
                )?),
            };
            let map_frame = Notification::StartMap(room).frame()?;
            entry.notify(&store.archive, maps, &map_frame)?;
            let notifications = [dungeon_frame, map_frame];
            let layout = entry.layout().context("missing dungeon layout")?;
            combat.quest_room = eligible.active.iter().find_map(|id| {
                let room = layout.quest_rooms.iter().find(|r| r.quest == *id)?;
                (random.random_range(0..100u8) <= room.chance).then_some(*room)
            });
            combat.plan_hunts(&entry, maps, position)?;
            notifications
        };
        // 先验证所有席位，再原子扣费。只有通过入场事务才发布挑战和首房。
        if !tutorial && (entry.script().uses_fatigue() || entry.script().required_item.is_some()) {
            let seats = party.map_or([Some(self.actor_id), None, None, None], |p| p.members);
            let mut recipients = [None; 4];
            for (seat, actor) in seats.into_iter().enumerate() {
                if let Some(actor) = actor {
                    recipients[seat] = Some((actor, store.parties.participant(actor)?.0.id));
                }
            }
            let tx = store.database.unchecked_transaction()?;
            if let Some(dimension) = dimension
                && let Some(refusal) = dimension.charge(
                    &tx, &recipients, self.actor_id, crate::stamina::day(crate::avatar::now()?),
                )?
            {
                return Ok(refusal);
            }
            let mut tickets = Vec::new();
            let costs = match store.check_tickets(
                &tx, seats, entry.script().required_item, hell_world.as_ref(), frames,
            )? {
                Ok(costs) => costs,
                Err(refusal) => return Ok(refusal),
            };
            {
                use dnf_protocol::inventory::Material;
                for (seat, recipient) in recipients.iter().enumerate() {
                    let Some((actor, id)) = *recipient else {
                        continue;
                    };
                    let (member, data) = store.parties.participant(actor)?;
                    let costs = &costs[seat];
                    if !costs.is_empty() && !consume_stacks(&tx, id, data, costs)? {
                        return Ok(SelectDungeonReply::Rejected {
                            code: 0x11,
                            detail: Some(seat.try_into()?),
                        });
                    }
                    let mut changes=if entry.tower_floor().is_some(){clear_tower_items(&tx,id)?}else{vec![]};
                    if !costs.is_empty(){
                        let list = Material::remaining(costs, &data.inventory)?;
                        changes.push(crate::avatar::changed(0,list.items)?);
                    }
                    if !changes.is_empty() {
                        let mut updated = data.clone();
                        for frame in &changes {updated.receive(frame.opcode, &frame.body)?;}
                        let check = LoadingValues::from_player(&updated)?;
                        if actor == self.actor_id {
                            expected = check;
                        }
                        tickets.push((actor, member.clone(), updated, changes));
                    }
                }
            }
            if !entry.script().uses_fatigue() {
                // CharacterStore.DungeonState.cs 入场即使本次消耗为零也先清上一轮待结经验。
                for (_, id) in recipients.iter().flatten() {
                    crate::guild::reset_run(&tx, *id)?;
                }
            } else if let Some(seat) = crate::stamina::charge_in(&tx, &store.guild_rules, &store.world, &recipients, true)? {
                frames.push(Frame {
                    kind: 1,
                    opcode: dnf_protocol::town::START_GAME,
                    body: vec![0, 0x16, seat],
                });
                return Ok(reject(0x16));
            }
            // 单人进图会清空城镇坐标。最后的门点和门票、疲劳必须在同一连接上共同提交。
            if party.is_none() && self.area_dirty {
                store.save_area(
                    self.selected.as_ref().context("missing solo character")?.id,
                    self.area.as_ref().context("missing solo gate")?,
                )?;
            }
            tx.commit()?;
            if party.is_none() {
                self.area_dirty = false;
            }
            for (actor, member, data, changes) in tickets {
                if party.is_some() {
                    store
                        .parties
                        .publish_progress(actor, member, data, &changes, &mut store.town);
                } else {
                    store.parties.slots_changed(actor, &data);
                    self.loading_data = Some(data);
                    frames.extend(changes);
                }
            }
            if party.is_some() {
                store.parties.sync_progress(self);
            }
        }
        // 全部验证通过后才注销街道可见性，拒绝不会把玩家移出城镇。
        if let Some(party) = party {
            store.parties.load(party, entry, combat, &notifications)?;
            if let Some((value, percent)) = progress {
                store.parties.hell_progress.insert(party.id, value);
                store.parties.broadcast(
                    party,
                    &crate::town_presence::notification(
                        dnf_protocol::dungeon::HELL_PARTY_VALUE,
                        percent.to_le_bytes().to_vec(),
                    ),
                );
            }
            return Ok(SelectDungeonReply::Accepted);
        }
        self.set_disguise(store, dnf_protocol::town::Disguise::None, frames)?;
        self.flush_area(store)?;
        self.area = None;
        self.selecting_dungeon = None;
        self.pending_entry = None;
        self.dungeon = Some(Instance {
            entry,
            expected,
            combat,
        });
        frames.extend(notifications);
        Ok(SelectDungeonReply::Accepted)
    }

    /// 只有当前角色本次首房的一次有效确认可以生成无正文的通知 30。
    pub(super) fn finish_loading(&mut self, body: &[u8]) -> Result<Frame> {
        let instance = self
            .dungeon
            .as_mut()
            .context("FINISH_LOADING outside dungeon")?;
        let request = FinishLoading::parse(body)?;
        ensure!(
            instance
                .expected
                .mask(&request)
                .is_some_and(|m| *self.loading_mask.get_or_insert(m) == m),
            "dungeon loading values differ"
        );
        instance
            .combat
            .started
            .get_or_insert_with(std::time::Instant::now);
        instance.entry.release_loading()
    }
}

/// 材料消耗与附魔共用同一组带旧编号和旧数量的条件写入；任一槽冲突由外层回滚。
pub(super) fn consume_stacks(
    tx: &crate::db::Transaction<'_>,
    id: i64,
    data: &PlayerData,
    rows: &[dnf_protocol::inventory::Material],
) -> Result<bool> {
    consume_space(tx, id, data, 0, rows)
}

/// 487D50 的条件扣料也用于宠物消耗品，严格匹配空间、物品、旧数量和有效期。
pub(super) fn consume_space(
    tx: &crate::db::Transaction<'_>,
    id: i64,
    data: &PlayerData,
    space: u8,
    rows: &[dnf_protocol::inventory::Material],
) -> Result<bool> {
    for item in rows {
        let Some(stack) = data.inventory.item(space, item.slot) else { return Ok(false) };
        let old = stack.additional;
        if stack.id != item.id || item.amount == 0 || item.amount > old {return Ok(false)}
        let changed = if old == item.amount {
            tx.execute("DELETE FROM character_items WHERE character_id=?1 AND space=?5 AND slot=?2 AND item_id=?3 AND additional=?4 AND (expires_at=0 OR expires_at>UNIX_TIMESTAMP())",crate::db::params![id,item.slot,item.id,old,space])?
        } else {
            tx.execute("UPDATE character_items SET additional=additional-?5 WHERE character_id=?1 AND space=?6 AND slot=?2 AND item_id=?3 AND additional=?4 AND (expires_at=0 OR expires_at>UNIX_TIMESTAMP())",crate::db::params![id,item.slot,item.id,old,item.amount,space])?
        };
        if changed != 1 {
            return Ok(false);
        }
    }
    Ok(true)
}
