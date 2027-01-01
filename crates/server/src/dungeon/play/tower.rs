//! TowerHandler 按关卡状态和本层存活表推进，全队共用同一份选人结果。
use super::*;

impl Combat {
    /// AdvanceTowerStage 的状态只增不减，首次进入 2 时暂停本层用时。
    pub(super) fn advance_tower_stage(&mut self, request: u8) -> bool {
        if !matches!(request, 1 | 2) || (request == 2 && !self.alive.is_empty()) {
            return false;
        }
        if self.tower_stage < request {
            self.tower_stage = request;
            if request == 2 {
                self.stop_clock();
            }
        }
        true
    }

    /// 先装好下一层再替换存活表。地图格在两列之间交替，UID 和挑战计时不回退。
    pub(in crate::dungeon) fn tower_map(
        &mut self,
        entry: &mut DungeonEntry,
        pvf: &dnf_pvf::Archive,
        maps: &MapCatalog,
        members: usize,
    ) -> Result<Frame> {
        let (floor, map_index, pos) = entry.next_tower_map().context("missing tower floor")?;
        ensure!(
            floor == 1 || (self.tower_stage == 2 && self.alive.is_empty()),
            "tower not cleared"
        );
        let mut next = self.clone();
        next.tower_stage = 0;
        next.tower_result.floor_start = next.elapsed;
        // TowerHandler 换层清空 groundItems。手动丢弃的原实例和地面 UID 同时失效。
        next.ground.clear();
        next.transferred.clear();
        next.destroyed_objects.clear();
        next.map_apcs.clear();
        next.companions.clear();
        next.action_apcs.clear();
        next.event_monster_drops.clear();
        let monsters = next.spawn(entry, maps, map_index, members, pos)?;
        let frame = Notification::StartDeathTowerMap {
            floor,
            map_random_seed: room_random::fresh_seed(),
            map: MapCreateInfo {
                map_index,
                monsters,
                items: vec![],
                hell_enabled: 0,
            },
        }
        .frame()?;
        entry.notify(pvf, maps, &frame)?;
        *self = next;
        Ok(frame)
    }
}
