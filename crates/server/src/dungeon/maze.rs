//! DungeonLoader 1617..1684。任务迷宫按队伍当前存档选择，不信任客户端的自报进度。
use super::*;
use std::collections::BTreeSet;

pub(super) struct Candidates {
    pub indices: Vec<usize>,
    /// BuildQuestRoom 按队伍席位及每个角色的接取顺序检查，不能按任务号排序。
    pub active: Vec<u16>,
}

/// 正在执行的任务优先于已完成任务，均不匹配才选普通迷宫。
pub(super) fn candidates(
    store: &Store,
    entry: &DungeonEntry,
    seats: [Option<u16>; 4],
    ticket: bool,
    random: bool,
) -> Result<Candidates> {
    let mut active = Vec::new();
    let mut done = BTreeSet::new();
    let mut quests = store.database.prepare_cached(
        "SELECT quest_id FROM character_quests WHERE character_id=?1 AND progress<>0 ORDER BY rowid",
    )?;
    let mut completed = store
        .database
        .prepare_cached("SELECT quest_id FROM character_completed_quests WHERE character_id=?1")?;
    let members = seats.iter().flatten().count();
    for actor in seats.into_iter().flatten() {
        let (member, _) = store.parties.participant(actor)?;
        for q in quests.query_map([member.id], |r| r.get::<_, u16>(0))? {
            active.push(q?);
        }
        for q in completed.query_map([member.id], |r| r.get::<_, u16>(0))? {
            done.insert(q?);
        }
    }
    let mut groups: [Vec<usize>; 3] = Default::default();
    for (i, m) in entry.script().mazes.iter().enumerate() {
        // SealMap 与 SealX/Y 只属于该布局，不能从另一份任务迷宫借用。
        if (ticket || random) && entry.script().seal(i).is_none() {
            continue;
        }
        let Some((kind, key, minimum)) = m.quest_connection.filter(|v| v.0 != -1) else {
            groups[2].push(i);
            continue;
        };
        // DungeonLoader 1651 只过滤任务连接，普通候选保留。
        if ticket || random && m.escape_hell.is_some_and(|v| v != 0) {
            continue;
        }
        let key = u16::try_from(key)?;
        if (members > 1 || random)
            && store
                .quests
                .get(&key)
                .is_some_and(|q| q.definition.cant_giveup == Some(true))
        {
            continue;
        }
        match kind {
            0 if active.contains(&key)
                && i32::from(entry.difficulty())
                    >= minimum.context("missing maze difficulty")? =>
            {
                groups[0].push(i)
            }
            1 if done.contains(&key) => groups[1].push(i),
            _ => {}
        }
    }
    let indices = groups
        .into_iter()
        .find(|g| !g.is_empty())
        .unwrap_or_default();
    Ok(Candidates { indices, active })
}
