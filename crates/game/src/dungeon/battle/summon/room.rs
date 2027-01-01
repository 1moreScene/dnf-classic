//! 500B59 在 MOB 上写入 +4B8 与 +4BC，随后与随行 APC 共用 550997 的过门筛选。
use super::*;

type Identity = [u16; 2];

impl Battle {
    /// 5509C8 在目标世界中避让编号。保留原怪物、装备、技能冷却和已经过去的持续时间。
    pub(in crate::dungeon::battle) fn transfer_linked_monsters(
        &mut self,
        previous: &mut Battle,
        room: &Room,
        area: [i32; 4], facing: MovementDirection,
        living: &[Identity],
        apcs: &BTreeMap<u16, u16>,
        now: i32,
    ) -> Result<BTreeMap<Identity, (Identity, [i32; 3])>> {
        let mut moved = BTreeMap::new();
        // 5506A9 → 500EE0。塔中普通 211h 在 550997 选择随行对象前已被摘除。
        let tower = crate::global::object::IsTowerDungeon(room);
        for mut m in previous.monsters.extract_if(.., |m| {
            m.hp > 0
                && !m.acknowledged
                && (!tower || m.boss_falls_on_death())
                && m.source().is_some_and(|owner| living.contains(&owner))
                && m.summon.as_ref().is_some_and(|s| {
                    !s.exiting
                        && s.row.parameters.is_some_and(|p| {
                            p.link != 0
                                && (p.lifetime == 0 || now.wrapping_sub(s.born) < p.lifetime)
                        })
                })
        }) {
            let [domain, old] = m.identity();
            let id = (0..u32::from(u16::MAX))
                .map(|d| [domain, ((u32::from(old) + d) % u32::from(u16::MAX)) as u16])
                .find(|id| !self.has_object(*id))
                .context("summon id space exhausted")?;
            let [x, y] = room.spawn_at(id[1], m.data.width, area)?;
            let position = [x, y, m.data.floating_height];
            moved.insert([domain, old], (id, position));
            m.info.monster_unique_id = id[1];
            let summon = m.summon.as_mut().context("missing linked summon")?;
            summon.row.identity = id;
            summon.row.position = position.map(|v| v as i16);
            summon.launch = None;
            m.right = facing == MovementDirection::Right;
            m.position = position.map(|v| v as f32);
            m.walking_velocity = [0.; 2];
            m.held = None;
            m.wave_held = None;
            m.suction = None;
            m.pending_get_up = None;
            m.field = Default::default();
            m.target_order = Default::default();
            m.objects.reset_for_room();
            m.transfer_provocation(now)?;
            m.transfer_contract_support();
            m.object_particles = None;
            m.reaction.clear();
            m.reaction.map_adjustment = self.summons.map_adjustment;
            if let Some(statuses) = &mut m.statuses {
                statuses.transfer_sources(&self.roster.members, apcs);
            }
            let master = m
                .master()
                .filter(|uid| self.roster.members.contains(&Some(*uid)));
            m.control = Default::default();
            m.sync = Default::default();
            m.set_master(master, now);
            m.last = Some(now);
            m.switch(State::Waiting, now)?;
            self.target_registry
                .register(crate::action::Key::Monster(id));
            self.monsters.push(m);
        }
        Ok(moved)
    }
}
