//! DungeonLoader.AppendRandomApcs 与 495190 的摆放行共用地图点数和 AIC 登记。
use crate::global::object::GetDuegonIndex;
use super::MapCatalog;
use anyhow::{Context, Result, ensure};
use dnf_protocol::dungeon::MapMonster;
use std::collections::BTreeSet;

impl MapCatalog {
    /// 逐次按剩余点数截取区间。抽掉模板后仍用原组人数作分母，空组也保留区间边界。
    pub fn append_random_apcs(
        &self,
        map: u16,
        monsters: &mut Vec<MapMonster>,
        next: &mut u16,
        mut random: impl FnMut() -> f64,
    ) -> Result<()> {
        let room = &self.maps.get(&map).context("missing APC map")?.map.dungeon;
        let Some(mut budget) = room.apc_random_point else {
            return Ok(());
        };
        ensure!(budget >= 0, "negative APC budget");
        let mut used = BTreeSet::new();
        for m in monsters.iter().filter(|m| m.is_apc()) {
            ensure!(m.list_index < 64, "APC placement already expanded");
            used.insert(m.monster_index);
        }
        let mut placement = 64;
        let mut pending = Vec::new();
        let mut uid = *next;
        while budget > 0 {
            let mut groups = self.apc_points.range(..=budget).peekable();
            let mut first = true;
            let mut total = 0.;
            let mut choices = Vec::new();
            while let Some((&cost, group)) = groups.next() {
                let lower = if first { 1 } else { cost };
                first = false;
                let upper = groups.peek().map_or(budget, |(v, _)| **v - 1);
                let weight = f64::from(upper - lower + 1) / group.len() as f64;
                for &id in group {
                    if !used.contains(&id) {
                        total += weight;
                        choices.push((total, id, cost));
                    }
                }
            }
            if choices.is_empty() {
                break;
            }
            ensure!(
                placement < 128
                    && monsters.len() + pending.len() < 255
                    && !room.monster_spawn_pos.is_empty(),
                "invalid random APC placement"
            );
            let sample = random() * total;
            let &(_, id, cost) = choices
                .iter()
                .find(|(c, _, _)| sample < *c)
                .unwrap_or_else(|| choices.last().unwrap());
            pending.push(MapMonster {
                prefix: 0,
                list_index: placement,
                monster_unique_id: uid,
                monster_index: id,
                monster_level: self.apc_levels[&i32::from(id)],
                monster_type: 5,
                is_box_monster: 0,
                box_index: 0,
            });
            uid = uid.checked_add(1).context("random APC UID overflow")?;
            placement += 1;
            budget -= cost;
            used.insert(id);
        }
        *next = uid;
        monsters.extend(pending);
        Ok(())
    }

    /// 495190..4952B6 以摆放号循环读取三整数记录，仅取 X/Y。先验证整批，避免部分出生。
    pub(super) fn random_apc_positions(
        &self,
        map: u16,
        rows: &[MapMonster],
    ) -> Result<Vec<[i32; 3]>> {
        let room = &self.maps.get(&map).context("missing APC map")?.map.dungeon;
        let mut used = BTreeSet::new();
        let mut budget = room.apc_random_point.unwrap_or(0);
        let mut positions = Vec::new();
        for m in rows.iter().filter(|m| m.prefix == 0 && m.is_apc()) {
            let fresh = used.insert(m.monster_index);
            if m.list_index < 64 {
                ensure!(positions.is_empty(), "static APC after random placement");
                continue;
            }
            let index = usize::from(m.list_index - 64);
            ensure!(
                fresh
                    && index == positions.len()
                    && m.list_index < 128
                    && m.monster_type == 5
                    && self.apc_levels.get(&i32::from(m.monster_index)) == Some(&m.monster_level),
                "invalid random APC template"
            );
            let (&cost, _) = self
                .apc_points
                .range(..=budget)
                .find(|(_, group)| group.contains(&m.monster_index))
                .context("invalid APC appearance points")?;
            budget -= cost;
            let points = &room.monster_spawn_pos;
            ensure!(!points.is_empty(), "missing monster spawn pos");
            let [x, y, _] = points[index % points.len()];
            positions.push([x, y, 0]);
        }
        Ok(positions)
    }
}

use super::{CNRDMap, Direction, DungeonEntry, DungeonScript, Room, battle};
use dnf_protocol::dungeon::{MapCreateInfo, MapInfo, Notification, StartMap};
use dnf_pvf::Archive;

/// 429BAF、429EB0 的楼层号独立于两个交替复用的地图格。
pub(super) struct DeathTower {
    maps: Vec<u16>,
    floor: u16,
}

impl DeathTower {
    /// DungeonEntryRules.ReadTowerMaps 以显式层号为准，拒绝漏层、重复或无效地图。
    pub(super) fn load(script: &DungeonScript) -> Result<Option<Self>> {
        if script.tower_maps.is_empty() {
            return Ok(None);
        }
        ensure!(
            battle::MonsterDifficulty::new(script, 0)?.tower,
            "invalid death tower type"
        );
        let mut maps = vec![0; u16::try_from(script.tower_maps.len())?.into()];
        for &[floor, id] in &script.tower_maps {
            let slot = maps
                .get_mut(
                    usize::try_from(floor)?
                        .checked_sub(1)
                        .context("zero floor")?,
                )
                .context("invalid tower floor")?;
            ensure!(*slot == 0 && id > 0, "invalid or repeated tower floor");
            *slot = id.try_into()?;
        }
        Ok(Some(Self { maps, floor: 0 }))
    }

    /// 429EF0、42A30D 将层号奇偶写入 X，Y 固定为零，既有房间不复用。
    fn position(floor: u16) -> [u8; 2] {
        [(floor & 1) as u8, 0]
    }
}

impl DungeonEntry {
    /// 仅实际选图有地下城编号。两座塔使用通知 154 的编号，不创建普通迷宫。
    pub fn dungeon_index(&self) -> Option<u16> {
        self.dungeon.as_ref().map(|(s, _)| s.dungeon_index)
    }

    /// 154 的楼层总数由登记表确定。
    pub fn tower_info(&self) -> Option<Notification> {
        let tower = self.tower.as_ref()?;
        Some(Notification::DeathTowerInfo {
            dungeon_index: GetDuegonIndex(self)?.into(),
            floors: tower.maps.len() as u16,
        })
    }

    /// 当前层和总层数。收到首层生成记录前当前层为零。
    pub fn tower_floor(&self) -> Option<(u16, u16)> {
        self.tower.as_ref().map(|t| (t.floor, t.maps.len() as u16))
    }

    /// 只有服务器决定下一层，客户端只核对层号和登记地图。
    pub fn next_tower_map(&self) -> Option<(u16, u16, [u8; 2])> {
        let tower = self.tower.as_ref()?;
        let map = *tower.maps.get(usize::from(tower.floor))?;
        let floor = tower.floor + 1;
        Some((floor, map, DeathTower::position(floor)))
    }

    /// 550E5F 将通道方向改为零，48F720 从左门矩形按角色足迹选出生点。
    pub(super) fn start_floor(
        &mut self,
        pvf: &Archive,
        catalog: &MapCatalog,
        floor: u16,
        seed: u32,
        data: MapCreateInfo,
        commit: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let (expected, map_index, position) =
            self.next_tower_map().context("no next tower floor")?;
        ensure!(
            floor == expected && map_index == data.map_index,
            "tower floor mismatch"
        );
        let entry = catalog.maps.get(&map_index).context("unknown tower map")?;
        let room = &entry.map.dungeon;
        let left = room.pathgate_pos.context("missing tower pathgate")?[0];
        catalog.random_apc_positions(map_index, &data.monsters)?;
        let mut seen = BTreeSet::new();
        for m in &data.monsters {
            ensure!(seen.insert(m.monster_unique_id), "duplicate tower monster");
            if m.is_apc() && m.list_index < 64 {
                ensure!(
                    room.ai_characters
                        .get(usize::from(m.list_index))
                        .is_some_and(|r| r.index == i32::from(m.monster_index)),
                    "unknown tower APC placement"
                );
            }
        }
        let monster_difficulty = battle::MonsterDifficulty::for_tower(
            self.script(),
            self.difficulty(),
            GetDuegonIndex(self).context("missing tower")?,
        )?;
        let next = Room {
            start: StartMap {
                position,
                map_random_seed: seed,
                dungeon_flags: 0,
                info: MapInfo::Create(data),
            },
            map_index,
            gates: vec![],
            monster_difficulty,
            shadow_type: Default::default(),
            collision: CNRDMap::load(pvf, &entry.path, &entry.map)?,
            start_area: Some(Direction::Left.spawn_area(left)),
        };
        if floor == 1 {
            commit()?;
        }
        self.tower.as_mut().unwrap().floor = floor;
        self.room = Some(next);
        Ok(())
    }
}

/// 两座塔走真实 154/155 和 40/30，完整创建每层的怪物与玩家角色，测试不扣线上门票。
#[test]
#[ignore = "由 tests/test_apc_modes.py 回放登记楼层"]
fn apc_tower_floors() -> Result<()> {
    use super::*;
    use crate::jobs::player::PlayerCharacter;
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pvf = Archive::open(root.join("dnf-client/Script.pvf"), &Default::default())?;
    let maps = MapCatalog::load(&pvf)?;
    let equipment = dnf_pvf::equipment::Catalog::load_runtime(&pvf)?;
    let mut total = [0; 4];
    let mut failures = Vec::new();
    for (id, count) in [(11000, 45), (11001, 25)] {
        let mut entry = DungeonEntry::from_selection(
            &pvf,
            60,
            SelectDungeon {
                dungeon_index: id,
                dungeon_difficulty: 0,
                mode: 0,
            },
        )?;
        assert_eq!(entry.tower_floor(), Some((0, count)));
        let rates = dnf_pvf::parameter::TowerEqualization::load(&pvf, entry.script())?;
        assert_eq!(rates.tower_cube, id == 11000);
        assert_eq!(rates.skills.skill_damage_rate, 0.75);
        assert_eq!(rates.slave_hp_rate, 0.2);
        assert_eq!(rates.rate(60, 2, 0, 0x111), 11.4);
        assert_eq!(rates.rate(60, 2, 100, 0x111), 19.);
        assert_eq!(
            rates.rate(60, 2, 100, 0x211),
            if id == 11000 { 7.6 } else { 6.84 }
        );
        assert_eq!(rates.rate(-1, 2, 100, 0x111), 1.);
        let header = entry.tower_info().unwrap().frame()?;
        assert_eq!(header.body.len(), 6);
        entry.notify(&pvf, &maps, &header)?;
        let mut uid = 10000;
        while let Some((floor, map_index, _)) = entry.next_tower_map() {
            let (mut rows, mut next) = maps.monster_rows(&entry, map_index, 1, uid, &[])?;
            let before = rows.len();
            maps.append_random_apcs(map_index, &mut rows, &mut next, || 0.)?;
            assert_eq!(usize::from(next - uid), rows.len());
            uid = next;
            let random = rows.len() - before;
            let dungeon = &maps.maps[&map_index].map.dungeon;
            if dungeon.apc_random_point.is_some_and(|p| p > 0) {
                total[1] += 1;
                assert!(random > 0);
                assert!(dungeon.hostile_row(64, true));
                assert_eq!(dungeon.drop_counts(64, true), Some([0, 0]));
                let mut bad = rows.clone();
                bad[before].list_index = 128;
                assert!(maps.random_apc_positions(map_index, &bad).is_err());
                bad[before] = rows[before].clone();
                bad.truncate(before + 1);
                bad.push(MapMonster {
                    list_index: 65,
                    ..rows[before].clone()
                });
                assert!(maps.random_apc_positions(map_index, &bad).is_err());
            }
            let expected = rows.iter().filter(|m| m.is_apc()).count();
            let n = rows.len();
            let msg = Notification::StartDeathTowerMap {
                floor,
                map_random_seed: u32::from(map_index),
                map: MapCreateInfo {
                    map_index,
                    monsters: rows,
                    items: vec![],
                    hell_enabled: 0,
                },
            };
            let frame = msg.frame()?;
            assert_eq!(frame.body.len(), 10 + n * 9);
            assert_eq!(Notification::parse(&frame)?, msg);
            let mut wrong = frame.clone();
            wrong.body[0] = 0;
            assert!(entry.notify(&pvf, &maps, &wrong).is_err());
            wrong.body.push(0);
            assert!(Notification::parse(&wrong).is_err());
            entry.notify(&pvf, &maps, &frame)?;
            let percent = match (id, floor) {
                (11000, 1..=5) => 25.,
                (11000, 6..=10) => 15.,
                (11000, 11..=40) => 6.,
                (11000, _) => 0.,
                (11001, 1..=10) => 100.,
                _ => 50.,
            };
            assert_eq!(entry.tower_recovery_rate(10_000), percent * 0.01);
            assert!(entry.notify(&pvf, &maps, &frame).is_err());
            let room = entry.room().unwrap();
            let run = (|| -> Result<()> {
                let mut player = PlayerCharacter::load_job_in_mode(
                    &pvf,
                    0,
                    [0.; 3],
                    0,
                    0,
                    60,
                    0,
                    room.skill_mode(),
                )?;
                player.install_tower_skills(&pvf, &rates, &[])?;
                use crate::character::skill_use::SkillUseEnvironment;
                assert!(player.skill_environment.is_local_player());
                assert_eq!(
                    player.skill_environment.resolve_item(3037)?,
                    if id == 11000 { 6515 } else { 3037 }
                );
                assert_eq!(player.skill_environment.resolve_item(3036)?, 3036);
                let hp = player.runtime.hp.value;
                player.register_tower(&rates, 0)?;
                assert_eq!(player.runtime.hp.value, hp);
                assert_eq!(
                    player.runtime.regeneration_scene.hp_scale,
                    f64::from(11.4_f32)
                );
                player.runtime.network_identity = Some([0x111, 11]);
                let foot = player.runtime.collision_footprint();
                player.place_in_room(room, 0, room.spawn(11, [foot.width, foot.depth])?)?;
                let mut battle = battle::Battle::load_with_equipment(
                    &pvf,
                    &maps,
                    room,
                    false,
                    0,
                    Some(&equipment),
                )?;
                assert_eq!(battle.apcs.len(), expected);
                for m in &battle.monsters {
                    assert_eq!(m.hp, m.max_hp());
                    assert_eq!(battle.tower_level(m.identity()), i32::from(m.info.monster_level));
                }
                for actor in &mut battle.apcs {
                    assert!(!actor.player.skill_environment.is_local_player());
                    assert_eq!(actor.player.skill_environment.modifier.mode, 10);
                    let expected_hp =
                        rates.rate(actor.player.runtime.level.into(), 2, actor.team, 0x111);
                    assert_eq!(
                        actor.player.runtime.regeneration_scene.hp_scale,
                        f64::from(expected_hp)
                    );
                    assert_eq!(
                        actor.player.runtime.hp.value,
                        actor.player.runtime.attributes.integer("[hp max]")?
                    );
                    if actor.info.list_index >= 64 {
                        assert_eq!(actor.team, 100);
                    }
                }
                battle.install_control(11, None, 0);
                for now in (0..=1000).step_by(20) {
                    player.update(now, &Default::default(), Some(&room.collision))?;
                    battle.update(&mut player, &room.collision, now, &[])?;
                    battle.finish_solo_frame()?;
                }
                Ok(())
            })();
            if let Err(e) = run {
                failures.push(format!("{id}/{floor} MAP {map_index}: {e:#}"));
            }
            entry.finish_loading(&FinishLoading { values: [0; 2] }.body())?;
            entry.notify(&pvf, &maps, &Notification::FinishLoading.frame()?)?;
            total[0] += 1;
            total[2] += expected - random;
            total[3] += random;
        }
        assert_eq!(entry.tower_floor(), Some((count, count)));
    }
    println!("楼层、随机楼层、固定和随机 APC 数 {:?}", total);
    assert_eq!(&total[..2], &[70, 17]);
    ensure!(failures.is_empty(), "{}", failures.join("\n"));
    Ok(())
}

impl DungeonEntry {
    /// B081F0、B082BB 和 B08371。层区间含两端，结束层为零表示不限，秒区间左闭右开。
    pub fn tower_recovery_rate(&self,elapsed_ms:i32)->f32 {
        use dnf_pvf::town::dungeon::Parameter;
        let Some((floor,_))=self.tower_floor() else {return 0.};
        let seconds=elapsed_ms as f32*0.001;
        self.script().parameters.iter().find_map(|(_,p)|{
            let Parameter::Recovery((low,high,rate),times)=p else{return None};
            let n=i32::from(floor);
            if n<*low || (*high!=0 && n>*high){return None}
            Some(times.iter().find(|t| t[0]<=seconds && seconds<t[1]).map_or(*rate,|t|t[2])*0.01)
        }).unwrap_or_default()
    }
}

impl crate::jobs::player::PlayerCharacter {
    /// 54F1D1 → B08720 → B084E0。存活队员按各自最大值建立 472690、472880 两个半秒实例。
    pub fn tower_recovery(&mut self,rate:f32,now:i32)->Result<()> {
        use crate::character::equipment_effects::Restore;
        if !self.runtime.hp.dead && rate>0. {
            let values=[self.runtime.attributes.integer("[hp max]")?,self.skill_environment.maximum_mp];
            for (hp,maximum) in [true,false].into_iter().zip(values) {
                let amount=crate::numeric::truncate_i32(f64::from(maximum)*f64::from(rate));
                self.runtime.damage.delayed.push(Restore::attached_recovery(hp,amount,500,now));
            }
        }
        Ok(())
    }
}
