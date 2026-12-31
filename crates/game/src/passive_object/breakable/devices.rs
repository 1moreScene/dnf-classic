//! 6263D0、62A280 的范围查询及 4FA848 的动态运动参数。时钟归 MAP 实例所有。
use crate::global::animation::IsEnd;
use crate::global::object::GetDirection;
use super::*;
use dnf_protocol::peer::{
    ObjectDirection, ParticleMovement, PassiveObjectPacket, StationaryObjectPacket,
};
type Packet = PassiveObjectPacket<ParticleMovement>;

/// 616D9B、61B074 经同一构造器 606750 登记 CNGateKeeper。
pub fn gate_keeper(index: u32) -> bool {
    matches!(index, 30397 | 30398)
}

#[derive(Default)]
pub(super) struct Device {
    pub last: i32,
    pub active: bool,
    pub(super) reset: i32,
    gate_check: Option<i32>,
    pub(super) targets: Vec<Identity>,
}

/// 629A60 复制本地 PTL 后才写角度和投掷距离。收包端用相同范围重建并核对完整运动块。
fn aimed(
    pvf: &Archive,
    owner: &str,
    index: u32,
    angle: i32,
    distance: i32,
) -> Result<Arc<ParticleDocument>> {
    let file = match index {
        1048 => "FastThrowStone",
        42001 => "IceMissile",
        40001 => "FireMissile",
        30021 => "AimingBomb",
        _ => anyhow::bail!("invalid bunker projectile"),
    };
    let mut doc = load_motion(pvf, &relative(owner, &format!("Particle/{file}.ptl"))?)?;
    let path = Arc::make_mut(&mut doc);
    path.rotation[0] = angle;
    if index == 30021 {
        ensure!(path.gravity > 0, "invalid bomb gravity");
        let flight = 2 * path.axes[2].first[0] * 1000 / path.gravity;
        ensure!(flight > 0, "invalid throwing time");
        crate::global::particle::SetSpeedToMoveParticle(path, 0, distance.min(250) * 1000 / flight);
        path.landing = "[vanish]".into();
    }
    Ok(doc)
}

impl PassiveObject {
    /// 4A8E70 对空来源爆炸仍查询创建控制端；角色所在席位不受房主判交限制。
    pub fn controls_independent_attack(&self)->bool {self.independent &&!self.remote}
    /// 空创建者身份在副本保留，收包端也可据此验证非房主发出的场地命中。
    pub fn independent_attack(&self)->bool {self.independent}
    /// 4FC970 先筛活动对象、敌我及非战斗队伍，再沿场景的 X、Y 轴检查矩形。
    pub(in crate::passive_object) fn device_targets(
        &self,
        width: i32,
        depth: i32,
    ) -> impl Iterator<Item = &Candidate> {
        let origin = self.position();
        self.scene.iter().filter(move |c| {
            c.alive
                && matches!(c.kind, Kind::Character(_) | Kind::Monster(_) | Kind::Apc)
                && c.team != self.team
                && crate::combat::relation::in_enemy_rectangle(origin, c.position, c.team, [width, depth])
        })
    }

    /// 625E60、62A830 在状态 3 安装开门目标表或火焰动作，状态 0 恢复主体。
    pub(crate) fn receive_device_state(
        &mut self,
        state: u8,
        args: &[i32],
        now: i32,
    ) -> Result<bool> {
        if self.native_map_state(state, args, now)? { return Ok(true); }
        if self.mechanism_state(state, args, now)? {
            return Ok(true);
        }
        if state == 2 && args.is_empty() && self.dm_notice(0) {
            return Ok(true);
        }
        if !matches!(state, 0 | 3) {
            return Ok(false);
        }
        // 61D290 的状态 0 只修改实例通行类型，不替换基础动画。
        if gate_keeper(self.definition.index) {
            ensure!(state == 0 && args.is_empty(), "invalid gate keeper state");
            if !self.stage.device.active {
                self.stage.device.active = true;
                self.pass_type = None;
                self.class_sound("BOSS_GATE_OPEN");
            }
            return Ok(true);
        }
        match self.kind() {
            Some(Breakable::Bunker) => {
                self.stage.device.targets.clear();
                if state == 3 {
                    let (&count, rest) = args.split_first().context("missing bunker targets")?;
                    ensure!(
                        rest.len() % 2 == 0 && count == i32::try_from(rest.len() / 2)?,
                        "invalid bunker targets"
                    );
                    for pair in rest.chunks_exact(2) {
                        self.stage
                            .device
                            .targets
                            .push([pair[0].try_into()?, pair[1].try_into()?]);
                    }
                    self.bunker_motion(now, false)?;
                    let slot = if self.stage.damaged { 9 } else { 6 };
                    let clip = self
                        .definition
                        .breakable
                        .as_ref()
                        .and_then(|d| d.motions.get(slot))
                        .and_then(Option::as_ref)
                        .context("missing bunker door")?;
                    ensure!(clip.clip.frames.len() > 1, "invalid bunker door");
                    // 长帧可能跨过整个开门动作，在附件被回收后仍要交付第二帧事件。
                    self.stage.device.reset = now.wrapping_add(clip.clip.frames[0].delay_ms);
                    let mut door = clip.start(now, 0.)?;
                    door.layer = 100;
                    *self.attached.first_mut().context("missing closed door")? = door;
                    self.class_sound("BUNKER_OPEN");
                } else {
                    self.bunker_motion(now, false)?;
                }
            }
            Some(Breakable::DragonHead) if matches!(self.definition.index, 1037 | 1041 | 1045) => {
                ensure!(args.is_empty(), "invalid flame state");
                if self.stage.damaged {
                    return Ok(true);
                }
                self.attack_enabled = state == 3;
                self.history.reset_for_attack();
                self.switch_map_motion((state == 3).then_some(1), now)?;
                // 槽 1 是喷火，动画结束要由房主发出状态 0，不能先走普通物件受击恢复。
                self.stage.returning = false;
                if state == 3 {
                    // 62616A 在物体前一行发射。+5C 仅由喷火动作推进，受击时和动作同时停止。
                    let (dx, dz) = if self.definition.index == 1045 { (42, 55) } else { (80, 50) };
                    let [x, y, z] = self.position();
                    let x = if self.motion.right { x + dx } else { x - dx };
                    self.start_map_emitter([x, y + 1, z + dz], now)?;
                    self.stage.device.reset = now;
                }
            }
            _ => return Ok(false),
        }
        self.stage.device.active = state == 3;
        Ok(true)
    }

    /// 2A0 由控制方发送，副本只走状态消费者，不自行重复抽取。
    pub(in crate::passive_object) fn device_state(&mut self, state: u8, arguments: Vec<i32>, now: i32) -> Result<()> {
        // +238 可以同步销毁自身（如 62CE30 的第五次受击），状态必须在这次 17h 前交付。
        let at = self.messages.len();
        self.receive_device_state(state, &arguments, now)?;
        if let Some([network_id, object_id]) = self.peer_id {
            self.messages.insert(at,
                dnf_protocol::peer::ObjectMessage::State(SetStatePacket {
                    network_id,
                    object_id,
                    state,
                    arguments,
                })
                .message()?,
            );
        }
        Ok(())
    }

    /// 625B50、625CC0、626236 按侧面或正面分别判断朝向。破损动作下停止新的攻击。
    fn dragon(&mut self, pvf: &Archive, network: u16, actor: &mut ObjectWorld, now: i32) -> Result<()> {
        if self.stage.damaged {
            return Ok(());
        }
        if self.stage.device.active {
            if now.wrapping_sub(self.stage.device.reset) > 500 {
                self.history.reset_for_attack();
                self.stage.device.reset = now;
            }
            if self.animation.as_ref().is_some_and(|a| IsEnd(a)) {
                self.motion_emitters.clear();
                if !self.remote {
                    self.device_state(0, vec![], now)?;
                }
            }
            return Ok(());
        }
        if self.remote
            || now.wrapping_sub(self.stage.device.last) <= 5000
            || matches!(self.definition.index, 1036 | 1040 | 1044)
        {
            return Ok(());
        }
        self.stage.device.last = now;
        let [x, y, z] = self.position();
        let front = self.definition.index >= 1045;
        let right = self.motion.right;
        let near = if front {
            self.device_targets(100, 200).any(|c| c.position[1] > y)
        } else {
            self.device_targets(200, 50).any(|c| {
                if right {
                    c.position[0] >= x
                } else {
                    c.position[0] <= x
                }
            })
        };
        if !near || self.random.next_value() % 100 >= 50 {
            return Ok(());
        }
        let data = &self.definition.document.int_data;
        let sign = if right { 1 } else { -1 };
        match self.definition.index {
            1037 | 1041 | 1045 => self.device_state(3, vec![], now)?,
            1038 | 1042 | 1046 => {
                let (index, path) = if front {
                    (30083, "Particle/DragonHeadEnergyBallVertical.ptl")
                } else {
                    (30082, "Particle/DragonHeadEnergyBall.ptl")
                };
                // 625D80 将 +2CC 创建返回的实例号保存到 +95C。横向的 625BD0 不作此登记。
                let id = actor.create_moving(
                    ObjectSpawn {
                        definition: ObjectDefinition::load(pvf, index)?.into(),
                        level: 0,
                        master: Some(self.candidate().key),
                    },
                    load_motion(pvf, &relative(&self.definition.owner, path)?)?,
                    [x + sign * data[9], y, z + data[10]],
                    right || front,
                    now,
                    self.peer_id.map(|source| (source, network)),
                )?;
                if front {
                    // 625E00 检查 21h 和 +44。当前创建已绑定席位，不能按模板放行其它投射物。
                    let child = actor.instances.iter_mut().find(|o| o.id == id)
                        .context("missing dragon projectile")?;
                    self.passage.allow(&mut child.passage);
                }
            }
            _ => self.map_child(
                data[13].try_into()?,
                data[9],
                [x + sign * data[10], y + data[11], z + data[12]],
                String::new(),
                ObjectDirection::Neutral,
            ),
        }
        Ok(())
    }

    /// 62A580 只在开门动画进入第二帧时按事先锁定的身份逐一重新查找目标。
    fn bunker(
        &mut self,
        pvf: &Archive,
        network: u16,
        actor: &mut ObjectWorld,
        now: i32,
    ) -> Result<()> {
        if self.remote || self.stage.returning {
            return Ok(());
        }
        if !self.stage.device.active {
            if now.wrapping_sub(self.stage.device.last) < 3000 {
                return Ok(());
            }
            self.stage.device.last = now;
            if self.random.next_value() % 100 > 10 {
                return Ok(());
            }
            let mut targets: Vec<_> = self
                .device_targets(250, 75)
                .filter_map(|c| c.network)
                .collect();
            if targets.is_empty() {
                return Ok(());
            }
            if self.random.next_value() % 100 > 10 {
                targets.truncate(1);
            }
            let mut args = vec![targets.len().try_into()?];
            for id in targets {
                args.extend(id.map(i32::from));
            }
            return self.device_state(3, args, now);
        }
        if now.wrapping_sub(self.stage.device.reset) < 0 {
            return Ok(());
        }
        for id in std::mem::take(&mut self.stage.device.targets) {
            let Some(c) = self.scene.iter().find(|c| c.network == Some(id) && c.alive) else {
                continue;
            };
            let [x, y, z] = self.position();
            let mut angle = homing::direction([x, y, z], c.position);
            let distance =
                crate::global::motion::GetDistanceObject(self.position(), c.position, false);
            let data = &self.definition.document.int_data;
            let (index, level) = match self.random.next_value() % 10 {
                0..=3 => (1048, 0),
                4..=6 => (42001, data[9]),
                7..=8 => (40001, data[10]),
                _ => (30021, 0),
            };
            let right = index != 42001 || !(90..270).contains(&angle);
            if !right {
                angle = 180 - angle;
            }
            let doc = aimed(pvf, &self.definition.owner, index, angle, distance)?;
            let spawn = ObjectSpawn {
                definition: ObjectDefinition::load(pvf, index)?.into(),
                level,
                master: Some(self.candidate().key),
            };
            actor.create_moving(
                spawn,
                doc,
                [x, y + 10, z + 50],
                right,
                now,
                self.peer_id.map(|id| (id, network)),
            )?;
        }
        self.device_state(0, vec![], now)
    }

    /// 4FA010 精灵和机关共用当前动画碰撞。禁用受击框和死亡各自阻断接触。
    pub fn character_contact(
        &self,
        r: &crate::character::runtime::CharacterRuntime,
    ) -> Option<crate::collision::CollisionBox> {
        if self.dead || !self.attack_enabled || r.hp.dead || !r.hit_enabled || !r.damage_box_enabled
        {
            return None;
        }
        let frame = r.resources.motions.current_frame()?;
        crate::collision::intersect_animation_boxes(
            self.attack_box_slice(),
            self.position(),
            self.motion.right,
            &frame.damage_boxes,
            r.position(),
            GetDirection(&r.resources) == MovementDirection::Right,
        )
    }

    /// 地图直接创建的攻击对象保留创建者，角色只提供网络编号。
    pub fn device_attack(&self) -> bool {
        self.attack_enabled
            && !self.dead
            && self.attack.is_some()
            && (self.independent || self.definition.index == 1014 || self.target_controlled_field()
                || matches!(self.definition.index, 866 | 881..=883 | 1063 | 344)
                // 51EF52 取当前动作的攻击框。MAP 上的附加 ACT 也可在换动作时启用攻击，
                // 例如倒下的书柜从未声明 ON ATTACKSUCCESS，待机时由 ATTACKRECT OFF 关闭。
                || (self.peer_id.is_some_and(|id| id[0] == dnf_protocol::peer::MAP_OBJECT_NETWORK)
                    && (self.definition.basic.attack_trigger(&self.definition.document)
                        || self.custom_program().is_some())
                    && !self.attack_box_slice().is_empty())
                || matches!(
                    self.kind(),
                    Some(
                        Breakable::DragonHead
                            | Breakable::RollingStone
                            | Breakable::Spiner
                            | Breakable::TwistFootHold
                            | Breakable::Chandelier
                            | Breakable::ChandelierWithSwitch
                            | Breakable::ChandelierWithAction
                    )
                )
                // 60DAB0 产生的地雷与直接布雷保留怪物来源，在怪物物件表判交。
                // 只有无怪物攻击来源的机关地雷由房主在地图表判交。
                || self.kind() == Some(Breakable::MinePressure) && self.inherited_attack.is_none()
                || matches!(self.master, Some(Key::Passive(None, _)))
                    && matches!(
                        self.definition.index,
                        48045
                            | 30095
                            | 30082
                            | 30083
                            | 1048
                            | 42001
                            | 40001
                            | 30021
                            | 40003
                            | 40006
                            | 40008
                    ))
    }
}

impl ObjectWorld {
    /// 61D410 只在房主端判定。前两项是消息编号，后续每项累加该模板在本次地下城的击杀次数。
    pub fn update_gate_keepers(&mut self, kills: &BTreeMap<i32, usize>, now: i32) -> Result<()> {
        for o in self.instances.iter_mut().filter(|o| {
            !o.dead && !o.remote && gate_keeper(o.definition.index) && !o.stage.device.active
        }) {
            let last = o.stage.device.gate_check.get_or_insert(o.motion.spawn.at);
            if now.wrapping_sub(*last) < 1000 {
                continue;
            }
            *last = now;
            let required = o
                .definition
                .document
                .int_data
                .get(2..)
                .context("missing gate keeper messages")?;
            let count: usize = required.iter().filter_map(|id| kills.get(id)).sum();
            if count >= required.len() {
                o.device_state(0, Vec::new(), now)?;
            }
        }
        Ok(())
    }

    /// 机关在物件时钟推进后读取真实附件帧。投掷物在控制席位登记。
    pub fn update_devices(
        &mut self,
        pvf: &Archive,
        seat: u8,
        actor: &mut ObjectWorld,
        now: i32,
    ) -> Result<()> {
        self.update_backbone(pvf, seat, actor, now, crate::character::damage::system_milliseconds)?;
        self.switch_chandeliers();
        self.publish_map_devices(seat, actor, now)?;
        for o in self.instances.iter_mut().filter(|o| !o.dead) {
            o.advance_tripwire(now)?;
            o.advance_mechanism(now)?;
            match o.kind() {
                Some(Breakable::StarfishEgg) => o.advance_egg(now)?,
                Some(Breakable::Bunker) => {
                    o.bunker(pvf, dnf_protocol::peer::passive_network(seat), actor, now)?
                }
                Some(Breakable::DragonHead) => {
                    o.dragon(pvf, dnf_protocol::peer::passive_network(seat), actor, now)?
                }
                _ if field_object(o.definition.index) => o.update_field(actor, now, self.map_cleared)?,
                _ => {}
            }
        }
        Ok(())
    }

    /// 龙头气体和黏液没有预告状态。黏液的 15 先于 17 到达时仍以在场的蛋为来源。
    pub fn expect_device_child(
        &mut self,
        p: &StationaryObjectPacket<0>,
        seat: u8,
        actor: &mut ObjectWorld,
    ) -> Result<()> {
        if actor.instances.iter().any(|o| o.local_identity() == p.identity) { return Ok(()); }
        if actor.instances.iter_mut().any(|o|o.expect_falling_child(p)) {actor.collect_outputs();return Ok(());}
        let mut tripwire=false;
        for o in &mut self.instances {if o.expect_tripwire_child(p,o.last)? {tripwire=true;break;}}
        if tripwire {
            self.route_map_children(seat, actor);
            return Ok(());
        }
        if let Some(o) = self.instances.iter_mut().find(|o| {
            !o.dead
                && o.remote
                && o.peer_id == p.owner
                && (matches!(o.definition.index, 1039 | 1043 | 1047)
                    || matches!(
                        o.kind(),
                        Some(
                            Breakable::StarfishEgg
                                | Breakable::EventBarrier
                                | Breakable::MinePressure
                        )
                    ))
        }) {
            if o.kind() == Some(Breakable::MinePressure) {
                let d = &o.definition.document.int_data;
                if o.stage.device.active
                    && !o.stage.mechanism.started
                    && i32::from(p.index) == d[0]
                    && p.parameter == d[1]
                    && p.position.map(i32::from) == o.position()
                    && p.direction == ObjectDirection::Neutral
                {
                    o.pressure_child();
                    self.route_map_children(seat, actor);
                }
                return Ok(());
            }
            if o.kind() == Some(Breakable::EventBarrier) {
                let [x, y, z] = o.position();
                if !o.stage.mechanism.started
                    && p.index == 40008
                    && p.parameter == o.definition.document.int_data[9]
                    && p.position.map(i32::from) == [x, y, z - 10]
                    && p.direction == o.motion.right.into()
                {
                    o.stage.mechanism.started = true;
                    o.map_child(
                        40008,
                        p.parameter,
                        [x, y, z - 10],
                        String::new(),
                        p.direction,
                    );
                    self.route_map_children(seat, actor);
                }
                return Ok(());
            }
            if o.kind() == Some(Breakable::StarfishEgg) {
                if p.index == 1031
                    && p.parameter == 0
                    && p.position.map(i32::from) == o.position()
                    && p.direction == o.motion.right.into()
                {
                    o.egg_pool();
                    self.route_map_children(seat, actor);
                }
                return Ok(());
            }
            let [x, y, z] = o.position();
            let d = &o.definition.document.int_data;
            let pos = [
                x + if o.motion.right { d[10] } else { -d[10] },
                y + d[11],
                z + d[12],
            ];
            if p.position.map(i32::from) == pos
                && p.direction == ObjectDirection::Neutral
                && d[13] == i32::from(p.index)
                && d[9] == p.parameter
            {
                o.map_child(p.index.into(), p.parameter, pos, String::new(), p.direction);
                self.route_map_children(seat, actor);
            }
        }
        Ok(())
    }

    /// 944F0D 对动态发射只接受原模板可产生的运动块。子对象不得冒用普通 ACT 路径。
    pub fn receive_device_motion(
        &self,
        pvf: &Archive,
        p: &Packet,
        actor: &mut ObjectWorld,
        now: i32,
    ) -> Result<bool> {
        let Some(o) = self
            .instances
            .iter()
            .find(|o| !o.dead && o.remote && o.peer_id == Some(p.owner))
        else {
            return Ok(false);
        };
        let [x, y, z] = o.position();
        let d = &o.definition.document.int_data;
        let index = u32::from(p.index);
        let doc = match (o.definition.index, index) {
            (1038 | 1042, 30082) | (1046, 30083) => {
                let right = o.motion.right || index == 30083;
                if p.parameter != 0
                    || p.motion.right != right
                    || p.motion.position != [x + if right { d[9] } else { -d[9] }, y, z + d[10]]
                {
                    return Ok(false);
                }
                let name = if index == 30083 {
                    "Particle/DragonHeadEnergyBallVertical.ptl"
                } else {
                    "Particle/DragonHeadEnergyBall.ptl"
                };
                load_motion(pvf, &relative(&o.definition.owner, name)?)?
            }
            (1015 | 8496, 1048 | 42001 | 40001 | 30021) => {
                let level = match index {
                    42001 => d[9],
                    40001 => d[10],
                    _ => 0,
                };
                let angle = i32::from(p.motion.rotation[0]);
                if p.parameter != level
                    || p.motion.position != [x, y + 10, z + 50]
                    || !(-89..360).contains(&angle)
                    || (!p.motion.right && index != 42001)
                {
                    return Ok(false);
                }
                let mut doc = aimed(pvf, &o.definition.owner, index, angle, 250)?;
                if index == 30021 {
                    let speed = p.motion.first[0][0];
                    if !(0..=doc.axes[0].first[0]).contains(&speed) {
                        return Ok(false);
                    }
                    crate::global::particle::SetSpeedToMoveParticle(Arc::make_mut(&mut doc), 0, speed);
                }
                doc
            }
            _ => return Ok(false),
        };
        actor.accept_motion(pvf, p, doc, Some(o.candidate().key), now)
    }
}

/// 两份原档 OBJ 共用房主检查，非房主只接受状态包，重复处理不会再开门。
#[test]
fn gate_keeper_party() -> Result<()> {
    use dnf_protocol::peer::MAP_OBJECT_NETWORK;
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    for id in [30397, 30398] {
        let def = Arc::new(ObjectDefinition::load(&pvf, id)?);
        let mut host = ObjectWorld::default();
        let mut guest = ObjectWorld::default();
        for (world, remote) in [(&mut host, false), (&mut guest, true)] {
            world.install_map_control(Arc::from([]), remote);
            world.create_stationary(
                def.clone(),
                [300, 180, 0],
                true,
                1,
                100,
                (MAP_OBJECT_NETWORK, Some(8)),
            )?;
            world.advance_on_map(100, [0; 3], true, None)?;
        }
        let mut kills = BTreeMap::new();
        let (last, rest) = def.document.int_data[2..].split_last().unwrap();
        for &m in rest {
            kills.insert(m, 1);
        }
        host.update_gate_keepers(&kills, 1100)?;
        kills.insert(*last, 1);
        host.update_gate_keepers(&kills, 2099)?;
        guest.update_gate_keepers(&kills, 2100)?;
        for world in [&mut host, &mut guest] {
            assert!(world.take_messages().is_empty());
            assert_eq!(
                world.instances[0].pass_type.as_deref(),
                Some("[do not pass]")
            );
        }
        host.update_gate_keepers(&kills, 2100)?;
        let messages = host.take_messages();
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].opcode, SET_STATE);
        let p = SetStatePacket::decode_body(&messages[0].body)?;
        assert_eq!(
            (p.network_id, p.object_id, p.state),
            (MAP_OBJECT_NETWORK, 8, 0)
        );
        for _ in 0..2 {
            guest.receive_object_state(&p, 2100)?;
        }
        for world in [&mut host, &mut guest] {
            assert!(world.instances[0].pass_type.is_none());
            world.install_map_control(Arc::from([]), false);
            world.update_gate_keepers(&kills, 3200)?;
            assert!(world.take_messages().is_empty());
        }
    }
    Ok(())
}

/// 双端独立时钟，检查动态运动块、火焰时钟和气体。拒绝篡改过的速度和重复创建。
#[test]
fn breakable_device_creation() -> Result<()> {
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, MAP_OBJECT_NETWORK, SET_STATE};
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    for id in [1037, 1038, 1039, 1045, 1046, 1047, 1015] {
        let mut host = ObjectWorld::default();
        let mut guest = ObjectWorld::default();
        let mut actor = ObjectWorld::default();
        let mut remote = ObjectWorld::default();
        actor.install_scene([0x111, 11], false, Arc::from([]));
        remote.install_scene([0x111, 11], true, Arc::from([]));
        let def = Arc::new(ObjectDefinition::load(&pvf, id)?);
        for (w, r) in [(&mut host, false), (&mut guest, true)] {
            w.install_map_control(Arc::from([]), r);
            w.create_stationary(
                def.clone(),
                [300, 180, 0],
                true,
                1,
                0,
                (MAP_OBJECT_NETWORK, Some(8)),
            )?;
            let mut target = w.instances[0].candidate();
            target.kind = Kind::Character(0);
            target.key = Key::Character([0x111, 11]);
            target.network = Some([0x111, 11]);
            target.team = Some(0);
            target.position = [360, 195, 0];
            w.install_map_control(Arc::from([target]), r);
        }
        let mut clock = 0;
        let mut created = false;
        for _ in 0..100 {
            clock += 5001;
            host.advance_on_map(clock, [0; 3], true, None)?;
            host.update_devices(&pvf, 0, &mut actor, clock)?;
            for p in host
                .take_messages()
                .into_iter()
                .filter(|p| p.opcode == SET_STATE)
            {
                guest.receive_object_state(&SetStatePacket::decode_body(&p.body)?, clock)?;
            }
            host.route_map_children(0, &mut actor);
            crate::particle_scene::ParticleScene::default().advance(&pvf, &mut actor, clock)?;
            if matches!(id, 1037 | 1045) && host.instances[0].device_attack() {
                assert!(guest.instances[0].device_attack());
                clock += 5001;
                host.advance_on_map(clock, [0; 3], true, None)?;
                host.update_devices(&pvf, 0, &mut actor, clock)?;
                assert!(!host.instances[0].device_attack());
                for msg in host
                    .take_messages()
                    .into_iter()
                    .filter(|m| m.opcode == SET_STATE)
                {
                    guest.receive_object_state(&SetStatePacket::decode_body(&msg.body)?, clock)?;
                }
                assert!(!guest.instances[0].device_attack());
                created = true;
            }
            for msg in actor
                .take_messages()
                .into_iter()
                .filter(|p| p.opcode == CREATE_PASSIVE_OBJECT)
            {
                if matches!(id, 1039 | 1047) {
                    let p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                    guest.expect_device_child(&p, 0, &mut remote)?;
                    assert!(remote.receive_child(&pvf, &p, clock)?);
                } else {
                    let mut p = Packet::decode_particle(&msg.body)?;
                    p.motion.gravity += 1;
                    assert!(!guest.receive_device_motion(&pvf, &p, &mut remote, clock)?);
                    p.motion.gravity -= 1;
                    assert!(guest.receive_device_motion(&pvf, &p, &mut remote, clock)?);
                    assert!(!guest.receive_device_motion(&pvf, &p, &mut remote, clock)?);
                }
                assert_eq!(
                    actor.instances[0].position(),
                    remote.instances[0].position()
                );
                assert!(remote.instances[0].device_attack(), "inactive device {id}");
                if id == 1046 {
                    let body = MovementBody::passive(&host.instances[0]);
                    let obstacle = crate::world::PassiveObjectCollision::from_instance(&host.instances[0]).unwrap();
                    let map = crate::world::CNRDMap {
                        tiles: vec![vec![[0; 14]; 20]; 4],
                        extended_tiles: vec![],
                        virtual_movable_area: vec![],
                        passive_objects: vec![obstacle],
                    };
                    let position = host.instances[0].position();
                    let check = |o: &PassiveObject| o.can_move_to(
                        position, Some(&map), std::slice::from_ref(&body), &mut None,
                    );
                    assert!(check(&actor.instances[0]));
                    assert!(!check(&remote.instances[0]));
                    for index in [20032, 30083] {
                        actor.create(ObjectDefinition::load(&pvf, index)?.into(),
                            position.map(|n| n as f32), true, clock)?;
                        assert!(!check(actor.instances.last().unwrap()), "unregistered {index}");
                    }
                }
                created = true;
            }
            if created {
                break;
            }
        }
        assert!(created, "inactive emitter {id}");
    }
    Ok(())
}
