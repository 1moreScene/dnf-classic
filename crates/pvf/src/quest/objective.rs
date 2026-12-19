//! 5521F0、552240、552D4F..552EDF、554736。任务目标与原始剩余进度字。
use super::{QuestDefinition, QuestType};
use anyhow::{Context, Result, bail, ensure};

#[derive(Debug)]
pub enum Objective {
    Meet(u32),
    Seeking(Vec<(u32, u32)>),
    PvpRank(u8),
    Hunt(Vec<HuntTarget>),
    ClearMap {
        map: u32,
        escort: Option<u32>,
    },
    ConditionUnderClear {
        dungeon: i32,
        difficulty: i32,
        condition: ClearCondition,
    },
}

#[derive(Debug, Clone, Copy)]
pub struct HuntTarget {
    pub dungeon: i32,
    pub difficulty: i32,
    pub enemy: u32,
    pub enemy_type: u8,
    pub count: u16,
}
#[derive(Debug, Clone, Copy)]
pub enum ClearCondition {
    Seconds(u32),
    Hits(u32),
    Technique(u32),
    Style(u32),
    NoRevival,
    Party(u32),
    Clear,
    Rank(u32),
}
#[derive(Debug, Clone, Copy)]
pub struct ClearResult {
    pub dungeon: u16,
    pub difficulty: u8,
    pub elapsed_ms: u64,
    pub revivals: Option<u32>,
    pub members: u8,
    pub hits: Option<u32>,
    pub technique: Option<u32>,
    pub style: Option<u32>,
    pub rank: Option<u32>,
}

/// 频道在控制者死亡确认与结算时构造，客户端只从确认过的怪物和结算通知构造。
#[derive(Clone, Copy, Debug)]
pub enum QuestEvent {
    Killed {
        dungeon: u16,
        difficulty: u8,
        enemy: u32,
        enemy_type: u8,
    },
    Cleared(ClearResult),
}
impl QuestEvent {
    /// 已归零时不会因重复确认回退进度。
    pub fn advance(self, objective: &Objective, progress: u32) -> u32 {
        match self {
            Self::Killed {
                dungeon,
                difficulty,
                enemy,
                enemy_type,
            } => objective.killed(progress, dungeon, difficulty, enemy, enemy_type),
            Self::Cleared(result) if objective.cleared(result) => 0,
            _ => progress,
        }
    }
    /// QuestRules.FilterMonsterQuestRewardsForDifficulty 与 FilterClearQuestItemRewardsForDifficulty。
    /// 不限难度的行始终保留，其他行对每个物品取不超过本次难度的最高档。
    pub fn drops(self, q: &QuestDefinition) -> Vec<[i32; 4]> {
        let mut rows = Vec::new();
        let (dungeon, difficulty) = match self {
            Self::Killed {
                dungeon,
                difficulty,
                enemy,
                enemy_type,
            } => {
                if enemy_type == 1 {
                    for &[id, map, mode, item, n, chance, limit] in &q.monster_items {
                        if u32::try_from(id) == Ok(enemy) {
                            rows.push([map, mode, item, n, chance, limit]);
                        }
                    }
                }
                for &[id, ty, map, mode, item, n, chance, limit] in &q.enemy_items {
                    if u32::try_from(id) == Ok(enemy) && ty == i32::from(enemy_type) {
                        rows.push([map, mode, item, n, chance, limit]);
                    }
                }
                (dungeon, difficulty)
            }
            Self::Cleared(result) => {
                rows.extend_from_slice(&q.clear_items);
                (result.dungeon, result.difficulty)
            }
        };
        let mut best = std::collections::BTreeMap::<i32, i32>::new();
        rows.retain(|&[map, mode, item, _, _, _]| {
            if !(map == i32::from(dungeon) || map == -1 && matches!(self, Self::Killed { .. }))
                || mode > i32::from(difficulty)
            {
                return false;
            }
            best.entry(item)
                .and_modify(|m| *m = (*m).max(mode))
                .or_insert(mode);
            true
        });
        rows.into_iter()
            .filter_map(|[_, mode, item, n, chance, limit]| {
                (mode == -1 || mode == best[&item]).then_some([item, n, chance, limit])
            })
            .collect()
    }
}

impl Objective {
    /// 552DCD..552E62、552EC3..552EDF 的本机统计需要在通关后由命令 35 确认。
    pub fn client_metric(&self) -> bool {
        matches!(
            self,
            Self::ConditionUnderClear {
                condition: ClearCondition::Hits(_)
                    | ClearCondition::Technique(_)
                    | ClearCondition::Style(_)
                    | ClearCondition::Rank(_),
                ..
            }
        )
    }

    /// 915A15..915C98 与 QuestRules.ReadQuestDefinition。空活动收集表保留为空，不视为已完成。
    pub fn read(q: &QuestDefinition) -> Result<Self> {
        let data = q.data.as_slice();
        let ty = q.kind.context("missing type")?;
        Ok(match ty {
            QuestType::Seeking => {
                let (rows, tail) = data.as_chunks::<2>();
                ensure!(tail.is_empty(), "incomplete seeking target");
                let mut values = Vec::new();
                for &[key, count] in rows {
                    ensure!(count > 0, "empty seeking count");
                    values.push((key.try_into()?, count.try_into()?));
                }
                Self::Seeking(values)
            }
            QuestType::MeetNpc => {
                let &[npc] = data else {
                    bail!("invalid meet npc")
                };
                Self::Meet(npc.try_into()?)
            }
            QuestType::PvpRank => {
                let &[rank] = data else {
                    bail!("invalid pvp rank")
                };
                Self::PvpRank(rank.try_into()?)
            }
            QuestType::ClearMap => match (q.subtype.unwrap_or(-1), data) {
                (-1, &[map]) => Self::ClearMap {
                    map: map.try_into()?,
                    escort: None,
                },
                (0, &[map, npc]) => Self::ClearMap {
                    map: map.try_into()?,
                    escort: Some(npc.try_into()?),
                },
                _ => bail!("invalid clear map"),
            },
            QuestType::ConditionUnderClear => {
                let &[dungeon, difficulty, ref rest @ ..] = data else {
                    bail!("missing dungeon condition")
                };
                use ClearCondition::*;
                let condition = match (q.subtype, rest) {
                    (Some(0), &[n]) => Seconds(n.try_into()?),
                    (Some(1), &[n]) => Hits(n.try_into()?),
                    (Some(2), &[n]) => Technique(n.try_into()?),
                    (Some(3), &[n]) => Style(n.try_into()?),
                    (Some(4), &[]) => NoRevival,
                    (Some(5), &[n @ 1..=4]) => Party(n.try_into()?),
                    (Some(6), &[]) => Clear,
                    (Some(7), &[n]) => Rank(n.try_into()?),
                    _ => bail!("invalid dungeon condition"),
                };
                Self::ConditionUnderClear {
                    dungeon,
                    difficulty,
                    condition,
                }
            }
            QuestType::HuntMonster | QuestType::HuntEnemy => {
                let width = if ty == QuestType::HuntMonster { 4 } else { 5 };
                ensure!(
                    !data.is_empty() && data.len().is_multiple_of(width) && data.len() / width <= 3,
                    "invalid hunt targets"
                );
                let mut targets = Vec::new();
                for row in data.chunks_exact(width) {
                    let count = row[width - 1];
                    ensure!((1..=0x1ff).contains(&count), "invalid hunt count");
                    targets.push(HuntTarget {
                        dungeon: row[0],
                        difficulty: row[1],
                        enemy: row[2].try_into()?,
                        enemy_type: if width == 4 { 1 } else { row[3].try_into()? },
                        count: count.try_into()?,
                    });
                }
                Self::Hunt(targets)
            }
        })
    }
    /// 每个击杀目标的低九位依次存放在偏移 0、9、18。其他类型使用单个待完成标记。
    pub fn initial_progress(&self) -> u32 {
        match self {
            Self::Hunt(targets) => targets
                .iter()
                .enumerate()
                .fold(0, |p, (i, t)| p | (u32::from(t.count) << (9 * i))),
            _ => 1,
        }
    }
    /// 945A54、5533C9..5533FE 匹配物件编号。每行独立发出 552940 的单个位标记。
    pub fn building_triggers(
        &self,
        progress: u32,
        dungeon: u16,
        difficulty: u8,
        object: u32,
    ) -> Vec<u8> {
        let Self::Hunt(rows) = self else {
            return Vec::new();
        };
        rows.iter()
            .enumerate()
            .filter_map(|(i, row)| {
                let bit = 0x10 << i;
                (row.enemy == object
                    && self.building_progress(progress, dungeon, difficulty, bit) != progress)
                    .then_some(bit)
            })
            .collect()
    }
    /// QuestRules.AdvanceBuildingQuestTrigger。频道使用当前地下城和难度，不从客户端接收剩余量。
    pub fn building_progress(
        &self,
        mut progress: u32,
        dungeon: u16,
        difficulty: u8,
        trigger: u8,
    ) -> u32 {
        if trigger == 0 || trigger & !0x70 != 0 {
            return progress;
        }
        if let Self::Hunt(rows) = self {
            for (i, t) in rows.iter().enumerate() {
                let shift = 9 * i;
                if trigger & (0x10 << i) != 0
                    && t.enemy_type == 3
                    && (progress >> shift) & 511 != 0
                    && (t.dungeon == -1 || t.dungeon == i32::from(dungeon))
                    && t.difficulty <= i32::from(difficulty)
                {
                    progress -= 1 << shift;
                }
            }
        }
        progress
    }
    /// 同一敌人可同时满足多行，已归零的行不能向后一行借位。
    pub fn killed(
        &self,
        mut progress: u32,
        dungeon: u16,
        difficulty: u8,
        enemy: u32,
        enemy_type: u8,
    ) -> u32 {
        if let Self::Hunt(targets) = self {
            for (i, t) in targets.iter().enumerate() {
                let shift = 9 * i;
                if (progress >> shift) & 0x1ff != 0
                    && t.enemy == enemy
                    && t.enemy_type == enemy_type
                    && (t.dungeon == -1 || t.dungeon == i32::from(dungeon))
                    && t.difficulty <= i32::from(difficulty)
                {
                    progress -= 1 << shift;
                }
            }
        }
        progress
    }
    /// 552D65..552ED8 使用结算时成员数，单人要求恰为一人，多人要求达到下限。缺失评分不补零。
    pub fn cleared(&self, result: ClearResult) -> bool {
        let Self::ConditionUnderClear {
            dungeon,
            difficulty,
            condition,
        } = *self
        else {
            return false;
        };
        if dungeon != i32::from(result.dungeon) || difficulty > i32::from(result.difficulty) {
            return false;
        }
        use ClearCondition::*;
        match condition {
            Seconds(n) => result.elapsed_ms / 1000 <= u64::from(n),
            Hits(n) => result.hits.is_some_and(|v| v <= n),
            Technique(n) => result.technique.is_some_and(|v| v >= n),
            Style(n) => result.style.is_some_and(|v| v >= n),
            NoRevival => result.revivals == Some(0),
            Party(1) => result.members == 1,
            // Citris60-Server QuestRules.cs 668..676 与本版任务说明均允许多人条件由单人完成。
            Party(_) => result.members >= 1,
            Clear => true,
            Rank(n) => result.rank.is_some_and(|v| v >= n),
        }
    }
}
