//! 运营活动只在新挑战分配一次。普通 MAP 行、通知 29、死亡 42/38 和掉落仍共用原入口。
use super::*;
use dnf_game::dungeon::event_monsters::EventMonsterRules;
use dnf_pvf::Archive;
use crate::db::Connection;

/// ReadEventRuntimeCore 使用原表和条件。没有启用活动 36 时不因 DGN 声明自动刷怪。
pub(in crate::dungeon) fn enabled(db: &Connection) -> Result<bool> {
    Ok(db.query_row("SELECT EXISTS(SELECT 1 FROM dnf_event_log WHERE event_type=36 AND start_time<=UNIX_TIMESTAMP() AND end_time=0)",
        [], |r| r.get(0))?)
}

impl Combat {
    /// DungeonRoomsHandler 每次新房重建 Random。首房先抽计划，当前房间的位置接着使用该序列。
    pub(super) fn room_event_monsters(
        &mut self,
        pvf: &Archive,
        entry: &DungeonEntry,
        db: &Connection,
        seed: u32,
        pos: [u8; 2],
        data: &mut MapCreateInfo,
    ) -> Result<()> {
        // 活动未开或者该房没有计划时不必初始化取样表。
        let mut random = None;
        let mut draw = |n| random.get_or_insert_with(|| room_random::RoomRandom::new(seed)).below(n);
        self.plan_event_monsters(pvf, entry, db, &mut draw)?;
        self.append_event_monsters(entry, pos, data, |n| draw(n as u32) as usize)
    }

    /// DungeonEntryHandler:790 经 prepareObjectDrops 在首房锁定计划。第二类没有活动 36 的启动依据。
    pub(in crate::dungeon) fn plan_event_monsters(
        &mut self,
        pvf: &Archive,
        entry: &DungeonEntry,
        db: &Connection,
        draw: impl FnMut(u32) -> u32,
    ) -> Result<()> {
        if self.event_monster_plan_known {
            return Ok(());
        }
        let mut plan = BTreeMap::new();
        let rules = if !entry.is_tutorial()
            && let Some(raw) = &entry.script().event_monster
            && enabled(db)?
        {
            Some(EventMonsterRules::read(raw)?)
        } else {
            None
        };
        if let Some(rules) = rules.filter(EventMonsterRules::can_spawn) {
            let paths = dnf_pvf::appearance::numbered_paths(&pvf.read("monster/monster.lst")?)?;
            ensure!(
                rules
                    .rows
                    .iter()
                    .all(|r| paths.contains_key(&u32::from(r.monster))),
                "unknown event monster"
            );
            let maze_index = entry
                .layout()
                .context("missing event layout")?
                .info
                .maze_index;
            let maze = entry
                .script()
                .mazes
                .get(usize::from(maze_index))
                .context("missing event maze")?;
            let rooms = dnf_game::dungeon::event_monsters::rooms(maze)?;
            plan = rules.plan(&rooms, draw);
        }
        self.event_monster_plan = plan;
        self.event_monster_plan_known = true;
        Ok(())
    }

    /// 参考服按原房间普通怪的位置追加，等级为 DGN basis level，独立 UID 不替换原怪。
    pub(super) fn append_event_monsters(
        &mut self,
        entry: &DungeonEntry,
        pos: [u8; 2],
        data: &mut MapCreateInfo,
        mut draw: impl FnMut(usize) -> usize,
    ) -> Result<()> {
        let Some(row) = self.event_monster_plan.get(&pos).copied() else {
            return Ok(());
        };
        let original = data
            .monsters
            .iter()
            .filter(|m| !m.is_apc())
            .cloned()
            .collect::<Vec<_>>();
        if original.is_empty() {
            return Ok(());
        }
        let count = usize::from(row.count).min(original.len());
        ensure!(
            data.monsters.len() + count <= usize::from(u8::MAX),
            "too many event monsters"
        );
        let level: u8 = entry
            .script()
            .basis_level
            .context("missing event basis level")?
            .try_into()?;
        let next = self.next_uid.as_mut().context("missing event UID")?;
        for _ in 0..count {
            let position = &original[draw(original.len())];
            let monster = MapMonster {
                prefix: 0,
                list_index: position.list_index,
                monster_unique_id: *next,
                monster_index: row.monster,
                monster_level: level,
                monster_type: 0,
                is_box_monster: 0,
                box_index: 0,
            };
            *next = next.checked_add(1).context("event UID exhausted")?;
            self.event_monster_drops.insert(
                monster.monster_unique_id,
                [row.random_drops.into(), row.specific_drops.into()],
            );
            self.alive
                .insert(monster.monster_unique_id, monster.clone());
            data.monsters.push(monster);
        }
        Ok(())
    }
}
