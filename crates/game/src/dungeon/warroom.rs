//! CNWarRoomModule 处理竞争地下城的房间与怪物序列。没有普通迷宫通道或首领候选。
use super::*;
use dnf_protocol::warroom::{Notification as WarNotification, Spawn, WarRoomInfo, WarRoomResult};
use dnf_pvf::town::dungeon::WarRoomRules;

/// B2987D 从零起算档号定位 dungeon.lst。
pub(super) const FIRST_DUNGEON: u16 = 2000;

/// 57B31C…57B350 给自由席、红蓝两队和观察席分别写入组号，空席不登记对象。
pub fn seat_group(info: &WarRoomInfo, seat: u8) -> Option<u16> {
    let entry = info.seats.get(usize::from(seat))?;
    if entry.actor == u16::MAX {
        return None;
    }
    match entry.state {
        0 => Some(u16::from(seat) + 3),
        1 => Some(0),
        2 => Some(1),
        3 | 4 => Some(2),
        _ => None,
    }
}

pub struct WarRoom {
    pub info: WarRoomInfo,
    pub script: DungeonScript,
    pub area: RegisteredMap,
    pub rules: WarRoomRules,
    pub dungeon: u16,
    pub spawn: Vec<Spawn>,
    pub limit: u8,
    pub result: Option<WarRoomResult>,
    started: bool,
    last: i32,
    cursor: usize,
    killed: std::collections::BTreeSet<u16>,
    last_kill: Option<i32>,
}

impl MapCatalog {
    /// 8AC40F 的 [warroom map index] 与通知 87 的末列、MAP 反向归属必须一致。
    pub fn war_map(&self, id: u16, script: &DungeonScript) -> Result<Option<u16>> {
        let Some(rules) = script.war_room_rules()? else {
            return Ok(None);
        };
        self.check_war_map(id, rules.map)?;
        Ok(Some(rules.map))
    }

    /// 战场登记和进入战斗共用地图反查、出生区域和位置序号校验。
    fn check_war_map(&self, id: u16, key: u16) -> Result<()> {
        let map = &self.maps.get(&key).context("unknown war map")?.map;
        ensure!(
            map.dungeon.dungeons.contains(&i32::from(id))
                && map.pvp_start_area.is_some()
                && !map.dungeon.monster_spawn_pos.is_empty()
                && map.dungeon.monster_spawn_pos.len() <= usize::from(u8::MAX) + 1,
            "incomplete war area"
        );
        Ok(())
    }

    /// 57B8F0 以服务器房间记录选择战场，错误归属、席位数量或未登记地图均不进入。
    pub fn war_room(&self, pvf: &Archive, mut info: WarRoomInfo) -> Result<WarRoom> {
        let area = self.maps.get(&info.map).context("missing war area")?;
        let [min, max] = area.map.player_number.context("missing player limits")?;
        info.update_seats(&[])?;
        let count = info.members().into_iter().flatten().count() as i32;
        // 通知 89 先让本人进房待机。MAP 的人数下限在通知 90 开战时才是必要条件。
        let required = if info.state == dnf_protocol::warroom::WAIT {
            1
        } else {
            min
        };
        ensure!((required..=max).contains(&count), "invalid war seats");
        // B2987D 用档号查登记 DGN，不能只凭 MAP 反向选择第一个声明战场的副本。
        let dungeon = FIRST_DUNGEON + u16::from(info.level_separation);
        self.check_war_map(dungeon, info.map)?;
        let script = DungeonScript::load(pvf, dungeon.into())?;
        let rules = script.war_room_rules()?.context("unregistered war area")?;
        ensure!(rules.map == info.map, "war room level and map mismatch");
        Ok(WarRoom {
            area: area.clone(),
            rules,
            script,
            info,
            dungeon,
            spawn: vec![],
            limit: 0,
            result: None,
            started: false,
            last: 0,
            cursor: 0,
            killed: Default::default(),
            last_kill: None,
        })
    }
}

impl WarRoom {
    /// B2987D 按零起算档号查 DGN，B29147 取第一组 [pvp start area]。怪物由通知 91 创建。
    pub fn enter(&self, pvf: &Archive, seed: u32) -> Result<Room> {
        ensure!(
            self.dungeon == FIRST_DUNGEON + u16::from(self.info.level_separation)
                && self.rules.map == self.info.map,
            "war room level and map mismatch"
        );
        let mut difficulty = battle::MonsterDifficulty::new(&self.script, 0)?;
        difficulty.dungeon_index = Some(self.dungeon);
        let map_index = self.info.map;
        let area = self
            .area
            .map
            .pvp_start_area
            .context("missing war room start area")?;
        Ok(Room {
            shadow_type: Default::default(),
            monster_difficulty: difficulty,
            map_index,
            gates: Vec::new(),
            start_area: Some(area[..4].try_into()?),
            collision: CNRDMap::load(pvf, &self.area.path, &self.area.map)?,
            start: StartMap {
                position: self.info.room.to_le_bytes(),
                map_random_seed: seed,
                dungeon_flags: 0,
                info: MapInfo::Create(dungeon::MapCreateInfo {
                    map_index,
                    monsters: Vec::new(),
                    items: Vec::new(),
                    hell_enabled: 0,
                }),
            },
        })
    }

    /// 已有入座记录时直接装入地图，保留 DGN 和装载阶段，既不选普通迷宫也不请求普通选图。
    pub fn entry(&self, pvf: &Archive, seed: u32) -> Result<DungeonEntry> {
        let room = self.enter(pvf, seed)?;
        Ok(DungeonEntry {
            tower: None,
            dungeon: Some((
                SelectDungeon {
                    dungeon_index: self.dungeon,
                    dungeon_difficulty: room.monster_difficulty.difficulty,
                    mode: 0,
                },
                self.script.clone(),
            )),
            selected_difficulty: None,
            destroy_remaining: Vec::new(),
            phase: EntryPhase::Loading,
            layout: None,
            room: Some(room),
            visited: BTreeMap::new(),
        })
    }

    /// 验证战场及席位仍属于本次装入的地图。换场时不能使用上一场的角色编号。
    fn actor(&self, room: &Room, seat: u8) -> Result<u16> {
        ensure!(
            room.map_index == self.info.map && room.start.position == self.info.room.to_le_bytes(),
            "unexpected war room"
        );
        self.info
            .members()
            .get(usize::from(seat))
            .copied()
            .flatten()
            .context("absent war actor")
    }

    /// B29127…B29147、B27D13…B27D32 以角色编号与原席位的乘积采样第零组，空席不参与。
    pub fn spawn(&self, room: &Room, seat: u8, footprint: [i32; 2]) -> Result<[i32; 2]> {
        let actor = self.actor(room, seat)?;
        room.spawn_seeded(
            u32::from(actor) * u32::from(seat),
            footprint,
            room.start_area.context("missing war room start area")?,
        )
    }

    /// B29436 在休战后进入下一轮。B29522…B29578 取上轮序号、上一张 91 的上限和当前席位累计值。
    /// B29632 在落点确定后才增加轮数。48F820 对不可通行位置沿用同一种子继续抽取。
    pub fn resume_spawn(
        &self,
        room: &Room,
        seat: u8,
        footprint: [i32; 2],
        previous_wave: u32,
        kp: u32,
    ) -> Result<[i32; 2]> {
        let actor = self.actor(room, seat)?;
        let group = seat_group(&self.info, seat)
            .filter(|&g| g != 2)
            .context("watching war seat")?;
        let count = self.info.members().into_iter().flatten().count() as u32;
        let seed = (u32::from(actor) + u32::from(self.info.room))
            .wrapping_mul(previous_wave.wrapping_add(seat.into()))
            .wrapping_mul(self.limit.into())
            .wrapping_add(kp)
            .wrapping_add(count);
        room.collision.getPVPStartPos(
            seed,
            footprint,
            room.start_area.context("missing war room start area")?,
            group,
        )
    }

    /// 通知 90 和 91 分别开始比赛与下发生成表。先校验完整表，错误行不得覆盖当前序列。
    pub fn notify(&mut self, f: &Frame, now: i32) -> Result<()> {
        match WarNotification::parse(f)? {
            WarNotification::Start if !self.started => {
                let [min, max] = self
                    .area
                    .map
                    .player_number
                    .context("missing player limits")?;
                let count = self.info.members().into_iter().flatten().count() as i32;
                ensure!((min..=max).contains(&count), "invalid war start seats");
                self.started = true;
            }
            WarNotification::Monsters(limit, rows) if self.started && self.result.is_none() => {
                for m in &rows {
                    self.resolve(*m)?;
                }
                self.limit = limit;
                self.spawn = rows;
                self.killed.clear();
                self.last_kill = None;
                self.cursor = 0;
                self.last = now;
            }
            WarNotification::Result(v) if self.started && self.result.is_none() => {
                self.result = Some(v)
            }
            _ => bail!("unexpected war room notification"),
        }
        Ok(())
    }

    /// 42CEF6、42D440 经 A428A0 确认本波击杀。慢端尚未生成时也按 91 的 UID 去重并保留出生点。
    pub fn confirm_kill(&mut self, uid: u16, now: i32) -> Result<Option<[i32; 3]>> {
        let Some(row) = self.spawn.iter().find(|r| r.uid == uid) else {
            return Ok(None);
        };
        let (_, [x, y, _]) = self.resolve(*row)?;
        if !self.killed.insert(uid) {
            return Ok(None);
        }
        self.last_kill = Some(now);
        self.skip_killed();
        Ok(Some([x, y, 0]))
    }

    /// 频道已确认死亡的行不再安装实体，不影响随后未处理行的相对顺序。
    fn skip_killed(&mut self) {
        while self
            .spawn
            .get(self.cursor)
            .is_some_and(|row| self.killed.contains(&row.uid))
        {
            self.cursor += 1;
        }
    }

    /// B27A70 的 +AC、+B0 与 A428CD 的计时器分别在新表和确认死亡时重置。
    pub fn kill_progress(&self, now: i32) -> (u32, u32, Option<u32>) {
        (
            self.killed.len() as u32,
            self.spawn.len() as u32,
            self.last_kill.map(|t| now.wrapping_sub(t).max(0) as u32),
        )
    }

    /// 42EF57 → B28FC0 → B28BCE 按种类和序号查模板，B28C32 取同一 MAP 的出生坐标。
    fn resolve(&self, m: Spawn) -> Result<(u16, [i32; 3])> {
        let id = self
            .rules
            .monsters
            .get(usize::from(m.kind))
            .context("invalid war monster type")?
            .get(usize::from(m.sequence))
            .context("unknown war monster sequence")?;
        let pos = self
            .area
            .map
            .dungeon
            .monster_spawn_pos
            .get(usize::from(m.position))
            .context("invalid war spawn position")?;
        Ok((*id, *pos))
    }

    /// B28B83…B28D52 取到行后走正式战斗工厂。构造失败不消费通知的序号和间隔。
    pub fn spawn_next(
        &mut self,
        pvf: &Archive,
        battle: &mut battle::Battle,
        now: i32,
    ) -> Result<bool> {
        let active = battle
            .monsters
            .iter()
            .filter(|m| m.is_map_monster() && !m.acknowledged)
            .count();
        let Some((row, id, pos)) = self.due_monster(now, active)? else {
            return Ok(false);
        };
        battle.spawn_war_monster(pvf, self.dungeon, row, id, pos, now)?;
        self.last = now;
        self.cursor += 1;
        self.skip_killed();
        Ok(true)
    }

    /// B28B83…B28D52 每次更新至多交付一行，满员时不消费下一行或重启间隔。
    pub fn next_monster(
        &mut self,
        now: i32,
        active: usize,
    ) -> Result<Option<(Spawn, u16, [i32; 3])>> {
        let next = self.due_monster(now, active)?;
        if next.is_some() {
            self.last = now;
            self.cursor += 1;
            self.skip_killed();
        }
        Ok(next)
    }

    /// 发放和实际安装读取同一个到期条件，预检不改变游标。
    fn due_monster(&self, now: i32, active: usize) -> Result<Option<(Spawn, u16, [i32; 3])>> {
        if self.result.is_some()
            || active >= usize::from(self.limit)
            || self.cursor >= self.spawn.len()
            || self.cursor > 0
                && now.wrapping_sub(self.last) < i32::from(self.spawn[self.cursor - 1].interval)
        {
            return Ok(None);
        }
        let row = self.spawn[self.cursor];
        let (id, pos) = self.resolve(row)?;
        Ok(Some((row, id, pos)))
    }
}

#[cfg(test)]
include!("warroom_test.rs");
