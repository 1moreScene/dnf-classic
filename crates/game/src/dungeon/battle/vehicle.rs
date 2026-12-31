//! 831140 至 832A19。原始攻击槽驱动发射、蓄力和近战，投射物沿用 PTL 与 OBJ 工厂。
use crate::global::animation::GetAnimationFrameIndex;
use super::*;
use crate::passive_object::{EffectClip, ObjectDefinition};

use crate::particle_scene::GraphicSource;

pub(super) struct Effects {
    trail: Arc<GraphicSource>,
    destroy: Arc<GraphicSource>,
    damage: Option<Arc<GraphicSource>>,
    flame: Option<Arc<GraphicSource>>,
    muzzle: Vec<Arc<GraphicSource>>,
    smoke: Option<EffectClip>,
}
impl Effects {
    /// 8323A0、832580 使用构造器所在的 MOB 目录解析 PTL，按模板预加载。
    pub(super) fn load(pvf: &Archive, id: u16, dungeon: Option<u16>) -> Result<Option<Self>> {
        if !vehicle(id) {
            return Ok(None);
        }
        let load =
            |name: &str| crate::global::particle::CreateParticleCreater(pvf, &format!("monster/vehicle/particle/{name}.ptl"));
        // 4BA8C6 → 4BAB70(2)，44ED64、44F25E、44F3B5 对应全局表 13、39、46。
        let trail = match dungeon {
            _ if crate::dungeon::water_bubbles(dungeon) => "waterbubblemove",
            Some(40) => "snowmove",
            _ => "dustmove",
        };
        let cannon = cannon(id);
        Ok(Some(Self {
            trail: crate::global::particle::CreateParticleCreater(pvf, &format!("common/commoneffect/particle/{trail}.ptl"))?,
            destroy: load(match id {
                271 => "batidestroy",
                272 => "fcatadestroy",
                273 => "lcatadestroy",
                _ => "catadestroy",
            })?,
            damage: (id == 271).then(|| load("batidamage")).transpose()?,
            flame: (id == 272).then(|| load("flamethrower")).transpose()?,
            muzzle: if cannon {
                vec![load("ef_fire")?, load("ef_hikari")?]
            } else {
                vec![]
            },
            smoke: cannon
                .then(|| EffectClip::load(pvf, "monster/vehicle/particle/ani/firesmoke.ani"))
                .transpose()?,
        }))
    }
}

/// CNVehicle 的四种派生构造器，两个作战室编号共用普通龙头炮。
pub(super) fn vehicle(id: u16) -> bool {
    cannon(id) || matches!(id, 271 | 273)
}

/// 832860 只用于 CNCatapult 及调用该入口的 CNFlameCatapult。
fn cannon(id: u16) -> bool {
    matches!(id, 270 | 272 | 41005 | 42004)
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
        (id, 0 | 1) if cannon(id) => (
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
            reverse: None,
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
    /// 831540 → 8311B0 由 +60C 的公共时钟驱动，方向时钟到期不能额外改变模式。
    pub(super) fn vehicle_mode(&mut self, now: i32, roll: impl FnMut() -> u32) -> Result<()> {
        if vehicle(self.info.monster_index) && self.native_ai_mode_due(now) && self.hp > 0 {
            self.advance_pursuit_mode(self.control.target.is_some(), now, 2, roll)?;
        }
        Ok(())
    }

    /// 831900、8328B3 的炮弹槽。只有这两槽在发射完成后装入水平后坐速度。
    pub(super) fn cannon_shot(&self) -> bool {
        matches!(self.state, State::Attack(i) if self.data.skills[i].index <= 1)
            && cannon(self.info.monster_index)
    }

    /// 8321B0、832220 经 831D50 在自身移除时向场景提交碎片，死亡开始时仅播放爆裂声。
    pub(super) fn vehicle_removed(
        &mut self,
        scene: &mut crate::particle_scene::ParticleScene,
        now: i32,
    ) -> Result<()> {
        if let Some(v) = self.data.native.as_ref().and_then(|n| n.vehicle.as_ref()) {
            self.native.audio.push(None);
            let [x, y, z] = self.position();
            scene.emit_at(&v.destroy, [x, y, z + 50], self.right, now)?;
        }
        Ok(())
    }

    /// 组 16 由车辆自己持有，切换动作和销毁只停本实例。
    pub fn vehicle_audio(&mut self) -> impl Iterator<Item = Option<&'static str>> {
        self.native.audio.drain(..)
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
            if self.drake_attack_locked(s.index){continue}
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
    /// 8321F0 在 +274 直接发出受损粒子。STUCK、连续接触和受击后未换动作也会进入。
    pub(super) fn vehicle_hit(
        &self,
        scene: &mut crate::particle_scene::ParticleScene,
        now: i32,
    ) -> Result<()> {
        if let Some(source) = self
            .data
            .native
            .as_ref()
            .and_then(|n| n.vehicle.as_ref())
            .and_then(|v| v.damage.as_ref())
        {
            let [x, y, z] = self.position();
            scene.emit_at(source, [x - 20, y, z + 20], self.right, now)?;
        }
        Ok(())
    }

    /// 831650、831900 的准备动作与主体同时开始。独立的 48029 按自己的 ANI 结束。
    pub(super) fn vehicle_state(&mut self, previous: State, now: i32) -> Result<()> {
        if self.native.flame.take().is_some() || previous == State::Moving {
            self.native.audio.push(None);
        }
        if self.state == State::Moving {
            self.native.audio.push(Some("DRGCANNON_MOVE_LOOP"));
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
            (272, 2) => ("DRGCANNON_READY", [0, 0]),
            (272, 0 | 1) => ("DRGCANNON_SHOOT", [0, 0]),
            (id, 0 | 1) if cannon(id) => ("DRGCANNON_SHOOT", [33, -62]),
            _ => return Ok(()),
        };
        self.native.sounds.push(tag);
        // 831ADA、831B0E 只把 +3010、+3014 加到第二层。第一层的偏移已在 ANI 帧内。
        let native = self
            .data
            .native
            .as_ref()
            .context("missing vehicle motions")?;
        for (slot, layer, origin) in [(0, 100, [0; 2]), (1, 200, offset)] {
            if let Some(motion) = native.extra.get(&slot) {
                Self::attach_layer_at_speed(
                    &mut self.attached,
                    motion,
                    layer,
                    origin,
                    now,
                    self.animation.speed_percent,
                )?;
            }
        }
        Ok(())
    }

    /// 8319E7 在状态八选定主体时提交瞄准线。控制权交接保留已创建的段组。
    pub(super) fn aim_vehicle(
        &mut self,
        map: &CNRDMap,
        now: i32,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
    ) -> Result<()> {
        if party.controller
            && !self.native.fired
            && self.native.received_laser & 1 == 0
            && matches!(self.state, State::Attack(i) if matches!(self.data.skills[i].index, 3 | 4))
            && self
                .data
                .native
                .as_ref()
                .is_some_and(|n| !n.lasers.is_empty())
        {
            self.fire_laser(map, 0, now, player, party)?;
        }
        Ok(())
    }
    /// 831430 从车辆中心量到地图边缘，首段起点另加方向相关的炮口偏移。
    fn fire_laser(
        &mut self,
        map: &CNRDMap,
        slot: usize,
        now: i32,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
    ) -> Result<()> {
        if self.native.received_laser & (1 << slot) != 0 {
            return Ok(());
        }
        let (pos, segments) = salvo::laser_placement(self.position(), self.right, map, [85, 50]);
        let definition = self
            .data
            .native
            .as_ref()
            .and_then(|n| n.lasers.get(&slot))
            .context("missing laser")?;
        self.native_stationary(
            player,
            party,
            now,
            self.identity(),
            definition.clone(),
            pos,
            self.right.into(),
            segments,
            false,
        )?;
        self.native.received_laser |= 1 << slot;
        Ok(())
    }
    /// 对端也从 05 的原始动作号播放，发射门槛每次入态仅通过一次。
    pub(super) fn native_frames(
        &mut self,
        player: &mut PlayerCharacter,
        map: &CNRDMap,
        now: i32,
        dt: i32,
        entered: &[usize],
        party: &mut PartyFrame<'_>,
    ) -> Result<()> {
        // 4A8980 先推进上帧安装的运动。发射当帧不能把蓄力的时间算进后坐位移。
        if self.cannon_shot() && self.attack_motion.axes.is_some() {
            self.fly(map, dt)?;
        }
        if let Some(v) = self.data.native.as_ref().and_then(|n| n.vehicle.as_ref()) {
            let [x, y, z] = self.position();
            // 831E57 帧 1 或 3 首次触发，回到第 0 帧才允许下一次。
            if self.state == State::Moving {
                match GetAnimationFrameIndex(&self.animation) {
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
        let frame = GetAnimationFrameIndex(&self.animation).unwrap_or(0);
        let sound = match self.state {
            State::Ritual(Ritual::Sacrifice) if entered.contains(&2) => "KNIFE_STICK",
            State::Attack(i) => match (self.info.monster_index, self.data.skills[i].index) {
                (263 | 55008 | 50009 | 56414 | 50012 | 56417, 1 | 2) if frame == 1 => "THROW_STONE",
                (271, 0) if frame >= 9 => "COWCANNON_SHOOT",
                _ if self.cannon_shot() && frame >= 11 => {
                    // 8328DA 只限制 8315F0 的 15h，随后 832690 的画面在各端独立登记。
                    if party.controller {
                        self.throw_at(player, party, i, now, frame)?;
                    }
                    let [x, y, z] = self.position();
                    let sign = if self.right { 1 } else { -1 };
                    if let Some(v) = self.data.native.as_ref().and_then(|n| n.vehicle.as_ref()) {
                        for source in &v.muzzle {
                            player.particles.emit_at(
                                source,
                                [x + sign * 85, y, z + 60],
                                self.right,
                                now,
                            )?;
                        }
                        if let Some(smoke) = &v.smoke {
                            smoke.emit(
                                &mut player.particles,
                                [x + sign * 75, y, z + 55],
                                self.right,
                                None,
                                now,
                            )?;
                        }
                    }
                    self.native.fired = true;
                    // 4CB892 选来源 2，832908 写两档 70，449870 反向，5004F0 只让控制席起步。
                    if party.controller {
                        self.start_horizontal_slide_at_rate(!self.right, 70, 0, self.attack_rate())?;
                    }
                    return Ok(());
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
                    self.aim_vehicle(map, now, player, party)?;
                    if frame < 2 {
                        return Ok(());
                    }
                    if party.controller {
                        self.fire_laser(map, 4, now, player, party)?;
                    }
                    // 8329BF…8329E7 两席都按 ETC 实例卸下蓄力层，保留同层的其他效果。
                    if let Some(native) = &self.data.native {
                        self.attached.retain(|(a, _)| {
                            !native.extra.range(0..=1)
                                .any(|(_, m)| Arc::ptr_eq(&a.clock.clip, &m.clip))
                        });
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
    yaw: i16,
}

impl Impact {
    /// 按 93C910 的平面旋转和轴比例核对落点。坐标逐轴向零截断，两个坐标必须对应同一段行程。
    fn accepts(&self, position: [i32; 3]) -> bool {
        let (sin, cos) = crate::global::math::ToRadian(f64::from(self.yaw)).sin_cos();
        let mut min = 0.0_f64;
        let mut max = f64::from(self.range);
        for (axis, direction) in [if self.right { cos } else { -cos }, sin]
            .into_iter()
            .enumerate()
        {
            let delta = position[axis] - self.position[axis];
            let rate = direction * f64::from(crate::particle::SCALE[axis]) / 100.;
            if rate == 0. {
                if delta != 0 {
                    return false;
                }
                continue;
            }
            let value = if rate < 0. { -delta } else { delta };
            if value < 0 {
                return false;
            }
            min = min.max(f64::from(value) / rate.abs());
            max = max.min(f64::from(value + 1) / rate.abs());
        }
        min <= max && position[2] == 0
    }
}
impl Monster {
    /// 4FA8F0 → 4FA610 的完整运动创建共用静止物件的编号池、攻击继承和控制席位。
    pub(super) fn native_moving(
        &mut self, player: &mut PlayerCharacter, party: &mut PartyFrame<'_>, now: i32,
        projectile: &Projectile, position: [i32;3], right: bool, level: i32,
    ) -> Result<u32> {
        self.native_moving_data(player,party,now,projectile,position,right,level,vec![])
    }

    /// 4FA8F0 → 4FA610 运动创建的附加数据区与运动参数分开发送。
    pub(super) fn native_moving_data(
        &mut self, player: &mut PlayerCharacter, party: &mut PartyFrame<'_>, now: i32,
        projectile: &Projectile, position: [i32;3], right: bool, level: i32, data:Vec<u8>,
    ) -> Result<u32> {
        let uid = summon::allocate(player, &Default::default())?;
        let identity = [passive_network(party.seat), uid];
        let owner = self.identity();
        let attack = self.attack_values();
        let yaw = projectile.initial_yaw()?;
        let motion = projectile.movement(position, right, yaw)?;
        let remote = std::mem::replace(&mut self.objects.remote,false);
        let result = projectile.fire_at_level(&mut self.objects, now, position, right,
            projectile.lifetime().unwrap_or(-1), [i32::from(yaw),projectile.pitch()], level).map(|o|o.id);
        self.objects.remote = remote;
        let handle = result?;
        let o = self.objects.instances.iter_mut().find(|o|o.id==handle).context("missing native projectile")?;
        o.peer_id = Some(identity);
        o.inherit_monster(&attack);
        o.set_monster_creator(owner);
        let handle = o.id;
        self.objects.published.insert(identity);
        party.summons.shots.insert(identity);
        #[cfg(test)]
        party.summons.emitted.push(projectile.definition.index);
        player.objects.summon_ids.insert(uid);
        if !party.others.is_empty() {
            let packet = PassiveObjectPacket { owner, identity, secondary:[u16::MAX,0],
                index:projectile.definition.index.try_into()?, parameter:level, data, motion };
            party.summons.created.push(crate::global::projectile::SendCreatePassiveObjectPacketParticleInfo(&packet)?);
        }
        Ok(handle)
    }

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
        self.publish_stationary(player,party.summons,party.seat,!party.others.is_empty(),now,parent,def,position,direction,level,warning)
    }

    /// 6CBEB9 使用预警 +528 的创建者。944E75 先安装父对象，944FDA 再由 522CD3 选取追踪目标。
    /// 直接由怪物创建的定点物件在第一次更新前即需看见该怪物，事后只补攻击属性会漏掉锁定。
    fn stationary_spawn(&self, definition: Arc<ObjectDefinition>, level: i32) -> crate::passive_object::ObjectSpawn {
        crate::passive_object::ObjectSpawn {
            definition,
            level,
            master: Some(crate::action::Key::Monster(self.identity())),
        }
    }

    /// 定点创建由已验证的来源继承攻击数据和身份，观察席不再创建第二份发包记录。
    pub(super) fn install_stationary<const N:usize>(&mut self, p:&StationaryObjectPacket<N>, def:Arc<ObjectDefinition>, now:i32)->Result<u32> {
        let attack=self.attack_values();
        let creator=self.identity();
        // 接收的 15h 固定由发送席控制，不能沿用本地创建队列的默认权限。
        let previous=std::mem::replace(&mut self.objects.remote,true);
        let result = self.objects.stationary_with_binding(
            self.stationary_spawn(def, p.parameter), p.position.map(i32::from),
            p.direction.initial_right(), now, None,
        );
        self.objects.remote=previous;
        let handle = result?;
        let o=self.objects.instances.last_mut().context("missing stationary object")?;
        o.peer_id=Some(p.identity);
        o.inherit_monster(&attack);
        o.set_monster_creator(creator);
        Ok(handle)
    }

    /// 4FA3A0 的创建与发包也可来自全局延时通知，不依赖当前是否在推进怪物动作。
    pub(super) fn publish_stationary(&mut self,player:&mut PlayerCharacter,summons:&mut summon::Registry,
        seat:u8,networked:bool,now:i32,parent:[u16;2],def:Arc<ObjectDefinition>,position:[i32;3],
        direction:ObjectDirection,level:i32,warning:bool)->Result<u32> {
        let index=def.index.try_into()?;
        let (handle,id)=self.bind_stationary(player,summons,seat,now,def,position,direction,level)?;
        if networked {
            let packet = StationaryObjectPacket {
                owner: Some(parent),
                identity: id,
                index,
                parameter: level,
                position: position.map(|x| x as i16),
                direction,
                data: [],
            };
            summons.created.push(if warning {
                dnf_protocol::peer::WarningChild::Stationary(packet).message()?
            } else {
                packet.message()
            });
        }
        Ok(handle)
    }

    /// 4FA519 对无附加数据和带参数的定点物件分配相同的发送席身份。
    pub(super) fn bind_stationary(&mut self,player:&mut PlayerCharacter,summons:&mut summon::Registry,
        seat:u8,now:i32,def:Arc<ObjectDefinition>,position:[i32;3],
        direction:ObjectDirection,level:i32)->Result<(u32,[u16;2])> {
        if def.index == 48043 {
            self.native.disenchant = Some(position);
        }
        let remote = std::mem::replace(&mut self.objects.remote,false);
        let handle = self.objects.stationary_with_binding(
            self.stationary_spawn(def, level), position, direction.initial_right(), now, None,
        );
        self.objects.remote = remote;
        let handle = handle?;
        let uid = summon::allocate(player, &Default::default())?;
        let id = [passive_network(seat), uid];
        let attack = self.attack_values();
        let creator=self.identity();
        let o = self
            .objects
            .instances
            .last_mut()
            .context("missing stationary object")?;
        o.peer_id = Some(id);
        o.inherit_monster(&attack);
        o.set_monster_creator(creator);
        self.objects.published.insert(id);
        summons.shots.insert(id);
        player.objects.summon_ids.insert(uid);
        Ok((handle,id))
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
    /// 4FA3A0 的接收对象使用发送席位的被动对象域。拒绝回送、保留值和已有身份。
    pub(super) fn accepts_stationary<const N:usize>(&self, sender:u16, p:&StationaryObjectPacket<N>)->bool {
        let Some(seat)=self.roster.members.iter().position(|s|*s==Some(sender)) else{return false;};
        sender!=self.roster.local && p.identity[0]==passive_network(seat as u8) &&
            p.identity[1]!=u16::MAX && !self.has_object(p.identity) && !self.summons.retired.contains(&p.identity)
    }

    /// 944F0D 按实际控制席位、攻击原槽、运动块和本次发射标志核对完整 PTL。
    pub fn receive_native_throw(
        &mut self,
        sender: u16,
        p: &PassiveObjectPacket<ParticleMovement>,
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
            || p.secondary != [u16::MAX, 0]
            || if p.index == 30200 {
                !(0..=map.rows() as i32 * 12).contains(&p.parameter)
            } else if matches!(p.index,30004|30058|30110|30321|30070|30360|30529) {false} else { p.parameter != 0 }
            || p.data.len()!=match p.index {30564..=30566=>2,30553=>6,_=>0}
            || self.summons.impacts.contains_key(&p.identity)
        {
            return Ok(false);
        }
        let Some(m) = self.monsters.iter_mut().find(|m| {
            m.identity() == p.owner
                && (matches!(m.state,State::Attack(i) if m.uses_particle_packet(i)) || m.doll_master.is_some() || m.dragon.is_some() || m.nugol_spinning() || (p.index==30529 && m.piper.is_some()))
                && m.master() == Some(sender)
                && m.hp > 0
                && !m.acknowledged
        }) else {
            return Ok(false);
        };
        if p.index==30529 {return m.receive_rat_rush(p,map,now);}
        if m.nugol_spinning(){return m.receive_needle(p,now);}
        if m.dragon.is_some(){return m.receive_dragon_shot(p,map,now);}
        if m.doll_master.is_some(){return m.receive_doll_bubble(p,now);}
        let State::Attack(i) = m.state else {
            return Ok(false);
        };
        let lightning=if p.index==30070 {
            if m.info.monster_index!=50081 || m.data.skills[i].index!=2 {return Ok(false);}
            let Some((pos,level))=m.hidden_b_shot() else {return Ok(false)};
            if level!=p.parameter{return Ok(false)}
            Some(pos)
        } else {None};
        // 84E7A6 的参数来自当前实例 +301C，接收端按同一 MOB 数值和朝向验证。
        if p.index == 30058 && (m.data.attack_motion.icicle_level != Some(p.parameter)
            || p.motion.right != m.right) {return Ok(false);}
        if p.index == 30004 && (m.data.attack_motion.eye_level != Some(p.parameter)
            || p.motion.right != m.right || m.attack_motion.eye_seed.is_none()) { return Ok(false); }
        if p.index==30540 && (m.removed_equipment.contains(&9) || p.motion.right!=m.right) {return Ok(false);}
        if p.index==30110 && m.data.magma.as_ref().is_none_or(|v|v.ints[1]!=p.parameter){return Ok(false);}
        if p.index==30321 && m.data.magma.as_ref().is_none_or(|v|v.ints[0]!=p.parameter){return Ok(false);}
        let [x, y, z] = m.position();
        let attack = m.attack_values();
        let skill = &m.data.skills[i];
        // 6D02E0、6C0600、6C06A0 在 +374 消费同一份两个字节；按已登记的来源重算。
        if p.index==30360 && !m.data.summon_skill.as_ref().is_some_and(|s|p.parameter==s.fire_level()) {return Ok(false)}
        if !p.data.is_empty() && !m.data.summon_skill.as_ref().is_some_and(|s|s.shot_data(p.index.into(),m.summon.as_ref().and_then(|v|v.attack))==p.data){return Ok(false)}
        let aimed = (m.info.monster_index, skill.index) == (50062, 2)
            || (m.info.monster_index, skill.index) == (50004, 3) && p.motion.right;
        for (n, t) in skill.throws.iter().enumerate() {
            if m.thrown[n] || u32::from(p.index) != t.object.definition.index || (t.reverse.is_some() && p.motion.right!=t.direction(m.right)) {
                continue;
            }
            let shot;
            let (object,yaw)=if p.index==30002 {
                let speed=p.motion.first[0][0];
                if !(-35..=35).contains(&p.motion.rotation[0]) || !(81..=100).any(|k|golem::bullet_speed(&t.object,k)==speed){return Ok(false)}
                shot=t.object.with_speed(speed);
                (&shot,p.motion.rotation[0])
            }else if p.index==30370 {
                let speed=p.motion.first[0][0];
                let lift=p.motion.first[2][0];
                if !p.motion.right || !(0..360).contains(&p.motion.rotation[0]) || !(0..=180).contains(&speed)
                    || !matches!(lift,200|400) {return Ok(false);}
                shot=t.object.hodor_bomb(speed,lift);
                (&shot,p.motion.rotation[0])
            }else if aimed {
                // 84FE40 在控制端锁定目标。用本房最大平面距离限制接收速度，其他字段仍须逐项一致。
                let speed = p.motion.first[0][0];
                let max = crate::global::motion::GetDistanceObject(
                    [0; 3],
                    [map.columns() as i32 * 16, map.rows() as i32 * 12, 0], false,
                );
                if !p.motion.right
                    || !(0..360).contains(&p.motion.rotation[0])
                    || !(0..=max * 1000 / t.object.aim_time()?).contains(&speed)
                {
                    return Ok(false);
                }
                shot = t.object.with_speed(speed);
                (&shot, p.motion.rotation[0])
            } else {
                (&t.object, t.yaw)
            };
            let [dx, dy, dz] = t.offset;
            let dx = if p.index == 30004 && p.motion.right {
                40
            } else if p.index == 30003 && p.motion.right {
                80
            } else {
                dx
            };
            let pos = lightning.unwrap_or([x + if p.motion.right { dx } else { -dx }, y + dy, z + dz]);
            if object.movement(pos, p.motion.right, yaw)? != p.motion {
                continue;
            }
            let o = object.fire_at_level(
                &mut m.objects,
                now,
                pos,
                p.motion.right,
                t.life,
                [i32::from(yaw), object.pitch()],
                if matches!(p.index,30004|30058|30070|30360) { p.parameter } else { 0 },
            )?;
            if p.index == 30004 { m.native.sounds.push("ZOMBIE_EYEPULL"); }
            if p.index==30372 && (skill.index!=5 || !m.thrown.iter().any(|v|*v)) {m.native.sounds.push("THROW_STONE");}
            if p.index==30370 {m.attached.retain(|(a,_)| a.layer != 100);}
            if matches!(p.index,30200|30110|30321) { o.set_factory_parameter(p.parameter); }
            if let Some(data)=&m.data.summon_skill {data.apply_shot(o,m.summon.as_ref().and_then(|v|v.attack),now)?;}
            o.inherit_monster(&attack);
            o.set_monster_creator(p.owner);
            o.receive_projectile(p.identity);
            // 激光由控制端按时钟重发，不同弹体仍须各自通过身份去重。
            m.thrown[n] = p.index!=30027;
            if m.info.monster_index==1032 && skill.index==2 {m.thrown.fill(true);}
            if m.info.monster_index == 50062 && skill.index == 0 {
                for (j, flag) in m.thrown.iter_mut().take(12).enumerate() {
                    *flag |= n / 4 != j / 4;
                }
            }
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
                        yaw,
                    },
                );
            }
            if p.index==30540 {m.remove_equipment(&[9]);}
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
        if p.index == 30005 { return self.receive_eye_explosion(sender, p, now); }
        if p.index == 30523 { return self.receive_rebirth_blast(sender, p, now); }
        if p.index == 30567 { return self.receive_sword_rain(sender,p,now); }
        if matches!(p.index,44001|30563) {return self.receive_spirit_explosion(sender,p,now);}
        let Some(seat) = self.roster.members.iter().position(|v| *v == Some(sender)) else {
            return Ok(false);
        };
        if sender == self.local_actor()
            || p.identity[0] != passive_network(seat as u8)
            || p.identity[1] == u16::MAX
            || self.has_object(p.identity)
            || !(p.direction.horizontal() || p.index==30068 && p.direction==ObjectDirection::Neutral)
        {
            return Ok(false);
        }
        // 820C8E 以 11h 选取活动对象，1025 同轮也可能对 APC 或召唤物创建。
        let other_monsters = self.monsters.len().saturating_sub(1);
        let Some(m) = self.monsters.iter_mut().find(|m| {
            Some(m.identity()) == p.owner
                && m.master() == Some(sender)
                && m.hp > 0
                && !m.acknowledged
        }) else {
            return Ok(false);
        };
        // 7C9620 在待机倒计时结束时发布 40002，状态十七可先于对象到达。
        if m.lord.is_some() {return m.receive_lord_laser(p,map,now);}
        if m.doll_master.is_some(){return m.receive_doll_stationary(p,map,now);}
        if self.summons.retired.contains(&p.identity) { return Ok(false); }
        if let Some(accepted) = m.receive_stationary_throw(p, now)? { return Ok(accepted); }
        if let Some(params)=&m.data.golem && matches!(p.index,30055|30022) {
            let [x,y,z]=m.position();
            let id=m.info.monster_index;
            let valid=match (id,p.index,m.state) {
                (76|78,30022,State::Attack(_))=>p.parameter==0 && p.position.map(i32::from)==[x+if id==76{-200}else{200},y,0],
                (77|61140,30055,State::Attack(i))=>m.data.skills[i].index==1 && p.parameter==params.ints[4] && p.position.map(i32::from)==[x,y,z+50],
                _=>false
            };
            if !valid || m.golem.as_ref().unwrap().received {return Ok(false)}
            m.install_stationary(p,m.data.attack_motion.stationary[&p.index].clone(),now)?;
            m.golem.as_mut().unwrap().received=true;
            return Ok(true)
        }
        if m.info.monster_index == 60011 && p.index == 40002 {
            let [x, y, z] = p.position.map(i32::from);
            if p.parameter != m.robot_explosion_level() || z != 0
                || m.vilmark.as_ref().unwrap().received_explosion
                || !m.accept_alarm_position(map, p.identity[1], [x, y])
            {
                return Ok(false);
            }
            m.install_stationary(p, m.data.attack_motion.stationary[&40002].clone(), now)?;
            let v = m.vilmark.as_mut().unwrap();
            v.explosion = Some((p.identity[1], [x, y]));
            v.received_explosion = true;
            return Ok(true);
        }
        let State::Attack(i) = m.state else {
            return Ok(false);
        };
        if m.info.monster_index != 273 && !native_rtti::evil_eye(m.info.monster_index) {
            let pos = p.position.map(i32::from);
            let [x, y, z] = m.position();
            let right = p.direction.initial_right();
            let (limit, level) = match (m.info.monster_index, m.data.skills[i].index, p.index) {
                (id, 0, 30022) if native_rtti::tau_beast(id) && right == m.right
                    && pos == salvo::tau_impact(m.position(), right) => (1, 0),
                (id, 2, 48043) if native_rtti::titan(id) && pos == [x, y, z] => (1, 0),
                (id, _, 30320) if native_rtti::hela(id) && p.direction==m.right.into() => (1,0),
                (3002, 15, 1025)
                    if pos[0] == 0
                        && pos[2] == 500
                        && (0..map.rows() as i32 * 12).contains(&pos[1]) =>
                {
                    (
                        self.roster.members.iter().flatten().count() + self.apcs.len() + other_monsters,
                        i32::from(m.identity()[1]),
                    )
                }
                (3001, slot @ (2 | 3), 30068)
                    if pos[2] == 0
                        && (0..map.columns() as i32 * 16).contains(&pos[0])
                        && (0..map.rows() as i32 * 12).contains(&pos[1]) =>
                {
                    (if slot == 2 { 4 } else { 3 }, 10)
                }
                (50004, 4, 30043) if pos == [x + if right { 30 } else { -30 }, y, z] => (1, 0),
                (50095, 5, 48012) if !right && pos[2] == 0
                    && (0..map.columns() as i32 * 16).contains(&pos[0])
                    && (0..map.rows() as i32 * 12).contains(&pos[1]) => (1,1),
                (1006 | 50073..=50076, 3, 48012)
                    if m.attack_motion.underground.is_some()
                        && pos[2] == 0
                        && (0..map.columns() as i32 * 16).contains(&pos[0])
                        && (0..map.rows() as i32 * 12).contains(&pos[1]) =>
                {
                    (1, 1)
                }
                (50073, 4, 30401) if pos == [x + if right { 60 } else { -60 }, y, z + 50] => (1, 0),
                (50096, 1, 340) if pos == [x, y, z] => (1, m.data.attack_motion.mine_level),
                _ => return Ok(false),
            };
            if m.attack_motion.emitted >= limit || level != p.parameter {
                return Ok(false);
            }
            if p.index == 48043 {
                m.native.disenchant = Some(pos);
            }
            m.install_stationary(p, m.data.attack_motion.stationary[&p.index].clone(), now)?;
            m.attack_motion.emitted += 1;
            return Ok(true);
        }
        if native_rtti::evil_eye(m.info.monster_index) {
            let bit = match (m.data.skills[i].index, p.index) {
                (0, 30305) => 1,
                (1, 48029) => 2,
                (1, 30301) if m.attack_motion.extra == Some(0) => 4,
                _ => return Ok(false),
            };
            let right = p.direction.initial_right();
            let (pos, level) = salvo::placement(p.index, m.position(), right, map);
            if m.native.received_laser & bit != 0
                || pos != p.position.map(i32::from)
                || level != p.parameter
            {
                return Ok(false);
            }
            let def = m.data.attack_motion.stationary[&p.index].clone();
            m.install_stationary(p, def, now)?;
            let handle = m.objects.instances.last().context("missing stationary object")?.id;
            m.record_eye_stationary(p.index, handle);
            m.native.received_laser |= bit;
            return Ok(true);
        }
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
        let (pos, segments) =
            salvo::laser_placement(m.position(), p.direction.initial_right(), map, [85, 50]);
        if pos != p.position.map(i32::from) || p.parameter != segments {
            return Ok(false);
        }
        let Some(definition) = m
            .data
            .native
            .as_ref()
            .and_then(|n| n.lasers.get(&slot))
        else {
            return Ok(false);
        };
        m.install_stationary(p, definition.clone(), now)?;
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
        if row.sender != sender
            || p.identity[0] != parent[0]
            || p.identity[1] == u16::MAX
            || p.identity == parent
            || self.has_object(p.identity)
            || p.direction != ObjectDirection::Neutral
            || u32::from(p.index) != row.definition.index
            || p.parameter != row.level
            || !row.accepts(pos)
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
        let attack = m.attack_values();
        let child = m
            .objects
            .instances
            .last_mut()
            .context("missing remote impact")?;
        child.peer_id = Some(p.identity);
        child.inherit_monster(&attack);
        self.summons.impacts.remove(&parent);
        Ok(Some(true))
    }
}
