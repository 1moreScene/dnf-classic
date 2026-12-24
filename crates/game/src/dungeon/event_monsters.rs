//! Citris60-Server 的 EventMonsterRules / EventMonsterPlanner。配置字段来自 DGN 原行。
use anyhow::{Result, ensure};
use dnf_pvf::town::dungeon::{DungeonScript, EventMonster, MazeInfo};
use std::collections::BTreeMap;

/// AppendEventMonsters 按整个迷宫逐行枚举非 AA 格，包括不与起点连通的声明格。
pub fn rooms(maze: &MazeInfo) -> Result<Vec<[u8; 2]>> {
    let [width, height] = maze.size;
    ensure!(
        (1..=256).contains(&width) && (1..=256).contains(&height),
        "invalid event maze size"
    );
    // ParseDungeonRoomCode 对不完整的 greed 整体返回失败，不用已有前缀凑一张房间表。
    if maze.greed.len() != (width * height) as usize {
        return Ok(vec![]);
    }
    let mut rooms = vec![];
    for y in 0..height {
        for x in 0..width {
            if maze.cell([x, y])? != 0 {
                rooms.push([x as u8, y as u8]);
            }
        }
    }
    Ok(rooms)
}

/// 494E59 和 4954AB 对大于等于一百的行号取余一百，读取 MAP 专用事件位置。
pub fn position(map: &dnf_pvf::town::dungeon_map::DungeonMap, index: u8) -> Option<[i32; 3]> {
    if index < 100 || map.monsters.is_empty() {
        return None;
    }
    map.event_monster_position
        .get(usize::from(index % 100))
        .copied()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventMonsterRow {
    pub monster: u16,
    pub count: u8,
    pub weight: u32,
    pub random_drops: u8,
    pub specific_drops: u8,
}

pub struct EventMonsterRules {
    pub attempts: u8,
    pub chance: u16,
    pub total_weight: u32,
    pub rows: Vec<EventMonsterRow>,
}

impl EventMonsterRules {
    /// ReadEventMonsterRules 校验全部五列；末两列是掉落次数，不是怪物等级。
    pub fn read(raw: &EventMonster) -> Result<Self> {
        let attempts = raw.header[0].try_into()?;
        let chance = raw.header[1].try_into()?;
        ensure!(
            chance <= 10000 && !raw.entries.is_empty(),
            "invalid event monster header"
        );
        let mut rows = vec![];
        let mut total_weight = 0u32;
        for &[monster, count, weight, random, specific] in &raw.entries {
            let row = EventMonsterRow {
                monster: monster.try_into()?,
                count: count.try_into()?,
                weight: weight.try_into()?,
                random_drops: random.try_into()?,
                specific_drops: specific.try_into()?,
            };
            ensure!(
                row.monster > 0 && row.count > 0 && row.weight > 0,
                "invalid event monster row"
            );
            total_weight = total_weight
                .checked_add(row.weight)
                .ok_or_else(|| anyhow::anyhow!("event weight overflow"))?;
            rows.push(row);
        }
        Ok(Self {
            attempts,
            chance,
            total_weight,
            rows,
        })
    }

    /// AppendEventMonsters 对零次数或零概率跳过模板检查、房间枚举和随机抽取。
    pub fn can_spawn(&self) -> bool {
        self.attempts != 0 && self.chance != 0
    }

    /// PlanEventMonsters 先概率、再权重、最后选房。同一房重复抽中时跳过，不重抽或覆盖。
    pub fn plan(
        &self,
        rooms: &[[u8; 2]],
        mut draw: impl FnMut(u32) -> u32,
    ) -> BTreeMap<[u8; 2], EventMonsterRow> {
        let mut plan = BTreeMap::new();
        if !self.can_spawn() || rooms.is_empty() || self.total_weight == 0 {
            return plan;
        }
        for _ in 0..self.attempts {
            if draw(10000) >= u32::from(self.chance) {
                continue;
            }
            let mut weight = draw(self.total_weight);
            let selected = self.rows.iter().find(|r| {
                if weight < r.weight {
                    true
                } else {
                    weight -= r.weight;
                    false
                }
            });
            let room = rooms[draw(rooms.len() as u32) as usize];
            if let Some(row) = selected {
                plan.entry(room).or_insert(*row);
            }
        }
        plan
    }
}

/// 通知 29 没有独立事件类型，参考服沿用普通摆放行，但模板必须属于 DGN 明确声明。
pub fn declared(script: &DungeonScript, index: u16) -> bool {
    [&script.event_monster, &script.event_monster2]
        .into_iter()
        .flatten()
        .any(|r| r.entries.iter().any(|v| v[0] == i32::from(index)))
}

#[cfg(test)]
#[path = "event_monsters/event2_tests.rs"]
mod event2_tests;
