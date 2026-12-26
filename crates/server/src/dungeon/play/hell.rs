//! ReadHellEntry 和 PrepareHellRoom。队伍在选图时共享一份难度与波次，先校验再扣票。
use super::*;
use dnf_pvf::town::{dungeon_map::SpecialObjectContent, hellparty::HellParty};

#[derive(Clone)]
pub(super) struct Plan {
    pub started: bool,
    pub cleared: bool,
    pub position: [u8; 2],
    map: u16,
    grade: u8,
    pub experience: u16,
    pub drops: u8,
    members: Vec<(u8, u16, bool)>,
}

impl Session {
    /// 已登记波次沿用本房 UID。只有当前封印房房主的单向报告可以激活待战队伍。
    pub(crate) fn hellparty_start(&mut self, store: &mut Store) {
        let actor = self.actor_id;
        let current = if let Some(p) = store.parties.find(actor) {
            if p.host() != actor {
                return;
            }
            store.parties.battle(p)
        } else {
            self.dungeon.as_mut().map(|i| (&mut i.entry, &mut i.combat))
        };
        if let Some((entry, state)) = current
            && entry.phase() == EntryPhase::Ready
            && let Some(room) = entry.room()
            && let Some(plan) = state.hell.as_mut()
            && room.start.position == plan.position
            && room.map_index == plan.map
            && !plan.cleared
        {
            plan.started = true;
        }
    }
}

impl Combat {
    /// 未触发的封印与箱内怪共用折返保存。激活后所有未击杀的波次都参与开门判断。
    pub(super) fn required(&self, m: &MapMonster) -> bool {
        m.is_box_monster == 0 || (m.prefix != 0 && self.hell.as_ref().is_some_and(|p| p.started))
    }

    /// 从所选迷宫的封印格预抽各波，缺少该难度或模板时不产生入场事务。
    pub(in crate::dungeon) fn plan_hell(
        &mut self,
        pvf: &dnf_pvf::Archive,
        entry: &DungeonEntry,
        maps: &MapCatalog,
        maze_index: usize,
        paid: bool,
        roll: u32,
    ) -> Result<()> {
        let rules = HellParty::load(pvf)?;
        let mut rng = rand::rng();
        let grade = rules.choose(paid, roll)?;
        let (position, map) = entry.script().seal(maze_index).context("missing seal")?;
        let rows = &maps.maps.get(&map).context("missing seal map")?.map.dungeon;
        let choices = rows
            .special_passive_objects
            .iter()
            .flat_map(|r| &r.contents)
            .filter_map(|c| match c {
                SpecialObjectContent::HellParty(v) => Some(v.as_slice()),
                _ => None,
            })
            .flatten()
            .copied()
            .collect::<Vec<_>>();
        let waves = rules.waves(grade, &choices, |n| rng.random_range(1..=n))?;
        let mut members = Vec::new();
        let mobs = dnf_pvf::appearance::numbered_paths(&pvf.read("monster/monster.lst")?)?;
        let apcs = dnf_pvf::appearance::numbered_paths(&pvf.read("aicharacter/aicharacter.lst")?)?;
        for (wave, group) in waves {
            for &(id, apc) in &group.members {
                ensure!(
                    (if apc { &apcs } else { &mobs }).contains_key(&u32::from(id)),
                    "missing hell template {id}"
                );
                members.push((wave, id, apc));
            }
        }
        let rule = &rules.difficulty[&grade];
        self.hell = Some(Plan {
            started: false,
            cleared: false,
            position,
            map,
            grade,
            members,
            drops: rule.drops,
            experience: rule.experience,
        });
        Ok(())
    }

    /// 通知 29 的难度字段在所有地图和回访中保持一致。
    pub(in crate::dungeon) fn grade(&self) -> u8 {
        self.hell.as_ref().map_or(0, |p| p.grade)
    }

    /// DungeonAndTowerPackets 按当前房间普通行与箱内怪之后的序号继续分配。
    pub(super) fn append_waves(
        &mut self,
        data: &mut MapCreateInfo,
        pos: [u8; 2],
        entry: &DungeonEntry,
    ) -> Result<()> {
        let Some(plan) = &self.hell else {
            return Ok(());
        };
        data.hell_enabled = 1;
        if plan.position != pos {
            return Ok(());
        }
        ensure!(data.map_index == plan.map, "incorrect hell map");
        let uid = self.next_uid.as_mut().context("missing monster UID")?;
        for &(wave, id, apc) in &plan.members {
            ensure!(
                data.monsters.len() < usize::from(u8::MAX),
                "hell room over capacity"
            );
            let m = MapMonster {
                prefix: wave.into(),
                list_index: data.monsters.len().try_into()?,
                monster_unique_id: *uid,
                monster_index: id,
                monster_level: entry
                    .script()
                    .basis_level
                    .context("missing basis")?
                    .try_into()?,
                monster_type: if apc { 5 } else { 0 },
                is_box_monster: 1,
                box_index: 0,
            };
            if apc {
                self.map_apcs.insert(*uid, id);
            }
            self.alive.insert(*uid, m.clone());
            data.monsters.push(m);
            *uid = uid.checked_add(1).context("monster UID overflow")?;
        }
        Ok(())
    }
}
