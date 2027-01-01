//! Citris60-Server 的 BuildDummyRoute 和 DiscardRoom。路线按挑战生成，房间仍在过门时抽取。
use super::*;

impl Combat {
    /// 每次仅排除刚选中的格子，允许第三次回到第一格。后续坐标不写入通知 28。
    pub(in crate::dungeon) fn build_dummy_route(
        &mut self,
        entry: &DungeonEntry,
        random: &mut impl Rng,
    ) -> Result<()> {
        let layout = entry.layout().context("missing dungeon layout")?;
        let maze = &entry.script().mazes[usize::from(layout.info.maze_index)];
        let mut previous = layout.info.boss_position.map(i32::from);
        self.dummy_route.clear();
        for _ in 0..layout.dummy_remaining() {
            let candidates: Vec<_> = maze
                .boss_map
                .iter()
                .copied()
                .filter(|&p| p != previous)
                .collect();
            previous = *candidates
                .choose(random)
                .context("missing next boss position")?;
            self.dummy_route
                .push_back([previous[0].try_into()?, previous[1].try_into()?]);
        }
        Ok(())
    }

    /// 重建前撤销该格的存活行、地面物品和摆放记录。仅修改换房暂存副本，失败仍保留旧房。
    pub(super) fn discard_room(&mut self, room: &dnf_game::dungeon::Room) {
        let pos = room.start.position;
        self.dormant.remove(&pos);
        self.destroyed_objects.retain(|(p, _), _| *p != pos);
        self.ground.retain(|uid, (p, _)| {
            if *p != pos {
                return true;
            }
            self.transferred.remove(uid);
            false
        });
        if let MapInfo::Create(data) | MapInfo::Recreate(data) = &room.start.info {
            for m in &data.monsters {
                let uid = &m.monster_unique_id;
                self.map_apcs.remove(uid);
                self.companions.remove(uid);
                self.event_monster_drops.remove(uid);
            }
        }
    }
}
