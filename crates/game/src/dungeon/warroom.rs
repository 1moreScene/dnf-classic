//! CNWarRoomModule 处理竞争地下城的房间与怪物序列。没有普通迷宫通道或首领候选。
use super::*;
use dnf_protocol::warroom::{Notification as WarNotification, Spawn, WarRoomInfo, WarRoomResult};
use dnf_pvf::town::dungeon::Parameter;

pub struct WarRoom<'a> {
    pub info: WarRoomInfo,
    pub script: DungeonScript,
    pub area: &'a RegisteredMap,
    pub dungeon: u16,
    pub spawn: Vec<Spawn>,
    pub limit: u8,
    pub result: Option<WarRoomResult>,
    started: bool,
    last: i32,
    cursor: usize,
}

impl MapCatalog {
    /// 8AC40F 的 [warroom map index] 与通知 87 的末列、MAP 反向归属必须一致。
    pub fn war_map(&self, id: u16, script: &DungeonScript) -> Result<Option<u16>> {
        let Some(n) = script.parameters.iter().find_map(|(tag, p)| match p {
            Parameter::Integer(m) if tag == "[warroom map index]" => Some(*m),
            _ => None,
        }) else {
            return Ok(None);
        };
        let key = n.try_into()?;
        let map = &self.maps.get(&key).context("unknown war map")?.map;
        ensure!(
            map.dungeon.dungeons.contains(&i32::from(id))
                && map.pvp_start_area.is_some()
                && !map.dungeon.monster_spawn_pos.is_empty(),
            "incomplete war area"
        );
        Ok(Some(key))
    }

    /// 57B8F0 以服务器房间记录选择战场，错误归属、席位数量或未登记地图均不进入。
    pub fn war_room(&self, pvf: &Archive, info: WarRoomInfo) -> Result<WarRoom<'_>> {
        let area = self.maps.get(&info.map).context("missing war area")?;
        let [min, max] = area.map.player_number.context("missing player limits")?;
        let count = info.seats.iter().filter(|s| s.actor != u16::MAX).count() as i32;
        ensure!((min..=max).contains(&count), "invalid war seats");
        for &id in &area.map.dungeon.dungeons {
            let script = DungeonScript::load(pvf, id.try_into()?)?;
            if self.war_map(id.try_into()?, &script)? == Some(info.map) {
                return Ok(WarRoom {
                    area,
                    script,
                    info,
                    dungeon: id.try_into()?,
                    spawn: vec![],
                    limit: 0,
                    result: None,
                    started: false,
                    last: 0,
                    cursor: 0,
                });
            }
        }
        bail!("unregistered war area")
    }
}

impl WarRoom<'_> {
    /// 通知 90 和 91 分别开始比赛与下发生成表。先校验完整表，错误行不得覆盖当前序列。
    pub fn notify(&mut self, f: &Frame, now: i32) -> Result<()> {
        match WarNotification::parse(f)? {
            WarNotification::Start if !self.started => self.started = true,
            WarNotification::Monsters(limit, rows) if self.started && self.result.is_none() => {
                for m in &rows {
                    self.resolve(*m)?;
                }
                self.limit = limit;
                self.spawn = rows;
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

    /// 42EF57 → B28FC0 → B28BCE 按种类和序号查模板，B28C32 取同一 MAP 的出生坐标。
    fn resolve(&self, m: Spawn) -> Result<(u16, [i32; 3])> {
        let tag = [
            "[spawn common monster index]",
            "[spawn common champion index]",
            "[spawn super champion index]",
            "[spawn boss index]",
        ]
        .get(usize::from(m.kind))
        .context("invalid war monster type")?;
        let id = self
            .script
            .parameters
            .iter()
            .find_map(|(key, p)| match p {
                Parameter::Integers(v) if key == tag => v.get(usize::from(m.sequence)),
                _ => None,
            })
            .context("unknown war monster sequence")?;
        let pos = self
            .area
            .map
            .dungeon
            .monster_spawn_pos
            .get(usize::from(m.position))
            .context("invalid war spawn position")?;
        Ok(((*id).try_into()?, *pos))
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

/// 对三个登记战场使用真实地图和脚本，复核战场对象受击、开战通知、生成上限和结果的单次提交。
#[test]
fn breakable_war_rooms() -> Result<()> {
    use crate::passive_object::{ObjectDefinition, ObjectWorld};
    use dnf_protocol::warroom::Seat;
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let maps = MapCatalog::load(&pvf)?;
    for map in 45000..=45002 {
        let mut seats = [Seat {
            state: 255,
            actor: u16::MAX,
        }; 8];
        seats[0] = Seat {
            state: 1,
            actor: 11,
        };
        seats[1] = Seat {
            state: 2,
            actor: 22,
        };
        let info = WarRoomInfo {
            room: 17,
            dungeon_kind: 0,
            level_separation: 0,
            list_index: 0,
            state: 0,
            map,
            seats,
        };
        let msg = WarNotification::Rooms(vec![info.clone()]);
        assert_eq!(WarNotification::parse(&msg.frame()?)?, msg);
        let mut room = maps.war_room(&pvf, info)?;
        let collision = CNRDMap::load(&pvf, &room.area.path, &room.area.map)?;
        let mut objects = ObjectWorld::default();
        for (i, &[id, x, y, z]) in room.area.map.passive_objects.iter().enumerate() {
            if !matches!(id, 1054 | 1055) {
                continue;
            }
            objects.create_stationary(
                ObjectDefinition::load(&pvf, id.try_into()?)?.into(),
                [x, y, z],
                true,
                room.script.basis_level.unwrap(),
                0,
                (dnf_protocol::peer::MAP_OBJECT_NETWORK, Some(i.try_into()?)),
            )?;
            let o = objects.instances.last_mut().unwrap();
            assert!(!o.damage_boxes().is_empty(), "{id}");
            o.damage(o.hp.unwrap(), true, 1)?;
            assert!(o.dead);
        }
        objects.advance_on_map(2, [0; 3], true, Some(&collision))?;
        assert_eq!(objects.destroyed_map_objects.len(), 11);
        room.notify(&WarNotification::Start.frame()?, 0)?;
        let rows = (0..4)
            .map(|kind| Spawn {
                uid: 100 + u16::from(kind),
                kind,
                level: 30,
                position: kind,
                sequence: 0,
                interval: 100,
            })
            .collect();
        room.notify(&WarNotification::Monsters(1, rows).frame()?, 0)?;
        assert!(room.next_monster(0, 1)?.is_none());
        for i in 0..4 {
            assert_eq!(room.next_monster(i * 100, 0)?.unwrap().0.kind, i as u8);
            assert!(room.next_monster(i * 100 + 99, 0)?.is_none());
        }
        let frame = WarNotification::Result(WarRoomResult {
            finish_point: 1,
            sp: 0,
            original: 10,
            avatar: 0,
            premium: 0,
            channel: 0,
            member: 0,
        })
        .frame()?;
        room.notify(&frame, 500)?;
        assert!(room.notify(&frame, 501).is_err());
    }
    Ok(())
}
