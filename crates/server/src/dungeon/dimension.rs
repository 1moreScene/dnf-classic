//! DungeonTicketPolicy、EntryExhausted 与 ChargeDungeonEntryLocked 的异界入场部分。
use super::*;
use crate::db::{Connection, Transaction, params};
use dnf_pvf::town::dungeon::DungeonScript;
use std::path::Path;

/// DungeonTicketPolicy.Load 从数据库同目录读取开关。原配套 INI 和缺省值均为 0。
pub(crate) fn require_party_size(database: &Path) -> Result<bool> {
    let file = database.with_file_name("dungeon_tickets.ini");
    let raw = match std::fs::read_to_string(&file) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e).with_context(|| file.display().to_string()),
    };
    let mut section = false;
    for line in raw.trim_start_matches('\u{feff}').lines() {
        let line = line.split(';').next().unwrap().trim();
        if line.starts_with('[') {
            section = line.eq_ignore_ascii_case("[DungeonTickets]");
        } else if section
            && let Some((key, value)) = line.split_once('=')
            && key.trim().eq_ignore_ascii_case("RequirePartySize")
        {
            return Ok(value.trim().parse::<i32>()? != 0);
        }
    }
    Ok(false)
}

/// B23FD4..B2401C 同一 WDM 的同一地下城任一条件即可，已接或已完成任务均有效。
pub(super) fn quest_access(db: &Connection, id: i64, requirements: &[i32]) -> Result<bool> {
    for &key in requirements {
        if key == -1 || db.prepare_cached(
            "SELECT 1 FROM character_quests WHERE character_id=?1 AND quest_id=?2
             UNION ALL SELECT 1 FROM character_completed_quests WHERE character_id=?1 AND quest_id=?2",
        )?.exists(params![id, key])? {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(super) struct DimensionEntry {
    group: u8,
    limit: u8,
    necessary: u8,
    requirements: Vec<i32>,
}

impl DimensionEntry {
    /// 首房收费前保存这次选图对应的 DGN 和 WDM 条件，不能让队员借用队长的任务。
    pub(super) fn new(
        script: &DungeonScript,
        require_party_size: bool,
        requirements: Vec<i32>,
    ) -> Option<Self> {
        let (group, limit) = script.dimension_dungeon()?;
        Some(Self {
            group,
            limit,
            necessary: if require_party_size {
                script.necessary_party().unwrap_or(0)
            } else {
                0
            },
            requirements,
        })
    }

    /// 日期回退时不覆盖未来记录。MySQL 按赋值次序求值，须先根据旧日期计算次数。
    fn consume(&self, tx: &Transaction<'_>, id: i64, today: i64) -> Result<bool> {
        if tx.execute(
            "INSERT INTO character_entry_usage(character_id,entry_group,game_day,used_count)
             VALUES(?1,?2,?3,1) ON CONFLICT(character_id,entry_group) DO NOTHING",
            params![id, self.group, today],
        )? == 1
        {
            return Ok(true);
        }
        Ok(tx.execute(
            "UPDATE character_entry_usage SET used_count=CASE WHEN game_day<?3 THEN 1 ELSE used_count+1 END,
             game_day=?3 WHERE character_id=?1 AND entry_group=?2
             AND game_day<=?3 AND (game_day<?3 OR used_count<?4)",
            params![id,self.group,today,self.limit],
        )? == 1)
    }

    /// 先看队长，再查原席位。与门票、疲劳共用事务，任何拒绝都由调用方回滚全队。
    pub(super) fn charge(
        &self,
        tx: &Transaction<'_>,
        members: &[Option<(u16, i64)>; 4],
        host: u16,
        today: i64,
    ) -> Result<Option<SelectDungeonReply>> {
        let leader = members
            .iter()
            .position(|m| m.is_some_and(|(actor, _)| actor == host))
            .context("missing party leader")?;
        let mut denied = false;
        for seat in std::iter::once(leader).chain((0..members.len()).filter(|&n| n != leader)) {
            let Some((_, id)) = members[seat] else {
                continue;
            };
            // 原服免次数与任务只读账号标志，与本地开发服聊天指令权限无关。
            let gm: i64 = tx.query_row(
                "SELECT gm_enabled FROM accounts JOIN characters USING(account_id) WHERE character_id=?1",
                [id], |row| row.get(0),
            )?;
            if gm == 1 {
                continue;
            }
            if !quest_access(tx, id, &self.requirements)? {
                denied = true;
                if seat != leader {
                    break;
                }
            }
            if !self.consume(tx, id, today)? {
                return Ok(Some(SelectDungeonReply::Rejected {
                    code: 0xac,
                    detail: Some(seat.try_into()?),
                }));
            }
        }
        let short = members.iter().flatten().count() < self.necessary as usize;
        Ok((short || denied).then_some(SelectDungeonReply::Rejected {
            code: if short { 0xaa } else { 8 },
            detail: None,
        }))
    }
}

#[cfg(test)]
include!("dimension_test.rs");
