//! 单人和队伍首次进图。只在当前连接持有选图资格时建立会话，不接受客户端指定的房间和落点。
mod play;
mod rewards;
use crate::{Session, Store};
use anyhow::{Context, Result, ensure};
use dnf_game::dungeon::{DungeonEntry, LoadingValues, MapCatalog};
use dnf_protocol::{
    Frame,
    dungeon::{
        DungeonInfo, FinishLoading, MapCreateInfo, MapInfo, Notification, SelectDungeon,
        SelectDungeonReply, StartMap,
    },
    player::PlayerData,
};
use dnf_pvf::town::WorldMap;
pub(super) use play::Combat;
use rand::{Rng, seq::IndexedRandom};

pub(super) struct Instance {
    entry: DungeonEntry,
    combat: Combat,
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

/// 参考服 MonsterLevelRules.IsNamedMonster，经验与精英选取共用。
fn named_monster(id: u16) -> bool {
    matches!(id,50000..=51000|56000..=60000)
}

impl Session {
    /// 29 至 30 之间的校验值已经冻结。成功换位必须和持久化、组队快照在同一把锁内完成。
    pub(super) fn change_skill_slot(&mut self, store: &mut Store, slots: [u8; 2]) -> Result<bool> {
        let (Some(row), Some(data)) = (&self.selected, &mut self.loading_data) else {
            return Ok(false);
        };
        if self
            .dungeon
            .as_ref()
            .is_some_and(|room| room.entry.phase() != dnf_game::dungeon::EntryPhase::Ready)
            || store
                .parties
                .run(self.actor_id)
                .is_some_and(crate::party::Run::loading)
        {
            return Ok(false);
        }
        let info = data.skill_info.as_mut().context("missing SKILL_INFO")?;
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
        if !world
            .dungeons
            .contains(&[i32::from(request.dungeon_index), -1])
        {
            return Ok(reject(0x15));
        }
        if request.dungeon_difficulty != 0 {
            return Ok(reject(8));
        }
        if request.mode != 0 {
            return Ok(reject(0x13));
        }
        let level = party.map_or(row.character.level, |p| store.parties.lowest(p));
        let Ok(mut entry) = DungeonEntry::select(&store.archive, &world, level, request.clone())
        else {
            return Ok(reject(0x15));
        };
        let Some(expected) = self
            .loading_data
            .as_ref()
            .and_then(|data| LoadingValues::from_player(data).ok())
        else {
            return Ok(reject(0x13));
        };
        if store.maps.is_none() {
            store.maps = Some(MapCatalog::load(&store.archive)?);
        }
        let maps = store.maps.as_ref().context("missing map catalog")?;
        // 本地服务在脚本允许的候选中等概率选择。未取得原始服务端的随机分布。
        let mut random = rand::rng();
        let eligible: Vec<_> = entry
            .script()
            .mazes
            .iter()
            .enumerate()
            .filter(|(_, m)| m.quest_connection.is_none())
            .collect();
        let &(index, maze) = eligible.choose(&mut random).context("no eligible maze")?;
        let boss = *maze.boss_map.choose(&mut random).context("missing boss")?;
        let start = *maze
            .start_map
            .choose(&mut random)
            .context("missing start")?;
        let info = DungeonInfo {
            dungeon_index: request.dungeon_index,
            dungeon_difficulty: request.dungeon_difficulty,
            maze_index: index.try_into()?,
            boss_position: [boss[0].try_into()?, boss[1].try_into()?],
            // 9F6872 先检查地狱状态，普通模式该坐标无消费者。
            seal_door_position: Default::default(),
        };
        let map_index = *maps
            .initial_maps(&info, maze, start)?
            .choose(&mut random)
            .context("missing initial MAP")?;
        let mut combat = Combat::default();
        let members = party.map_or(1, |p| p.actors().count());
        let position = [start[0].try_into()?, start[1].try_into()?];
        let room = StartMap {
            position,
            map_random_seed: random.random(),
            dungeon_flags: 0,
            info: MapInfo::Create(MapCreateInfo {
                map_index,
                monsters: combat.spawn(&entry, maps, map_index, members, position)?,
                items: Vec::new(),
                hell_enabled: 0,
            }),
        };
        let notifications = [
            Notification::DungeonInfo(info).frame()?,
            Notification::StartMap(room).frame()?,
        ];
        for frame in &notifications {
            entry.notify(&store.archive, maps, frame)?;
        }
        combat.plan_hunts(&entry, maps, position)?;
        // 全部验证通过后才注销街道可见性，拒绝不会把玩家移出城镇。
        if let Some(party) = party {
            store.parties.load(party, entry, combat, &notifications)?;
            return Ok(SelectDungeonReply::Accepted);
        }
        // 先通知异区申请者，再撤销街道视野。频道名册和跨区域队列必须保留到返回选角。
        store.parties.leave_town(self.actor_id, &store.town, false);
        store.town.leave(self.actor_id, None);
        self.area = None;
        self.selecting_dungeon = None;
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
