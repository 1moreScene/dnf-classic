//! 831140 至 832A19。原始攻击槽驱动发射、蓄力和近战，投射物沿用 PTL 与 OBJ 工厂。
use super::*;
use crate::passive_object::ObjectDefinition;

use crate::particle_scene::GraphicSource;

pub(super) struct Effects {
    trail: Arc<GraphicSource>,
    destroy: Arc<GraphicSource>,
    damage: Option<Arc<GraphicSource>>,
    flame: Option<Arc<GraphicSource>>,
    muzzle: Vec<Arc<GraphicSource>>,
}
impl Effects {
    /// 8323A0、832580 使用构造器所在的 MOB 目录解析 PTL，按模板预加载。
    pub(super) fn load(pvf: &Archive, id: u16, dungeon: Option<u16>) -> Result<Option<Self>> {
        if !vehicle(id) {
            return Ok(None);
        }
        let load =
            |name: &str| GraphicSource::load(pvf, &format!("monster/vehicle/particle/{name}.ptl"));
        // 4BA8C6 → 4BAB70(2)，44ED64、44F25E、44F3B5 对应全局表 13、39、46。
        let trail = match dungeon {
            Some(15 | 16) => "waterbubblemove",
            Some(40) => "snowmove",
            _ => "dustmove",
        };
        Ok(Some(Self {
            trail: GraphicSource::load(pvf, &format!("common/commoneffect/particle/{trail}.ptl"))?,
            destroy: load(match id {
                271 => "batidestroy",
                272 => "fcatadestroy",
                273 => "lcatadestroy",
                _ => "catadestroy",
            })?,
            damage: (id == 271).then(|| load("batidamage")).transpose()?,
            flame: (id == 272).then(|| load("flamethrower")).transpose()?,
            muzzle: if matches!(id, 270 | 272 | 41005 | 42004) {
                vec![load("ef_fire")?, load("ef_hikari")?]
            } else {
                vec![]
            },
        }))
    }
}

/// CNVehicle 的四种派生构造器，两个作战室编号共用普通投石车。
pub(super) fn vehicle(id: u16) -> bool {
    matches!(id, 270..=273 | 41005 | 42004)
}

/// 激光与瞄准线没有 PTL，每次发射按当时的地图宽度决定段数。
pub(super) fn laser_objects(
    pvf: &Archive,
    id: u16,
) -> Result<BTreeMap<usize, Arc<ObjectDefinition>>> {
    let mut result = BTreeMap::new();
    if id == 273 {
        for (slot, index) in [(4, 30036), (0, 48029)] {
            result.insert(slot, ObjectDefinition::load(pvf, index)?.into());
        }
    }
    Ok(result)
}
/// 8315F0 和 833770 共享怪物投掷队列。原来没有 [throw frame] 的槽按专属帧门槛加入。
pub(super) fn projectiles(
    pvf: &Archive,
    id: u16,
    i: usize,
    parameter: Option<i32>,
    throws: &mut Vec<Throw>,
) -> Result<()> {
    let (index, path, offset, after_frame) = match (id, i) {
        (270 | 41005 | 42004 | 272, 0) | (270 | 41005 | 42004, 1) => (
            u32::try_from(parameter.context("missing catapult [int data]")?)?,
            if i == 0 {
                "monster/vehicle/particle/cannonballangle.ptl"
            } else {
                "monster/vehicle/particle/cannonballdirect.ptl"
            },
            [70, 0, 50],
            10,
        ),
        (263 | 55008 | 50009 | 56414 | 50012 | 56417, 1 | 2) => (
            match id {
                50009 | 56414 => 30041,
                50012 | 56417 => 30042,
                _ => 30014,
            },
            "monster/zealot/particle/dagger.ptl",
            [40, 0, if i == 1 { 50 } else { 20 }],
            0,
        ),
        _ => return Ok(()),
    };
    let directions: &[i16] = if matches!(id, 50009 | 56414) {
        &[0, 45, 320]
    } else {
        &[0]
    };
    for &yaw in directions {
        let object = Projectile::load(pvf, index, path)?;
        let life = object.lifetime().context("missing PTL lifetime")?;
        throws.push(Throw {
            object,
            offset,
            life,
            after_frame,
            yaw,
        });
    }
    Ok(())
}
/// 90529D 每对先写外边界、再写内边界。504E30 的外框容纳目标四分之一足迹，内框只判断中心。
pub(super) fn attack_area(
    ranges: [[i32; 2]; 4],
    [dx, dy]: [i32; 2],
    [w, h]: [i32; 2],
    right: bool,
    keep: i32,
) -> bool {
    let [[front, a], [back, b], [up, c], [down, d]] = ranges;
    if (front == 0 && back == 0) || (up == 0 && down == 0) {
        return false;
    }
    let along = if right { dx - keep } else { -dx - keep };
    along + w / 4 >= -back
        && along - w / 4 <= front
        && (dx <= -a || dx >= b)
        && dy + h / 4 >= -up
        && dy - h / 4 <= down
        && (dy <= -c || dy >= d)
}

#[test]
/// 504F9C 至 5051E9 对称翻转外框，中心落在内框边界时仍允许攻击。
fn breakable_attack_area() {
    let ranges = [[200, 0], [30, 0], [40, 0], [40, 0]];
    let allows = |dx, dy, right| attack_area(ranges, [dx, dy], [20, 12], right, 0);
    assert!(allows(205, 43, true) && allows(-205, -43, false));
    assert!(!allows(206, 43, true) && !allows(-206, -43, false));
    assert!(allows(-35, 0, true) && !allows(-36, 0, true));
    assert!(!allows(0, 44, true) && !allows(0, -44, false));
    assert!(!attack_area([[0; 2]; 4], [0; 2], [20, 12], true, 0));
    assert!(!attack_area(
        [[50, 10], [50, 10], [30, 0], [30, 0]],
        [9, 0],
        [0; 2],
        true,
        0
    ));
    assert!(attack_area(
        [[50, 10], [50, 10], [30, 0], [30, 0]],
        [10, 0],
        [0; 2],
        true,
        0
    ));
}
/// 505A67 目标未通过时仍检查第二列。50B7D2…50B83E 收齐原槽号后才从中等概率抽一次。
pub(super) fn choose_attack(
    mut candidates: Vec<(usize, Option<f32>, f32)>,
    roll: &mut impl FnMut() -> u32,
) -> Option<usize> {
    candidates.retain(|&(_, direct, fallback)| {
        direct.is_some_and(|chance| ((roll() % 10000) as f32) < chance)
            || ((roll() % 10000) as f32) < fallback
    });
    if candidates.is_empty() {
        return None;
    }
    Some(candidates[roll() as usize % candidates.len()].0)
}

/// 两槽同时通过时能选中后者，范围外只走第二列，直接命中不多用一次随机值。
#[test]
fn breakable_attack_choice() {
    let mut random = [0, 0, 1].into_iter();
    assert_eq!(
        choose_attack(vec![(1, Some(50.), 0.), (3, Some(50.), 0.)], &mut || random
            .next()
            .unwrap()),
        Some(3)
    );
    let mut random = [50, 1, 0].into_iter();
    assert_eq!(
        choose_attack(vec![(1, Some(50.), 2.)], &mut || random.next().unwrap()),
        Some(1)
    );
    assert_eq!(choose_attack(vec![(2, None, 0.)], &mut || 0), None);
}

impl Monster {
    /// 组 16 由车辆自己持有，切换动作和销毁只停本实例。
    pub fn vehicle_audio(&mut self) -> impl Iterator<Item = Option<&'static str>> {
        self.native.audio.drain(..)
    }
    /// 831B30…831D3E 在 +2610 的槽 0 或槽 4 调整 +8。272 的 +6E4 走 8312F0，没有乘法。
    pub(super) fn condition_chance(&self, slot: usize, chance: f32) -> f32 {
        if matches!(self.condition, Some([0, _] | [2, 0]))
            && matches!(
                (self.info.monster_index, slot),
                (270 | 41005 | 42004, 0) | (273, 4)
            )
        {
            chance * 3.
        } else {
            chance
        }
    }
    /// 505800 以原槽顺序检查开关、攻击区域和万分比，空路径不会压缩攻击种类。
    pub(super) fn native_candidates(
        &mut self,
        target: [i32; 3],
        now: i32,
        size: [i32; 2],
    ) -> Vec<(usize, Option<f32>, f32)> {
        let mut candidates = Vec::new();
        let Some(n) = self.data.native.as_ref() else {
            return candidates;
        };
        let [x, y, _] = self.position();
        let delta = [target[0] - x, target[1] - y];
        for (i, s) in self.data.skills.iter().enumerate() {
            let Some(k) = self.data.attack_kinds.get(s.index) else {
                continue;
            };
            if !self.attack_timers[i].ready(s.cooltime, now) {
                continue;
            }
            let direct = attack_area(k.ranges, delta, size, self.right, n.keep_distance)
                .then(|| self.condition_chance(s.index, k.parameters[0]) * 100.);
            candidates.push((i, direct, k.parameters[1] * 100.));
        }
        candidates
    }
    /// 831650、831900 的准备动作与主体同时开始，取消攻击时回收预瞄对象。
    pub(super) fn vehicle_state(&mut self, previous: State, now: i32) -> Result<()> {
        if self.native.flame.take().is_some() || previous == State::Moving {
            self.native.audio.push(None);
        }
        if self.state == State::Moving {
            self.native.audio.push(Some("DRGCANNON_MOVE_LOOP"));
        }
        if matches!(self.state, State::Knockback(_) | State::Damage) {
            self.native.damage = true;
        }
        if self.state == State::Down {
            self.native.fragments = true;
        }
        if let Some(uid) = self.native.guide.take()
            && let Some(o) = self.objects.instances.iter_mut().find(|o| o.id == uid)
        {
            o.destroy()?;
        }
        if self.state == State::Down {
            self.native.sounds.push("DRGCANNON_BREAK");
        }
        let State::Attack(i) = self.state else {
            return Ok(());
        };
        let (tag, offset) = match (self.info.monster_index, self.data.skills[i].index) {
            (271, 0) => ("COWCANNON_READY", [76, -41]),
            (273, 3 | 4) => ("LASERCANNON_READY", [0, 0]),
            (272, 2) => {
                self.native_layer(0, 100, [0, 0], now)?;
                return self.native_layer(1, 200, [0, 0], now);
            }
            (270 | 41005 | 42004 | 272, 0 | 1) => ("DRGCANNON_READY", [33, -62]),
            _ => return Ok(()),
        };
        self.native.sounds.push(tag);
        self.native_layer(0, 100, offset, now)?;
        self.native_layer(1, 200, offset, now)
    }
    /// 831430 从车辆中心量到地图边缘，首段起点另加方向相关的炮口偏移。
    fn fire_laser(
        &mut self,
        map: &CNRDMap,
        slot: usize,
        now: i32,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
    ) -> Result<u32> {
        let [x, y, z] = self.position();
        let distance = if self.right {
            map.columns() as i32 * 16 - x
        } else {
            x
        };
        let definition = self
            .data
            .native
            .as_ref()
            .and_then(|n| n.lasers.get(&slot))
            .context("missing laser")?;
        let pos = [x + if self.right { 85 } else { -85 }, y, z + 50];
        self.native_stationary(
            player,
            party,
            now,
            self.identity(),
            definition.clone(),
            pos,
            self.right.into(),
            distance.max(0) / 100,
            false,
        )
    }
    /// 对端也从 05 的原始动作号播放，发射门槛每次入态仅通过一次。
    pub(super) fn native_frames(
        &mut self,
        player: &mut PlayerCharacter,
        map: &CNRDMap,
        now: i32,
        entered: &[usize],
        party: &mut PartyFrame<'_>,
    ) -> Result<()> {
        for sound in self.native.sounds.drain(..) {
            player.runtime.resources.play(sound);
        }
        if let Some(v) = self.data.native.as_ref().and_then(|n| n.vehicle.as_ref()) {
            let [x, y, z] = self.position();
            // 831E57 帧 1 或 3 首次触发，回到第 0 帧才允许下一次。
            if self.state == State::Moving {
                match self.animation.frame {
                    Some(0) => self.native.trail_emitted = false,
                    Some(1 | 3) if !self.native.trail_emitted => {
                        self.native.trail_emitted = true;
                        player.particles.emit_at_position(
                            &v.trail,
                            [x + if self.right { -20 } else { 20 }, y + 1, z],
                            !self.right,
                            now,
                        );
                    }
                    _ => {}
                }
            }
            if std::mem::take(&mut self.native.fragments) {
                player
                    .particles
                    .emit_at(&v.destroy, [x, y, z + 50], self.right, now)?;
            }
            if std::mem::take(&mut self.native.damage)
                && let Some(d) = &v.damage
            {
                player
                    .particles
                    .emit_at(d, [x - 20, y, z + 20], self.right, now)?;
            }
            if let Some(g) = &v.flame
                && let Some(clock) = &mut self.native.flame
            {
                player.particles.emit_directed(
                    g,
                    clock,
                    [x + if self.right { 80 } else { -80 }, y + 1, z + 50],
                    self.right,
                    now,
                    None,
                )?;
            }
        }
        if self.native.fired {
            return Ok(());
        }
        let frame = self.animation.frame.unwrap_or(0);
        let sound = match self.state {
            State::Ritual(Ritual::Sacrifice) if entered.contains(&2) => "KNIFE_STICK",
            State::Attack(i) => match (self.info.monster_index, self.data.skills[i].index) {
                (263 | 55008 | 50009 | 56414 | 50012 | 56417, 1 | 2) if frame == 1 => "THROW_STONE",
                (271, 0) if frame >= 9 => "COWCANNON_SHOOT",
                (270 | 41005 | 42004 | 272, 0 | 1) if frame >= 11 => {
                    let [x, y, z] = self.position();
                    if let Some(v) = self.data.native.as_ref().and_then(|n| n.vehicle.as_ref()) {
                        for source in &v.muzzle {
                            player.particles.emit_at(
                                source,
                                [x + if self.right { 85 } else { -85 }, y, z + 60],
                                self.right,
                                now,
                            )?;
                        }
                    }
                    "DRGCANNON_SHOOT"
                }
                (272, 2) if frame >= 6 => {
                    let mut clock = player.particles.emitter(now);
                    if let Some(g) = self
                        .data
                        .native
                        .as_ref()
                        .and_then(|n| n.vehicle.as_ref())
                        .and_then(|v| v.flame.as_ref())
                    {
                        let [x, y, z] = self.position();
                        player.particles.emit_directed(
                            g,
                            &mut clock,
                            [x + if self.right { 80 } else { -80 }, y + 1, z + 50],
                            self.right,
                            now,
                            None,
                        )?;
                    }
                    self.native.flame = Some(clock);
                    self.native.audio.push(Some("FLAMETHROWER_LOOP"));
                    "FLAMETHROWER_FIRE"
                }
                (273, 3 | 4) => {
                    // 8319B4 在公共主体选好之后把 +20DC 的 3 改写为 4，保留原槽动画。
                    let slot = 4;
                    if party.controller && self.native.guide.is_none() {
                        self.native.guide = Some(self.fire_laser(map, 0, now, player, party)?);
                    }
                    if frame < 2 {
                        return Ok(());
                    }
                    if let Some(uid) = self.native.guide.take()
                        && let Some(o) = self.objects.instances.iter_mut().find(|o| o.id == uid)
                    {
                        o.destroy()?;
                    }
                    if party.controller {
                        self.fire_laser(map, slot, now, player, party)?;
                    }
                    "LASERCANNON_SHOOT"
                }
                _ => return Ok(()),
            },
            _ => return Ok(()),
        };
        self.native.fired = true;
        player.runtime.resources.play(sound);
        Ok(())
    }
}

use dnf_protocol::peer::{
    ObjectDirection, ParticleMovement, PassiveObjectPacket, StationaryObjectPacket, passive_network,
};

pub(super) struct Impact {
    pub sender: u16,
    source: [u16; 2],
    definition: Arc<ObjectDefinition>,
    level: i32,
    position: [i32; 3],
    right: bool,
    range: i32,
}
impl Monster {
    /// 4FA3A0 的静止创建。使用控制席位的编号空间，保留直接创建者。
    pub(super) fn native_stationary(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        now: i32,
        parent: [u16; 2],
        def: Arc<ObjectDefinition>,
        position: [i32; 3],
        direction: ObjectDirection,
        level: i32,
        warning: bool,
    ) -> Result<u32> {
        let index = def.index.try_into()?;
        let handle = self.objects.create_at_level(
            def,
            position.map(|x| x as f32),
            direction.initial_right(),
            now,
            level,
        )?;
        let uid = summon::allocate(player, &Default::default())?;
        let id = [passive_network(party.seat), uid];
        self.objects
            .instances
            .last_mut()
            .context("missing stationary object")?
            .peer_id = Some(id);
        self.objects.published.insert(id);
        party.summons.shots.insert(id);
        player.objects.summon_ids.insert(uid);
        if !party.others.is_empty() {
            let packet = StationaryObjectPacket {
                owner: Some(parent),
                identity: id,
                index,
                parameter: level,
                position: position.map(|x| x as i16),
                direction,
                data: [],
            };
            party.summons.created.push(if warning {
                dnf_protocol::peer::WarningChild::Stationary(packet).message()?
            } else {
                packet.message()
            });
        }
        Ok(handle)
    }
    /// 落地子对象在炮弹移除包之前登记，身份来自发射席位的公共分配器。
    pub(super) fn publish_impacts(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        now: i32,
    ) -> Result<()> {
        for (parent, def, level, position, warning) in std::mem::take(&mut self.objects.landed) {
            self.native_stationary(
                player,
                party,
                now,
                parent,
                def,
                position,
                warning.map_or(ObjectDirection::Neutral, ObjectDirection::from),
                level,
                warning.is_some(),
            )?;
        }
        Ok(())
    }
}
impl Battle {
    /// 944F0D 按实际控制席位、攻击原槽、运动块和本次发射标志核对完整 PTL。
    pub fn receive_native_throw(
        &mut self,
        sender: u16,
        p: &PassiveObjectPacket<ParticleMovement>,
        now: i32,
    ) -> Result<bool> {
        let Some(seat) = self.roster.members.iter().position(|v| *v == Some(sender)) else {
            return Ok(false);
        };
        if sender == self.local_actor()
            || p.identity[0] != passive_network(seat as u8)
            || p.identity[1] == u16::MAX
            || self.has_object(p.identity)
            || p.secondary != [u16::MAX, 0]
            || p.parameter != 0
            || !p.data.is_empty()
            || self.summons.impacts.contains_key(&p.identity)
        {
            return Ok(false);
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            m.identity() == p.owner
                && m.data.native.is_some()
                && m.master() == Some(sender)
                && m.hp > 0
                && !m.acknowledged
        }) else {
            return Ok(false);
        };
        let State::Attack(i) = m.state else {
            return Ok(false);
        };
        let [x, y, z] = m.position();
        let attack = m.attack_values();
        for (t, used) in m.data.skills[i].throws.iter().zip(&mut m.thrown) {
            let [dx, dy, dz] = t.offset;
            let pos = [x + if p.motion.right { dx } else { -dx }, y + dy, z + dz];
            if *used
                || u32::from(p.index) != t.object.definition.index
                || t.object.movement(pos, p.motion.right, t.yaw)? != p.motion
            {
                continue;
            }
            let o = t.object.fire(
                &mut m.objects,
                now,
                pos,
                p.motion.right,
                t.life,
                [i32::from(t.yaw), 0],
            )?;
            o.inherit_monster(&attack);
            o.peer_id = Some(p.identity);
            *used = true;
            if let Some((definition, level)) = t.object.impact() {
                self.summons.impacts.insert(
                    p.identity,
                    Impact {
                        sender,
                        source: p.owner,
                        definition,
                        level,
                        position: pos,
                        right: p.motion.right,
                        range: t.object.range(t.life),
                    },
                );
            }
            return Ok(true);
        }
        Ok(false)
    }

    /// 831430 激光和引导线均由控制端发出，副本按原槽、炮口和地图段数验收。
    pub fn receive_laser(
        &mut self,
        sender: u16,
        p: &StationaryObjectPacket<0>,
        map: &CNRDMap,
        now: i32,
    ) -> Result<bool> {
        let Some(seat) = self.roster.members.iter().position(|v| *v == Some(sender)) else {
            return Ok(false);
        };
        if sender == self.local_actor()
            || p.identity[0] != passive_network(seat as u8)
            || p.identity[1] == u16::MAX
            || self.has_object(p.identity)
            || !p.direction.horizontal()
        {
            return Ok(false);
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            Some(m.identity()) == p.owner
                && m.info.monster_index == 273
                && m.master() == Some(sender)
                && m.hp > 0
                && !m.acknowledged
        }) else {
            return Ok(false);
        };
        let State::Attack(i) = m.state else {
            return Ok(false);
        };
        if !matches!(m.data.skills[i].index, 3 | 4) {
            return Ok(false);
        }
        let slot = match p.index {
            48029 => 0,
            30036 => 4,
            _ => return Ok(false),
        };
        if m.native.received_laser & (1 << slot) != 0 {
            return Ok(false);
        }
        let [x, y, z] = m.position();
        let right = p.direction.initial_right();
        let pos = [x + if right { 85 } else { -85 }, y, z + 50];
        let distance = if right {
            map.columns() as i32 * 16 - x
        } else {
            x
        };
        if pos != p.position.map(i32::from) || p.parameter != distance.max(0) / 100 {
            return Ok(false);
        }
        let definition = m
            .data
            .native
            .as_ref()
            .and_then(|n| n.lasers.get(&slot))
            .context("missing laser")?;
        m.objects.create_at_level(
            definition.clone(),
            pos.map(|v| v as f32),
            right,
            now,
            p.parameter,
        )?;
        m.objects
            .instances
            .last_mut()
            .context("missing remote laser")?
            .peer_id = Some(p.identity);
        m.native.received_laser |= 1 << slot;
        Ok(true)
    }

    /// 到地时只消费本席位发射且尚未注销的父弹。收包早于本地落地也不能重复生成。
    pub fn receive_impact(
        &mut self,
        sender: u16,
        p: &StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<Option<bool>> {
        let Some(parent) = p.owner else {
            return Ok(None);
        };
        let Some(row) = self.summons.impacts.get(&parent) else {
            return Ok(None);
        };
        let pos = p.position.map(i32::from);
        let dx = if row.right {
            pos[0] - row.position[0]
        } else {
            row.position[0] - pos[0]
        };
        if row.sender != sender
            || p.identity[0] != parent[0]
            || p.identity[1] == u16::MAX
            || p.identity == parent
            || self.has_object(p.identity)
            || p.direction != ObjectDirection::Neutral
            || u32::from(p.index) != row.definition.index
            || p.parameter != row.level
            || !(0..=row.range).contains(&dx)
            || pos[1] != row.position[1]
            || pos[2] != 0
        {
            return Ok(Some(false));
        }
        let Some(m) = self
            .monsters
            .iter_mut()
            .find(|m| m.identity() == row.source)
        else {
            return Ok(Some(false));
        };
        m.objects.create_at_level(
            row.definition.clone(),
            pos.map(|v| v as f32),
            p.direction.initial_right(),
            now,
            row.level,
        )?;
        m.objects
            .instances
            .last_mut()
            .context("missing remote impact")?
            .peer_id = Some(p.identity);
        self.summons.impacts.remove(&parent);
        Ok(Some(true))
    }
}
